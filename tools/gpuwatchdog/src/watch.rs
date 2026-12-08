//! The watchdog itself: what `main` runs, against a world.
//!
//! This is `tools/gpuwatchdog.py` from its `_text()` to the end of its
//! `main()`, in the script's own order and with the script's comments, each
//! beside the code that now does that job. Every statement of the script
//! has one here, and where Python decided something by what it is (what
//! counts as true, how a number is read or printed, where a line ends) the
//! decision is made by `py`, which is Python's.
//!
//! What was an exception nobody caught is a `Fatal` here, handed up to
//! `run`, which answers `Outcome::Failed`: one line on stderr and status 1,
//! decided on the main thread. A walk's failure travels the script's way:
//! it is kept where the walk leaves its answer and met at the next
//! `Walker::collect`, never acted on from the walk's own thread, so that a
//! critical stage in progress still writes its capture.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::args::{self, Args, Parsed};
use crate::py;
use crate::world::{Child, Flow, Job, OsError, Signal, World};

pub(crate) const MEMINFO: &str = "/proc/meminfo";

// fdinfo keys that describe private (unshared) GTT residency for a DRM client.
const DRM_TOTAL: &str = "drm-total-gtt:";
const DRM_SHARED: &str = "drm-shared-gtt:";
const DRM_CLIENT_ID: &str = "drm-client-id:";
const DRM_PDEV: &str = "drm-pdev:";
// The kernel's DRM_MAJOR: every /dev/dri/card* and /dev/dri/renderD* node.
const DRM_MAJOR: u64 = 226;

/// A number of KiB: the unit of /proc/meminfo and of every figure of
/// attribution. Signed and wide, because Python's integers were both and
/// the script did its sums in them: a client that reports more shared than
/// total must come to a negative difference and then to nothing, not to
/// the 1.8e19 an unsigned subtraction wraps to, which would make its
/// process the largest holder by far.
pub(crate) type Kib = i128;

/// KiB per fdinfo size unit. The kernel prints each size in the largest unit
/// that divides it exactly, so one client can report "307660 KiB" of total
/// and "30 MiB" of shared. The three are matched as they are written, and
/// any other third word counts as 1, as the script's `DRM_UNIT.get(word, 1)`
/// counted it.
fn drm_unit(word: &str) -> Kib {
    match word {
        "MiB" => 1024,
        "GiB" => 1024 * 1024,
        // "KiB", and whatever else.
        _ => 1,
    }
}

/// `kib / 1048576`: KiB as GiB, in the double Python's true division gave.
fn gib(kib: Kib) -> f64 {
    kib as f64 / 1_048_576.0
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Outcome {
    /// It came to an end of its own: `--once` and the help with 0, a
    /// command line that was refused with 2.
    Exit(u8),
    /// A sleep answered `Flow::Stop`, which in the service is Ctrl-C. The
    /// process leaves with status 130, as the script did on
    /// KeyboardInterrupt, a critical capture in hand written first.
    Stopped,
    /// What was an uncaught exception in the script, as one line that says
    /// what failed. The process says it on stderr and leaves with status 1,
    /// and systemd starts it again 5 s later with everything forgotten.
    Failed(String),
}

/// What the script raised and never caught, as the one line that says what
/// failed: /proc that cannot be listed, a number in a meminfo or an fdinfo
/// that is not one, a line that cannot be printed. It is carried up to
/// `run` by `?`, and out of a walk through `Walker::collect`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fatal(pub(crate) String);

/// What a /proc file says. Every read of /proc goes through here, and
/// through `py::text`, which says why it reads as it does.
fn text(w: &dyn World, path: &str) -> Result<String, OsError> {
    w.read(path).map(|bytes| py::text(&bytes))
}

/// The four numbers the script took from /proc/meminfo, in KiB. It used
/// only the first two; a line of the other two that cannot be read ends the
/// run all the same, as it ended the script.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Meminfo {
    pub(crate) gpu_active: Option<Kib>,
    pub(crate) mem_available: Option<Kib>,
    pub(crate) mem_total: Option<Kib>,
    pub(crate) swap_free: Option<Kib>,
}

/// GPUActive and MemAvailable in KiB. GPUActive is absent on kernels
/// without the xe/i915 accounting patch; treat that as 'no signal'.
///
/// A meminfo that cannot be read is no reading at all (Python's `{}`). A
/// line of one of the four keys that has no number on it is not that: the
/// script died of it (IndexError, ValueError), and so does this.
pub(crate) fn read_meminfo(w: &dyn World) -> Result<Meminfo, Fatal> {
    let mut out = Meminfo::default();
    let Ok(text) = text(w, MEMINFO) else {
        return Ok(Meminfo::default());
    };
    for line in py::splitlines(&text) {
        // With no colon the whole line is the key: a line that is exactly
        // `GPUActive` has that key, and no value.
        let (key, rest) = py::partition(line, ':');
        let slot = match key {
            "GPUActive" => &mut out.gpu_active,
            "MemAvailable" => &mut out.mem_available,
            "MemTotal" => &mut out.mem_total,
            "SwapFree" => &mut out.swap_free,
            _ => continue,
        };
        let Some(word) = py::split(rest).next() else {
            return Err(Fatal(format!(
                "{MEMINFO}: no number on the line {}",
                py::repr(line)
            )));
        };
        let Some(number) = py::int(word) else {
            return Err(Fatal(format!(
                "{MEMINFO}: {} is not a number, on the line {}",
                py::repr(word),
                py::repr(line)
            )));
        };
        *slot = Some(number);
    }
    Ok(out)
}

/// A process's name, as text that prints anywhere: what `/proc/<pid>/comm`
/// says, less the one newline the kernel puts after it.
///
/// Only that newline goes. A name is whatever its process chose, spaces and
/// newlines included, and stripped instead " floorp " read as floorp, an
/// allowlisted name, and so was a target. What does not print comes back as
/// its escape, so that no name begins a line of its own in the journal or in
/// a capture's table. Compared with a --target, the result is exact for any
/// target that prints and has no backslash in it, since every escape brings
/// one, and `prepare()` leaves out a target that does not.
pub(crate) fn comm(w: &dyn World, pid: i32) -> String {
    match text(w, &format!("/proc/{pid}/comm")) {
        Ok(name) => py::printable(py::removesuffix(&name, "\n"), ""),
        Err(_) => String::new(),
    }
}

/// Field 22 of `/proc/<pid>/stat`. Pinned alongside the PID so a recycled
/// PID is never mistaken for the process we decided to signal. It is kept
/// as the text it was read as and never made a number: two start times are
/// the same when their texts are.
pub(crate) fn start_time(w: &dyn World, pid: i32) -> Option<String> {
    let data = text(w, &format!("/proc/{pid}/stat")).ok()?;
    // comm can contain spaces and parentheses; everything after the last ')'
    // is positional.
    py::split(py::after_last(&data, ')'))
        .nth(19)
        .map(str::to_string)
}

/// Whether `pid` is still the process pinned at escalation. Every signal
/// goes through this one test: it used to be written out at each site, and
/// the SIGKILL copy had lost its start-time comparison.
pub(crate) fn same_process(w: &dyn World, pid: i32, name: &str, started: Option<&str>) -> bool {
    started.is_some() && comm(w, pid) == name && start_time(w, pid).as_deref() == started
}

/// The size on a 'drm-total-gtt:\t672 MiB' line, in KiB. A bare number is
/// bytes; in practice that is only ever 0. Floored, as Python's `//`
/// floored it.
///
/// The error is the script's IndexError (a line with no second word) or
/// ValueError (one that is not a number), in words: the walk it was met in
/// ends the watchdog, since a size taken for 0 would be a silent misjudgment
/// in the one program that must not misjudge who holds the memory.
fn kib(line: &str) -> Result<Kib, String> {
    let mut words = py::split(line);
    let (Some(_key), Some(number)) = (words.next(), words.next()) else {
        return Err(format!("no size on the line {}", py::repr(line)));
    };
    let Some(size) = py::int(number) else {
        return Err(format!(
            "{} is not a number, on the line {}",
            py::repr(number),
            py::repr(line)
        ));
    };
    match words.next() {
        None => Ok(size.div_euclid(1024)),
        Some(unit) => size
            .checked_mul(drm_unit(unit))
            .ok_or_else(|| format!("a size too large to count, on the line {}", py::repr(line))),
    }
}

/// Whether the fd is open on a DRM device node. Asked before its fdinfo is
/// read, because fdinfo is not cheap for every kind of fd: an inotify fd lists
/// each of its watches. On 13/10/2026 two of those (gitkraken's 124573
/// watches, 17.9 MB of text, and an electron's 86221) were 94% of a 636 ms
/// walk in which the 63 DRM fds took 4 ms. With this check it takes 19 ms.
///
/// The device number is tested rather than the link's path, which is only
/// what the node was called where the process opened it.
fn is_drm_fd(w: &dyn World, pid: i32, fd: &str) -> bool {
    let Ok(node) = w.stat(&format!("/proc/{pid}/fd/{fd}")) else {
        return false;
    };
    // S_ISCHR(), and major() as the C library takes it: the device number
    // is 64 bits, and the major is not its second byte alone.
    let major = ((node.rdev >> 32) & 0xffff_f000) | ((node.rdev >> 8) & 0x0000_0fff);
    node.mode & 0o170000 == 0o020000 && major == DRM_MAJOR
}

/// A PID out of a name in /proc that is all digits, as `int(entry)` made
/// one. None for a number no process can have, one that does not fit the
/// kernel's own pid type: nothing can be read of such a process and no
/// signal can be sent to it, and the walk passes it by.
fn pid_of(entry: &str) -> Option<i32> {
    py::int(entry).and_then(|pid| i32::try_from(pid).ok())
}

/// Private GTT per process in KiB, in the order each process was first
/// counted, which with a real /proc is by rising PID. The order is
/// behaviour, as it was a dict's in Python: the first of two equal holders
/// is the target, and a capture's table keeps equal rows in it.
pub(crate) type Clients = Vec<(i32, Kib)>;

/// Private GTT per process, deduplicated by (pdev, drm-client-id).
///
/// A process holding several fds for one DRM client would otherwise be
/// counted once per fd. Shared pages are subtracted so a buffer imported by
/// the compositor is not charged twice across the two processes.
///
/// A client open in several processes is charged to the first of them in
/// /proc's order. The id and the device are compared as the text they were
/// printed as, never as numbers.
pub(crate) fn gpu_clients(w: &dyn World) -> Result<Clients, Fatal> {
    let mut per_pid: Clients = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let entries = w
        .list("/proc")
        .map_err(|error| Fatal(format!("/proc could not be listed: {error}")))?;
    for entry in entries {
        if !py::isdigit(&entry) {
            continue;
        }
        let Some(pid) = pid_of(&entry) else {
            continue;
        };
        let fdinfo_dir = format!("/proc/{pid}/fdinfo");
        // The whole listing or none of it: a process that goes while its
        // fds are listed is passed by whole.
        let Ok(fds) = w.list(&fdinfo_dir) else {
            continue;
        };
        for fd in fds {
            if !is_drm_fd(w, pid, &fd) {
                continue;
            }
            let path = format!("{fdinfo_dir}/{fd}");
            let Ok(text) = text(w, &path) else {
                continue;
            };
            // Anywhere in the text here, at the head of a line below: the
            // script made both tests, and they are not the same test.
            if !text.contains(DRM_CLIENT_ID) {
                continue;
            }
            let failed = |what: String| Fatal(format!("{path}: {what}"));
            let no_value = |line: &str| failed(format!("no value on the line {}", py::repr(line)));
            let (mut total, mut shared): (Kib, Kib) = (0, 0);
            let (mut client, mut pdev) = (String::new(), String::new());
            // Every line is read before the client is looked up, so a size
            // that cannot be read ends the walk even on an fd that would
            // then have been passed by as already counted.
            for line in py::splitlines(&text) {
                if line.starts_with(DRM_TOTAL) {
                    total = kib(line).map_err(failed)?;
                } else if line.starts_with(DRM_SHARED) {
                    shared = kib(line).map_err(failed)?;
                } else if line.starts_with(DRM_CLIENT_ID) {
                    client = py::split(line)
                        .nth(1)
                        .ok_or_else(|| no_value(line))?
                        .to_string();
                } else if line.starts_with(DRM_PDEV) {
                    pdev = py::split(line)
                        .nth(1)
                        .ok_or_else(|| no_value(line))?
                        .to_string();
                }
            }
            if !seen.insert((pdev, client)) {
                continue;
            }
            let too_large = || failed("sizes too large to count".to_string());
            // max(0, total - shared), in signed arithmetic.
            let private = total.checked_sub(shared).ok_or_else(too_large)?.max(0);
            match per_pid.iter_mut().find(|(holder, _)| *holder == pid) {
                Some((_, held)) => *held = held.checked_add(private).ok_or_else(too_large)?,
                None => per_pid.push((pid, private)),
            }
        }
    }
    Ok(per_pid)
}

/// PIDs whose fdinfo this process may not open. The kernel gates the
/// directory itself with ptrace_may_access(), so for root any entry means
/// CAP_SYS_PTRACE is missing -- and unlike a DRM client count, that holds at
/// boot, before any client exists.
///
/// "May not" is Python's PermissionError, which is two errnos (EACCES and
/// EPERM); any other failure is a process that went meanwhile.
pub(crate) fn fdinfo_denied(w: &dyn World) -> Result<Vec<i32>, Fatal> {
    let mut denied = Vec::new();
    let entries = w
        .list("/proc")
        .map_err(|error| Fatal(format!("/proc could not be listed: {error}")))?;
    for entry in entries {
        if !py::isdigit(&entry) {
            continue;
        }
        if let Err(error) = w.list(&format!("/proc/{entry}/fdinfo"))
            && error.is_permission()
            && let Some(pid) = pid_of(&entry)
        {
            denied.push(pid);
        }
    }
    Ok(denied)
}

/// `pick_target()`'s choice: the tuple `(pid, kib, comm)` of the script. It
/// prints as Python printed that tuple, `(5000003, 8388608, 'floorp')`, the
/// name quoted as `repr()` quotes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub(crate) pid: i32,
    pub(crate) kib: Kib,
    pub(crate) comm: String,
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&py::tuple(self.pid, self.kib, &self.comm))
    }
}

/// `{target}` in an f-string: the tuple, or `None`.
fn shown(target: Option<&Target>) -> String {
    target.map_or_else(|| py::NONE.to_string(), Target::to_string)
}

/// The biggest private-GTT holder whose comm is in the allowlist, out of
/// one `gpu_clients()` walk. Each name is read now; of two that hold the
/// same, the first in the walk's order is kept. A process that holds no DRM
/// client is in no walk, and so is never a target, whatever it is called.
pub(crate) fn pick_target(
    w: &dyn World,
    targets: &BTreeSet<String>,
    clients: &Clients,
) -> Option<Target> {
    let mut best: Option<Target> = None;
    for &(pid, kib) in clients {
        let comm = comm(w, pid);
        if !targets.contains(&comm) {
            continue;
        }
        if best.as_ref().is_none_or(|held| kib > held.kib) {
            best = Some(Target { pid, kib, comm });
        }
    }
    best
}

/// One walk's answer. `at` is when the walk began, which is as old as
/// anything in it can be. `target` is `pick_target()`'s choice from
/// `clients`, and `started` that PID's start time as the walk found it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Attribution {
    pub(crate) at: f64,
    pub(crate) clients: Clients,
    pub(crate) target: Option<Target>,
    pub(crate) started: Option<String>,
}

/// What a walk comes to: its answer, or what ended it.
type Found = Result<Attribution, Fatal>;

/// One walk, from /proc to its answer. `began` is handed over by value: it
/// cannot change while this walk is out.
fn walk(w: &dyn World, targets: &BTreeSet<String>, began: f64) -> Found {
    let clients = gpu_clients(w)?;
    let target = pick_target(w, targets, &clients);
    // The start time is pinned here, with the PID. Read at the stage
    // instead, it would vouch for whatever holds the PID by then, and
    // an attribution can be minutes old when it is acted on.
    let started = target.as_ref().and_then(|target| start_time(w, target.pid));
    Ok(Attribution {
        at: began,
        clients,
        target,
        started,
    })
}

/// Where a walk leaves what it found, and what `collect` waits on: the
/// script's `_found` and `_done`. Each walk has its own.
#[derive(Default)]
struct Slot {
    found: Mutex<Option<Found>>,
    done: Condvar,
}

impl Slot {
    fn put(&self, found: Found) {
        *self.found.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
        self.done.notify_all();
    }

    /// What the walk left, if it leaves it within `seconds` of real time.
    /// With no time to wait this only looks, as `Event.wait(0.0)` only
    /// looked.
    fn take_within(&self, seconds: f64) -> Option<Found> {
        // None is a time too far off to name: wait on.
        let deadline = Duration::try_from_secs_f64(seconds)
            .ok()
            .and_then(|whole| Instant::now().checked_add(whole));
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(found) = found.take() {
                return Some(found);
            }
            let left = match deadline {
                Some(deadline) => deadline.saturating_duration_since(Instant::now()),
                None => Duration::MAX,
            };
            if left.is_zero() {
                return None;
            }
            found = self
                .done
                .wait_timeout(found, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// A walk's promise to leave an answer. The script's walk caught everything
/// and always set its flag; a Rust thread that panics unwinds past its last
/// line and sets nothing, and the walker would then be "out" for ever, every
/// later stage acting on an attribution that only ages. So the answer is
/// left on every way out: by `send`, or else when this is dropped, which
/// also covers a job that was handed to a thread and never run.
struct Delivery {
    slot: Arc<Slot>,
    sent: bool,
}

impl Delivery {
    fn send(&mut self, found: Found) {
        self.sent = true;
        self.slot.put(found);
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        if !self.sent {
            self.send(Err(Fatal(
                "the fd walk ended without an answer".to_string(),
            )));
        }
    }
}

/// What a panic said, for the one line a failure leaves.
pub(crate) fn panic_text(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(text) = payload.downcast_ref::<&'static str>() {
        text
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text
    } else {
        "with no message"
    }
}

/// `gpu_clients()` on a thread of its own, one walk at a time, and the last
/// attribution a walk delivered.
///
/// Reading a DRM client's fdinfo can stand still in the kernel for as long as
/// the driver is busy with that client's buffers. On 13/10/2026, with xe
/// evicting GPU memory, the two samplers that read it stopped for up to 140 s
/// at a time, 19 times in three hours, and the one stage of this watchdog
/// that began inside such a stretch took 31.9 s where 1.7 s was usual. A loop
/// that waits the walk out stops reading GPUActive for as long, and a
/// critical stage holds its SIGTERM back for as long. So a walk is given
/// `wait` seconds from its start, and past that the caller goes ahead on the
/// attribution it already has.
pub(crate) struct Walker {
    world: Arc<dyn World>,
    targets: Arc<BTreeSet<String>>,
    /// the last Attribution to arrive
    latest: Option<Arc<Attribution>>,
    /// whether a walk is out
    out: bool,
    /// when it, or the last one, began
    began: f64,
    slot: Arc<Slot>,
}

impl Walker {
    pub(crate) fn new(world: Arc<dyn World>, targets: Arc<BTreeSet<String>>) -> Self {
        Self {
            world,
            targets,
            latest: None,
            out: false,
            began: f64::NEG_INFINITY,
            slot: Arc::new(Slot::default()),
        }
    }

    /// Begin a walk, unless one is still out.
    pub(crate) fn start(&mut self) -> Result<(), Fatal> {
        self.collect(0.0)?;
        if self.out {
            return Ok(());
        }
        self.out = true;
        self.began = self.world.monotonic();
        self.slot = Arc::new(Slot::default());
        let (world, targets, began) = (
            Arc::clone(&self.world),
            Arc::clone(&self.targets),
            self.began,
        );
        let mut delivery = Delivery {
            slot: Arc::clone(&self.slot),
            sent: false,
        };
        let job: Job = Box::new(move || {
            // Whatever ends the walk is kept for collect() to hand to the
            // loop: an error it foresaw, and a panic it did not.
            let found = catch_unwind(AssertUnwindSafe(|| walk(&*world, &targets, began)))
                .unwrap_or_else(|panic| {
                    Err(Fatal(format!(
                        "the fd walk panicked: {}",
                        panic_text(&*panic)
                    )))
                });
            delivery.send(found);
        });
        // No lock is held here: the job may have run to its end before
        // spawn() returns.
        if let Err(job) = self.world.spawn("walk", job) {
            job(); // no thread to be had: walk here, as before
        }
        Ok(())
    }

    /// Take in the walk that is out, if it has finished. Waits for it
    /// until `wait` seconds after it began, so one already overdue costs
    /// nothing more. Returns the latest attribution: None until a walk has
    /// come back.
    ///
    /// The wait is in real time, whatever clock the world has. A walk that
    /// failed fails the caller here, on the caller's own thread, as the
    /// script raised it again here.
    pub(crate) fn collect(&mut self, wait: f64) -> Result<Option<Arc<Attribution>>, Fatal> {
        if self.out {
            // max(0.0, began + wait - now), as Python's max() took it: 0.0
            // unless the other is greater.
            let left = self.began + wait - self.world.monotonic();
            let left = if left > 0.0 { left } else { 0.0 };
            if let Some(found) = self.slot.take_within(left) {
                self.out = false;
                self.latest = Some(Arc::new(found?));
            }
        }
        Ok(self.latest.clone())
    }

    /// The attribution of a walk begun now, or of the one already out, if
    /// it is back within `wait` seconds of its start; else the latest.
    pub(crate) fn fresh(&mut self, wait: f64) -> Result<Option<Arc<Attribution>>, Fatal> {
        self.start()?;
        self.collect(wait)
    }

    /// For the log and the capture: empty when the attribution in hand is
    /// from the walk last asked for, else how old it is.
    pub(crate) fn caveat(&self) -> String {
        if !self.out {
            return String::new();
        }
        let now = self.world.monotonic();
        match &self.latest {
            None => format!(
                " (no attribution: the fd walk has been out {}s)",
                py::fixed(now - self.began, 0)
            ),
            Some(latest) => format!(
                " (attribution {}s old: the fd walk has been out {}s)",
                py::fixed(now - latest.at, 0),
                py::fixed(now - self.began, 0)
            ),
        }
    }
}

/// Read everything that dies with the process: thread states, wchan,
/// and the system's memory and pressure picture. Returns the capture's path
/// and its text and writes nothing: all of it is read from /proc, so this
/// waits on no disk and can run ahead of a signal.
///
/// `clients` is the walk the target was picked from: the table then shows
/// what the decision saw, and the fds are not walked again ahead of the
/// signal. `caveat` is `Walker::caveat()` for that walk.
///
/// The one failure is the script's: a thread whose `stat` has nothing after
/// its last `)` (IndexError there), which ends the watchdog with no capture.
#[expect(
    clippy::too_many_arguments,
    reason = "the script's own seven, and the world they are read from"
)]
pub(crate) fn snapshot(
    w: &dyn World,
    capture_dir: &str,
    reason: &str,
    reading: &str,
    target: Option<&Target>,
    dry_run: bool,
    clients: &Clients,
    caveat: &str,
) -> Result<(String, String), Fatal> {
    let stamp = w.local_time().file_stamp();
    // The stage is in the name. A warn and a critical capture can be taken in
    // the same second, by the same reading even, and under one name the second
    // replaced the first.
    let path = py::path_join(capture_dir, &format!("gpuwatchdog-{stamp}-{reason}.txt"));
    let mut lines = vec![
        format!("reason: {reason}"),
        // A reading of the clock of its own, as the script's was.
        format!("when: {}", w.local_time().stamp_with_zone()),
        format!("dry-run: {}", py::bool(dry_run)),
        format!("reading: {reading}"),
        format!("target: {}{caveat}", shown(target)),
        String::new(),
    ];
    // Read here, not through `cat`: a capture is taken when memory is short,
    // and each child was a fork and an exec ahead of the signal.
    for (name, source) in [
        ("meminfo", MEMINFO),
        ("pressure-memory", "/proc/pressure/memory"),
        ("pressure-io", "/proc/pressure/io"),
    ] {
        lines.push(format!("--- {name} ---"));
        match text(w, source) {
            Ok(body) => lines.push(body),
            // a capture must never break the watchdog
            Err(error) => lines.push(format!("({name} failed: {error})")),
        }
    }

    if let Some(target) = target {
        let proc = format!("/proc/{}", target.pid);
        lines.push(format!("--- process {} ---", target.pid));
        for name in ["status", "wchan", "stack"] {
            match text(w, &format!("{proc}/{name}")) {
                // status's Name has only its newlines and backslashes escaped
                // by the kernel, and the target may have renamed itself since
                // the walk picked it: a carriage return there began a line.
                Ok(body) => lines.push(format!("[{name}]\n{}", py::printable(&body, "\t\n"))),
                Err(error) => lines.push(format!("[{name}] unavailable: {error}")),
            }
        }
        lines.push("[threads] tid state wchan".to_string());
        match w.list(&format!("{proc}/task")) {
            Ok(mut tids) => {
                // As text, the way sorted() ordered the names: 5000010
                // comes before 500002.
                tids.sort();
                for tid in tids {
                    let Ok(stat) = text(w, &format!("{proc}/task/{tid}/stat")) else {
                        continue;
                    };
                    let Some(state) = py::split(py::after_last(&stat, ')')).next() else {
                        return Err(Fatal(format!(
                            "{proc}/task/{tid}/stat: no state after the name, in {}",
                            py::repr(&stat)
                        )));
                    };
                    let Ok(wchan) = text(w, &format!("{proc}/task/{tid}/wchan")) else {
                        continue;
                    };
                    let wchan = py::strip(&wchan);
                    lines.push(format!(
                        "  {tid} {state} {}",
                        if wchan.is_empty() { "-" } else { wchan }
                    ));
                }
            }
            Err(error) => lines.push(format!("  (unavailable: {error})")),
        }
    }

    lines.push("--- gpu clients (private GTT, KiB) ---".to_string());
    let mut rows = clients.clone();
    // Largest first, and a stable sort, as sorted() is: equal sizes stay in
    // the walk's order.
    rows.sort_by_key(|&(_, kib)| std::cmp::Reverse(kib));
    for (pid, kib) in rows.iter().take(12) {
        // The name is read now, and padded to 20 characters, not bytes.
        lines.push(format!("  {pid:>8} {:<20} {kib:>10}", comm(w, *pid)));
    }
    Ok((path, lines.join("\n") + "\n"))
}

/// Put a `snapshot()` on disk. `Ok(true)` when it is written, `Ok(false)`
/// when it could not be and stderr says so (the script's None): a capture
/// must never break the watchdog.
///
/// What can break it is the script's own exception here: stderr that takes
/// no line. On the main thread that ended the script; on a capture's own
/// thread it ended the thread, and the caller there lets it pass.
pub(crate) fn write_capture(w: &dyn World, path: &str, text: &str) -> Result<bool, Fatal> {
    let written = py::makedirs(w, py::dirname(path)).and_then(|()| w.write(path, text.as_bytes()));
    match written {
        Ok(()) => Ok(true),
        Err(error) => match w.err(&format!("capture {path} failed: {error}")) {
            Ok(()) => Ok(false),
            Err(unsaid) => Err(Fatal(format!(
                "capture {path} failed ({error}) and stderr could not be told: {unsaid}"
            ))),
        },
    }
}

/// `write_capture()` on a thread of its own, for the warn stage, whose loop
/// has readings still to take: the critical line can be 15 s away, and a
/// machine that short of memory keeps its disk busy. The thread is detached,
/// so a watchdog on its way out does not wait for the disk either: a capture
/// it has not written by then is lost, or left empty or cut short under the
/// name the WARN line gave. `Ok(true)` when a thread took it, `Ok(false)`
/// when there was none to be had and the capture was written here.
pub(crate) fn write_behind(
    world: &Arc<dyn World>,
    path: String,
    text: String,
) -> Result<bool, Fatal> {
    let capture = Arc::new((path, text));
    let (w, handed) = (Arc::clone(world), Arc::clone(&capture));
    let job: Job = Box::new(move || {
        // On its own thread a failure that cannot even be said ends the
        // thread and nothing else.
        let _ = write_capture(&*w, &handed.0, &handed.1);
    });
    match world.spawn("capture", job) {
        Ok(()) => Ok(true),
        Err(unrun) => {
            // no thread to be had: write here, as before
            drop(unrun);
            write_capture(&**world, &capture.0, &capture.1)?;
            Ok(false)
        }
    }
}

/// Keep the watchdog's memory in RAM. Returns None when it is locked, else
/// why it is not. How, and why that way, is the world's to say: see
/// `Service::lock_memory`. Before the first thread, and never for `--once`.
pub(crate) fn lock_memory(w: &dyn World) -> Option<String> {
    w.lock_memory()
}

/// Raise a desktop notification in the user's session. Best effort: the
/// watchdog's job does not depend on the user being logged in.
///
/// Nor does it wait for the session. The critical notification is raised
/// between choosing the target and signalling it, and a desktop that is
/// thrashing can hold notify-send to its whole timeout, so the send runs on
/// a thread of its own. Returns whether a thread took it: false when
/// nothing was sent.
pub(crate) fn notify(world: &Arc<dyn World>, uid: i128, summary: &str, body: &str) -> bool {
    let bus = format!("/run/user/{uid}/bus");
    // Looked for here, on the caller's thread: with no session bus there is
    // nobody to tell, and no thread is asked for.
    if world.stat(&bus).is_err() {
        return false;
    }
    let (w, summary, body) = (Arc::clone(world), summary.to_string(), body.to_string());
    let job: Job = Box::new(move || notify_send(&*w, uid, &bus, &summary, &body));
    // no thread to be had; the signal matters more
    world.spawn("notify", job).is_ok()
}

/// `notify()`'s thread: run notify-send as the user, and give up on it at
/// the timeout. Whatever goes wrong goes unsaid.
fn notify_send(w: &dyn World, uid: i128, bus: &str, summary: &str, body: &str) {
    let user = if w.euid() == 0 {
        match u32::try_from(uid) {
            Ok(user) => Some(user),
            // No user has such a number. Python refused it inside the `try`
            // that let everything pass, and nothing was sent.
            Err(_) => return,
        }
    } else {
        None
    };
    let child = Child {
        argv: [
            "notify-send",
            "-u",
            "critical",
            "-a",
            "gpuwatchdog",
            summary,
            body,
        ]
        .map(String::from)
        .to_vec(),
        // These three and no others. HOME is /home/ and the number, a
        // directory that is not there: the script's own, kept.
        env: vec![
            (
                "DBUS_SESSION_BUS_ADDRESS".to_string(),
                format!("unix:path={bus}"),
            ),
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("HOME".to_string(), format!("/home/{uid}")),
        ],
        uid: user,
        timeout: 5.0,
    };
    let _ = w.run_child(&child);
}

/// One line of the log: local time without a zone, a space, the message. To
/// stdout, whole and at once. A line that cannot be written ends the
/// watchdog, as a `print` that raised ended the script: systemd then starts
/// it again with a new stdout, where one that went on would signal with
/// nothing in the journal.
pub(crate) fn log(w: &dyn World, message: &str) -> Result<(), Fatal> {
    // The clock is read once the message is whole.
    let line = format!("{} {message}", w.local_time().stamp());
    w.out(&line).map_err(unprinted)
}

fn unprinted(error: OsError) -> Fatal {
    Fatal(format!("a line could not be written to stdout: {error}"))
}

// ---- main ----------------------------------------------------------------------

/// What `prepare()` hands the loop: the options, and what it made of them.
struct Plan {
    args: Args,
    targets: Arc<BTreeSet<String>>,
    warn_kib: f64,
    crit_kib: f64,
    crit_avail_kib: f64,
}

/// How the first half of a run ended.
enum Begun {
    /// The run is over: the help, a refused command line, `--once`, or a
    /// failure.
    Over(Outcome),
    /// Memory is locked, or it is said why not, and the watch can begin.
    Ready(Box<Plan>),
}

/// `main`, less the reading of the arguments from the process and less the
/// exit status: `argv` is what follows the program's name. This is what the
/// tests drive, and what the start-up rehearsal runs against a machine that
/// exists only in memory.
pub(crate) fn run(world: &Arc<dyn World>, argv: &[OsString]) -> Outcome {
    run_rehearsed(world, argv, || Ok(()))
}

/// `run`, with the start-up rehearsal where it belongs: after the command
/// line is read and `--once` has returned, after the lock and the line that
/// reports it, before the first thread and the first walk. The process's
/// own `main` passes the rehearsal; nothing else does, so a test of `run`
/// starts no thread of its own and the rehearsal cannot rehearse itself.
///
/// A rehearsal that fails says what failed, and the watchdog goes on:
/// the stages work without it, only colder.
///
/// The two halves on either side of it are each one copy of machine code
/// (`#[inline(never)]`), entered with a world the optimiser cannot see
/// through (`black_box`): the rehearsal must run the code the service's
/// loop will run, not a copy made for the one world visible at a call.
pub(crate) fn run_rehearsed(
    world: &Arc<dyn World>,
    argv: &[OsString],
    rehearse: impl FnOnce() -> Result<(), String>,
) -> Outcome {
    match begin(black_box(world), argv) {
        Begun::Over(outcome) => outcome,
        Begun::Ready(plan) => {
            if let Err(what) = rehearse() {
                // One line, whatever was in the way: what does not print is
                // said as its escape.
                let _ = world.err(&format!(
                    "{}: note: the start-up rehearsal failed ({}), so a first stage may \
                     wait on the disk for its own code",
                    crate::NAME,
                    py::printable(&what, "")
                ));
            }
            watch(black_box(world), &plan)
        }
    }
}

/// The first half of `main`: the command line, the targets, `--once`, and
/// the memory lock with its line.
#[inline(never)]
fn begin(world: &Arc<dyn World>, argv: &[OsString]) -> Begun {
    let w: &dyn World = &**world;
    let args = match args::parse(argv) {
        Parsed::Run(args) => args,
        Parsed::Help => {
            // On stdout, with status 0, and nothing else done. A line at a
            // time: the world's `out` is a line.
            for line in args::help().lines() {
                if let Err(error) = w.out(line) {
                    return Begun::Over(Outcome::Failed(format!(
                        "the help could not be printed: {error}"
                    )));
                }
            }
            return Begun::Over(Outcome::Exit(0));
        }
        Parsed::Refused(message) => {
            // On stderr, with status 2, and nothing else done: no reading,
            // no lock, no log line. argparse let a write that failed here
            // pass, and the status was 2 all the same.
            for line in args::USAGE.lines() {
                let _ = w.err(line);
            }
            let _ = w.err(&args::error_line(&message));
            return Begun::Over(Outcome::Exit(2));
        }
    };
    match prepare(w, args) {
        Ok(begun) => begun,
        Err(Fatal(what)) => Begun::Over(Outcome::Failed(what)),
    }
}

fn prepare(w: &dyn World, args: Args) -> Result<Begun, Fatal> {
    // (The script set stdout to print what its encoding could not carry as
    // an escape. There is no encoding here: a line is its UTF-8 bytes.)

    // `args.target or ["hellfire"]`: the default only when --target was
    // never given, not when every target given is then left out.
    let mut targets: BTreeSet<String> = match &args.target {
        Some(given) => given.iter().cloned().collect(),
        None => BTreeSet::from(["hellfire".to_string()]),
    };
    // A target is compared with what comm() reads, which is exact only for a
    // name that prints and has no backslash, and the kernel keeps 15 bytes of
    // a name: any other target could never match its own process, or could
    // match another. An empty one would match each process whose name could
    // not be read, one gone mid-walk among them. Each is left out, and said
    // so, rather than armed for ever.
    let unmatchable: Vec<String> = targets
        .iter()
        .filter(|target| {
            target.is_empty()
                || !py::all_printable(target)
                || target.contains('\\')
                || target.len() > 15
        })
        .cloned()
        .collect();
    for target in &unmatchable {
        targets.remove(target);
    }
    let warn_kib = args.warn_gib * 1024.0 * 1024.0;
    let crit_kib = args.crit_gib * 1024.0 * 1024.0;
    let crit_avail_kib = args.crit_avail_gib * 1024.0 * 1024.0;

    if !unmatchable.is_empty() {
        log(
            w,
            &format!(
                "WARNING: ignoring --target {}: a target must be a name that prints, has no \
                 backslash and fits in the 15 bytes the kernel keeps of a name",
                py::list(&unmatchable)
            ),
        )?;
    }

    if args.once {
        let mem = read_meminfo(w)?;
        let gpu = match mem.gpu_active {
            None => "absent".to_string(),
            Some(gpu) => format!("{} GiB", py::fixed(gib(gpu), 2)),
        };
        w.out(&format!("GPUActive: {gpu}")).map_err(unprinted)?;
        w.out(&format!(
            "MemAvailable: {} GiB",
            py::fixed(gib(mem.mem_available.unwrap_or(0)), 2)
        ))
        .map_err(unprinted)?;
        let best = pick_target(w, &targets, &gpu_clients(w)?);
        let best = best.map_or_else(|| "none".to_string(), |best| best.to_string());
        w.out(&format!("largest target: {best}"))
            .map_err(unprinted)?;
        return Ok(Begun::Over(Outcome::Exit(0)));
    }

    // Before the first thread: see `Service::lock_memory`.
    match lock_memory(w) {
        // `if unlocked:` was true of a reason, and a reason is not empty.
        Some(unlocked) if !unlocked.is_empty() => log(
            w,
            &format!(
                "note: memory not locked ({unlocked}), so a stage may wait on the \
                 disk for its own code; the unit sets LimitMEMLOCK=infinity for this"
            ),
        )?,
        _ => log(w, "memory locked")?,
    }

    Ok(Begun::Ready(Box::new(Plan {
        args,
        targets: Arc::new(targets),
        warn_kib,
        crit_kib,
        crit_avail_kib,
    })))
}

/// The second half of `main`: the start-up walk and its lines, and the loop,
/// which never returns of its own.
#[inline(never)]
fn watch(world: &Arc<dyn World>, plan: &Plan) -> Outcome {
    match watching(world, plan) {
        Ok(outcome) => outcome,
        Err(Fatal(what)) => Outcome::Failed(what),
    }
}

/// What the loop remembers from one pass to the next. All of it is lost
/// when the process ends: a restart forgets the holds and the cooldown.
struct Held {
    above_warn_since: Option<f64>,
    above_crit_since: Option<f64>,
    /// the plateau already reported as unattributable
    blind_since: Option<f64>,
    warned: bool,
    acted_at: f64,
    last_beat: f64,
}

/// `since = since or now`, as Python's `or` took it: `now` where there was
/// nothing, and also where there was a 0.0, which Python counts as nothing.
/// (No clock on a real machine reads 0.0.)
fn or_now(since: Option<f64>, now: f64) -> f64 {
    match since {
        Some(since) if since != 0.0 => since,
        _ => now,
    }
}

fn watching(world: &Arc<dyn World>, plan: &Plan) -> Result<Outcome, Fatal> {
    let w: &dyn World = &**world;
    let args = &plan.args;
    let sorted_targets = py::list(plan.targets.iter());

    if !args.dry_run && w.euid() != 0 {
        log(
            w,
            "note: not root -- it can only signal processes this user owns, \
             which is enough for a rehearsal but not for the service",
        )?;
    }

    // A watchdog that cannot read fdinfo cannot attribute a runaway to anyone,
    // and would reach the critical stage only to find no target. That is a
    // silent failure worth one loud line at startup: the usual cause is a
    // missing CAP_SYS_PTRACE, because fdinfo is gated by ptrace_may_access().
    // Test the permission, not the client count: the service starts at boot
    // before any DRM client exists, and on 1/10 "none visible" was reported as
    // a missing capability when nothing was wrong.
    let mut walker = Walker::new(Arc::clone(world), Arc::clone(&plan.targets));
    let seen = walker.fresh(args.walk_wait)?;
    let denied = if w.euid() == 0 {
        fdinfo_denied(w)?
    } else {
        Vec::new()
    };
    if let Some(first) = denied.first() {
        log(
            w,
            &format!(
                "WARNING: fdinfo unreadable for {} processes (e.g. {}({first})) -- their GPU \
                 memory cannot be attributed. CAP_SYS_PTRACE is missing.",
                denied.len(),
                comm(w, *first)
            ),
        )?;
    } else if let Some(seen) = &seen {
        if !seen.clients.is_empty() {
            log(
                w,
                &format!("attribution ok: {} DRM clients visible", seen.clients.len()),
            )?;
        } else if w.euid() == 0 {
            log(w, "attribution ok: fdinfo readable, no DRM clients yet")?;
        } else {
            log(
                w,
                "WARNING: no DRM clients visible -- not root, so only this user's \
                 processes can be attributed",
            )?;
        }
    } else {
        log(
            w,
            &format!(
                "WARNING: the first fd walk is not back after {}s; \
                 nothing can be attributed until it is",
                py::float(args.walk_wait)
            ),
        )?;
    }

    log(
        w,
        &format!(
            "armed: warn {} GiB/{}s, critical {} GiB + avail<={} GiB/{}s, targets={}, dry_run={}",
            py::float(args.warn_gib),
            py::float(args.warn_hold),
            py::float(args.crit_gib),
            py::float(args.crit_avail_gib),
            py::float(args.crit_hold),
            sorted_targets,
            py::bool(args.dry_run)
        ),
    )?;

    let mut held = Held {
        above_warn_since: None,
        above_crit_since: None,
        blind_since: None,
        warned: false,
        // -inf, not 0.0: the monotonic clock counts from boot, so a zero here
        // means "acted at boot" and the first --cooldown seconds of uptime
        // were spent in a cooldown, with the critical stage skipped and
        // nothing logged.
        acted_at: f64::NEG_INFINITY,
        last_beat: f64::NEG_INFINITY,
    };

    // An interval the script's first sleep raised on (OverflowError), and
    // so died of here, after its armed line: the command line lets a finite
    // one through, and a sleep that long would be a watchdog that never
    // reads.
    if py::sleep_overflows(args.interval) {
        return Err(Fatal(format!(
            "--interval {} is longer than a sleep can be",
            py::float(args.interval)
        )));
    }

    loop {
        if w.sleep(args.interval) == Flow::Stop {
            return Ok(Outcome::Stopped);
        }
        let now = w.monotonic();
        let mem = read_meminfo(w)?;
        let Some(gpu) = mem.gpu_active else {
            continue;
        };
        let avail = mem.mem_available.unwrap_or(0);

        if args.heartbeat != 0.0 && now - held.last_beat >= args.heartbeat {
            held.last_beat = now;
            let seen = walker.fresh(args.walk_wait)?;
            let best = seen.as_ref().and_then(|seen| seen.target.as_ref());
            let holder = match best {
                Some(best) => format!("{} GiB by {}", py::fixed(gib(best.kib), 2), best.comm),
                None => "none".to_string(),
            };
            log(
                w,
                &format!(
                    "alive: GPUActive={} GiB MemAvailable={} GiB held={holder}{}",
                    py::fixed(gib(gpu), 2),
                    py::fixed(gib(avail), 2),
                    walker.caveat()
                ),
            )?;
        }

        if (gpu as f64) < plan.warn_kib {
            // One reading below the line clears the state: the runaway we care
            // about is a plateau, not a spike.
            held.above_warn_since = None;
            held.above_crit_since = None;
            held.warned = false;
            continue;
        }

        let above_warn_since = or_now(held.above_warn_since, now);
        held.above_warn_since = Some(above_warn_since);
        let reading = format!(
            "GPUActive={} GiB MemAvailable={} GiB",
            py::fixed(gib(gpu), 2),
            py::fixed(gib(avail), 2)
        );

        // Up here the attribution is kept recent, so that a stage whose own
        // walk does not come back has one worth acting on.
        if args.walk_every != 0.0 && now - walker.began >= args.walk_every {
            walker.start()?;
        }

        if !held.warned && now - above_warn_since >= args.warn_hold {
            held.warned = true;
            let seen = walker.fresh(args.walk_wait)?;
            let target = seen.as_ref().and_then(|seen| seen.target.as_ref());
            let no_clients = Clients::new();
            let clients = seen.as_ref().map_or(&no_clients, |seen| &seen.clients);
            let (path, text) = snapshot(
                w,
                &args.capture_dir,
                "warn",
                &reading,
                target,
                args.dry_run,
                clients,
                &walker.caveat(),
            )?;
            log(
                w,
                &format!(
                    "WARN {reading} target={} capture={path}{}",
                    shown(target),
                    walker.caveat()
                ),
            )?;
            notify(
                world,
                args.uid,
                "GPU memory climbing",
                &format!(
                    "{reading}\nHolding: {}",
                    target.map_or("unknown", |target| target.comm.as_str())
                ),
            );
            // The file last, and on a thread of its own: the critical line can
            // be crossed while the disk holds it. The log line above has named
            // it already, as the critical stage's does, and a write that fails
            // says so in a line of its own, by name.
            write_behind(world, path, text)?;
        }

        let above_crit_since = if gpu as f64 >= plan.crit_kib && avail as f64 <= plan.crit_avail_kib
        {
            let since = or_now(held.above_crit_since, now);
            held.above_crit_since = Some(since);
            since
        } else {
            held.above_crit_since = None;
            continue;
        };

        if now - above_crit_since < args.crit_hold {
            continue;
        }
        if now - held.acted_at < args.cooldown {
            continue;
        }

        // The clock is read anew for the attribution's age, and not at all
        // when there is none.
        let seen = match walker.fresh(args.walk_wait)? {
            Some(seen) if w.monotonic() - seen.at > args.attribution_max_age => None,
            seen => seen,
        };
        let Some(seen) = seen else {
            // Nothing recent enough to choose a target from. Say so once for
            // this plateau and look again at the next reading: the stage goes
            // ahead as soon as a walk is back.
            if held.blind_since != held.above_crit_since {
                held.blind_since = held.above_crit_since;
                log(
                    w,
                    &format!(
                        "CRITICAL {reading} but no attribution newer than {}s{}; \
                         signalling once a walk is back",
                        py::fixed(args.attribution_max_age, 0),
                        walker.caveat()
                    ),
                )?;
            }
            continue;
        };

        // Read here, since what a capture records dies with the target, and
        // written below, after the stage's last signal and whichever way the
        // code leaves the stage. The write is the one step here that waits on
        // the disk, and a machine this short of memory keeps its disk busy.
        // Until then the capture is only in memory: a watchdog killed inside
        // the stage loses it, which is the price of no signal waiting on the
        // disk. The log lines name the file before it exists; a write that
        // fails says so in a line of its own, by name. The loop takes no
        // reading while the write lasts: a warn stage or a heartbeat due
        // meanwhile waits for it, and so does the next critical stage once
        // the write outlasts the cooldown less the hold after a stage that
        // signalled (285 s as shipped), or the whole cooldown after one that
        // did not.
        let (path, text) = snapshot(
            w,
            &args.capture_dir,
            "critical",
            &reading,
            seen.target.as_ref(),
            args.dry_run,
            &seen.clients,
            &walker.caveat(),
        )?;
        let stage = Stage {
            world,
            plan,
            sorted_targets: &sorted_targets,
            walker: &walker,
            seen: &seen,
            reading: &reading,
            path: &path,
            now,
        };
        // The script's try/finally. The stage is one function, so that each
        // of its ways out comes back here: its four early ones, its end, a
        // stop heard inside its grace loop, a line that could not be logged.
        // A panic comes back here too, and goes on once the file is written.
        let ended = catch_unwind(AssertUnwindSafe(|| critical(&stage, &mut held)));
        let written = write_capture(w, &path, &text);
        let ended = ended.unwrap_or_else(|panic| resume_unwind(panic));
        // As an exception raised inside a `finally` took the place of the one
        // that was passing through it.
        written?;
        if ended? == Ended::Stop {
            return Ok(Outcome::Stopped);
        }
    }
}

/// What a critical stage is given: the pass it belongs to.
struct Stage<'a> {
    world: &'a Arc<dyn World>,
    plan: &'a Plan,
    sorted_targets: &'a str,
    walker: &'a Walker,
    seen: &'a Attribution,
    reading: &'a str,
    path: &'a str,
    /// the pass's own reading of the clock
    now: f64,
}

/// How a critical stage was left, when nothing failed in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    /// By one of its `continue`s, or by its end: on with the loop.
    Done,
    /// A sleep of its grace loop answered `Flow::Stop`: the run is over,
    /// once the capture is written.
    Stop,
}

/// The critical stage, from its capture's snapshot to its last signal: the
/// body of the script's `try`. Nothing in it takes in a walk (`collect`):
/// a walk that failed meanwhile is met at the next pass, after the capture
/// is written.
fn critical(stage: &Stage<'_>, held: &mut Held) -> Result<Ended, Fatal> {
    let w: &dyn World = &**stage.world;
    let args = &stage.plan.args;
    let (reading, path, now) = (stage.reading, stage.path, stage.now);

    let Some(target) = &stage.seen.target else {
        log(
            w,
            &format!(
                "CRITICAL {reading} but no target in {} holds \
                 GPU memory; not signalling. capture={path}",
                stage.sorted_targets
            ),
        )?;
        held.acted_at = now;
        return Ok(Ended::Done);
    };

    let (pid, kib, comm) = (target.pid, target.kib, target.comm.as_str());
    let started = stage.seen.started.as_deref();
    log(
        w,
        &format!(
            "CRITICAL {reading} target={comm}({pid}) holding {} GiB capture={path}{}",
            py::fixed(gib(kib), 2),
            stage.walker.caveat()
        ),
    )?;
    notify(
        stage.world,
        args.uid,
        &format!("GPU runaway: restarting {comm}"),
        &format!(
            "{reading}\n{comm} holds {} GiB. Sending SIGTERM so the session is saved.",
            py::fixed(gib(kib), 1)
        ),
    );

    if args.dry_run {
        log(w, &format!("dry-run: would SIGTERM {pid}"))?;
        held.acted_at = now;
        return Ok(Ended::Done);
    }

    // Re-read identity immediately before signalling: between the scan
    // and here the process may have exited and the PID been reused.
    if !same_process(w, pid, comm, started) {
        log(
            w,
            &format!("target {pid} changed identity before signalling; standing down"),
        )?;
        held.acted_at = now;
        return Ok(Ended::Done);
    }

    if let Err(error) = w.kill(pid, Signal::Term) {
        log(w, &format!("SIGTERM {pid} failed: {error}"))?;
        held.acted_at = now;
        return Ok(Ended::Done);
    }

    let deadline = w.monotonic() + args.term_grace;
    while w.monotonic() < deadline {
        if w.sleep(0.5) == Flow::Stop {
            return Ok(Ended::Stop);
        }
        if !same_process(w, pid, comm, started) {
            break;
        }
    }
    if same_process(w, pid, comm, started) {
        log(
            w,
            &format!(
                "{comm}({pid}) ignored SIGTERM for {}s; SIGKILL",
                py::float(args.term_grace)
            ),
        )?;
        if let Err(error) = w.kill(pid, Signal::Kill) {
            log(w, &format!("SIGKILL {pid} failed: {error}"))?;
        }
    } else {
        log(w, &format!("{comm}({pid}) exited on SIGTERM"))?;
    }

    held.acted_at = w.monotonic();
    held.above_warn_since = None;
    held.above_crit_since = None;
    held.warned = false;
    Ok(Ended::Done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::*;
    use crate::world::{EIO, OsError};

    #[test]
    fn a_refused_command_line_is_status_2_and_nothing_else() {
        let rig = Rig::new();
        assert_eq!(rig.main(&["--once", "--bogus"]), Outcome::Exit(2));
        assert_eq!(rig.stdout(), "");
        assert_eq!(
            rig.stderr(),
            format!(
                "{}\ngpuwatchdog: error: unrecognized arguments: --bogus\n",
                args::USAGE
            )
        );
        // Nothing has run: no reading, no lock, no walk.
        assert_eq!(rig.calls(), [""; 0]);

        // The tests' own --capture-dir comes first and changes nothing.
        let rig = Rig::new();
        assert_eq!(rig.run(&["--interval", "x"], 1.0), Outcome::Exit(2));
        assert!(
            rig.stderr()
                .ends_with("\ngpuwatchdog: error: argument --interval: invalid float value: 'x'\n"),
            "{}",
            rig.stderr()
        );
        assert_eq!(rig.elapsed(), 0.0);

        // A stderr that takes nothing changes nothing either.
        let rig = Rig::new();
        rig.refuse_err(Some(OsError::new(EIO)));
        assert_eq!(rig.main(&["--interval"]), Outcome::Exit(2));
        assert_eq!(rig.stderr(), "");
    }

    #[test]
    fn help_is_on_stdout_with_status_0_and_nothing_else() {
        let rig = Rig::new();
        assert_eq!(
            rig.main(&["--bogus", "-h", "--interval", "x"]),
            Outcome::Exit(0)
        );
        assert_eq!(rig.stdout(), format!("{}\n", args::help()));
        assert_eq!(rig.stderr(), "");
        assert_eq!(rig.calls(), [""; 0]);
        // One line of it, as every line the watchdog prints is one.
        assert_eq!(rig.logged("usage: gpuwatchdog [-h]").len(), 1);
        assert_eq!(rig.logged("options:"), ["options:"]);
    }

    #[test]
    fn help_that_cannot_be_printed_is_a_failure() {
        let rig = Rig::new();
        rig.refuse_out(Some(OsError::new(EIO)));
        assert_eq!(
            rig.main(&["--help"]),
            Outcome::Failed(
                "the help could not be printed: [Errno 5] Input/output error".to_string()
            )
        );
        assert_eq!(rig.stdout(), "");
    }
}
