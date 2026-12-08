//! The fake machine every test runs the watchdog against, and the helpers
//! of tools/test_gpuwatchdog.py's WatchdogCase under their old names.
//!
//! Nothing here touches the machine the tests run on: /proc and the capture
//! directory are one tree in memory, the clock only counts, signals and
//! children are recorded. Every PID is above the kernel's PID_MAX_LIMIT all
//! the same.
//!
//! A walk runs where it was asked for (`Thread::Inline`), so a run is the
//! same every time; `stall()` makes it stand still instead. A capture handed
//! to a thread is written by the clock (`Thread::ByClock`): `disk_stall`
//! seconds after it was handed over, with the loop not held meanwhile. Only
//! a test that says `set_thread(name, Thread::Real)` starts a real thread.
//!
//! More of the watchdog runs here than ran under the Python suite, which
//! put Mocks in place of `log()`, `notify()` and `lock_memory()`: here each
//! runs against the fake. And when a `Rig` is dropped it checks what the
//! Python checked after every test: nothing was made outside `/t`, no
//! capture was written twice or left unwritten, every capture is UTF-8,
//! and no line of the log has a line break in it.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::ops::Deref;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::tree::{Node, Tree, parent};
use crate::watch::{self, Outcome};
use crate::world::*;

/// KiB in a GiB: the unit of /proc/meminfo.
pub const GIB: f64 = 1024.0 * 1024.0;

/// Above PID_MAX_LIMIT (4194304).
pub const BROWSER: i32 = 5_000_001;
pub const COMPOSITOR: i32 = 5_000_002;
pub const OTHER: i32 = 5_000_003;

/// A comm as the kernel keeps it: 14 letters and the first byte of a
/// two-byte one. CUT_READ is what the watchdog reads it as.
pub const CUT: &[u8] = b"Benutzeroberfl\xc3";
pub const CUT_READ: &str = "Benutzeroberfl\\xc3";

/// The one directory the watchdog may write under, and where a test's
/// captures go.
pub const ROOT: &str = "/t";
pub const CAPTURES: &str = "/t/captures";

const fn makedev(major: u64, minor: u64) -> u64 {
    (major << 8) | minor
}

/// What stat() answers for an fd, by what the fd is open on. An inotify fd
/// is an anonymous inode, which has no file type at all.
pub const RENDER_NODE: Stat = Stat {
    mode: 0o020666,
    rdev: makedev(226, 128),
};
pub const DEV_NULL: Stat = Stat {
    mode: 0o020666,
    rdev: makedev(1, 3),
};
pub const ANON_INODE: Stat = Stat {
    mode: 0o600,
    rdev: 0,
};
const DIRECTORY: Stat = Stat {
    mode: 0o040755,
    rdev: 0,
};
const REGULAR: Stat = Stat {
    mode: 0o100644,
    rdev: 0,
};
const SOCKET: Stat = Stat {
    mode: 0o140666,
    rdev: 0,
};

/// fdinfo of one xe DRM fd, as the kernel prints it. `shared` is "0" when
/// the Python helper's default is meant.
pub fn drm(client: u32, total: &str, shared: &str) -> String {
    format!(
        "pos:\t0\nflags:\t02100002\nmnt_id:\t28\nino:\t186\n\
         drm-driver:\txe\ndrm-client-id:\t{client}\ndrm-pdev:\t0000:00:02.0\n\
         drm-total-gtt:\t{total}\ndrm-shared-gtt:\t{shared}\n\
         drm-resident-gtt:\t{total}\n"
    )
}

/// assertAlmostEqual(value, wanted, delta=delta).
#[track_caller]
pub fn assert_near(value: f64, wanted: f64, delta: f64) {
    assert!(
        (value - wanted).abs() <= delta,
        "{value} is not within {delta} of {wanted}"
    );
}

/// `Escalation.quits()`, for `rig.on_term(quits)`: the browser exits on its
/// SIGTERM, and the memory it held comes back.
pub fn quits(fake: &Fake) {
    fake.exit(BROWSER);
    fake.meminfo(Some(1.9), 6.0);
}

// ---- the suite's regular expressions ----------------------------------------
//
// The Python suite has six `assertRegex`. `std` has no regular expressions,
// and a crate for six assertions is not worth its build: each pattern is
// kept as the pieces it was made of, and the test then pins the exact text
// the pattern stood for.

/// One piece of a pattern.
pub enum Re<'a> {
    /// The text itself.
    Lit(&'a str),
    /// `\S+`
    NotSpaces,
    /// ` +`
    Spaces,
    /// `\d{n}`, of ASCII digits
    Digits(usize),
    /// `\d+`, of ASCII digits
    SomeDigits,
    /// `$`, with no newline left to come before it
    End,
}

/// `re.match(pattern, text)`: whether the pattern matches where `text` begins.
pub fn matches_at(text: &str, pattern: &[Re<'_>]) -> bool {
    let Some((piece, rest)) = pattern.split_first() else {
        return true;
    };
    // One or more of a kind, the longest run tried first, as a greedy `+`
    // tries them.
    let run = |wanted: fn(char) -> bool| {
        let ends: Vec<usize> = text
            .char_indices()
            .take_while(|(_, c)| wanted(*c))
            .map(|(at, c)| at + c.len_utf8())
            .collect();
        ends.iter().rev().any(|end| matches_at(&text[*end..], rest))
    };
    match piece {
        Re::Lit(lit) => text
            .strip_prefix(lit)
            .is_some_and(|tail| matches_at(tail, rest)),
        Re::NotSpaces => run(|c| !crate::py::is_space(c)),
        Re::Spaces => run(|c| c == ' '),
        // The first `n` bytes are ASCII, so the text can be cut after them.
        Re::Digits(n) => {
            text.len() >= *n
                && text.bytes().take(*n).all(|byte| byte.is_ascii_digit())
                && matches_at(&text[*n..], rest)
        }
        Re::SomeDigits => run(|c| c.is_ascii_digit()),
        Re::End => text.is_empty() && matches_at(text, rest),
    }
}

/// `re.search(pattern, text)`, which is `assertRegex`: whether the pattern
/// matches anywhere in `text`.
pub fn search(text: &str, pattern: &[Re<'_>]) -> bool {
    (0..=text.len())
        .filter(|at| text.is_char_boundary(*at))
        .any(|at| matches_at(&text[at..], pattern))
}

// ---- the machine ------------------------------------------------------------
//
// Its files and directories are a `Tree` (src/tree.rs), which the start-up
// rehearsal's own machine is built on too.

/// What a test hands the fake to run later: at a time, on a SIGTERM, on a
/// notification. It is given the fake and holds no lock of its.
type Hook = Arc<dyn Fn(&Fake) + Send + Sync>;

enum Event {
    Do(Box<dyn FnOnce(&Fake) + Send>),
    /// A capture's thread, landing once the disk lets go of the file.
    Land(Job),
}

/// What `World::spawn` does with a thread of a given name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thread {
    /// Run the job where it was asked for, before spawn() returns. A "walk"
    /// stands still instead while the fake is stalled.
    Inline,
    /// Run the job from the clock, `disk_stall` seconds on, with the stall
    /// already served.
    ByClock,
    /// Start a real thread. `join_threads()` waits for it.
    Real,
    /// No thread to be had.
    Refuse,
}

/// Holds a read or a write of one path where a driver or a disk holds it.
pub struct Gate {
    state: Mutex<(bool, bool)>, // (reached, let go)
    turn: Condvar,
}

impl Gate {
    fn pass(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.turn.notify_all();
        let _held = self
            .turn
            .wait_timeout_while(state, Duration::from_secs(30), |state| !state.1);
    }

    /// Whether the held call arrived within `seconds` of real time.
    pub fn reached(&self, seconds: f64) -> bool {
        let state = self.state.lock().unwrap();
        let wait = Duration::from_secs_f64(seconds);
        self.turn
            .wait_timeout_while(state, wait, |state| !state.0)
            .unwrap()
            .0
            .0
    }

    pub fn let_go(&self) {
        self.state.lock().unwrap().1 = true;
        self.turn.notify_all();
    }
}

struct Machine {
    tree: Tree,
    now: f64,
    start: f64,
    stop_at: f64,
    stopped: bool,
    utc_offset: i32,
    due: Vec<(f64, Event)>,
    denied: HashSet<String>,
    nodes: HashMap<String, Stat>,
    bus: bool,
    opened: Vec<String>,
    calls: Vec<String>,
    signals: Vec<(i32, Signal)>,
    sent_at: Vec<f64>,
    on_disk: Vec<Option<Vec<String>>>,
    disk_stall: f64,
    landing: bool,
    pending: usize,
    on_term: Option<Hook>,
    kill_error: Option<OsError>,
    stdout: Vec<(f64, String, String)>, // (seconds into the run, the stamp then, the line)
    stderr: Vec<String>,
    stalled: bool,
    held: Vec<Job>,
    threads: HashMap<&'static str, Thread>,
    handles: Vec<JoinHandle<()>>,
    children: Vec<(f64, Child)>,
    on_notify: Option<Hook>,
    child_result: Result<(), ChildFailed>,
    child_gate: Option<Arc<Gate>>,
    euid: u32,
    /// What `lock_memory` answers: None is locked.
    lock: Option<String>,
    /// Files that open and then refuse the read: the errno, and no path.
    unreadable: HashMap<String, i32>,
    /// The errno every write fails with once its file is open.
    unwritable: Option<i32>,
    /// What a line to stdout, and to stderr, fails with.
    out_error: Option<OsError>,
    err_error: Option<OsError>,
    outside: Vec<String>,
}

impl Machine {
    fn elapsed(&self) -> f64 {
        self.now - self.start
    }

    fn local_time(&self) -> LocalTime {
        // The clock's seconds, read as seconds since the epoch: what the
        // Python Clock's strftime() did, through gmtime().
        let seconds = self.now.floor() as i64 + i64::from(self.utc_offset);
        let (days, rest) = (seconds.div_euclid(86400), seconds.rem_euclid(86400));
        let z = days + 719_468;
        let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        LocalTime {
            year: (yoe + era * 400 + i64::from(month <= 2)) as i32,
            month: month as u32,
            day: (doy - (153 * mp + 2) / 5 + 1) as u32,
            hour: (rest / 3600) as u32,
            minute: (rest % 3600 / 60) as u32,
            second: (rest % 60) as u32,
            utc_offset: self.utc_offset,
        }
    }

    fn stamp(&self) -> String {
        let t = self.local_time();
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        )
    }

    fn capture_names(&self) -> Vec<String> {
        let mut names = self.tree.list(CAPTURES).unwrap_or_default();
        names.sort();
        names
    }

    fn captured(&self) -> Vec<String> {
        self.capture_names()
            .iter()
            .map(|name| {
                let data = self.tree.read(&format!("{CAPTURES}/{name}")).unwrap();
                String::from_utf8_lossy(&data)
                    .split('\n')
                    .next()
                    .unwrap()
                    .to_string()
            })
            .collect()
    }

    fn exit(&mut self, pid: i32) {
        self.tree.remove(&format!("/proc/{pid}"));
        let below = format!("/proc/{pid}/");
        self.nodes.retain(|path, _| !path.starts_with(&below));
    }

    /// The empty path names nothing, so nothing can be made there.
    fn fence(&mut self, path: &str) {
        if !path.is_empty() && !path.starts_with(&format!("{ROOT}/")) {
            self.outside.push(path.to_string());
        }
    }

    fn schedule(&mut self, when: f64, event: Event) {
        let at = self.due.partition_point(|due| due.0 <= when);
        self.due.insert(at, (when, event));
    }
}

pub struct Fake {
    machine: Mutex<Machine>,
    holds: Mutex<HashMap<String, Arc<Gate>>>,
}

impl Fake {
    pub fn new() -> Arc<Fake> {
        let fake = Arc::new(Fake {
            machine: Mutex::new(Machine {
                tree: Tree::new(),
                // Long after boot. CLOCK_MONOTONIC counts from boot, and that
                // matters to the loop: see runaway_just_after_boot.
                now: 100_000.0,
                start: 100_000.0,
                stop_at: 0.0,
                stopped: false,
                utc_offset: 0,
                due: Vec::new(),
                denied: HashSet::new(),
                nodes: HashMap::new(),
                bus: true,
                opened: Vec::new(),
                calls: Vec::new(),
                signals: Vec::new(),
                sent_at: Vec::new(),
                on_disk: Vec::new(),
                disk_stall: 0.0,
                landing: false,
                pending: 0,
                on_term: None,
                kill_error: None,
                stdout: Vec::new(),
                stderr: Vec::new(),
                stalled: false,
                held: Vec::new(),
                threads: HashMap::from([
                    ("walk", Thread::Inline),
                    ("capture", Thread::ByClock),
                    ("notify", Thread::Inline),
                ]),
                handles: Vec::new(),
                children: Vec::new(),
                on_notify: None,
                child_result: Ok(()),
                child_gate: None,
                euid: 0,
                lock: None,
                unreadable: HashMap::new(),
                unwritable: None,
                out_error: None,
                err_error: None,
                outside: Vec::new(),
            }),
            holds: Mutex::new(HashMap::new()),
        });
        fake.mkdirs("/proc");
        fake.mkdirs(ROOT);
        fake.meminfo(Some(1.9), 6.0);
        fake
    }

    fn m(&self) -> MutexGuard<'_, Machine> {
        self.machine.lock().unwrap()
    }

    // ---- arranging the machine --------------------------------------------

    /// Set GPUActive and MemAvailable, in GiB. `None` is a kernel without
    /// the accounting patch.
    pub fn meminfo(&self, gpu: Option<f64>, avail: f64) {
        let mut text = format!(
            "MemTotal:       16053412 kB\nMemAvailable:   {} kB\nSwapFree:       12789040 kB\n",
            (avail * GIB) as u64
        );
        if let Some(gpu) = gpu {
            text += &format!(
                "GPUActive:      {} kB\nGPUReclaim:     0 kB\n",
                (gpu * GIB) as u64
            );
        }
        self.put("/proc/meminfo", text);
    }

    /// A process with one fd per fdinfo text: open on a render node when the
    /// text is a DRM client's, on an anonymous inode otherwise. Making a live
    /// PID again is that PID recycled. Python called this `spawn`.
    pub fn process(&self, pid: i32, comm: impl AsRef<[u8]>, fdinfo: &[&str], start: u64) {
        let comm = comm.as_ref();
        let join = |parts: &[&[u8]]| parts.concat();
        let mut m = self.m();
        m.exit(pid);
        let proc = format!("/proc/{pid}");
        m.tree
            .mkdirs(&format!("{proc}/fdinfo"))
            .expect("a directory to make");
        m.tree
            .write(&format!("{proc}/comm"), &join(&[comm, b"\n"]))
            .unwrap();
        // Field 22, the start time, is the 20th after the comm's closing paren.
        let stat = join(&[
            format!("{pid} (").as_bytes(),
            comm,
            format!(") S {}{start} 0 0\n", "0 ".repeat(18)).as_bytes(),
        ]);
        m.tree.write(&format!("{proc}/stat"), &stat).unwrap();
        let status = join(&[
            b"Name:\t",
            comm,
            format!("\nState:\tS (sleeping)\nPid:\t{pid}\n").as_bytes(),
        ]);
        m.tree.write(&format!("{proc}/status"), &status).unwrap();
        m.tree
            .write(&format!("{proc}/wchan"), b"futex_do_wait")
            .unwrap();
        m.tree
            .write(&format!("{proc}/stack"), b"[<0>] futex_do_wait+0x5d/0xa0\n")
            .unwrap();
        drop(m);
        self.thread(pid, pid, comm);
        let mut m = self.m();
        for (fd, text) in fdinfo.iter().enumerate() {
            m.tree
                .write(&format!("{proc}/fdinfo/{fd}"), text.as_bytes())
                .unwrap();
            let node = if text.contains("drm-client-id") {
                RENDER_NODE
            } else {
                ANON_INODE
            };
            m.nodes.insert(format!("{proc}/fd/{fd}"), node);
        }
    }

    /// A thread of `pid`, asleep in a futex.
    pub fn thread(&self, pid: i32, tid: i32, name: impl AsRef<[u8]>) {
        let task = format!("/proc/{pid}/task/{tid}");
        let stat = [format!("{tid} (").as_bytes(), name.as_ref(), b") S 0 0\n"].concat();
        self.put(&format!("{task}/stat"), stat);
        self.put(&format!("{task}/wchan"), "futex_do_wait");
    }

    pub fn exit(&self, pid: i32) {
        self.m().exit(pid);
    }

    /// Write a file, making the directories above it.
    pub fn put(&self, path: &str, data: impl AsRef<[u8]>) {
        let mut m = self.m();
        m.tree.mkdirs(parent(path).0).expect("a directory to make");
        m.tree.write(path, data.as_ref()).expect("a file to write");
    }

    /// Remove a file, or a directory and all below it.
    pub fn remove(&self, path: &str) {
        self.m().tree.remove(path);
    }

    pub fn mkdirs(&self, path: &str) {
        self.m().tree.mkdirs(path).expect("a directory to make");
    }

    /// What stat() answers for `path`, whatever the tree holds there.
    pub fn node(&self, path: &str, stat: Stat) {
        self.m().nodes.insert(path.to_string(), stat);
    }

    pub fn forget_node(&self, path: &str) {
        self.m().nodes.remove(path);
    }

    /// A directory whose listing answers EACCES.
    pub fn deny(&self, path: &str) {
        self.m().denied.insert(path.to_string());
    }

    /// A file that opens and then refuses its read with `errno`: the error
    /// carries no path, as a failed read() carried none in Python. It is
    /// the `[stack]` of every real capture (EACCES).
    pub fn refuse_read(&self, path: &str, errno: i32) {
        self.m().unreadable.insert(path.to_string(), errno);
    }

    /// From now on a file that is written opens, and is made or cut to
    /// nothing, and then refuses the write with `errno`: a full disk
    /// (ENOSPC). The error carries no path.
    pub fn refuse_write(&self, errno: i32) {
        self.m().unwritable = Some(errno);
    }

    /// What a line to stdout fails with from now on; None lets it through
    /// again. A line that fails is not kept.
    pub fn refuse_out(&self, error: Option<OsError>) {
        self.m().out_error = error;
    }

    /// The same for stderr.
    pub fn refuse_err(&self, error: Option<OsError>) {
        self.m().err_error = error;
    }

    /// A link to nowhere at `path`: stat does not find it, mkdir finds it
    /// in the way, and nothing can be made below it.
    pub fn link_to_nowhere(&self, path: &str) {
        let mut m = self.m();
        m.tree.mkdirs(parent(path).0).expect("a directory to make");
        m.tree.enter(path).expect("a directory to make the link in");
        m.tree.nodes.insert(path.to_string(), Node::Nowhere);
    }

    /// Whether /run/user/<uid>/bus is there. It is, unless a test says not.
    pub fn set_bus(&self, there: bool) {
        self.m().bus = there;
    }

    pub fn set_euid(&self, euid: u32) {
        self.m().euid = euid;
    }

    /// What `lock_memory()` answers: None is locked, else why not, as the C
    /// library says it (`Cannot allocate memory`).
    pub fn set_lock(&self, answer: Option<&str>) {
        self.m().lock = answer.map(String::from);
    }

    /// What a thread of this name gets: see `Thread`.
    pub fn set_thread(&self, name: &'static str, how: Thread) {
        self.m().threads.insert(name, how);
    }

    /// Seconds the disk holds a capture's file open.
    pub fn set_disk_stall(&self, seconds: f64) {
        self.m().disk_stall = seconds;
    }

    /// Start the clock `uptime` seconds after boot instead of 100000.
    pub fn boot(&self, uptime: f64) {
        let mut m = self.m();
        m.start = uptime;
        m.now = uptime;
    }

    pub fn set_utc_offset(&self, seconds: i32) {
        self.m().utc_offset = seconds;
    }

    /// Call `event` once the run is `seconds` older than now, before that
    /// reading.
    pub fn at(&self, seconds: f64, event: impl FnOnce(&Fake) + Send + 'static) {
        let mut m = self.m();
        let when = m.now + seconds;
        m.schedule(when, Event::Do(Box::new(event)));
    }

    /// A walk that begins from now on stands still.
    pub fn stall(&self) {
        self.m().stalled = true;
    }

    /// The driver lets go: every walk that stood still comes back.
    pub fn release(&self) {
        loop {
            let job = {
                let mut m = self.m();
                m.stalled = false;
                m.held.pop()
            };
            match job {
                Some(job) => job(),
                None => break,
            }
        }
    }

    /// What the target does on SIGTERM. Without one it ignores the signal.
    pub fn on_term(&self, hook: impl Fn(&Fake) + Send + Sync + 'static) {
        self.m().on_term = Some(Arc::new(hook));
    }

    pub fn ignore_term(&self) {
        self.m().on_term = None;
    }

    /// kill() fails with this from now on, once the signal is recorded.
    pub fn refuse_kill(&self, error: OsError) {
        self.m().kill_error = Some(error);
    }

    /// Called as each notification is sent, before the watchdog goes on.
    pub fn on_notify(&self, hook: impl Fn(&Fake) + Send + Sync + 'static) {
        self.m().on_notify = Some(Arc::new(hook));
    }

    /// What notify-send comes to, and a gate to hold it at.
    pub fn set_child(&self, result: Result<(), ChildFailed>, gate: Option<Arc<Gate>>) {
        let mut m = self.m();
        m.child_result = result;
        m.child_gate = gate;
    }

    /// Hold the next read or write of `path` until the gate is let go.
    pub fn hold(&self, path: &str) -> Arc<Gate> {
        let gate = Arc::new(Gate {
            state: Mutex::new((false, false)),
            turn: Condvar::new(),
        });
        self.holds
            .lock()
            .unwrap()
            .insert(path.to_string(), gate.clone());
        gate
    }

    pub fn new_gate() -> Arc<Gate> {
        Arc::new(Gate {
            state: Mutex::new((false, false)),
            turn: Condvar::new(),
        })
    }

    /// Wait for every real thread started so far. Panics if one panicked.
    pub fn join_threads(&self) {
        loop {
            let handle = self.m().handles.pop();
            match handle {
                Some(handle) => handle.join().expect("a thread of the watchdog panicked"),
                None => break,
            }
        }
    }

    /// How many of the real threads started so far have not finished.
    pub fn running(&self) -> usize {
        self.m()
            .handles
            .iter()
            .filter(|handle| !handle.is_finished())
            .count()
    }

    // ---- what the watchdog did ----------------------------------------------

    /// Seconds since the run began.
    pub fn elapsed(&self) -> f64 {
        self.m().elapsed()
    }

    /// (pid, signal) in the order sent.
    pub fn signals(&self) -> Vec<(i32, Signal)> {
        self.m().signals.clone()
    }

    /// ...and when, in seconds since the run began.
    pub fn sent_at(&self) -> Vec<f64> {
        self.m().sent_at.clone()
    }

    /// ...and the captures written by then: None while there was no capture
    /// directory at all.
    pub fn on_disk(&self) -> Vec<Option<Vec<String>>> {
        self.m().on_disk.clone()
    }

    /// Every path the watchdog read or wrote, in order, found or not.
    pub fn opened(&self) -> Vec<String> {
        self.m().opened.clone()
    }

    /// Every call that reached the machine, in order: "read <path>",
    /// "list <path>", "stat <path>", "mkdir <path>", "write <path>",
    /// "kill <pid> <signal>", "spawn <name>", "run <argv0>", "lock_memory".
    /// The clocks, the sleeps and the lines printed are not in it.
    pub fn calls(&self) -> Vec<String> {
        self.m().calls.clone()
    }

    /// How many times `call` was made.
    pub fn count(&self, call: &str) -> usize {
        self.m().calls.iter().filter(|made| *made == call).count()
    }

    /// The log lines that begin with `prefix`, less their time stamps. A
    /// line printed without one (`--once`) is matched as it is.
    pub fn logged(&self, prefix: &str) -> Vec<String> {
        self.journal()
            .into_iter()
            .filter(|(_, m)| m.starts_with(prefix))
            .map(|(_, m)| m)
            .collect()
    }

    pub fn logged_at(&self, prefix: &str) -> Vec<f64> {
        self.journal()
            .into_iter()
            .filter(|(_, m)| m.starts_with(prefix))
            .map(|(at, _)| at)
            .collect()
    }

    /// (seconds since the run began, message) for every line on stdout.
    pub fn journal(&self) -> Vec<(f64, String)> {
        self.m()
            .stdout
            .iter()
            .map(|(at, stamp, line)| {
                let message = line
                    .strip_prefix(stamp.as_str())
                    .and_then(|rest| rest.strip_prefix(' '))
                    .unwrap_or(line);
                (*at, message.to_string())
            })
            .collect()
    }

    /// stdout as it was written, a newline after each line.
    pub fn stdout(&self) -> String {
        self.m()
            .stdout
            .iter()
            .map(|(_, _, line)| format!("{line}\n"))
            .collect()
    }

    pub fn stderr(&self) -> String {
        self.m()
            .stderr
            .iter()
            .map(|line| format!("{line}\n"))
            .collect()
    }

    /// The names in the capture directory, sorted: oldest first, and within
    /// one second critical before warn.
    pub fn capture_names(&self) -> Vec<String> {
        self.m().capture_names()
    }

    /// The first line of every capture written, in that order.
    pub fn captured(&self) -> Vec<String> {
        self.m().captured()
    }

    /// The text of the one capture there is.
    #[track_caller]
    pub fn capture(&self) -> String {
        let names = self.capture_names();
        assert_eq!(names.len(), 1, "one capture was expected: {names:?}");
        self.file(&format!("{CAPTURES}/{}", names[0]))
    }

    /// A file's text. Panics if it is not there or not UTF-8.
    #[track_caller]
    pub fn file(&self, path: &str) -> String {
        String::from_utf8(self.bytes(path)).expect("UTF-8")
    }

    #[track_caller]
    pub fn bytes(&self, path: &str) -> Vec<u8> {
        self.m()
            .tree
            .read(path)
            .unwrap_or_else(|errno| panic!("{path}: errno {errno}"))
    }

    pub fn exists(&self, path: &str) -> bool {
        self.m().tree.nodes.contains_key(path)
    }

    /// Every notify-send run, and when.
    pub fn notified(&self) -> Vec<(f64, Child)> {
        self.m().children.clone()
    }

    /// Checked after every test, by `Rig`'s drop.
    #[track_caller]
    fn check(&self) {
        let m = self.m();
        // The fence: a file or directory made outside ROOT would, on a real
        // machine, have been made on it.
        assert_eq!(m.outside, Vec::<String>::new(), "made outside {ROOT}");
        // each_capture_written_once: a second write of a capture is a second
        // wait on the disk, and no test may end before a capture it handed
        // over has landed.
        let mut written: Vec<&String> = m
            .opened
            .iter()
            .filter(|path| path.starts_with(CAPTURES))
            .collect();
        written.sort();
        let all = written.len();
        written.dedup();
        assert_eq!(written.len(), all, "a capture was written twice");
        assert_eq!(m.pending, 0, "a capture handed to a thread never landed");
        // every_file_opened_as_utf8, as far as it carries over: a capture is
        // UTF-8 whatever the names in it were.
        for name in m.capture_names() {
            let data = m.tree.read(&format!("{CAPTURES}/{name}")).unwrap();
            assert!(String::from_utf8(data).is_ok(), "{name} is not UTF-8");
        }
        // One call of out() is one journal entry.
        for (_, _, line) in &m.stdout {
            assert!(
                !line.contains('\n'),
                "a line break inside a log line: {line:?}"
            );
        }
    }
}

/// Nothing in the fake has a working directory. The empty path is ENOENT,
/// as the kernel answers it, and so here is any other path that does not
/// begin at the root: the tree is asked about neither.
fn rooted(path: &str) -> Result<(), OsError> {
    if path.starts_with('/') {
        Ok(())
    } else {
        Err(OsError::at(ENOENT, path))
    }
}

impl World for Fake {
    fn read(&self, path: &str) -> Result<Vec<u8>, OsError> {
        {
            let mut m = self.m();
            m.opened.push(path.to_string());
            m.calls.push(format!("read {path}"));
        }
        rooted(path)?;
        let gate = self.holds.lock().unwrap().remove(path);
        if let Some(gate) = gate {
            gate.pass();
        }
        let m = self.m();
        // The open names its path in an error; the read that follows a good
        // open does not.
        let data = m
            .tree
            .read(path)
            .map_err(|errno| OsError::at(errno, path))?;
        match m.unreadable.get(path) {
            Some(errno) => Err(OsError::new(*errno)),
            None => Ok(data),
        }
    }

    // The whole listing or an error, as the trait asks: a tree in memory
    // has no listing that stops half-way.
    fn list(&self, path: &str) -> Result<Vec<String>, OsError> {
        let mut m = self.m();
        m.calls.push(format!("list {path}"));
        rooted(path)?;
        if m.denied.contains(path) {
            return Err(OsError::at(EACCES, path));
        }
        m.tree.list(path).map_err(|errno| OsError::at(errno, path))
    }

    fn stat(&self, path: &str) -> Result<Stat, OsError> {
        let mut m = self.m();
        m.calls.push(format!("stat {path}"));
        rooted(path)?;
        if let Some(node) = m.nodes.get(path) {
            return Ok(*node);
        }
        if m.bus && path.starts_with("/run/user/") && path.ends_with("/bus") {
            return Ok(SOCKET);
        }
        match m.tree.nodes.get(path) {
            Some(Node::Dir(_)) => Ok(DIRECTORY),
            Some(Node::File(_)) => Ok(REGULAR),
            Some(Node::Nowhere) => Err(OsError::at(ENOENT, path)),
            None => Err(OsError::at(m.tree.missing(path), path)),
        }
    }

    fn mkdir(&self, path: &str) -> Result<(), OsError> {
        let mut m = self.m();
        m.calls.push(format!("mkdir {path}"));
        m.fence(path);
        rooted(path)?;
        m.tree.mkdir(path).map_err(|errno| OsError::at(errno, path))
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<(), OsError> {
        {
            let mut m = self.m();
            m.opened.push(path.to_string());
            m.calls.push(format!("write {path}"));
            m.fence(path);
            if path.starts_with(CAPTURES) && !m.landing {
                m.now += m.disk_stall; // the disk holds the file's open
            }
        }
        rooted(path)?;
        let gate = self.holds.lock().unwrap().remove(path);
        if let Some(gate) = gate {
            gate.pass();
        }
        let mut m = self.m();
        match m.unwritable {
            // Opened, so made or cut to nothing, and then refused.
            Some(errno) => {
                m.tree
                    .write(path, b"")
                    .map_err(|errno| OsError::at(errno, path))?;
                Err(OsError::new(errno))
            }
            None => m
                .tree
                .write(path, data)
                .map_err(|errno| OsError::at(errno, path)),
        }
    }

    fn monotonic(&self) -> f64 {
        self.m().now
    }

    fn local_time(&self) -> LocalTime {
        self.m().local_time()
    }

    fn sleep(&self, seconds: f64) -> Flow {
        let mut m = self.m();
        assert!(
            !m.stopped,
            "the watchdog slept on after it was told to stop"
        );
        m.now += seconds;
        while m.due.first().is_some_and(|due| due.0 <= m.now) {
            let (_, event) = m.due.remove(0);
            match event {
                Event::Do(event) => {
                    drop(m);
                    event(self);
                }
                Event::Land(job) => {
                    m.landing = true;
                    drop(m);
                    job();
                    let mut m = self.m();
                    m.landing = false;
                    m.pending -= 1;
                }
            }
            m = self.m();
        }
        if m.now > m.stop_at {
            m.stopped = true;
            Flow::Stop
        } else {
            Flow::Go
        }
    }

    fn kill(&self, pid: i32, signal: Signal) -> Result<(), OsError> {
        let hook = {
            let mut m = self.m();
            m.calls.push(format!("kill {pid} {signal:?}"));
            m.signals.push((pid, signal));
            let at = m.elapsed();
            m.sent_at.push(at);
            let on_disk = m.tree.is_dir(CAPTURES).then(|| m.captured());
            m.on_disk.push(on_disk);
            if let Some(error) = m.kill_error.clone() {
                return Err(error);
            }
            if signal == Signal::Kill {
                m.exit(pid);
                return Ok(());
            }
            m.on_term.clone()
        };
        if let Some(hook) = hook {
            hook(self);
        }
        Ok(())
    }

    fn spawn(&self, name: &'static str, job: Job) -> Result<(), Job> {
        let mut m = self.m();
        m.calls.push(format!("spawn {name}"));
        match m.threads.get(name).copied().unwrap_or(Thread::Inline) {
            Thread::Refuse => Err(job),
            Thread::Real => {
                let thread = std::thread::Builder::new().name(name.to_string());
                m.handles.push(thread.spawn(job).expect("a real thread"));
                Ok(())
            }
            Thread::ByClock => {
                let when = m.now + m.disk_stall;
                m.pending += 1;
                m.schedule(when, Event::Land(job));
                Ok(())
            }
            Thread::Inline => {
                if name == "walk" && m.stalled {
                    m.held.push(job);
                } else {
                    drop(m);
                    job();
                }
                Ok(())
            }
        }
    }

    fn run_child(&self, child: &Child) -> Result<(), ChildFailed> {
        let (hook, result, gate) = {
            let mut m = self.m();
            m.calls.push(format!(
                "run {}",
                child.argv.first().map_or("", String::as_str)
            ));
            let at = m.elapsed();
            m.children.push((at, child.clone()));
            (
                m.on_notify.clone(),
                m.child_result.clone(),
                m.child_gate.clone(),
            )
        };
        if let Some(hook) = hook {
            hook(self);
        }
        if let Some(gate) = gate {
            gate.pass();
        }
        result
    }

    fn euid(&self) -> u32 {
        self.m().euid
    }

    // No memory is locked: a real lock would hold the test run's own.
    fn lock_memory(&self) -> Option<String> {
        let mut m = self.m();
        m.calls.push("lock_memory".to_string());
        m.lock.clone()
    }

    fn out(&self, line: &str) -> Result<(), OsError> {
        let mut m = self.m();
        if let Some(error) = m.out_error.clone() {
            return Err(error);
        }
        let (at, stamp) = (m.elapsed(), m.stamp());
        m.stdout.push((at, stamp, line.to_string()));
        Ok(())
    }

    fn err(&self, line: &str) -> Result<(), OsError> {
        let mut m = self.m();
        if let Some(error) = m.err_error.clone() {
            return Err(error);
        }
        m.stderr.push(line.to_string());
        Ok(())
    }
}

// ---- the rig ----------------------------------------------------------------

/// A watchdog wired to a fake machine: Python's WatchdogCase. It derefs to
/// the `Fake`, so `rig.meminfo(..)` and `rig.signals()` read as they did.
pub struct Rig {
    pub fake: Arc<Fake>,
    pub world: Arc<dyn World>,
}

impl Deref for Rig {
    type Target = Fake;

    fn deref(&self) -> &Fake {
        &self.fake
    }
}

impl Rig {
    /// A healthy machine with no DRM client on it.
    pub fn new() -> Rig {
        let fake = Fake::new();
        Rig {
            world: fake.clone(),
            fake,
        }
    }

    /// Escalation's setUp: the compositor holds more than the browser
    /// throughout, so every signal asserted is also a check that the biggest
    /// holder was passed over for the allowlisted one.
    pub fn escalation() -> Rig {
        let rig = Rig::new();
        rig.process(BROWSER, "hellfire", &[&drm(28, "7340036 KiB", "0")], 1);
        rig.process(COMPOSITOR, "shoji_wm", &[&drm(7, "9437188 KiB", "0")], 1);
        rig
    }

    fn argv(&self, args: &[&str]) -> Vec<OsString> {
        ["--capture-dir", CAPTURES]
            .iter()
            .chain(args)
            .map(OsString::from)
            .collect()
    }

    /// Run the loop for `seconds` of fake time and see it stopped. The
    /// watchdog's own defaults apply unless `args` override them.
    #[track_caller]
    pub fn watch(&self, args: &[&str], seconds: f64) {
        assert_eq!(self.run(args, seconds), Outcome::Stopped);
    }

    /// The same, for a run that may end another way.
    pub fn run(&self, args: &[&str], seconds: f64) -> Outcome {
        self.stop_after(seconds);
        watch::run(&self.world, &self.argv(args))
    }

    /// Let the clock stop a run `seconds` from now. `run` does this itself;
    /// it is here for a test that sets the watchdog going some other way
    /// (through `watch::run_rehearsed`, or against a world that wraps the
    /// fake).
    pub fn stop_after(&self, seconds: f64) {
        let mut m = self.fake.m();
        m.stop_at = m.now + seconds;
        m.stopped = false;
    }

    /// main() with these arguments and no others (`--once`).
    pub fn main(&self, args: &[&str]) -> Outcome {
        let argv: Vec<OsString> = args.iter().map(OsString::from).collect();
        watch::run(&self.world, &argv)
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.fake.join_threads();
            self.fake.check();
            // A walk a test left standing still holds the fake it was to
            // read, and the fake holds the walk: neither would ever be
            // freed. It goes unrun, once the fake's lock is let go of.
            let held = std::mem::take(&mut self.fake.m().held);
            drop(held);
        }
    }
}

// ---- the fake, held to what it claims ---------------------------------------

/// The tests stand on the fake, so the fake has tests: each is a promise a
/// test of the watchdog relies on without saying so.
mod of_the_fake {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A fake whose clock runs on for as long as it is slept.
    fn unending() -> Arc<Fake> {
        let fake = Fake::new();
        fake.m().stop_at = f64::INFINITY;
        fake
    }

    // The patterns of the Python suite, each against a text it must match
    // and texts it must not: a matcher that said yes to everything would
    // leave every `assertRegex` here asserting nothing.
    #[test]
    fn a_pattern_matches_what_the_pythons_matched() {
        // rf"{COMPOSITOR} shoji_wm +9437188\n"
        let row = [
            Re::Lit("5000002 shoji_wm"),
            Re::Spaces,
            Re::Lit("9437188\n"),
        ];
        assert!(search("   5000002 shoji_wm                9437188\n", &row));
        assert!(search("x 5000002 shoji_wm 9437188\n", &row));
        assert!(!search("   5000002 shoji_wm9437188\n", &row));
        assert!(!search("   5000002 shoji_wm\t9437188\n", &row));
        assert!(!search("   5000002 shoji_wm                9437188", &row));

        // r"^gpuwatchdog-\d{8}-\d{6}-warn\.txt$"
        let name = [
            Re::Lit("gpuwatchdog-"),
            Re::Digits(8),
            Re::Lit("-"),
            Re::Digits(6),
            Re::Lit("-warn.txt"),
            Re::End,
        ];
        assert!(matches_at("gpuwatchdog-19700102-034640-warn.txt", &name));
        assert!(!matches_at("gpuwatchdog-1970010-2034640-warn.txt", &name));
        assert!(!matches_at("gpuwatchdog-1970010x-034640-warn.txt", &name));
        assert!(!matches_at(
            "gpuwatchdog-19700102-034640-warn.txt.bak",
            &name
        ));
        assert!(!matches_at(
            "/t/gpuwatchdog-19700102-034640-warn.txt",
            &name
        ));

        // r"capture \S+/captures/gpuwatchdog-\S+-critical\.txt failed: "
        let failed = [
            Re::Lit("capture "),
            Re::NotSpaces,
            Re::Lit("/captures/gpuwatchdog-"),
            Re::NotSpaces,
            Re::Lit("-critical.txt failed: "),
        ];
        assert!(search(
            "capture /t/x/captures/gpuwatchdog-19700102-034640-critical.txt failed: [Errno 20]\n",
            &failed
        ));
        // `\S+` is one at least, and none of them a space.
        assert!(!search(
            "capture /captures/gpuwatchdog-19700102-034640-critical.txt failed: ",
            &failed
        ));
        assert!(!search(
            "capture /t/x/captures/gpuwatchdog-1970 0102-critical.txt failed: ",
            &failed
        ));

        // r"\(attribution \d+s old: the fd walk has been out \d+s\)\n"
        let old = [
            Re::Lit("(attribution "),
            Re::SomeDigits,
            Re::Lit("s old: the fd walk has been out "),
            Re::SomeDigits,
            Re::Lit("s)\n"),
        ];
        assert!(search(
            "target: None (attribution 50s old: the fd walk has been out 40s)\n",
            &old
        ));
        assert!(!search(
            "(attribution s old: the fd walk has been out 40s)\n",
            &old
        ));
        assert!(!search(
            "(attribution 50s old: the fd walk has been out 4.0s)\n",
            &old
        ));

        // No pattern at all matches anything, and an end is only the end.
        assert!(matches_at("", &[]) && search("x", &[]));
        assert!(matches_at("", &[Re::End]) && !matches_at("\n", &[Re::End]));
    }

    // A test may end with a walk still standing, as six of the script's
    // tests do. The job holds the fake and the fake holds the job, so the
    // rig lets the job go, unrun, when it is dropped.
    #[test]
    fn a_walk_left_standing_goes_with_its_rig() {
        let rig = Rig::new();
        let fake = Arc::downgrade(&rig.fake);
        let ran = Arc::new(AtomicUsize::new(0));
        let (world, count) = (Arc::clone(&rig.world), Arc::clone(&ran));
        rig.stall();
        let job: Job = Box::new(move || {
            let _ = world.euid();
            count.fetch_add(1, Ordering::SeqCst);
        });
        assert!(rig.world.spawn("walk", job).is_ok());
        drop(rig);
        assert!(fake.upgrade().is_none(), "the fake outlived its rig");
        assert_eq!(ran.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn the_tree_answers_as_a_directory_would() {
        let fake = Fake::new();
        let w: &dyn World = &*fake;
        fake.put("/proc/7/comm", "seven\n");
        fake.put("/proc/3/comm", "three\n");
        // A listing is in the order things were made, and whole.
        assert_eq!(
            w.list("/proc"),
            Ok(vec![
                "meminfo".to_string(),
                "7".to_string(),
                "3".to_string()
            ])
        );
        assert_eq!(w.read("/proc/7/comm"), Ok(b"seven\n".to_vec()));
        // An error names the path the call was given.
        assert_eq!(
            w.read("/proc/9/comm"),
            Err(OsError::at(ENOENT, "/proc/9/comm"))
        );
        assert_eq!(
            w.read("/proc/7/comm/x"),
            Err(OsError::at(ENOTDIR, "/proc/7/comm/x"))
        );
        assert_eq!(w.read("/proc/7"), Err(OsError::at(EISDIR, "/proc/7")));
        assert_eq!(
            w.list("/proc/7/comm"),
            Err(OsError::at(ENOTDIR, "/proc/7/comm"))
        );
        assert_eq!(w.list("/proc/9"), Err(OsError::at(ENOENT, "/proc/9")));
        assert_eq!(w.stat("/proc/9"), Err(OsError::at(ENOENT, "/proc/9")));
        assert_eq!(w.stat("/proc/7"), Ok(DIRECTORY));
        assert_eq!(w.stat("/proc/7/comm"), Ok(REGULAR));
        fake.deny("/proc/7");
        assert_eq!(w.list("/proc/7"), Err(OsError::at(EACCES, "/proc/7")));
        // Nothing has a working directory, and the empty path names nothing.
        assert_eq!(w.read(""), Err(OsError::at(ENOENT, "")));
        assert_eq!(w.stat("rel"), Err(OsError::at(ENOENT, "rel")));
        assert_eq!(w.list("rel"), Err(OsError::at(ENOENT, "rel")));
        fake.remove("/proc/7");
        assert_eq!(
            w.list("/proc"),
            Ok(vec!["meminfo".to_string(), "3".to_string()])
        );
        // Every read is kept, found or not; a listing and a stat are calls
        // but open no file.
        assert_eq!(
            fake.opened(),
            [
                "/proc/7/comm",
                "/proc/9/comm",
                "/proc/7/comm/x",
                "/proc/7",
                ""
            ]
        );
        assert_eq!(fake.count("list /proc"), 2);
        assert_eq!(fake.count("stat rel"), 1);
    }

    #[test]
    fn a_file_can_open_and_then_refuse_its_read() {
        let fake = Fake::new();
        let w: &dyn World = &*fake;
        fake.put("/proc/5000001/stack", "[<0>] futex_do_wait+0x5d/0xa0\n");
        fake.refuse_read("/proc/5000001/stack", EACCES);
        let error = w
            .read("/proc/5000001/stack")
            .expect_err("a read that is refused");
        assert_eq!(error, OsError::new(EACCES));
        assert_eq!(error.to_string(), "[Errno 13] Permission denied");
        // One that is not there still fails at its open, by name.
        fake.refuse_read("/proc/5000001/gone", EACCES);
        assert_eq!(
            w.read("/proc/5000001/gone"),
            Err(OsError::at(ENOENT, "/proc/5000001/gone"))
        );
    }

    #[test]
    fn a_capture_directory_is_made_and_written_in() {
        let fake = Fake::new();
        let w: &dyn World = &*fake;
        assert_eq!(w.mkdir(CAPTURES), Ok(()));
        assert_eq!(w.mkdir(CAPTURES), Err(OsError::at(EEXIST, CAPTURES)));
        assert_eq!(w.mkdir("/t/a/b"), Err(OsError::at(ENOENT, "/t/a/b")));
        assert_eq!(w.mkdir(""), Err(OsError::at(ENOENT, "")));
        let capture = format!("{CAPTURES}/gpuwatchdog-19700102-034640-warn.txt");
        assert_eq!(w.write(&capture, b"reason: warn\nwhen\n"), Ok(()));
        assert_eq!(fake.file(&capture), "reason: warn\nwhen\n");
        assert_eq!(fake.capture(), "reason: warn\nwhen\n");
        assert_eq!(fake.captured(), ["reason: warn"]);
        assert_eq!(
            fake.capture_names(),
            ["gpuwatchdog-19700102-034640-warn.txt"]
        );
        assert_eq!(
            w.write("/t/gone/c.txt", b"x"),
            Err(OsError::at(ENOENT, "/t/gone/c.txt"))
        );
        assert_eq!(w.write(CAPTURES, b"x"), Err(OsError::at(EISDIR, CAPTURES)));
        // A disk that fills: the file is opened, so cut to nothing, and the
        // error names no path.
        fake.refuse_write(ENOSPC);
        assert_eq!(
            w.write(&capture, b"reason: critical\n"),
            Err(OsError::new(ENOSPC))
        );
        assert_eq!(fake.file(&capture), "");
        assert!(fake.m().outside.is_empty());
    }

    #[test]
    fn a_link_to_nowhere_is_in_the_way_and_not_there() {
        let fake = Fake::new();
        let w: &dyn World = &*fake;
        fake.link_to_nowhere("/t/dangling");
        assert_eq!(
            w.stat("/t/dangling"),
            Err(OsError::at(ENOENT, "/t/dangling"))
        );
        assert_eq!(
            w.mkdir("/t/dangling"),
            Err(OsError::at(EEXIST, "/t/dangling"))
        );
        assert_eq!(
            w.mkdir("/t/dangling/captures"),
            Err(OsError::at(ENOENT, "/t/dangling/captures"))
        );
        assert_eq!(
            w.stat("/t/dangling/captures"),
            Err(OsError::at(ENOENT, "/t/dangling/captures"))
        );
        assert_eq!(w.list("/t"), Ok(vec!["dangling".to_string()]));
    }

    #[test]
    fn a_process_is_laid_out_as_proc_lays_one_out() {
        let rig = Rig::escalation();
        let w: &dyn World = &*rig.world;
        assert_eq!(
            rig.file("/proc/meminfo"),
            "MemTotal:       16053412 kB\nMemAvailable:   6291456 kB\nSwapFree:       12789040 kB\n\
             GPUActive:      1992294 kB\nGPUReclaim:     0 kB\n"
        );
        assert_eq!(rig.file("/proc/5000001/comm"), "hellfire\n");
        let stat = rig.file("/proc/5000001/stat");
        assert_eq!(
            stat,
            format!("5000001 (hellfire) S {}1 0 0\n", "0 ".repeat(18))
        );
        // The start time is field 22: the 20th word after the comm's paren.
        assert_eq!(
            stat.rsplit(')')
                .next()
                .and_then(|tail| tail.split(' ').nth(20)),
            Some("1")
        );
        assert_eq!(
            rig.file("/proc/5000001/status"),
            "Name:\thellfire\nState:\tS (sleeping)\nPid:\t5000001\n"
        );
        assert_eq!(rig.file("/proc/5000001/wchan"), "futex_do_wait");
        assert_eq!(
            rig.file("/proc/5000001/stack"),
            "[<0>] futex_do_wait+0x5d/0xa0\n"
        );
        assert_eq!(
            rig.file("/proc/5000001/task/5000001/stat"),
            "5000001 (hellfire) S 0 0\n"
        );
        assert_eq!(
            rig.file("/proc/5000001/task/5000001/wchan"),
            "futex_do_wait"
        );
        assert_eq!(
            rig.file("/proc/5000001/fdinfo/0"),
            "pos:\t0\nflags:\t02100002\nmnt_id:\t28\nino:\t186\ndrm-driver:\txe\n\
             drm-client-id:\t28\ndrm-pdev:\t0000:00:02.0\ndrm-total-gtt:\t7340036 KiB\n\
             drm-shared-gtt:\t0\ndrm-resident-gtt:\t7340036 KiB\n"
        );
        assert_eq!(w.stat("/proc/5000001/fd/0"), Ok(RENDER_NODE));
        assert_eq!(
            w.list("/proc"),
            Ok(["meminfo", "5000001", "5000002"].map(String::from).to_vec())
        );

        // An fd that is no DRM client's is an anonymous inode, and a comm
        // may be any bytes.
        rig.process(OTHER, CUT, &["pos:\t0\n", &drm(9, "4 MiB", "0")], 7);
        assert_eq!(w.stat("/proc/5000003/fd/0"), Ok(ANON_INODE));
        assert_eq!(w.stat("/proc/5000003/fd/1"), Ok(RENDER_NODE));
        assert_eq!(rig.bytes("/proc/5000003/comm"), b"Benutzeroberfl\xc3\n");
        rig.forget_node("/proc/5000003/fd/1");
        assert_eq!(
            w.stat("/proc/5000003/fd/1"),
            Err(OsError::at(ENOENT, "/proc/5000003/fd/1"))
        );
        rig.node("/proc/5000003/fd/1", DEV_NULL);
        assert_eq!(w.stat("/proc/5000003/fd/1"), Ok(DEV_NULL));
        rig.thread(OTHER, 9, "worker");
        assert_eq!(
            w.list("/proc/5000003/task"),
            Ok(vec!["5000003".to_string(), "9".to_string()])
        );
        // Made again, a PID is that PID recycled: all of the old one goes.
        rig.process(OTHER, "floorp", &[], 8);
        assert_eq!(rig.file("/proc/5000003/comm"), "floorp\n");
        assert_eq!(
            w.list("/proc/5000003/task"),
            Ok(vec!["5000003".to_string()])
        );
        assert_eq!(
            w.stat("/proc/5000003/fd/1"),
            Err(OsError::at(ENOENT, "/proc/5000003/fd/1"))
        );
        rig.exit(OTHER);
        assert!(!rig.exists("/proc/5000003"));
        rig.meminfo(None, 1.0);
        assert_eq!(
            rig.file("/proc/meminfo"),
            "MemTotal:       16053412 kB\nMemAvailable:   1048576 kB\nSwapFree:       12789040 kB\n"
        );
    }

    #[test]
    fn the_clock_only_counts() {
        let fake = unending();
        let w: &dyn World = &*fake;
        // Long after boot, and the wall clock is the same seconds read as
        // seconds since 1970, in UTC.
        assert_eq!(w.monotonic(), 100_000.0);
        assert_eq!(fake.elapsed(), 0.0);
        assert_eq!(w.local_time().stamp(), "1970-01-02T03:46:40");
        assert_eq!(w.local_time().file_stamp(), "19700102-034640");
        assert_eq!(w.local_time().stamp_with_zone(), "1970-01-02T03:46:40+0000");
        assert_eq!(w.sleep(15.5), Flow::Go);
        assert_eq!((w.monotonic(), fake.elapsed()), (100_015.5, 15.5));
        assert_eq!(w.local_time().file_stamp(), "19700102-034655");
        assert_eq!(w.sleep(45.0), Flow::Go);
        assert_eq!(w.local_time().file_stamp(), "19700102-034740");
        assert_eq!(w.sleep(389.5), Flow::Go);
        assert_eq!(w.local_time().file_stamp(), "19700102-035410");
        fake.set_utc_offset(3600);
        assert_eq!(w.local_time().stamp_with_zone(), "1970-01-02T04:54:10+0100");
        fake.set_utc_offset(-12600);
        assert_eq!(w.local_time().stamp_with_zone(), "1970-01-02T00:24:10-0330");
        // Just after boot.
        fake.set_utc_offset(0);
        fake.boot(20.0);
        assert_eq!(w.sleep(15.5), Flow::Go);
        assert_eq!(fake.elapsed(), 15.5);
        assert_eq!(w.local_time().file_stamp(), "19700101-000035");
        // A disk that holds a capture's file moves the clock, and no more.
        fake.set_disk_stall(30.0);
        assert_eq!(
            w.write(&format!("{CAPTURES}/c.txt"), b""),
            Err(OsError::at(ENOENT, "/t/captures/c.txt"))
        );
        assert_eq!(fake.elapsed(), 45.5);
    }

    #[test]
    fn an_event_runs_inside_the_sleep_that_reaches_it() {
        let fake = Fake::new();
        let w: &dyn World = &*fake;
        let seen = Arc::new(Mutex::new(Vec::new()));
        for (seconds, name) in [(1.0, "first at 1"), (0.5, "at 0.5"), (1.0, "second at 1")] {
            let seen = Arc::clone(&seen);
            fake.at(seconds, move |fake| {
                seen.lock().unwrap().push((name, fake.elapsed()))
            });
        }
        fake.m().stop_at = 100_000.75;
        assert_eq!(w.sleep(0.5), Flow::Go);
        assert_eq!(*seen.lock().unwrap(), [("at 0.5", 0.5)]);
        // Two for one time run in the order given, and before the run is
        // told to stop.
        assert_eq!(w.sleep(0.5), Flow::Stop);
        assert_eq!(
            *seen.lock().unwrap(),
            [("at 0.5", 0.5), ("first at 1", 1.0), ("second at 1", 1.0)]
        );
    }

    #[test]
    #[should_panic(expected = "slept on after it was told to stop")]
    fn a_watchdog_that_sleeps_on_after_a_stop_fails_its_test() {
        let fake = Fake::new();
        let _ = fake.sleep(0.5);
        let _ = fake.sleep(0.5);
    }

    #[test]
    fn a_thread_is_given_by_its_name() {
        let fake = unending();
        let w: &dyn World = &*fake;
        let ran = Arc::new(AtomicUsize::new(0));
        let job = || -> Job {
            let ran = Arc::clone(&ran);
            Box::new(move || {
                ran.fetch_add(1, Ordering::SeqCst);
            })
        };
        let count = || ran.load(Ordering::SeqCst);

        // A walk has run before spawn returns...
        assert!(w.spawn("walk", job()).is_ok());
        assert_eq!(count(), 1);
        // ...unless the driver holds it, and then until it lets go.
        fake.stall();
        assert!(w.spawn("walk", job()).is_ok());
        assert_eq!(count(), 1);
        // A stall holds walks, not notifications.
        assert!(w.spawn("notify", job()).is_ok());
        assert_eq!(count(), 2);
        fake.release();
        assert_eq!(count(), 3);

        // A capture lands by the clock, once the disk has let go.
        fake.set_disk_stall(30.0);
        assert!(w.spawn("capture", job()).is_ok());
        assert_eq!(w.sleep(29.5), Flow::Go);
        assert_eq!((count(), fake.m().pending), (3, 1));
        assert_eq!(w.sleep(0.5), Flow::Go);
        assert_eq!((count(), fake.m().pending), (4, 0));

        // No thread to be had: the job comes back, not run.
        fake.set_thread("capture", Thread::Refuse);
        let back = w.spawn("capture", job()).expect_err("the job handed back");
        assert_eq!(count(), 4);
        back();
        assert_eq!(count(), 5);

        // A real one, waited for through the fake.
        fake.set_thread("walk", Thread::Real);
        assert!(w.spawn("walk", job()).is_ok());
        fake.join_threads();
        assert_eq!((count(), fake.running()), (6, 0));
        assert_eq!(
            (
                fake.count("spawn walk"),
                fake.count("spawn notify"),
                fake.count("spawn capture")
            ),
            (3, 1, 2)
        );
    }

    #[test]
    fn a_read_can_be_held_where_a_driver_holds_it() {
        let fake = Fake::new();
        fake.set_thread("walk", Thread::Real);
        fake.put("/proc/5000001/fdinfo/0", "pos:\t0\n");
        let gate = fake.hold("/proc/5000001/fdinfo/0");
        let world: Arc<dyn World> = fake.clone();
        let reader = Arc::clone(&world);
        let job: Job = Box::new(move || {
            let _ = reader.read("/proc/5000001/fdinfo/0");
        });
        assert!(world.spawn("walk", job).is_ok());
        assert!(gate.reached(30.0));
        assert_eq!(fake.running(), 1);
        gate.let_go();
        fake.join_threads();
        assert_eq!(fake.running(), 0);
        assert_eq!(fake.opened(), ["/proc/5000001/fdinfo/0"]);
    }

    #[test]
    fn a_signal_is_recorded_and_reaches_nobody() {
        let rig = Rig::escalation();
        let w: &dyn World = &*rig.world;
        // A target ignores SIGTERM until a test says what it does.
        assert_eq!(w.kill(BROWSER, Signal::Term), Ok(()));
        assert!(rig.exists("/proc/5000001"));
        rig.on_term(|fake| fake.exit(BROWSER));
        assert_eq!(w.kill(BROWSER, Signal::Term), Ok(()));
        assert!(!rig.exists("/proc/5000001"));
        // SIGKILL is not a thing to ignore.
        assert_eq!(w.kill(COMPOSITOR, Signal::Kill), Ok(()));
        assert!(!rig.exists("/proc/5000002"));
        // A refused signal is recorded all the same, and does nothing.
        rig.process(OTHER, "floorp", &[], 1);
        rig.refuse_kill(OsError::new(EPERM));
        assert_eq!(w.kill(OTHER, Signal::Kill), Err(OsError::new(EPERM)));
        assert_eq!(w.kill(OTHER, Signal::Term), Err(OsError::new(EPERM)));
        assert!(rig.exists("/proc/5000003"));
        assert_eq!(
            rig.signals(),
            [
                (BROWSER, Signal::Term),
                (BROWSER, Signal::Term),
                (COMPOSITOR, Signal::Kill),
                (OTHER, Signal::Kill),
                (OTHER, Signal::Term)
            ]
        );
        assert_eq!(rig.sent_at(), [0.0; 5]);
        // No capture directory yet at any of them.
        assert_eq!(rig.on_disk(), [const { None }; 5]);
        assert_eq!(rig.count("kill 5000001 Term"), 2);
        assert_eq!(rig.count("kill 5000002 Kill"), 1);
    }

    #[test]
    fn what_is_said_is_kept_with_the_time_it_was_said_at() {
        let rig = Rig::new();
        rig.m().stop_at = f64::INFINITY;
        let w: &dyn World = &*rig.world;
        assert_eq!(w.out("1970-01-02T03:46:40 memory locked"), Ok(()));
        assert_eq!(w.sleep(0.5), Flow::Go);
        // A line with no stamp (`--once`), and one with the wrong one, are
        // kept whole.
        assert_eq!(w.out("GPUActive: absent"), Ok(()));
        assert_eq!(w.out("1970-01-02T03:46:41 a second late"), Ok(()));
        assert_eq!(
            rig.journal(),
            [
                (0.0, "memory locked".to_string()),
                (0.5, "GPUActive: absent".to_string()),
                (0.5, "1970-01-02T03:46:41 a second late".to_string())
            ]
        );
        assert_eq!(rig.logged("memory"), ["memory locked"]);
        assert_eq!(rig.logged_at("GPUActive"), [0.5]);
        assert_eq!(
            rig.stdout(),
            "1970-01-02T03:46:40 memory locked\nGPUActive: absent\n1970-01-02T03:46:41 a second late\n"
        );
        assert_eq!(
            w.err("capture /t/captures/c.txt failed: [Errno 28] No space left on device"),
            Ok(())
        );
        assert_eq!(
            rig.stderr(),
            "capture /t/captures/c.txt failed: [Errno 28] No space left on device\n"
        );
        // A stream that takes nothing keeps nothing.
        rig.refuse_out(Some(OsError::new(EIO)));
        rig.refuse_err(Some(OsError::new(EIO)));
        assert_eq!(w.out("alive"), Err(OsError::new(EIO)));
        assert_eq!(w.err("alive"), Err(OsError::new(EIO)));
        rig.refuse_out(None);
        assert_eq!(w.out("back"), Ok(()));
        assert_eq!(rig.journal().len(), 4);
        assert_eq!(rig.stderr().lines().count(), 1);
        // None of it is a call on the machine.
        assert_eq!(rig.calls(), [""; 0]);
    }

    #[test]
    fn the_lock_the_bus_the_user_and_a_child_are_what_a_test_says() {
        let fake = Fake::new();
        let w: &dyn World = &*fake;
        assert_eq!(w.lock_memory(), None);
        fake.set_lock(Some("Cannot allocate memory"));
        assert_eq!(w.lock_memory().as_deref(), Some("Cannot allocate memory"));
        fake.set_lock(None);
        assert_eq!(w.lock_memory(), None);

        assert_eq!(w.euid(), 0);
        fake.set_euid(1000);
        assert_eq!(w.euid(), 1000);
        assert_eq!(w.stat("/run/user/1000/bus"), Ok(SOCKET));
        fake.set_bus(false);
        assert_eq!(
            w.stat("/run/user/1000/bus"),
            Err(OsError::at(ENOENT, "/run/user/1000/bus"))
        );

        // A child is written down, not run.
        let child = Child {
            argv: ["notify-send", "-u", "critical"].map(String::from).to_vec(),
            env: vec![("PATH".to_string(), "/usr/bin:/bin".to_string())],
            uid: Some(1000),
            timeout: 5.0,
        };
        let hooked = Arc::new(AtomicUsize::new(0));
        let hook = Arc::clone(&hooked);
        fake.on_notify(move |_| {
            hook.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(w.run_child(&child), Ok(()));
        fake.set_child(Err(ChildFailed::TimedOut), None);
        assert_eq!(w.run_child(&child), Err(ChildFailed::TimedOut));
        assert_eq!(fake.notified(), [(0.0, child.clone()), (0.0, child)]);
        assert_eq!(hooked.load(Ordering::SeqCst), 2);
        assert_eq!(
            fake.calls(),
            [
                "lock_memory",
                "lock_memory",
                "lock_memory",
                "stat /run/user/1000/bus",
                "stat /run/user/1000/bus",
                "run notify-send",
                "run notify-send"
            ]
        );
    }

    #[test]
    #[should_panic(expected = "made outside /t")]
    fn something_made_outside_the_fence_fails_its_test() {
        let rig = Rig::new();
        let _ = rig.world.mkdir("/var/log/gpuwatchdog");
    }

    #[test]
    #[should_panic(expected = "made outside /t")]
    fn so_does_a_file_written_where_the_watchdog_was_started() {
        let rig = Rig::new();
        let _ = rig
            .world
            .write("gpuwatchdog-19700102-034640-warn.txt", b"reason: warn\n");
    }

    #[test]
    #[should_panic(expected = "a capture was written twice")]
    fn a_capture_written_twice_fails_its_test() {
        let rig = Rig::new();
        let capture = format!("{CAPTURES}/gpuwatchdog-19700102-034640-critical.txt");
        assert_eq!(rig.world.mkdir(CAPTURES), Ok(()));
        assert_eq!(rig.world.write(&capture, b"reason: critical\n"), Ok(()));
        assert_eq!(rig.world.write(&capture, b"reason: critical\n"), Ok(()));
    }

    #[test]
    #[should_panic(expected = "never landed")]
    fn a_capture_left_with_its_thread_fails_its_test() {
        let rig = Rig::new();
        assert!(rig.world.spawn("capture", Box::new(|| {})).is_ok());
    }
}
