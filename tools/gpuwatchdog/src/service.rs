//! The machine itself: the world the service runs in.
//!
//! This is the only module that calls the C library and the only one with
//! `unsafe` in it. Everything the watchdog decides is decided elsewhere,
//! against `World`, where a test can stand in for the machine; what is here
//! is each call's own small behaviour, and the tests below hold as much of
//! that as can be held without signalling anything, locking anything or
//! starting notify-send.

use std::ffi::CStr;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::os::fd::IntoRawFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once, PoisonError};
use std::time::{Duration, Instant};

use crate::py;
use crate::world::{
    Child, ChildFailed, EINTR, EINVAL, EIO, EISDIR, ENOENT, ESRCH, Flow, Job, LocalTime, OsError,
    Signal, Stat, World,
};

/// Set by SIGINT, once a sleep has asked to hear of it. See `Service::sleep`.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// The handler goes in once.
static HEEDING: Once = Once::new();

/// The service's world. It holds nothing of the machine: no file stays open
/// between two reads, and nothing is cached.
pub(crate) struct Service {
    /// What a sleep looks at to know it was interrupted.
    interrupted: &'static AtomicBool,
    /// Whether the first sleep takes SIGINT over. A test's does not: it
    /// would change what Ctrl-C does to the whole test run.
    heeds_sigint: bool,
}

impl Service {
    pub(crate) fn new() -> Self {
        Self {
            interrupted: &INTERRUPTED,
            heeds_sigint: true,
        }
    }

    /// The machine's own world for a test in another file: its sleeps leave
    /// SIGINT as the test run has it, and are never told to stop.
    #[cfg(test)]
    pub(crate) fn leaving_sigint_alone() -> Self {
        static NEVER: AtomicBool = AtomicBool::new(false);
        Self {
            interrupted: &NEVER,
            heeds_sigint: false,
        }
    }

    /// kill(2) of this very process with signal 0, which sends nothing and
    /// only asks whether one could be sent: the start-up rehearsal's way
    /// through the code a real signal takes. What it answers does not
    /// matter (a unit that filters the call answers EPERM).
    pub(crate) fn probe_kill(&self) -> Result<(), OsError> {
        // SAFETY: getpid takes nothing and cannot fail.
        send(unsafe { libc::getpid() }, 0)
    }
}

/// THP off for this process: `prctl(PR_SET_THP_DISABLE, 1, 0, 0, 0)`, the
/// first thing `main` does, whatever comes of it.
///
/// The allocator of MinkaDE's one binary asks for huge pages for its heap,
/// and this machine compacts memory to find one: a first write into a fresh
/// 2 MiB of heap took a median of 245 microseconds and up to 12.8 ms
/// (30/11/2026), and 1 to 2 microseconds with this set. A stage that grows
/// the heap would pay that at the moment memory is at its shortest.
pub(crate) fn disable_thp() {
    let (on, unused): (libc::c_ulong, libc::c_ulong) = (1, 0);
    // SAFETY: PR_SET_THP_DISABLE takes four integers and touches no memory
    // of ours.
    unsafe { libc::prctl(libc::PR_SET_THP_DISABLE, on, unused, unused, unused) };
}

/// SIGXFSZ ignored, as Python's start-up ignored it: a write that runs into
/// a file-size limit then fails with EFBIG, which a capture reports and the
/// loop outlives, where the signal's own action is the end of the process
/// in the middle of a stage. The unit sets no such limit; a shell's
/// `ulimit -f` does. notify-send is started with it ignored too (Python
/// put it back for its child), and writes no file.
pub(crate) fn ignore_sigxfsz() {
    // SAFETY: signal takes two integers, and to ignore a signal is to give
    // it no handler of ours to run.
    unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_IGN) };
}

/// `os.strerror(errno)`: the C library's text for an errno, in the C locale
/// (nothing in this program sets another), and `Unknown error N` for a
/// number it has no text for.
pub(crate) fn strerror(errno: i32) -> String {
    let mut buffer = [0_u8; 256];
    // SAFETY: the pointer and the length are those of `buffer`, which
    // strerror_r writes a string into and does not keep. (The libc crate
    // binds the XSI function, which fills the buffer and returns a status.)
    unsafe { libc::strerror_r(errno, buffer.as_mut_ptr().cast(), buffer.len()) };
    match CStr::from_bytes_until_nul(&buffer) {
        Ok(message) if !message.is_empty() => py::text(message.to_bytes()),
        _ => format!("Unknown error {errno}"),
    }
}

/// The errno of a failed call of std's. Each one made here is a system
/// call, so there is one; std itself refuses only a path with a NUL in it,
/// which is an invalid argument.
fn errno_of(error: &io::Error) -> i32 {
    match error.raw_os_error() {
        Some(errno) => errno,
        None if error.kind() == io::ErrorKind::InvalidInput => EINVAL,
        None => EIO,
    }
}

/// The errno of the libc call that has just failed.
fn last_errno() -> i32 {
    errno_of(&io::Error::last_os_error())
}

/// CLOCK_MONOTONIC's reading as a double of seconds, converted as CPython
/// converts it: a whole number of seconds by itself, anything else as
/// nanoseconds divided by 1e9.
fn seconds_of(seconds: impl Into<i64>, nanoseconds: impl Into<i64>) -> f64 {
    let (seconds, nanoseconds) = (seconds.into(), nanoseconds.into());
    if nanoseconds == 0 {
        return seconds as f64;
    }
    match seconds
        .checked_mul(1_000_000_000)
        .and_then(|whole| whole.checked_add(nanoseconds))
    {
        Some(total) => total as f64 / 1e9,
        None => seconds as f64 + nanoseconds as f64 / 1e9,
    }
}

/// A field of a broken-down time, none of which is negative.
fn field(value: libc::c_int) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

/// The PID to hand kill(2), or none: a process has a PID above 0. Zero and
/// the negative numbers name process groups, and -1 every process there is,
/// so none of them is ever passed on, whatever a walk read.
fn target(pid: i32) -> Option<libc::pid_t> {
    (pid > 0).then_some(pid)
}

/// kill(2). One copy of it, so that the rehearsal's probe warms the code a
/// stage's signal runs.
#[inline(never)]
fn send(pid: libc::pid_t, signal: libc::c_int) -> Result<(), OsError> {
    // SAFETY: kill takes two integers. Which process it reaches is the
    // caller's care: `target()` for a stage, this process for the probe.
    if unsafe { libc::kill(pid, signal) } == 0 {
        Ok(())
    } else {
        Err(OsError::new(last_errno()))
    }
}

/// One line and its newline to a descriptor, as one write(2): a line of the
/// journal is whole or absent, and never sits in a buffer. (`println!`
/// would do neither for a long line, and panics when the write fails.)
/// A short write is finished and an interrupted one made again.
fn write_line(descriptor: libc::c_int, line: &str) -> Result<(), OsError> {
    let mut bytes = Vec::with_capacity(line.len() + 1);
    bytes.extend_from_slice(line.as_bytes());
    bytes.push(b'\n');
    let mut left = bytes.as_slice();
    while !left.is_empty() {
        // SAFETY: the pointer and the length are those of `left`, a live
        // slice that write only reads.
        let wrote = unsafe { libc::write(descriptor, left.as_ptr().cast(), left.len()) };
        match usize::try_from(wrote) {
            Ok(0) => return Err(OsError::new(EIO)),
            Ok(count) => left = left.get(count..).unwrap_or_default(),
            Err(_) => {
                let errno = last_errno();
                if errno != EINTR {
                    return Err(OsError::new(errno));
                }
            }
        }
    }
    Ok(())
}

/// Close-on-exec for every descriptor above the standard three, which
/// closes none of them here. What this module opens has the flag from its
/// open; a descriptor the watchdog was started with may not (a shell's
/// `3>>file`), and would go on to notify-send, which runs as the user. A
/// kernel that cannot do it (before 5.11) is let pass.
fn keep_descriptors_from_children() {
    // SAFETY: close_range takes three integers, and with this flag it only
    // sets a flag on the descriptors that are open.
    unsafe {
        libc::close_range(
            3,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC as libc::c_int,
        );
    }
}

extern "C" fn on_sigint(_signal: libc::c_int) {
    INTERRUPTED.store(true, Ordering::Relaxed);
}

/// Take SIGINT over, unless it was being ignored (a shell starts a
/// background job that way, and Ctrl-C is then not for it): from here it
/// only sets a flag, which the sleep in progress and every later one answer
/// with `Flow::Stop`.
///
/// This is what Python's KeyboardInterrupt was to the script: a stage that
/// is inside its grace loop writes its capture, and the process leaves with
/// status 130. It goes in at the first sleep, because a sleep is the only
/// place a stop can be heard. In the service that is the sleep of no time
/// the start-up rehearsal makes, once the command line is read and the
/// memory lock reported. Until then, and for the whole of `--once`, which
/// never sleeps, Ctrl-C ends the process at once, as it ended the script.
/// SIGTERM is left alone: systemd's stop still ends the watchdog where it
/// stands.
fn heed_sigint() {
    // SAFETY: a sigaction is integers, a mask and a pointer, for which all
    // zeroes is a value. Both calls are given pointers to live values, and
    // the handler does one thing, which a signal handler may do: it stores
    // into an atomic.
    unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        if libc::sigaction(libc::SIGINT, std::ptr::null(), &mut old) != 0
            || old.sa_sigaction == libc::SIG_IGN
        {
            return;
        }
        let mut new: libc::sigaction = std::mem::zeroed();
        new.sa_sigaction = on_sigint as extern "C" fn(libc::c_int) as libc::sighandler_t;
        // A sleep is interrupted whatever this says; nothing else need be.
        new.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut new.sa_mask);
        libc::sigaction(libc::SIGINT, &new, std::ptr::null_mut());
    }
}

/// The longest one nap of a sleep: a sleep longer than this is taken in
/// several, so that no single request is too large for the kernel.
const NAP: Duration = Duration::from_secs(3600);

// ---- the memory lock ---------------------------------------------------------

/// mlockall(2)'s flags: what is mapped now, what is mapped later, and each
/// page only from its first use. See `Service::lock_memory`.
pub(crate) const LOCK_FLAGS: libc::c_int = libc::MCL_CURRENT | libc::MCL_FUTURE | libc::MCL_ONFAULT;

/// More segments than libc and the loader have between them (five and
/// four, as built today).
const SEGMENTS: usize = 32;

/// The mapped segments of the C library and of the loader: (start, length),
/// in whole pages.
struct Segments {
    found: [(usize, usize); SEGMENTS],
    count: usize,
    page: usize,
}

/// Whether a loaded object is the C library or the loader, by the path the
/// loader gives it: `/usr/lib/libc.so.6`, `/lib64/ld-linux-x86-64.so.2`.
fn locked_whole(name: &[u8]) -> bool {
    const LOADER: &[u8] = b"/ld-linux";
    name.ends_with(b"/libc.so.6") || name.windows(LOADER.len()).any(|part| part == LOADER)
}

/// The whole pages a segment covers: (start, length). None for a segment
/// that is empty or whose addresses do not add up.
fn page_span(base: usize, address: usize, size: usize, page: usize) -> Option<(usize, usize)> {
    if page == 0 {
        return None;
    }
    let first = base.checked_add(address)?;
    let start = first.checked_sub(first % page)?;
    let end = first.checked_add(size)?.checked_next_multiple_of(page)?;
    let length = end.checked_sub(start)?;
    (length > 0).then_some((start, length))
}

/// dl_iterate_phdr's callback: note the segments of an object that is to be
/// locked whole, and go on to the next.
unsafe extern "C" fn note_segments(
    info: *mut libc::dl_phdr_info,
    _size: libc::size_t,
    data: *mut libc::c_void,
) -> libc::c_int {
    // SAFETY: the loader calls this with a description of one loaded object
    // that is good for the length of the call, and `data` is the `Segments`
    // that `segments_to_lock` lent to dl_iterate_phdr for as long.
    let (info, segments) = unsafe {
        let (Some(info), Some(segments)) = (info.as_ref(), data.cast::<Segments>().as_mut()) else {
            return 0;
        };
        (info, segments)
    };
    if info.dlpi_name.is_null() || info.dlpi_phdr.is_null() {
        return 0;
    }
    // SAFETY: the name is a NUL-terminated string of the loader's, and the
    // headers are `dlpi_phnum` of them at `dlpi_phdr`, both good for the
    // length of the call.
    let (name, headers) = unsafe {
        (
            CStr::from_ptr(info.dlpi_name).to_bytes(),
            std::slice::from_raw_parts(info.dlpi_phdr, usize::from(info.dlpi_phnum)),
        )
    };
    if !locked_whole(name) {
        return 0;
    }
    for header in headers {
        // A segment with no access at all is the gap between two others.
        if header.p_type != libc::PT_LOAD || header.p_flags == 0 {
            continue;
        }
        let span = page_span(
            info.dlpi_addr as usize,
            header.p_vaddr as usize,
            header.p_memsz as usize,
            segments.page,
        );
        if let (Some(span), Some(slot)) = (span, segments.found.get_mut(segments.count)) {
            *slot = span;
            segments.count += 1;
        }
    }
    0
}

/// Where the C library and the loader are mapped. It reads the loader's own
/// list and changes nothing.
fn segments_to_lock() -> Segments {
    // SAFETY: sysconf takes an integer.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let mut segments = Segments {
        found: [(0, 0); SEGMENTS],
        count: 0,
        page: usize::try_from(page)
            .ok()
            .filter(|page| *page > 0)
            .unwrap_or(4096),
    };
    // SAFETY: the callback is given `segments`, which outlives the call, and
    // nothing else; dl_iterate_phdr keeps neither.
    unsafe { libc::dl_iterate_phdr(Some(note_segments), (&raw mut segments).cast()) };
    segments
}

impl World for Service {
    fn read(&self, path: &str) -> Result<Vec<u8>, OsError> {
        // Two steps, and only the first names the path: /proc/<pid>/stack
        // opens for anybody and then refuses the read, and the line that
        // makes in a capture has no path in it.
        let mut file = fs::File::open(path).map_err(|error| OsError::at(errno_of(&error), path))?;
        // Python's open() refused a directory here, by name. No path the
        // watchdog reads is one.
        if file.metadata().is_ok_and(|node| node.is_dir()) {
            return Err(OsError::at(EISDIR, path));
        }
        // To the end of the file: one in /proc says its size is 0.
        let mut data = Vec::new();
        let mut chunk = [0_u8; 8192];
        loop {
            match file.read(&mut chunk) {
                Ok(0) => return Ok(data),
                Ok(count) => data.extend_from_slice(chunk.get(..count).unwrap_or_default()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(OsError::new(errno_of(&error))),
            }
        }
    }

    fn list(&self, path: &str) -> Result<Vec<String>, OsError> {
        // All of it before any of it is used. A directory is read in
        // several calls, and for /proc/<pid>/fdinfo and /proc/<pid>/task
        // one of them answers ENOENT once the process has gone: that is the
        // failure of the whole listing, as `os.listdir` made it, not the
        // end of a shorter one. In the kernel's order, which nothing here
        // sorts: PIDs rising in /proc, fds rising in an fdinfo.
        let failed = |error: io::Error| OsError::at(errno_of(&error), path);
        let mut names = Vec::new();
        for entry in fs::read_dir(path).map_err(failed)? {
            names.push(py::text(entry.map_err(failed)?.file_name().as_bytes()));
        }
        Ok(names)
    }

    fn stat(&self, path: &str) -> Result<Stat, OsError> {
        // Following links: the node an fd is open on, not the link in
        // /proc/<pid>/fd that leads to it.
        let node = fs::metadata(path).map_err(|error| OsError::at(errno_of(&error), path))?;
        Ok(Stat {
            mode: node.mode(),
            rdev: node.rdev(),
        })
    }

    fn mkdir(&self, path: &str) -> Result<(), OsError> {
        fs::create_dir(path).map_err(|error| OsError::at(errno_of(&error), path))
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<(), OsError> {
        // open(path, "w"): made or cut to nothing, 0o666 less the umask,
        // following a link at the name. Then the bytes, and the close,
        // whose own failure Python reported too (a full disk or a quota can
        // wait until then to say so). No sync: that would be a wait on the
        // disk the script never made.
        let mut file =
            fs::File::create(path).map_err(|error| OsError::at(errno_of(&error), path))?;
        let written = file
            .write_all(data)
            .map_err(|error| OsError::new(errno_of(&error)));
        let descriptor = file.into_raw_fd();
        // SAFETY: `descriptor` was the file's own until the line above gave
        // it up, and it is closed once, here.
        let closed = unsafe { libc::close(descriptor) };
        written?;
        if closed == 0 {
            Ok(())
        } else {
            Err(OsError::new(last_errno()))
        }
    }

    fn monotonic(&self) -> f64 {
        // SAFETY: a timespec is integers, for which all zeroes is a value,
        // and clock_gettime is given a pointer to that live value. It
        // cannot fail for this clock (clock_gettime(2)).
        let now = unsafe {
            let mut now: libc::timespec = std::mem::zeroed();
            libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now);
            now
        };
        seconds_of(now.tv_sec, now.tv_nsec)
    }

    fn local_time(&self) -> LocalTime {
        // time() and localtime_r(), as `time.strftime` called them: the
        // zone is TZ or /etc/localtime, read at the first call and never
        // again, so no stage looks a file up for the time of day.
        //
        // SAFETY: time is given no pointer. A tm is integers and one
        // pointer, for which all zeroes is a value, and localtime_r is
        // given pointers to two live values and writes only to the second.
        let broken = unsafe {
            let now = libc::time(std::ptr::null_mut());
            let mut broken: libc::tm = std::mem::zeroed();
            libc::localtime_r(&now, &mut broken);
            broken
        };
        LocalTime {
            year: broken.tm_year.saturating_add(1900),
            month: field(broken.tm_mon.saturating_add(1)),
            day: field(broken.tm_mday),
            hour: field(broken.tm_hour),
            minute: field(broken.tm_min),
            second: field(broken.tm_sec),
            utc_offset: i32::try_from(broken.tm_gmtoff).unwrap_or(0),
        }
    }

    fn sleep(&self, seconds: f64) -> Flow {
        if self.heeds_sigint {
            HEEDING.call_once(heed_sigint);
        }
        if self.interrupted.load(Ordering::Relaxed) {
            return Flow::Stop;
        }
        // Nothing to sleep for zero, and nothing sensible for a negative
        // number or a NaN, which the command line refuses for an interval.
        if seconds > 0.0 {
            let whole = Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX);
            // On the clock the loop counts by. None is a time too far off
            // to name: sleep on.
            let until = Instant::now().checked_add(whole);
            loop {
                let left = match until {
                    Some(until) => until.saturating_duration_since(Instant::now()),
                    None => NAP,
                };
                if left.is_zero() {
                    break;
                }
                let nap = left.min(NAP);
                // SAFETY: a timespec is integers, for which all zeroes is a
                // value, and clock_nanosleep reads the one it is given and
                // is given nowhere to write what is left. (Both numbers
                // fit: at most 3600, and under a thousand million.)
                unsafe {
                    let mut request: libc::timespec = std::mem::zeroed();
                    request.tv_sec = nap.as_secs() as libc::time_t;
                    request.tv_nsec = nap.subsec_nanos() as libc::c_long;
                    libc::clock_nanosleep(libc::CLOCK_MONOTONIC, 0, &request, std::ptr::null_mut());
                }
                // Woken early by a signal: by SIGINT, or by one that is
                // nothing to do with the sleep, which then goes on, as
                // Python's did.
                if self.interrupted.load(Ordering::Relaxed) {
                    return Flow::Stop;
                }
            }
        }
        if self.interrupted.load(Ordering::Relaxed) {
            Flow::Stop
        } else {
            Flow::Go
        }
    }

    fn kill(&self, pid: i32, signal: Signal) -> Result<(), OsError> {
        let signal = match signal {
            Signal::Term => libc::SIGTERM,
            Signal::Kill => libc::SIGKILL,
        };
        match target(pid) {
            Some(pid) => send(pid, signal),
            // No call is made: there is no such process to find.
            None => Err(OsError::new(ESRCH)),
        }
    }

    fn spawn(&self, name: &'static str, job: Job) -> Result<(), Job> {
        // std drops the closure it was given when no thread can be had, so
        // the job waits where it can be taken back from. The thread is
        // never joined: it ends with its job, or with the process, as the
        // script's daemon threads did.
        let parked = Arc::new(Mutex::new(Some(job)));
        let taken = Arc::clone(&parked);
        let spawned = std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || {
                let job = taken.lock().unwrap_or_else(PoisonError::into_inner).take();
                if let Some(job) = job {
                    job();
                }
            });
        match spawned {
            Ok(_detached) => Ok(()),
            Err(_) => match parked.lock().unwrap_or_else(PoisonError::into_inner).take() {
                Some(job) => Err(job),
                // A thread that was never started took nothing.
                None => Ok(()),
            },
        }
    }

    fn run_child(&self, child: &Child) -> Result<(), ChildFailed> {
        // The script's `subprocess.run(argv, env=..., user=..., timeout=5,
        // capture_output=True)`, and what differs is meant:
        //   * the environment is `child.env` and nothing else, and the
        //     program is looked up in the PATH given there;
        //   * a uid, when one is given, is all that changes of who the
        //     child is: its gid stays the watchdog's. (std also empties the
        //     supplementary groups first when it runs as root; the service
        //     has none.)
        //   * all three standard streams are /dev/null. Python read the
        //     child's output through two pipes and dropped it; nothing here
        //     wants it, and a child of notify-send that kept a pipe open
        //     held the wait to its whole timeout.
        let Some((program, arguments)) = child.argv.split_first() else {
            return Err(ChildFailed::Os(OsError::new(ENOENT)));
        };
        let mut command = Command::new(program);
        command
            .args(arguments)
            .env_clear()
            .envs(child.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(uid) = child.uid {
            command.uid(uid);
        }
        // Python closed every descriptor but those three in its child.
        keep_descriptors_from_children();
        let mut running = command
            .spawn()
            .map_err(|error| ChildFailed::Os(OsError::new(errno_of(&error))))?;
        // Give up on it at the timeout: a desktop that is thrashing can
        // hold notify-send for as long as it is let. Looked at often at
        // first, since it usually takes a few milliseconds, then every
        // 50 ms. How it ended is nobody's business: a notification is best
        // effort.
        let limit = Duration::try_from_secs_f64(child.timeout).unwrap_or(Duration::ZERO);
        let began = Instant::now();
        let mut pause = Duration::from_micros(500);
        loop {
            match running.try_wait() {
                Ok(Some(_status)) => return Ok(()),
                Ok(None) => {}
                // There is no such child to wait for any more (ECHILD: it
                // ended and was reaped at once, as under an ignored
                // SIGCHLD). Its PID is then nobody's, or somebody else's:
                // not one to signal.
                Err(error) => return Err(ChildFailed::Os(OsError::new(errno_of(&error)))),
            }
            let left = limit.saturating_sub(began.elapsed());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(pause.min(left));
            pause = pause.saturating_mul(2).min(Duration::from_millis(50));
        }
        // Its own child, by the handle that names it, and not yet waited
        // for, so the PID is still its own: killed, and waited for so that
        // it is not left a zombie.
        let _ = running.kill();
        let _ = running.wait();
        Err(ChildFailed::TimedOut)
    }

    fn euid(&self) -> u32 {
        // SAFETY: geteuid takes nothing and cannot fail.
        unsafe { libc::geteuid() }
    }

    /// Keep the pages the watchdog uses in RAM.
    ///
    /// Its anonymous memory cannot leave already (the unit's
    /// MemorySwapMax=0). Its code is file pages, though, which a machine
    /// short of memory drops within seconds and reads back from the disk at
    /// their next use. The code a stage runs is used once a stage: on
    /// 28/11/2026 a copy of the script's start-up walk, heartbeats and
    /// first warn and critical stage took six major faults, and a locked
    /// copy none. Each is a wait on a disk that is, at the critical line,
    /// at its busiest; locked, the stage's own code waits on no disk.
    ///
    /// The script locked what it had mapped (MCL_CURRENT alone), all 26 MB
    /// of an interpreter. That call cannot be made here. The allocator of
    /// MinkaDE's one binary reserves 1 GiB of address space, readable and
    /// writable, and MCL_CURRENT would bring all of it into RAM: on
    /// 30/11/2026 a program with the same allocator was killed inside the
    /// call under MemoryMax=400M, and under the unit's 192M that would be a
    /// kill at every start. So the lock is on fault (MCL_ONFAULT): the call
    /// reads nothing and brings nothing in, and from then on a page stays
    /// once this process has used it. What makes that enough is the
    /// start-up rehearsal, which uses the code of every stage once.
    ///
    /// The script also kept MCL_FUTURE out: a thread that finds no finished
    /// one's stack to reuse would fault in a whole 8 MB stack as it starts,
    /// the critical notification's among them when the stage's walk is
    /// still out, just ahead of the SIGTERM. That was MCL_FUTURE without
    /// MCL_ONFAULT, measured at 2196 kB a thread; with it a new thread
    /// costs 28 kB, and what is mapped later (a stack, a larger heap) is
    /// held as it comes into use.
    ///
    /// Then the C library and the loader, whole: their cold paths (an error
    /// text, a first opendir) are not worth rehearsing one by one at
    /// 2.6 MB. A failure there is let pass: the lock itself stands.
    ///
    /// Before the first thread, and once: no second try with other flags.
    /// The kernel wants the limit to cover the whole address space, used or
    /// not, so the unit sets LimitMEMLOCK=infinity; under systemd's default
    /// 8 MB the call fails, this says why, and the watchdog goes on as it
    /// would have.
    fn lock_memory(&self) -> Option<String> {
        // SAFETY: mlockall takes one integer.
        if unsafe { libc::mlockall(LOCK_FLAGS) } != 0 {
            return Some(strerror(last_errno()));
        }
        let segments = segments_to_lock();
        for (start, length) in segments.found.iter().take(segments.count) {
            // SAFETY: the range is whole pages of a segment the loader has
            // mapped, and mlock only pins them: it reads and writes nothing
            // through the pointer.
            unsafe { libc::mlock(std::ptr::with_exposed_provenance(*start), *length) };
        }
        None
    }

    fn out(&self, line: &str) -> Result<(), OsError> {
        write_line(libc::STDOUT_FILENO, line)
    }

    fn err(&self, line: &str) -> Result<(), OsError> {
        write_line(libc::STDERR_FILENO, line)
    }
}

#[cfg(test)]
mod tests {
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU32;

    use super::*;
    use crate::world;

    /// A world for a test: the machine's own, except that its sleeps answer
    /// to `flag` and leave SIGINT as the test run has it.
    fn service(flag: &'static AtomicBool) -> Service {
        Service {
            interrupted: flag,
            heeds_sigint: false,
        }
    }

    static NEVER: AtomicBool = AtomicBool::new(false);

    /// A fresh directory under the temp dir, removed with all in it when
    /// the test is over. Nothing here writes anywhere else.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "gpuwatchdog-test-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            );
            let directory = std::env::temp_dir().join(name);
            fs::create_dir(&directory).expect("a fresh directory");
            Self(directory)
        }

        fn path(&self, name: &str) -> String {
            self.0
                .join(name)
                .to_str()
                .expect("a temp dir with a UTF-8 name")
                .to_string()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_errnos_are_linuxs() {
        assert_eq!(world::EPERM, libc::EPERM);
        assert_eq!(world::ENOENT, libc::ENOENT);
        assert_eq!(world::ESRCH, libc::ESRCH);
        assert_eq!(world::EINTR, libc::EINTR);
        assert_eq!(world::EIO, libc::EIO);
        assert_eq!(world::ENOMEM, libc::ENOMEM);
        assert_eq!(world::EACCES, libc::EACCES);
        assert_eq!(world::EEXIST, libc::EEXIST);
        assert_eq!(world::ENOTDIR, libc::ENOTDIR);
        assert_eq!(world::EISDIR, libc::EISDIR);
        assert_eq!(world::EINVAL, libc::EINVAL);
        assert_eq!(world::ENOSPC, libc::ENOSPC);
    }

    // os.strerror(), asked of Python 3.14.10 on 30/11/2026. The two texts a
    // refused lock can give are the first two.
    #[test]
    fn strerror_says_what_python_said() {
        for (errno, text) in [
            (libc::ENOMEM, "Cannot allocate memory"),
            (libc::EPERM, "Operation not permitted"),
            (libc::ENOENT, "No such file or directory"),
            (libc::ESRCH, "No such process"),
            (libc::EIO, "Input/output error"),
            (libc::EACCES, "Permission denied"),
            (libc::EEXIST, "File exists"),
            (libc::ENOTDIR, "Not a directory"),
            (libc::EISDIR, "Is a directory"),
            (libc::EINVAL, "Invalid argument"),
            (libc::EFBIG, "File too large"),
            (libc::ENOSPC, "No space left on device"),
            (libc::EDQUOT, "Disk quota exceeded"),
            (0, "Success"),
            (9999, "Unknown error 9999"),
            (-1, "Unknown error -1"),
        ] {
            assert_eq!(strerror(errno), text);
        }
    }

    // No write is made past a limit here: that would raise the signal in
    // the test run before the fix, and the limit is the whole process's.
    // What is held is the disposition, which is all the kernel asks.
    #[test]
    fn a_file_size_limit_is_an_error_to_report_not_a_signal() {
        ignore_sigxfsz();
        // SAFETY: a sigaction is integers, a mask and a pointer, for which
        // all zeroes is a value, and the call is given a pointer to a live
        // one to write the present disposition to. It changes nothing.
        let now = unsafe {
            let mut now: libc::sigaction = std::mem::zeroed();
            assert_eq!(
                libc::sigaction(libc::SIGXFSZ, std::ptr::null(), &mut now),
                0
            );
            now
        };
        assert_eq!(now.sa_sigaction, libc::SIG_IGN);
    }

    #[test]
    fn read_tells_an_open_from_a_read() {
        let (scratch, world) = (Scratch::new(), service(&NEVER));
        let file = scratch.path("meminfo");
        fs::write(&file, b"GPUActive:      1992294 kB\n\xff\r").expect("a file");
        assert_eq!(
            world.read(&file),
            Ok(b"GPUActive:      1992294 kB\n\xff\r".to_vec())
        );
        // More than one chunk, and nothing.
        let long: Vec<u8> = (0..50_000_u32).map(|n| (n % 251) as u8).collect();
        fs::write(&file, &long).expect("a file");
        assert_eq!(world.read(&file), Ok(long));
        fs::write(&file, b"").expect("a file");
        assert_eq!(world.read(&file), Ok(Vec::new()));

        // An open that fails names the path.
        let missing = scratch.path("gone");
        let error = world.read(&missing).expect_err("no such file");
        assert_eq!(error, OsError::at(libc::ENOENT, &missing));
        assert_eq!(
            error.to_string(),
            format!("[Errno 2] No such file or directory: '{missing}'")
        );
        assert_eq!(
            world.read(&format!("{file}/below")),
            Err(OsError::at(libc::ENOTDIR, &format!("{file}/below")))
        );
        // A directory is refused at the open, as Python refused it.
        assert_eq!(
            world.read(&scratch.path("")),
            Err(OsError::at(libc::EISDIR, &scratch.path("")))
        );
        // A file in /proc says its size is 0 and is read to its end.
        let comm = world.read("/proc/self/comm").expect("this process's name");
        assert!(comm.ends_with(b"\n") && comm.len() > 1, "{comm:?}");
    }

    // /proc/<pid>/stack opens for anybody and refuses the read without
    // CAP_SYS_ADMIN: the error then names no path, which is the
    // `[stack] unavailable: [Errno 13] Permission denied` of every capture.
    // On a kernel built without the file, or as a root that may read it,
    // there is nothing to see here.
    #[test]
    fn a_read_that_fails_names_no_path() {
        match service(&NEVER).read("/proc/self/stack") {
            Err(error) if error.path.is_none() => {
                assert_eq!(error.to_string(), "[Errno 13] Permission denied");
            }
            Err(error) => assert_eq!(error.path.as_deref(), Some("/proc/self/stack")),
            Ok(_) => {}
        }
    }

    #[test]
    fn list_is_whole_and_in_the_directorys_order() {
        let (scratch, world) = (Scratch::new(), service(&NEVER));
        assert_eq!(world.list(&scratch.path("")), Ok(Vec::new()));
        for name in ["10", "9", "caf\u{e9}"] {
            fs::write(scratch.path(name), b"").expect("a file");
        }
        // A name that is not UTF-8 comes back with its escape.
        fs::write(scratch.0.join(std::ffi::OsStr::from_bytes(b"cut\xc3")), b"").expect("a file");
        let mut names = world.list(&scratch.path("")).expect("a listing");
        names.sort();
        assert_eq!(names, ["10", "9", "caf\u{e9}", "cut\\xc3"]);

        let missing = scratch.path("gone");
        assert_eq!(
            world.list(&missing),
            Err(OsError::at(libc::ENOENT, &missing))
        );
        let file = scratch.path("10");
        assert_eq!(world.list(&file), Err(OsError::at(libc::ENOTDIR, &file)));

        // /proc: the fixed names first, then the PIDs, rising. Attribution
        // charges a client open in two processes to the first listed.
        let proc = world.list("/proc").expect("/proc");
        assert!(proc.iter().any(|name| name == "meminfo"));
        assert!(
            proc.iter()
                .any(|name| *name == std::process::id().to_string())
        );
        assert!(!proc.iter().any(|name| name == "." || name == ".."));
        let pids: Vec<u64> = proc.iter().filter_map(|name| name.parse().ok()).collect();
        assert!(pids.is_sorted(), "{pids:?}");
        let fds = world.list("/proc/self/fdinfo").expect("this process's fds");
        let fds: Vec<u64> = fds.iter().filter_map(|name| name.parse().ok()).collect();
        assert!(fds.is_sorted() && fds.len() >= 3, "{fds:?}");
    }

    #[test]
    fn stat_follows_links() {
        let (scratch, world) = (Scratch::new(), service(&NEVER));
        const S_IFMT: u32 = 0o170000;
        let file = scratch.path("file");
        fs::write(&file, b"").expect("a file");
        assert_eq!(
            world.stat(&file).map(|node| node.mode & S_IFMT),
            Ok(0o100000)
        );
        assert_eq!(
            world.stat(&scratch.path("")).map(|node| node.mode & S_IFMT),
            Ok(0o040000)
        );
        // /dev/null is the character device 1:3, also through a link, as an
        // fd in /proc/<pid>/fd is one.
        let link = scratch.path("null");
        std::os::unix::fs::symlink("/dev/null", &link).expect("a link");
        for path in ["/dev/null", link.as_str()] {
            let node = world.stat(path).expect("/dev/null");
            assert_eq!(node.mode & S_IFMT, 0o020000);
            assert_eq!((libc::major(node.rdev), libc::minor(node.rdev)), (1, 3));
        }
        let fd = world.stat("/proc/self/fd/0");
        assert!(fd.is_ok(), "{fd:?}");

        let missing = scratch.path("gone");
        assert_eq!(
            world.stat(&missing),
            Err(OsError::at(libc::ENOENT, &missing))
        );
        let nowhere = scratch.path("nowhere");
        std::os::unix::fs::symlink(&missing, &nowhere).expect("a link");
        assert_eq!(
            world.stat(&nowhere),
            Err(OsError::at(libc::ENOENT, &nowhere))
        );
    }

    #[test]
    fn mkdir_and_write_name_the_path_only_where_python_did() {
        let (scratch, world) = (Scratch::new(), service(&NEVER));
        let directory = scratch.path("captures");
        assert_eq!(world.mkdir(&directory), Ok(()));
        assert_eq!(
            world.mkdir(&directory),
            Err(OsError::at(libc::EEXIST, &directory))
        );
        let deep = scratch.path("a/b");
        assert_eq!(world.mkdir(&deep), Err(OsError::at(libc::ENOENT, &deep)));
        assert_eq!(world.mkdir(""), Err(OsError::at(libc::ENOENT, "")));

        let capture = format!("{directory}/gpuwatchdog-19700102-034655-critical.txt");
        assert_eq!(
            world.write(&capture, "reason: critical\nfen\u{ea}tre\n".as_bytes()),
            Ok(())
        );
        assert_eq!(
            fs::read(&capture).expect("the capture"),
            "reason: critical\nfen\u{ea}tre\n".as_bytes()
        );
        // A second write replaces the first.
        assert_eq!(world.write(&capture, b"reason: warn\n"), Ok(()));
        assert_eq!(fs::read(&capture).expect("the capture"), b"reason: warn\n");
        assert_eq!(world.write(&capture, b""), Ok(()));
        assert_eq!(fs::read(&capture).expect("the capture"), b"");

        // An open that fails names the path.
        let nowhere = scratch.path("gone/capture.txt");
        assert_eq!(
            world.write(&nowhere, b"x"),
            Err(OsError::at(libc::ENOENT, &nowhere))
        );
        assert_eq!(
            world.write(&directory, b"x"),
            Err(OsError::at(libc::EISDIR, &directory))
        );
        let below = format!("{capture}/x.txt");
        assert_eq!(
            world.write(&below, b"x"),
            Err(OsError::at(libc::ENOTDIR, &below))
        );
        // A write that fails after a good open does not: the device that is
        // always full. And the one the rehearsal writes to takes anything.
        let full = world.write("/dev/full", b"x").expect_err("a full device");
        assert_eq!(full, OsError::new(libc::ENOSPC));
        assert_eq!(full.to_string(), "[Errno 28] No space left on device");
        assert_eq!(world.write("/dev/null", b"reason: critical\n"), Ok(()));
    }

    // os.makedirs() through the machine's own calls, with the one thing the
    // fake has only a stand-in for: a link to nowhere, which stat does not
    // find and mkdir finds in the way. The texts are Python's, asked in a
    // directory laid out the same.
    #[test]
    fn makedirs_on_a_real_directory() {
        let (scratch, world) = (Scratch::new(), service(&NEVER));
        let at = |name: &str| scratch.path(name);
        fs::write(at("afile"), b"").expect("a file");
        std::os::unix::fs::symlink(at("nowhere"), at("dangling")).expect("a link");
        let made = |name: &str| py::makedirs(&world, &at(name)).map_err(|error| error.to_string());

        assert_eq!(made("new1/new2/new3"), Ok(()));
        assert_eq!(made("new1/new2/new3"), Ok(()));
        assert_eq!(made("new4/."), Ok(()));
        assert_eq!(made("new1/."), Ok(()));
        assert_eq!(made("new5//new6"), Ok(()));
        assert!(fs::metadata(at("new1/new2/new3")).is_ok_and(|node| node.is_dir()));
        assert!(fs::metadata(at("new5/new6")).is_ok_and(|node| node.is_dir()));
        assert_eq!(
            made("afile"),
            Err(format!("[Errno 17] File exists: '{}'", at("afile")))
        );
        assert_eq!(
            made("afile/captures"),
            Err(format!(
                "[Errno 20] Not a directory: '{}'",
                at("afile/captures")
            ))
        );
        assert_eq!(
            made("afile/a/b/captures"),
            Err(format!("[Errno 20] Not a directory: '{}'", at("afile/a")))
        );
        assert_eq!(
            made("afile/."),
            Err(format!("[Errno 20] Not a directory: '{}'", at("afile/.")))
        );
        assert_eq!(
            made("dangling"),
            Err(format!("[Errno 17] File exists: '{}'", at("dangling")))
        );
        assert_eq!(
            made("dangling/captures"),
            Err(format!(
                "[Errno 2] No such file or directory: '{}'",
                at("dangling/captures")
            ))
        );
        assert_eq!(
            made("dangling/a/b"),
            Err(format!(
                "[Errno 2] No such file or directory: '{}'",
                at("dangling/a")
            ))
        );
        assert_eq!(
            py::makedirs(&world, "").map_err(|error| error.to_string()),
            Err("[Errno 2] No such file or directory: ''".to_string())
        );
        assert_eq!(py::makedirs(&world, "/"), Ok(()));
    }

    #[test]
    fn the_clocks() {
        let world = service(&NEVER);
        let (first, second) = (world.monotonic(), world.monotonic());
        assert!(first > 0.0 && second >= first, "{first} then {second}");
        // CPython's conversion: whole seconds by themselves, the rest as
        // nanoseconds over 1e9.
        assert_eq!(seconds_of(219_303_i64, 0_i64), 219_303.0);
        assert_eq!(seconds_of(100_000_i64, 500_000_000_i64), 100_000.5);
        assert_eq!(seconds_of(1_i64, 1_i64), 1.000000001);
        assert_eq!(seconds_of(0_i64, 0_i64), 0.0);
        assert_eq!(seconds_of(i64::MAX, 5_i64), i64::MAX as f64);

        // The wall clock, in local time: put back on UTC it is now.
        let before = std::time::SystemTime::now();
        let local = world.local_time();
        let now = before
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a clock past 1970")
            .as_secs();
        let now = i64::try_from(now).expect("a clock this side of the year 292 billion");
        assert!(
            (1..=12).contains(&local.month) && (1..=31).contains(&local.day),
            "{local:?}"
        );
        assert!(
            local.hour < 24 && local.minute < 60 && local.second <= 60,
            "{local:?}"
        );
        assert!(local.utc_offset.abs() <= 16 * 3600, "{local:?}");
        // Days since 1970 of a date (the inverse of the fake's own clock).
        let (year, month) = (i64::from(local.year), i64::from(local.month));
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let of_era = year.rem_euclid(400);
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(local.day) - 1;
        let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
        let seconds = days * 86_400
            + i64::from(local.hour) * 3600
            + i64::from(local.minute) * 60
            + i64::from(local.second)
            - i64::from(local.utc_offset);
        assert!(
            (seconds - now).abs() <= 2,
            "{local:?} is {seconds}, and the clock says {now}"
        );
    }

    #[test]
    fn sleep_sleeps_and_answers_go() {
        let world = service(&NEVER);
        let began = Instant::now();
        assert_eq!(world.sleep(0.03), Flow::Go);
        let slept = began.elapsed();
        assert!(slept >= Duration::from_millis(30), "{slept:?}");
        assert!(slept < Duration::from_secs(20), "{slept:?}");
        // No time at all, and what is no time.
        let began = Instant::now();
        for none in [0.0, -0.0, -1.0, f64::NAN, f64::NEG_INFINITY] {
            assert_eq!(world.sleep(none), Flow::Go);
        }
        assert!(began.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn sleep_answers_stop_once_interrupted() {
        static INTERRUPTED: AtomicBool = AtomicBool::new(false);
        let world = service(&INTERRUPTED);
        assert_eq!(world.sleep(0.0), Flow::Go);
        // What SIGINT's handler does, without the signal.
        INTERRUPTED.store(true, Ordering::Relaxed);
        let began = Instant::now();
        assert_eq!(world.sleep(3600.0), Flow::Stop);
        assert_eq!(world.sleep(f64::INFINITY), Flow::Stop);
        assert_eq!(world.sleep(0.0), Flow::Stop);
        assert!(began.elapsed() < Duration::from_secs(20));
    }

    // Interrupted while it sleeps: the sleep that was in progress answers
    // Stop too. (The signal itself also cuts the nap short; no test sends
    // one, so here the nap runs its 30 ms.)
    #[test]
    fn a_sleep_in_progress_answers_stop_too() {
        static INTERRUPTED: AtomicBool = AtomicBool::new(false);
        let world = service(&INTERRUPTED);
        let interrupter = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(5));
            INTERRUPTED.store(true, Ordering::Relaxed);
        });
        assert_eq!(world.sleep(0.03), Flow::Stop);
        interrupter.join().expect("the interrupter");
    }

    // A signal goes to nobody: signal 0 to this very process asks only
    // whether one could be sent, and a PID that is no process's is refused
    // before any call is made.
    #[test]
    fn kill_reaches_only_a_process() {
        assert_eq!(service(&NEVER).probe_kill(), Ok(()));
        assert_eq!(target(5_000_001), Some(5_000_001));
        assert_eq!(target(1), Some(1));
        assert_eq!(target(0), None);
        assert_eq!(target(-1), None);
        assert_eq!(target(-5_000_001), None);
        assert_eq!(target(i32::MIN), None);
    }

    #[test]
    fn spawn_runs_the_job_on_a_thread_of_that_name() {
        let (said, heard) = std::sync::mpsc::channel();
        let job: Job = Box::new(move || {
            let _ = said.send(std::thread::current().name().map(String::from));
        });
        assert!(service(&NEVER).spawn("walk", job).is_ok());
        assert_eq!(
            heard
                .recv_timeout(Duration::from_secs(30))
                .ok()
                .flatten()
                .as_deref(),
            Some("walk")
        );
    }

    fn child(argv: &[&str], env: &[(&str, &str)]) -> Child {
        Child {
            argv: argv.iter().map(|word| word.to_string()).collect(),
            env: env
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            uid: None,
            timeout: 30.0,
        }
    }

    // Not notify-send: a shell that writes down the environment it was
    // given, in the test's own directory.
    #[test]
    fn a_child_gets_the_environment_it_is_given_and_no_other() {
        let (scratch, world) = (Scratch::new(), service(&NEVER));
        let out = scratch.path("env");
        let given = [
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/home/1000"),
            ("OUT", out.as_str()),
        ];
        // `sh` is found in the PATH given, not in the test run's.
        assert_eq!(
            world.run_child(&child(&["sh", "-c", "env > \"$OUT\""], &given)),
            Ok(())
        );
        let seen = fs::read_to_string(&out).expect("the child's environment");
        let seen: Vec<(&str, &str)> = seen
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        for pair in given {
            assert!(seen.contains(&pair), "{pair:?} is missing from {seen:?}");
        }
        // What a shell sets for itself, and nothing of the test run's.
        for (name, _) in &seen {
            let asked_for = given.iter().any(|(wanted, _)| wanted == name);
            let the_shells_own = ["PWD", "OLDPWD", "SHLVL", "_"].contains(name);
            assert!(asked_for || the_shells_own, "{name} was passed on");
        }
    }

    // Python's child was left the three standard streams and no other
    // descriptor (close_fds). What is opened here is close-on-exec; what
    // the watchdog was started with may not be (a shell's `3>>file`), and
    // a duplicate, which never is, stands in for one.
    #[test]
    fn a_child_is_left_no_descriptor_but_the_standard_three() {
        let (scratch, world) = (Scratch::new(), service(&NEVER));
        let out = scratch.path("seen");
        let file = fs::File::create(scratch.path("held")).expect("a file");
        // SAFETY: dup is given a descriptor that is open, and the one it
        // answers with is this test's alone: closed once, with `inherited`.
        let inherited = unsafe {
            let copy = libc::dup(file.as_raw_fd());
            assert!(copy > 2, "dup: {}", io::Error::last_os_error());
            OwnedFd::from_raw_fd(copy)
        };
        let number = inherited.as_raw_fd().to_string();
        let given = [
            ("PATH", "/usr/bin:/bin"),
            ("FD", number.as_str()),
            ("OUT", out.as_str()),
        ];
        // Looked for before the redirection, which may borrow a number.
        let look = "if [ -e \"/proc/$$/fd/$FD\" ]; then seen=open; else seen=closed; fi; \
                    echo \"$seen\" > \"$OUT\"";
        assert_eq!(world.run_child(&child(&["sh", "-c", look], &given)), Ok(()));
        assert_eq!(
            fs::read_to_string(&out).expect("what the child saw"),
            "closed\n"
        );
    }

    #[test]
    fn a_child_that_cannot_be_started_is_an_error_and_no_more() {
        let world = service(&NEVER);
        let path = [("PATH", "/usr/bin:/bin")];
        // How it ends is not looked at.
        assert_eq!(
            world.run_child(&child(&["sh", "-c", "exit 3"], &path)),
            Ok(())
        );
        assert_eq!(
            world.run_child(&child(&["gpuwatchdog-no-such-program"], &path)),
            Err(ChildFailed::Os(OsError::new(libc::ENOENT)))
        );
        assert_eq!(
            world.run_child(&child(&[], &path)),
            Err(ChildFailed::Os(OsError::new(libc::ENOENT)))
        );
    }

    #[test]
    fn euid_is_this_users() {
        let scratch = Scratch::new();
        let owner = fs::metadata(&scratch.0).expect("the directory").uid();
        assert_eq!(service(&NEVER).euid(), owner);
    }

    // The lock itself is never taken by a test: it would hold the test
    // run's own memory. What can be held without it is that one call is
    // asked for all three things, which objects are locked whole, and where
    // they are.
    #[test]
    fn the_lock_is_on_fault_and_covers_what_is_mapped_later() {
        assert_eq!(LOCK_FLAGS, 1 | 2 | 4);
        assert_eq!(
            (libc::MCL_CURRENT, libc::MCL_FUTURE, libc::MCL_ONFAULT),
            (1, 2, 4)
        );

        assert!(locked_whole(b"/usr/lib/libc.so.6"));
        assert!(locked_whole(b"/lib64/ld-linux-x86-64.so.2"));
        assert!(locked_whole(b"/usr/lib/ld-linux-aarch64.so.1"));
        assert!(!locked_whole(b""));
        assert!(!locked_whole(b"libc.so.6"));
        assert!(!locked_whole(b"/usr/lib/libc.so.60"));
        assert!(!locked_whole(b"/usr/lib/libm.so.6"));
        assert!(!locked_whole(b"/usr/lib/libgcc_s.so.1"));
        assert!(!locked_whole(b"linux-vdso.so.1"));

        // (base + address) down to a page, (base + address + size) up to one.
        assert_eq!(
            page_span(0x7f00_0000_0000, 0x28000, 0x16f000, 4096),
            Some((0x7f00_0002_8000, 0x16f000))
        );
        assert_eq!(page_span(0x1000, 0x234, 0x10, 4096), Some((0x1000, 0x1000)));
        assert_eq!(page_span(0x1000, 0xff8, 0x10, 4096), Some((0x1000, 0x2000)));
        assert_eq!(page_span(0, 0x2000, 0x1000, 4096), Some((0x2000, 0x1000)));
        assert_eq!(page_span(0x1000, 0, 0, 4096), None);
        assert_eq!(page_span(usize::MAX, 1, 1, 4096), None);
        assert_eq!(page_span(usize::MAX - 4096, 0, 8192, 4096), None);
        assert_eq!(page_span(0x1000, 0, 1, 0), None);
    }

    #[test]
    fn the_c_library_and_the_loader_are_found() {
        let segments = segments_to_lock();
        assert!(segments.page.is_power_of_two(), "{}", segments.page);
        // A test built against another C library has neither to find.
        if cfg!(all(target_os = "linux", target_env = "gnu")) {
            assert!(
                (2..=SEGMENTS).contains(&segments.count),
                "{}",
                segments.count
            );
        }
        for (start, length) in segments.found.iter().take(segments.count) {
            assert!(*start > 0 && start % segments.page == 0, "{start:#x}");
            assert!(*length > 0 && length % segments.page == 0, "{length:#x}");
        }
    }

    #[test]
    fn a_line_is_written_whole() {
        let scratch = Scratch::new();
        let file = fs::File::create(scratch.path("journal")).expect("a file");
        assert_eq!(
            write_line(file.as_raw_fd(), "2026-11-30T04:05:06 memory locked"),
            Ok(())
        );
        assert_eq!(write_line(file.as_raw_fd(), ""), Ok(()));
        assert_eq!(write_line(file.as_raw_fd(), "fen\u{ea}tre"), Ok(()));
        assert_eq!(
            fs::read(scratch.path("journal")).expect("the lines"),
            "2026-11-30T04:05:06 memory locked\n\nfen\u{ea}tre\n".as_bytes()
        );
        // A write that fails says so, by its errno: a device that is full,
        // and a descriptor that is none.
        let full = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .expect("/dev/full");
        assert_eq!(
            write_line(full.as_raw_fd(), "alive"),
            Err(OsError::new(libc::ENOSPC))
        );
        assert_eq!(write_line(-1, "alive"), Err(OsError::new(libc::EBADF)));
    }
}
