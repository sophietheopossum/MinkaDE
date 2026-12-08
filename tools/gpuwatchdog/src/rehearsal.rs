//! The start-up rehearsal: every stage run once, against a machine that
//! exists only in memory, before a real stage needs its code.
//!
//! The service locks its memory on fault (`Service::lock_memory`): a page
//! stays in RAM from the moment this process has used it, and not before.
//! Measured on 30/11/2026, on a file mapped read-only under that lock: 24
//! pages read before an eviction from outside came back with no fault at
//! all, and 24 never read cost 24 reads of the disk. The code a stage runs
//! is used once a stage, and a first stage is the moment the disk is at its
//! busiest. So the stages are run here, at start-up, when a wait on the
//! disk costs nothing: the warn stage, the critical stage down each of its
//! ways out, a heartbeat, the lines of the start-up itself. What they run
//! is the watchdog's own `run`, the same machine code the service's loop
//! runs (see `watch::run_rehearsed`), against a `Scene`.
//!
//! It runs in a root service and walks the SIGTERM and SIGKILL branches on
//! purpose, so it keeps to these rules:
//!   * A `Scene` is in memory only. It has no handle on the machine the
//!     service runs on and passes nothing through to it: its signals are a
//!     list, its files a tree, its notifications a count.
//!   * Its PIDs are numbers no process can have (2000000001 and up: the
//!     kernel's limit is 4194304). Never 0, 1, a negative number or the
//!     watchdog's own. Were one ever sent to the real kill(2), the answer
//!     would be "no such process".
//!   * Its clock is its own, and its sleeps take no time. A walk that is
//!     held is not waited for: every play passes `--walk-wait 0`.
//!   * It writes no file and starts no process, and it prints nothing: what
//!     a play says is kept in its scene and dropped with it.
//!   * It shares no state with the loop that follows: each play has a scene
//!     of its own and a walker of its own.
//!   * A panic in it does not stop the watchdog: it is caught, said in one
//!     line, and the stages then run as they would have, only colder.
//!
//! Beside the plays, the service's own world is used once in each way that
//! is harmless (`machine`): the reads of /proc a stage makes, made of this
//! very process; the clocks; a sleep of no time; signal 0 to itself, which
//! sends nothing; a write of one byte to /dev/null, if stat says that is
//! the null device; and one thread of each
//! name the watchdog starts, alive together, so that the three stacks are
//! there before a stage wants one. What they answer does not matter.
//!
//! Not rehearsed, and why: notify-send (it would raise a notification at
//! every start, and its send has a thread of its own that no stage waits
//! for), a real wait for a walk, and the unwinding of a panic.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::hint::black_box;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::tree::{Node, Tree, parent};
use crate::watch::{self, Outcome};
use crate::world::{
    Child, ChildFailed, EACCES, EPERM, Flow, Job, LocalTime, OsError, Signal, Stat, World,
};

/// The processes of a scene. No process has such a PID: the most the
/// kernel can be told to allow is 4194304 (PID_MAX_LIMIT), and this does
/// not build if one of them is ever brought within it.
const BROWSER: i32 = 2_000_000_001;
const COMPOSITOR: i32 = 2_000_000_002;
const _: () = assert!(BROWSER > 4_194_304 && COMPOSITOR > 4_194_304);

/// The browser's DRM client, and its total and shared sizes as an fdinfo
/// prints them: 7370752 KiB less 30 MiB is 7.00 GiB of its own.
const BROWSER_HOLDS: (u32, &str, &str) = (28, "7370752 KiB", "30 MiB");

/// Where a scene's captures go, in its own tree.
const CAPTURES: &str = "/rehearsal/captures";

/// A scene's clock starts here, long after its boot: the loop tells "never"
/// from a time by the clock not reading 0.
const CURTAIN: f64 = 50_000.0;

/// What stat answers for an fd, by what the fd is open on: a DRM render
/// node, /dev/null, and an inotify fd, which has no file type at all.
const RENDER_NODE: Stat = Stat {
    mode: 0o020666,
    rdev: (226 << 8) | 128,
};
const DEV_NULL: Stat = Stat {
    mode: 0o020666,
    rdev: (1 << 8) | 3,
};
const ANON_INODE: Stat = Stat {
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

/// What a scene's target does on SIGTERM.
#[derive(Clone, Copy)]
enum OnTerm {
    Exits,
    Ignores,
    /// kill(2) answers EPERM.
    Refused,
}

/// What happens in a scene at a time of its clock.
#[derive(Clone, Copy)]
enum Cue {
    /// GPUActive (none: a kernel without the field) and MemAvailable, in GiB.
    Meminfo(Option<f64>, f64),
    /// A walk that begins from now on stands still, as when a driver holds
    /// it.
    Stall,
    /// The driver lets go: every walk that stood still comes back.
    Release,
    /// The browser's PID is another process's now: same name, started later.
    Recycle,
}

struct State {
    tree: Tree,
    /// What stat answers for a path the tree does not hold: the fds.
    nodes: BTreeMap<String, Stat>,
    /// Directories whose listing answers EACCES.
    denied: BTreeSet<String>,
    /// Files that open and then refuse the read, as `/proc/<pid>/stack`
    /// does.
    unreadable: BTreeMap<String, i32>,
    now: f64,
    stop_at: f64,
    /// In the order they fall due.
    cues: Vec<(f64, Cue)>,
    on_term: OnTerm,
    /// SIGKILL answers EPERM.
    kill_refused: bool,
    stalled: bool,
    held: Vec<Job>,
    /// Whether a thread can be had.
    threads: bool,
    bus: bool,
    euid: u32,
    lock: Option<String>,
    child: Result<(), ChildFailed>,
    out: Vec<String>,
    err: Vec<String>,
    signals: Vec<(i32, Signal)>,
    sent: Vec<Child>,
}

/// A machine that exists only in memory, with a script: the world a play is
/// run against. See the rules at the top.
struct Scene {
    state: Mutex<State>,
}

/// A meminfo as the kernel lays one out, in round numbers of no machine.
fn meminfo_text(gpu: Option<f64>, avail: f64) -> String {
    let kib = |gib: f64| (gib * 1_048_576.0) as u64;
    let mut text = format!(
        "MemTotal:       16777216 kB\nMemFree:         1048576 kB\nMemAvailable:   {:>8} kB\n\
         Buffers:            8192 kB\nCached:          1048576 kB\nSwapCached:         4096 kB\n\
         Active:          2097152 kB\nInactive:        2097152 kB\nActive(anon):    1048576 kB\n\
         Inactive(anon):  2097152 kB\nActive(file):     262144 kB\nInactive(file):   524288 kB\n\
         Unevictable:      262144 kB\nMlocked:          262144 kB\nSwapTotal:      16777216 kB\n\
         SwapFree:        8388608 kB\nZswap:                 0 kB\nZswapped:              0 kB\n\
         Dirty:              8192 kB\nWriteback:             0 kB\nAnonPages:       4194304 kB\n\
         Mapped:           524288 kB\nShmem:            262144 kB\nKReclaimable:    1048576 kB\n\
         Slab:            2097152 kB\nSReclaimable:    1048576 kB\nSUnreclaim:      1048576 kB\n\
         KernelStack:       32768 kB\nPageTables:       262144 kB\nSecPageTables:      4096 kB\n\
         NFS_Unstable:          0 kB\nBounce:                0 kB\nWritebackTmp:          0 kB\n\
         CommitLimit:    25165824 kB\nCommitted_AS:   50331648 kB\nVmallocTotal:   34359738367 kB\n\
         VmallocUsed:      524288 kB\nVmallocChunk:          0 kB\nPercpu:             8192 kB\n\
         HardwareCorrupted:     0 kB\nAnonHugePages:         0 kB\nShmemHugePages:        0 kB\n\
         ShmemPmdMapped:        0 kB\nFileHugePages:         0 kB\nFilePmdMapped:         0 kB\n\
         CmaTotal:              0 kB\nCmaFree:               0 kB\nUnaccepted:            0 kB\n\
         Balloon:               0 kB\n",
        kib(avail)
    );
    if let Some(gpu) = gpu {
        text += &format!(
            "GPUActive:      {:>8} kB\nGPUReclaim:        65536 kB\n",
            kib(gpu)
        );
    }
    text += "HugePages_Total:       0\nHugePages_Free:        0\nHugePages_Rsvd:        0\n\
             HugePages_Surp:        0\nHugepagesize:       2048 kB\nHugetlb:               0 kB\n\
             DirectMap4k:    15728640 kB\nDirectMap2M:     1048576 kB\nDirectMap1G:     1048576 kB\n";
    text
}

/// A process's status, as long as a browser's is.
fn status_text(pid: i32, comm: &str, threads: usize) -> String {
    format!(
        "Name:\t{comm}\nUmask:\t0022\nState:\tS (sleeping)\nTgid:\t{pid}\nNgid:\t0\nPid:\t{pid}\n\
         PPid:\t1\nTracerPid:\t0\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\n\
         FDSize:\t2048\nGroups:\t1000 \nNStgid:\t{pid}\nNSpid:\t{pid}\nNSpgid:\t{pid}\n\
         NSsid:\t{pid}\nKthread:\t0\nVmPeak:\t33554432 kB\nVmSize:\t25165824 kB\n\
         VmLck:\t       0 kB\nVmPin:\t       0 kB\nVmHWM:\t 2097152 kB\nVmRSS:\t 1048576 kB\n\
         RssAnon:\t  524288 kB\nRssFile:\t  262144 kB\nRssShmem:\t  262144 kB\n\
         VmData:\t 2097152 kB\nVmStk:\t     512 kB\nVmExe:\t     512 kB\nVmLib:\t  524288 kB\n\
         VmPTE:\t    8192 kB\nVmSwap:\t  524288 kB\nHugetlbPages:\t       0 kB\nCoreDumping:\t0\n\
         THP_enabled:\t1\nuntag_mask:\t0xffffffffffffffff\nThreads:\t{threads}\nSigQ:\t0/65536\n\
         SigPnd:\t0000000000000000\nShdPnd:\t0000000000000000\nSigBlk:\t0000000000000000\n\
         SigIgn:\t0000000000001000\nSigCgt:\t0000000000004002\nCapInh:\t0000000000000000\n\
         CapPrm:\t0000000000000000\nCapEff:\t0000000000000000\nCapBnd:\t000001ffffffffff\n\
         CapAmb:\t0000000000000000\nNoNewPrivs:\t0\nSeccomp:\t0\nSeccomp_filters:\t0\n\
         Speculation_Store_Bypass:\tvulnerable\nSpeculationIndirectBranch:\talways enabled\n\
         Cpus_allowed:\tff\nCpus_allowed_list:\t0-7\nMems_allowed:\t1\nMems_allowed_list:\t0\n\
         voluntary_ctxt_switches:\t1048576\nnonvoluntary_ctxt_switches:\t524288\n"
    )
}

/// fdinfo of one xe DRM fd, as the kernel prints it.
fn drm_text(client: u32, total: &str, shared: &str) -> String {
    format!(
        "pos:\t0\nflags:\t02100002\nmnt_id:\t30\nino:\t191\ndrm-driver:\txe\n\
         drm-client-id:\t{client}\ndrm-pdev:\t0000:00:02.0\ndrm-total-system:\t0\n\
         drm-shared-system:\t0\ndrm-total-gtt:\t{total}\ndrm-shared-gtt:\t{shared}\n\
         drm-active-gtt:\t{total}\ndrm-resident-gtt:\t{total}\ndrm-purgeable-gtt:\t0\n\
         drm-total-stolen:\t0\ndrm-cycles-rcs:\t1048576\ndrm-total-cycles-rcs:\t1073741824\n"
    )
}

impl State {
    /// A file, and the directories above it. In a tree of the scene's own
    /// making neither can fail.
    fn put(&mut self, path: &str, data: &[u8]) {
        let _ = self.tree.mkdirs(parent(path).0);
        let _ = self.tree.write(path, data);
    }

    fn meminfo(&mut self, gpu: Option<f64>, avail: f64) {
        self.put("/proc/meminfo", meminfo_text(gpu, avail).as_bytes());
    }

    /// A process as /proc lays one out, holding one DRM client through two
    /// fds, with other fds beside them that a walk must pass by.
    fn process(
        &mut self,
        pid: i32,
        comm: &str,
        (client, total, shared): (u32, &str, &str),
        threads: usize,
        start: u64,
    ) {
        self.exit(pid);
        let proc = format!("/proc/{pid}");
        self.put(&format!("{proc}/comm"), format!("{comm}\n").as_bytes());
        // Field 22, the start time, is the 20th after the name's closing
        // paren.
        self.put(
            &format!("{proc}/stat"),
            format!("{pid} ({comm}) S {}{start} 0 0\n", "0 ".repeat(18)).as_bytes(),
        );
        self.put(
            &format!("{proc}/status"),
            status_text(pid, comm, threads).as_bytes(),
        );
        self.put(&format!("{proc}/wchan"), b"do_sys_poll");
        // It opens for anybody and then refuses the read: every capture of
        // the service says so.
        self.put(&format!("{proc}/stack"), b"[<0>] do_sys_poll+0x4c1/0x5e0\n");
        self.unreadable.insert(format!("{proc}/stack"), EACCES);
        for thread in 0..threads {
            let tid = i64::from(pid) + i64::try_from(thread).unwrap_or(0);
            let task = format!("{proc}/task/{tid}");
            self.put(
                &format!("{task}/stat"),
                format!("{tid} ({comm}) S 0 0\n").as_bytes(),
            );
            self.put(
                &format!("{task}/wchan"),
                if thread % 3 == 0 {
                    "do_epoll_wait"
                } else {
                    "futex_wait_queue"
                }
                .as_bytes(),
            );
        }
        let fds: [(Stat, String); 5] = [
            (
                DEV_NULL,
                "pos:\t0\nflags:\t0100002\nmnt_id:\t29\nino:\t4\n".to_string(),
            ),
            (
                ANON_INODE,
                "pos:\t0\nflags:\t02004000\nmnt_id:\t16\nino:\t2070\ninotify wd:1 ino:1\n"
                    .to_string(),
            ),
            (RENDER_NODE, drm_text(client, total, shared)),
            // The same client again: counted once.
            (RENDER_NODE, drm_text(client, total, shared)),
            // A DRM fd that is nobody's client yet.
            (
                RENDER_NODE,
                "pos:\t0\nflags:\t02100002\nmnt_id:\t30\nino:\t191\n".to_string(),
            ),
        ];
        for (fd, (node, text)) in fds.iter().enumerate() {
            self.put(&format!("{proc}/fdinfo/{fd}"), text.as_bytes());
            self.nodes.insert(format!("{proc}/fd/{fd}"), *node);
        }
    }

    fn exit(&mut self, pid: i32) {
        self.tree.remove(&format!("/proc/{pid}"));
        let below = format!("/proc/{pid}/");
        self.nodes.retain(|path, _| !path.starts_with(&below));
        self.unreadable.retain(|path, _| !path.starts_with(&below));
    }

    /// Everything a cue does but the release of held walks, which run
    /// outside the scene's lock.
    fn cue(&mut self, cue: Cue) {
        match cue {
            Cue::Meminfo(gpu, avail) => self.meminfo(gpu, avail),
            Cue::Stall => self.stalled = true,
            Cue::Release => self.stalled = false,
            Cue::Recycle => self.process(BROWSER, "hellfire", BROWSER_HOLDS, 3, 2),
        }
    }
}

impl Scene {
    /// A quiet machine with no process on it: GPUActive at 1.9 GiB, root, a
    /// session bus, threads to be had, memory that locks.
    fn new() -> Arc<Scene> {
        let mut state = State {
            tree: Tree::new(),
            nodes: BTreeMap::new(),
            denied: BTreeSet::new(),
            unreadable: BTreeMap::new(),
            now: CURTAIN,
            stop_at: CURTAIN,
            cues: Vec::new(),
            on_term: OnTerm::Exits,
            kill_refused: false,
            stalled: false,
            held: Vec::new(),
            threads: true,
            bus: true,
            euid: 0,
            lock: None,
            child: Ok(()),
            out: Vec::new(),
            err: Vec::new(),
            signals: Vec::new(),
            sent: Vec::new(),
        };
        let _ = state.tree.mkdirs("/proc");
        let _ = state.tree.mkdirs("/rehearsal");
        state.meminfo(Some(1.9), 6.0);
        state.put(
            "/proc/pressure/memory",
            b"some avg10=0.25 avg60=2.00 avg300=2.50 total=1073741824\n\
              full avg10=0.12 avg60=1.75 avg300=2.25 total=536870912\n",
        );
        state.put(
            "/proc/pressure/io",
            b"some avg10=1.25 avg60=2.50 avg300=5.75 total=2147483648\n\
              full avg10=1.12 avg60=2.25 avg300=4.75 total=1073741824\n",
        );
        Arc::new(Scene {
            state: Mutex::new(state),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The browser, which is on the allowlist, and the compositor, which
    /// holds more than it and is not: a signal that reaches the browser has
    /// passed the largest holder over. `threads` is the browser's.
    fn desktop(&self, threads: usize) {
        let mut state = self.state();
        state.process(BROWSER, "hellfire", BROWSER_HOLDS, threads, 1);
        state.process(COMPOSITOR, "shoji_wm", (7, "9 GiB", "0"), 2, 1);
    }

    /// `cue`, once the run is `seconds` old.
    fn at(&self, seconds: f64, cue: Cue) {
        let mut state = self.state();
        let when = state.now + seconds;
        let place = state.cues.partition_point(|due| due.0 <= when);
        state.cues.insert(place, (when, cue));
    }

    /// What was said and done in the scene, taken out of it. The walks it
    /// still held go with it, unrun.
    fn record(&self) -> Record {
        let (record, held) = {
            let mut state = self.state();
            let mut captures = Vec::new();
            for (path, node) in &state.tree.nodes {
                if let Node::File(data) = node
                    && path.starts_with("/rehearsal/")
                {
                    captures.push(crate::py::text(data));
                }
            }
            (
                Record {
                    out: std::mem::take(&mut state.out),
                    err: std::mem::take(&mut state.err),
                    captures,
                    signals: std::mem::take(&mut state.signals),
                    sent: std::mem::take(&mut state.sent),
                    #[cfg(test)]
                    pids: state
                        .tree
                        .list("/proc")
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|entry| crate::py::isdigit(entry))
                        .collect(),
                },
                std::mem::take(&mut state.held),
            )
        };
        drop(held);
        record
    }
}

impl World for Scene {
    fn read(&self, path: &str) -> Result<Vec<u8>, OsError> {
        let state = self.state();
        let data = state
            .tree
            .read(path)
            .map_err(|errno| OsError::at(errno, path))?;
        match state.unreadable.get(path) {
            Some(errno) => Err(OsError::new(*errno)),
            None => Ok(data),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<String>, OsError> {
        let state = self.state();
        if state.denied.contains(path) {
            return Err(OsError::at(EACCES, path));
        }
        state
            .tree
            .list(path)
            .map_err(|errno| OsError::at(errno, path))
    }

    fn stat(&self, path: &str) -> Result<Stat, OsError> {
        let state = self.state();
        if let Some(node) = state.nodes.get(path) {
            return Ok(*node);
        }
        if state.bus && path.starts_with("/run/user/") && path.ends_with("/bus") {
            return Ok(SOCKET);
        }
        match state.tree.nodes.get(path) {
            Some(Node::Dir(_)) => Ok(DIRECTORY),
            Some(Node::File(_)) => Ok(REGULAR),
            _ => Err(OsError::at(state.tree.missing(path), path)),
        }
    }

    fn mkdir(&self, path: &str) -> Result<(), OsError> {
        self.state()
            .tree
            .mkdir(path)
            .map_err(|errno| OsError::at(errno, path))
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<(), OsError> {
        self.state()
            .tree
            .write(path, data)
            .map_err(|errno| OsError::at(errno, path))
    }

    fn monotonic(&self) -> f64 {
        self.state().now
    }

    fn local_time(&self) -> LocalTime {
        // The first of January of no year in particular, at the clock's own
        // time of day.
        let seconds = self.state().now.max(0.0) as u64 % 86_400;
        let part = |value: u64| u32::try_from(value).unwrap_or(0);
        LocalTime {
            year: 2026,
            month: 1,
            day: 1,
            hour: part(seconds / 3600),
            minute: part(seconds % 3600 / 60),
            second: part(seconds % 60),
            utc_offset: 0,
        }
    }

    /// No time passes but the scene's own.
    fn sleep(&self, seconds: f64) -> Flow {
        let mut state = self.state();
        state.now += seconds;
        while state.cues.first().is_some_and(|due| due.0 <= state.now) {
            let (_, cue) = state.cues.remove(0);
            state.cue(cue);
            if matches!(cue, Cue::Release) {
                let held = std::mem::take(&mut state.held);
                drop(state);
                for job in held {
                    job();
                }
                state = self.state();
            }
        }
        if state.now > state.stop_at {
            Flow::Stop
        } else {
            Flow::Go
        }
    }

    /// Nothing is signalled: the signal is written down, and the scene's
    /// process does what the play says a target does.
    fn kill(&self, pid: i32, signal: Signal) -> Result<(), OsError> {
        let mut state = self.state();
        state.signals.push((pid, signal));
        let refused = match signal {
            Signal::Term => matches!(state.on_term, OnTerm::Refused),
            Signal::Kill => state.kill_refused,
        };
        if refused {
            return Err(OsError::new(EPERM));
        }
        if signal == Signal::Kill || matches!(state.on_term, OnTerm::Exits) {
            state.exit(pid);
        }
        Ok(())
    }

    /// No thread is started: the job runs here, before this returns, or is
    /// held where a driver would hold a walk.
    fn spawn(&self, name: &'static str, job: Job) -> Result<(), Job> {
        let mut state = self.state();
        if !state.threads {
            return Err(job);
        }
        if name == "walk" && state.stalled {
            state.held.push(job);
            return Ok(());
        }
        drop(state);
        job();
        Ok(())
    }

    /// No child is started: the one asked for is written down.
    fn run_child(&self, child: &Child) -> Result<(), ChildFailed> {
        let mut state = self.state();
        state.sent.push(child.clone());
        state.child.clone()
    }

    fn euid(&self) -> u32 {
        self.state().euid
    }

    /// No memory is locked.
    fn lock_memory(&self) -> Option<String> {
        self.state().lock.clone()
    }

    fn out(&self, line: &str) -> Result<(), OsError> {
        self.state().out.push(line.to_string());
        Ok(())
    }

    fn err(&self, line: &str) -> Result<(), OsError> {
        self.state().err.push(line.to_string());
        Ok(())
    }
}

/// What a play left behind.
struct Record {
    out: Vec<String>,
    err: Vec<String>,
    /// The text of each file the watchdog wrote.
    captures: Vec<String>,
    signals: Vec<(i32, Signal)>,
    sent: Vec<Child>,
    /// The PIDs in the scene's /proc at the end.
    #[cfg(test)]
    pids: Vec<String>,
}

impl Record {
    /// Whether `part` was said: in a line of the log, on stderr, in a
    /// capture, or to notify-send.
    fn says(&self, part: &str) -> bool {
        self.out.iter().any(|line| line.contains(part))
            || self.err.iter().any(|line| line.contains(part))
            || self.captures.iter().any(|text| text.contains(part))
            || self
                .sent
                .iter()
                .any(|child| child.argv.iter().any(|word| word.contains(part)))
    }
}

/// One run of the watchdog against a scene, and what it must come to. What
/// it must say is checked every time it is played, at each start of the
/// service as in the tests: a play that no longer reaches its branch warms
/// nothing, and nothing else would tell.
struct Play {
    name: &'static str,
    /// How the scene is set before the run.
    set: fn(&Scene),
    /// Options, after the ones every play is given (`USUAL`).
    argv: &'static [&'static str],
    /// Seconds of the scene's clock the run lasts.
    seconds: f64,
    /// Each a part of something that must have been said.
    says: &'static [&'static str],
    /// The signals that must have been sent, in order, and no others.
    signals: &'static [(i32, Signal)],
}

/// What every play is run with: its captures in the scene, no wait for a
/// walk, and holds short enough that a stage is a few readings away. With
/// GPUActive above both lines from the start, a pass comes every 0.5 s and:
/// the heartbeat is at 0.5 s, the warn stage at 1.5 s, the critical stage at
/// 2.5 s, and its SIGKILL at 4.5 s.
const USUAL: [&str; 12] = [
    "--capture-dir",
    CAPTURES,
    "--walk-wait",
    "0",
    "--warn-hold",
    "1",
    "--crit-hold",
    "2",
    "--term-grace",
    "2",
    "--walk-every",
    "1",
];

fn runaway(scene: &Scene) {
    scene.desktop(3);
    scene.state().meminfo(Some(8.0), 1.0);
}

static PLAYS: [Play; 13] = [
    Play {
        name: "the target exits on SIGTERM",
        // A browser's worth of threads, so that a capture has the size here
        // that it will have.
        set: |scene| {
            scene.desktop(300);
            scene.state().meminfo(Some(8.0), 1.0);
        },
        argv: &[],
        seconds: 5.0,
        says: &[
            "memory locked",
            "attribution ok: 2 DRM clients visible",
            "armed: warn 4.0 GiB/1.0s, critical 7.0 GiB + avail<=2.0 GiB/2.0s, \
             targets=['hellfire'], dry_run=False",
            "alive: GPUActive=8.00 GiB MemAvailable=1.00 GiB held=7.00 GiB by hellfire",
            "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB target=(2000000001, 7340032, \
             'hellfire') capture=/rehearsal/captures/gpuwatchdog-20260101-135321-warn.txt",
            "GPU memory climbing",
            "Holding: hellfire",
            "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(2000000001) \
             holding 7.00 GiB capture=/rehearsal/captures/gpuwatchdog-20260101-135322-critical.txt",
            "GPU runaway: restarting hellfire",
            "hellfire holds 7.0 GiB. Sending SIGTERM so the session is saved.",
            "hellfire(2000000001) exited on SIGTERM",
            "reason: warn\nwhen: 2026-01-01T13:53:21+0000\ndry-run: False\n",
            "reason: critical\n",
            "target: (2000000001, 7340032, 'hellfire')\n",
            "[wchan]\ndo_sys_poll\n[stack] unavailable: [Errno 13] Permission denied\n\
             [threads] tid state wchan\n  2000000001 S do_epoll_wait\n",
            "  2000000300 S futex_wait_queue\n--- gpu clients (private GTT, KiB) ---\n\
             \x20 2000000002 shoji_wm                9437184\n\
             \x20 2000000001 hellfire                7340032\n",
            // Once it is gone, the plateau warns again with nobody to name.
            "target=None capture=",
            "Holding: unknown",
        ],
        signals: &[(BROWSER, Signal::Term)],
    },
    Play {
        name: "the target ignores SIGTERM and is killed",
        set: |scene| {
            scene.desktop(300);
            let mut state = scene.state();
            state.meminfo(Some(8.0), 1.0);
            state.on_term = OnTerm::Ignores;
        },
        argv: &[],
        seconds: 5.0,
        says: &[
            "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(2000000001)",
            "hellfire(2000000001) ignored SIGTERM for 2.0s; SIGKILL",
        ],
        signals: &[(BROWSER, Signal::Term), (BROWSER, Signal::Kill)],
    },
    Play {
        name: "SIGKILL is refused",
        set: |scene| {
            runaway(scene);
            let mut state = scene.state();
            state.on_term = OnTerm::Ignores;
            state.kill_refused = true;
        },
        argv: &[],
        seconds: 5.0,
        says: &[
            "hellfire(2000000001) ignored SIGTERM for 2.0s; SIGKILL",
            "SIGKILL 2000000001 failed: [Errno 1] Operation not permitted",
        ],
        signals: &[(BROWSER, Signal::Term), (BROWSER, Signal::Kill)],
    },
    Play {
        name: "SIGTERM is refused, and notify-send hangs",
        set: |scene| {
            runaway(scene);
            let mut state = scene.state();
            state.on_term = OnTerm::Refused;
            state.child = Err(ChildFailed::TimedOut);
        },
        argv: &[],
        seconds: 3.0,
        says: &["SIGTERM 2000000001 failed: [Errno 1] Operation not permitted"],
        signals: &[(BROWSER, Signal::Term)],
    },
    Play {
        name: "no target on the allowlist",
        set: runaway,
        argv: &["--target", "absent"],
        seconds: 3.0,
        says: &[
            "targets=['absent']",
            "held=none",
            "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB target=None capture=",
            "Holding: unknown",
            "but no target in ['absent'] holds GPU memory; not signalling. capture=",
            "target: None\n",
        ],
        signals: &[],
    },
    Play {
        name: "a dry run, of a target that cannot be read",
        set: |scene| {
            runaway(scene);
            let mut state = scene.state();
            state.tree.remove("/proc/2000000001/status");
            state.denied.insert("/proc/2000000001/task".to_string());
            state.tree.remove("/proc/pressure/io");
        },
        argv: &["--dry-run"],
        seconds: 3.0,
        says: &[
            "dry_run=True",
            "dry-run: would SIGTERM 2000000001",
            "dry-run: True\n",
            "(pressure-io failed: [Errno 2] No such file or directory: '/proc/pressure/io')",
            "[status] unavailable: [Errno 2] No such file or directory: \
             '/proc/2000000001/status'",
            "  (unavailable: [Errno 13] Permission denied: '/proc/2000000001/task')",
        ],
        signals: &[],
    },
    Play {
        name: "the PID is another process's by the time of the stage",
        // The walks stand still from 1 s on, and the browser's PID changes
        // hands: the stage acts on the attribution of 0.5 s and finds that
        // the start time no longer matches.
        set: |scene| {
            runaway(scene);
            scene.at(1.0, Cue::Stall);
            scene.at(1.0, Cue::Recycle);
        },
        argv: &[],
        seconds: 3.0,
        says: &[
            "(attribution 1s old: the fd walk has been out 0s)",
            "target: (2000000001, 7340032, 'hellfire') (attribution 2s old: the fd walk has \
             been out 1s)\n",
            "target 2000000001 changed identity before signalling; standing down",
        ],
        signals: &[],
    },
    Play {
        name: "no attribution until a walk is back",
        set: |scene| {
            runaway(scene);
            scene.state().stalled = true;
            scene.at(3.2, Cue::Release);
        },
        argv: &[],
        seconds: 4.5,
        says: &[
            "WARNING: the first fd walk is not back after 0.0s; nothing can be attributed \
             until it is",
            "held=none (no attribution: the fd walk has been out 0s)",
            "target=None capture=/rehearsal/captures/gpuwatchdog-20260101-135321-warn.txt \
             (no attribution: the fd walk has been out 2s)",
            "target: None (no attribution: the fd walk has been out 2s)\n",
            "but no attribution newer than 300s (no attribution: the fd walk has been out 2s); \
             signalling once a walk is back",
            "hellfire(2000000001) exited on SIGTERM",
        ],
        signals: &[(BROWSER, Signal::Term)],
    },
    Play {
        name: "an attribution too old to act on",
        set: |scene| {
            runaway(scene);
            scene.at(0.2, Cue::Stall);
        },
        argv: &["--attribution-max-age", "1"],
        seconds: 3.0,
        says: &[
            "held=7.00 GiB by hellfire (attribution 0s old: the fd walk has been out 0s)",
            "but no attribution newer than 1s (attribution 2s old: the fd walk has been out \
             2s); signalling once a walk is back",
        ],
        signals: &[],
    },
    Play {
        name: "captures that cannot be written",
        set: |scene| {
            runaway(scene);
            scene.state().put("/rehearsal/afile", b"");
        },
        argv: &["--capture-dir", "/rehearsal/afile/captures"],
        seconds: 3.5,
        says: &[
            "capture /rehearsal/afile/captures/gpuwatchdog-20260101-135321-warn.txt failed: \
             [Errno 20] Not a directory: '/rehearsal/afile/captures'",
            "capture /rehearsal/afile/captures/gpuwatchdog-20260101-135322-critical.txt failed: \
             [Errno 20] Not a directory: '/rehearsal/afile/captures'",
            "hellfire(2000000001) exited on SIGTERM",
        ],
        signals: &[(BROWSER, Signal::Term)],
    },
    Play {
        name: "no thread, no lock, and targets that cannot match",
        set: |scene| {
            runaway(scene);
            let mut state = scene.state();
            state.threads = false;
            state.lock = Some("Cannot allocate memory".to_string());
        },
        argv: &["--target", "", "--target", "hellfire", "--target", "a\\b"],
        seconds: 3.5,
        says: &[
            "WARNING: ignoring --target ['', 'a\\\\b']: a target must be a name that prints, \
             has no backslash and fits in the 15 bytes the kernel keeps of a name",
            "note: memory not locked (Cannot allocate memory), so a stage may wait on the disk \
             for its own code; the unit sets LimitMEMLOCK=infinity for this",
            "reason: warn\n",
            "reason: critical\n",
            "hellfire(2000000001) exited on SIGTERM",
        ],
        signals: &[(BROWSER, Signal::Term)],
    },
    Play {
        name: "not root, and nothing to see",
        set: |scene| {
            let mut state = scene.state();
            state.meminfo(Some(8.0), 1.0);
            state.euid = 1000;
            state.bus = false;
        },
        argv: &[],
        seconds: 3.0,
        says: &[
            "note: not root -- it can only signal processes this user owns, which is enough \
             for a rehearsal but not for the service",
            "WARNING: no DRM clients visible -- not root, so only this user's processes can be \
             attributed",
            "but no target in ['hellfire'] holds GPU memory; not signalling.",
            "--- gpu clients (private GTT, KiB) ---\n",
        ],
        signals: &[],
    },
    Play {
        name: "a quiet machine, with fdinfo it may not read",
        // No GPUActive at first, as on a kernel without it; then a reading
        // below the warn line, a burst above it, and below again.
        set: |scene| {
            scene.desktop(3);
            let mut state = scene.state();
            state.meminfo(None, 6.0);
            state.denied.insert("/proc/2000000002/fdinfo".to_string());
            drop(state);
            scene.at(0.8, Cue::Meminfo(Some(3.0), 6.0));
            scene.at(1.8, Cue::Meminfo(Some(8.0), 6.0));
            scene.at(2.3, Cue::Meminfo(Some(3.0), 6.0));
        },
        argv: &[],
        seconds: 3.0,
        says: &[
            "WARNING: fdinfo unreadable for 1 processes (e.g. shoji_wm(2000000002)) -- their \
             GPU memory cannot be attributed. CAP_SYS_PTRACE is missing.",
            "alive: GPUActive=3.00 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire",
        ],
        signals: &[],
    },
];

/// Run one play and hand back how it ended and what it left.
fn perform(play: &Play) -> (Outcome, Record) {
    let scene = Scene::new();
    (play.set)(&scene);
    {
        let mut state = scene.state();
        state.stop_at = state.now + play.seconds;
    }
    let argv: Vec<OsString> = USUAL.iter().chain(play.argv).map(OsString::from).collect();
    let world: Arc<dyn World> = scene.clone();
    // Through black_box, as the service's own world goes in: see
    // `watch::run_rehearsed`.
    let outcome = watch::run(black_box(&world), &argv);
    (outcome, scene.record())
}

/// Run one play and see that it reached what it is there for.
fn act(play: &Play) -> Result<(), String> {
    let (outcome, record) = perform(play);
    if outcome != Outcome::Stopped {
        return Err(format!("the play \"{}\" ended as {outcome:?}", play.name));
    }
    if let Some(part) = play.says.iter().find(|part| !record.says(part)) {
        return Err(format!("the play \"{}\" never said {part:?}", play.name));
    }
    if record.signals != play.signals {
        return Err(format!(
            "the play \"{}\" sent {:?}",
            play.name, record.signals
        ));
    }
    Ok(())
}

/// The service's own world, used once in each way that only looks: see the
/// top. `probe` is signal 0 to this very process, which is not the
/// `World`'s to send. Nothing here cares what it is answered.
fn look(real: &dyn World, probe: &dyn Fn()) {
    for path in [
        "/proc/meminfo",
        "/proc/pressure/memory",
        "/proc/pressure/io",
        "/proc/self/comm",
        "/proc/self/stat",
        "/proc/self/status",
        "/proc/self/wchan",
        "/proc/self/stack",
    ] {
        let _ = black_box(real.read(path));
    }
    let _ = black_box(real.list("/proc/self/fdinfo"));
    let _ = black_box(real.list("/proc/self/task"));
    let _ = black_box(real.stat("/proc/self/fd/0"));
    let _ = black_box(real.monotonic());
    let now = real.local_time();
    let _ = black_box((now.stamp(), now.file_stamp(), now.stamp_with_zone()));
    let _ = real.sleep(0.0);
    let _ = black_box(real.euid());
    probe();
}

/// The service's own world, used once in each way that is harmless: all
/// that `look` does, and a write of one byte to /dev/null, which makes
/// nothing and changes nothing (a device is not cut short by being opened)
/// as long as that is the null device. So stat is asked first: the write
/// opens as a capture's does, and would make the name were it missing, or
/// cut a file of that name to nothing. One byte and not none: of no bytes
/// the service's write makes no write(2).
fn machine(real: &dyn World, probe: &dyn Fn()) {
    look(real, probe);
    let null = real.stat("/dev/null");
    if null.is_ok_and(|node| node.mode & 0o170000 == 0o020000 && node.rdev == DEV_NULL.rdev) {
        let _ = real.write("/dev/null", b"\n");
    }
}

/// The three names the watchdog gives a thread.
const THREADS: [&str; 3] = ["walk", "capture", "notify"];

/// How long a thread waits for the others to be alive beside it, and how
/// long the rehearsal waits for them all to end. Real time, and the only
/// waits here: threads cannot be had in none.
const TOGETHER: Duration = Duration::from_millis(250);
const CURTAIN_CALL: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Roll {
    arrived: usize,
    /// How many were started, once that is known.
    expected: Option<usize>,
    ended: usize,
    failed: Option<String>,
}

/// One thread of each name, through the service's own `spawn`, alive at
/// the same time: the C library keeps a finished thread's stack for the
/// next, so three that overlap leave three, and a stage whose walk,
/// capture and notification overlap finds them there. Each uses some of its
/// stack, lists a directory, and plays the first play through, which is a
/// capture's worth of allocation on that thread.
fn on_threads(real: &Arc<dyn World>) -> Result<(), String> {
    let roll = Arc::new((Mutex::new(Roll::default()), Condvar::new()));
    let mut started = 0;
    for name in THREADS {
        let (called, machine) = (Arc::clone(&roll), Arc::clone(real));
        let job: Job = Box::new(move || {
            let (lock, turn) = &*called;
            let played = catch_unwind(AssertUnwindSafe(|| {
                {
                    let mut roll = lock.lock().unwrap_or_else(PoisonError::into_inner);
                    roll.arrived += 1;
                    turn.notify_all();
                    let _together = turn.wait_timeout_while(roll, TOGETHER, |roll| {
                        roll.expected.is_none_or(|expected| roll.arrived < expected)
                    });
                }
                let mut stack = [0_u8; 64 * 1024];
                for page in stack.chunks_mut(4096) {
                    if let Some(byte) = page.first_mut() {
                        *byte = 1;
                    }
                }
                black_box(&mut stack);
                let _ = black_box(machine.list("/proc/self/task"));
                PLAYS.first().map_or(Ok(()), act)
            }))
            .unwrap_or_else(|panic| {
                Err(format!(
                    "a thread of it panicked: {}",
                    watch::panic_text(&*panic)
                ))
            });
            let mut roll = lock.lock().unwrap_or_else(PoisonError::into_inner);
            roll.ended += 1;
            if let Err(what) = played {
                roll.failed.get_or_insert(what);
            }
            turn.notify_all();
        });
        // With no thread to be had there is none to warm.
        if real.spawn(name, job).is_ok() {
            started += 1;
        }
    }
    let (lock, turn) = &*roll;
    let mut roll = lock.lock().unwrap_or_else(PoisonError::into_inner);
    roll.expected = Some(started);
    turn.notify_all();
    let (mut roll, _) = turn
        .wait_timeout_while(roll, CURTAIN_CALL, |roll| roll.ended < started)
        .unwrap_or_else(PoisonError::into_inner);
    if roll.ended < started {
        return Err("a thread of it did not come back".to_string());
    }
    roll.failed.take().map_or(Ok(()), Err)
}

/// One part of the rehearsal, with a panic in it caught and said.
fn caught(part: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    catch_unwind(AssertUnwindSafe(part))
        .unwrap_or_else(|panic| Err(format!("it panicked: {}", watch::panic_text(&*panic))))
}

/// The whole rehearsal: every play, the machine's harmless calls, the three
/// threads. `Err` says what failed first, a panic among it; the watchdog
/// goes on either way.
pub(crate) fn rehearse(real: &Arc<dyn World>, probe: &dyn Fn()) -> Result<(), String> {
    rehearse_with(&PLAYS, real, probe)
}

/// `rehearse`, of these plays. A part that fails, or panics, is the only
/// part lost: a play has a scene of its own and leaves nothing to the next,
/// so the parts after it are run all the same, and are as warm as ever.
fn rehearse_with(plays: &[Play], real: &Arc<dyn World>, probe: &dyn Fn()) -> Result<(), String> {
    let mut first = Ok(());
    for play in plays {
        first = first.and(caught(|| act(play)));
    }
    first = first.and(caught(|| {
        machine(&**real, probe);
        Ok(())
    }));
    first.and(caught(|| on_threads(real)))
}

/// `rehearse`, as the process's own `main` runs it: with nothing printed,
/// a panic included. A panic is caught and becomes the one line the caller
/// writes; for as long as the rehearsal lasts, the panic hook only notes
/// where the panic was, in place of printing lines of its own. (No other
/// thread exists yet to panic meanwhile.)
pub(crate) fn at_start_up(real: &Arc<dyn World>, probe: &dyn Fn()) -> Result<(), String> {
    let noted: Arc<Mutex<Option<String>>> = Arc::default();
    let note = Arc::clone(&noted);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let what = panic.payload_as_str().unwrap_or("with no message");
        let place = panic.location().map_or_else(String::new, |place| {
            format!(" at {}:{}", place.file(), place.line())
        });
        note.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(format!("it panicked: {what}{place}"));
    }));
    let result = rehearse(real, probe);
    std::panic::set_hook(hook);
    let noted = noted.lock().unwrap_or_else(PoisonError::into_inner).take();
    match (result, noted) {
        (Err(_), Some(noted)) => Err(noted),
        (result, _) => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::{Fake, Thread};
    use crate::world::ENOENT;

    #[test]
    fn every_play_reaches_what_it_is_there_for() {
        for play in &PLAYS {
            assert_eq!(act(play), Ok(()));
        }
        // And by name, so that a play dropped from the list is missed: the
        // warn stage, the critical stage whose target exits and the one
        // whose target is killed, nobody to signal, a PID that changed
        // hands, and a heartbeat.
        let said = |name: &str, part: &str| {
            let play = PLAYS
                .iter()
                .find(|play| play.name == name)
                .unwrap_or_else(|| panic!("no play called {name:?}"));
            let (outcome, record) = perform(play);
            assert_eq!(outcome, Outcome::Stopped, "{name}");
            assert!(
                record.says(part),
                "{name}: {:?} {:?}",
                record.out,
                record.err
            );
            record
        };
        let record = said("the target exits on SIGTERM", "exited on SIGTERM");
        assert!(record.says("WARN GPUActive=8.00 GiB"));
        assert!(record.says("alive: GPUActive=8.00 GiB"));
        assert_eq!(record.signals, [(BROWSER, Signal::Term)]);
        assert_eq!(record.err, [""; 0]);
        // Two warn captures and the critical one, each as large as a
        // browser's is: 300 threads, a row each.
        assert_eq!(record.captures.len(), 3);
        assert!(record.captures.iter().any(|text| text.len() > 10_000));
        // Notified at each stage, through a child that is only written down.
        assert_eq!(record.sent.len(), 3);
        assert!(record.sent.iter().all(|child| child.uid == Some(1000)));

        let record = said("the target ignores SIGTERM and is killed", "; SIGKILL");
        assert_eq!(
            record.signals,
            [(BROWSER, Signal::Term), (BROWSER, Signal::Kill)]
        );
        // It is gone from the scene, as a killed process is.
        assert_eq!(record.pids, ["2000000002"]);

        let record = said("no target on the allowlist", "but no target in");
        assert_eq!(record.signals, []);
        let record = said(
            "the PID is another process's by the time of the stage",
            "changed identity before signalling",
        );
        assert_eq!(record.signals, []);
        assert_eq!(record.pids, ["2000000002", "2000000001"]);

        // With no thread to be had the capture is written from the loop and
        // nothing is sent.
        let record = said(
            "no thread, no lock, and targets that cannot match",
            "memory not locked",
        );
        assert_eq!(record.sent.len(), 0);
        assert_eq!(record.captures.len(), 2);
    }

    #[test]
    fn a_play_that_misses_its_branch_says_so() {
        let never = Play {
            name: "never",
            set: runaway,
            argv: &["--dry-run"],
            seconds: 3.0,
            says: &["exited on SIGTERM"],
            signals: &[],
        };
        assert_eq!(
            act(&never),
            Err("the play \"never\" never said \"exited on SIGTERM\"".to_string())
        );
        let unsent = Play {
            says: &["dry-run: would SIGTERM"],
            signals: &[(BROWSER, Signal::Term)],
            ..never
        };
        assert_eq!(act(&unsent), Err("the play \"never\" sent []".to_string()));
        let refused = Play {
            name: "refused",
            set: runaway,
            argv: &["--bogus"],
            seconds: 1.0,
            says: &[],
            signals: &[],
        };
        assert_eq!(
            act(&refused),
            Err("the play \"refused\" ended as Exit(2)".to_string())
        );
    }

    // The rules a rehearsal in a root service keeps: nothing it signals,
    // reads or names is anything a real process could be.
    #[test]
    fn no_pid_of_a_scene_is_one_a_process_can_have() {
        let own = i32::try_from(std::process::id()).expect("a PID");
        for play in &PLAYS {
            let (_, record) = perform(play);
            for (pid, _) in &record.signals {
                assert!(*pid >= 2_000_000_000 && *pid != own, "{}", play.name);
            }
            for pid in &record.pids {
                let pid: i32 = pid.parse().expect("a PID");
                assert!(pid >= 2_000_000_000, "{}", play.name);
            }
        }
    }

    #[test]
    fn a_scene_keeps_what_is_done_to_it_to_itself() {
        let scene = Scene::new();
        scene.desktop(3);
        let w: &dyn World = &*scene;
        // A signal is written down and the process goes from the scene.
        assert_eq!(w.kill(BROWSER, Signal::Term), Ok(()));
        assert_eq!(
            w.read("/proc/2000000001/comm"),
            Err(OsError::at(ENOENT, "/proc/2000000001/comm"))
        );
        // A child is written down, and a sleep takes no time.
        let child = Child {
            argv: vec!["notify-send".to_string()],
            env: Vec::new(),
            uid: None,
            timeout: 5.0,
        };
        assert_eq!(w.run_child(&child), Ok(()));
        let began = std::time::Instant::now();
        assert_eq!(w.sleep(3600.0), Flow::Stop);
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_eq!(w.monotonic(), CURTAIN + 3600.0);
        assert_eq!(w.lock_memory(), None);
        assert_eq!(w.out("a line"), Ok(()));
        assert_eq!(w.err("another"), Ok(()));
        let record = scene.record();
        assert_eq!(record.signals, [(BROWSER, Signal::Term)]);
        assert_eq!(record.sent, [child]);
        assert_eq!(
            (record.out, record.err),
            (vec!["a line".to_string()], vec!["another".to_string()])
        );
    }

    // The machine's own world is asked for nothing that changes it: no
    // signal, no child, no directory, no lock, no line, and no write, for
    // the fake has no null device (with one, see
    // `the_write_is_made_only_to_the_null_device`).
    #[test]
    fn the_machine_is_only_read() {
        let fake = Fake::new();
        for name in THREADS {
            fake.set_thread(name, Thread::Real);
        }
        let world: Arc<dyn World> = fake.clone();
        let probed = std::cell::Cell::new(0);
        assert_eq!(rehearse(&world, &|| probed.set(probed.get() + 1)), Ok(()));
        fake.join_threads();
        assert_eq!(probed.get(), 1);
        let mut calls = fake.calls();
        calls.sort();
        calls.dedup();
        assert_eq!(
            calls,
            [
                "list /proc/self/fdinfo",
                "list /proc/self/task",
                "read /proc/meminfo",
                "read /proc/pressure/io",
                "read /proc/pressure/memory",
                "read /proc/self/comm",
                "read /proc/self/stack",
                "read /proc/self/stat",
                "read /proc/self/status",
                "read /proc/self/wchan",
                "spawn capture",
                "spawn notify",
                "spawn walk",
                "stat /dev/null",
                "stat /proc/self/fd/0",
            ]
        );
        assert_eq!(fake.count("stat /dev/null"), 1);
        assert_eq!(fake.count("spawn walk"), 1);
        // Each thread listed its tasks once, and the main thread once.
        assert_eq!(fake.count("list /proc/self/task"), 4);
        assert_eq!(fake.signals(), []);
        assert_eq!(fake.notified().len(), 0);
        assert_eq!(fake.stdout(), "");
        assert_eq!(fake.stderr(), "");
        // Nothing was made.
        assert!(!fake.exists("/dev/null") && !fake.exists("/rehearsal"));
        assert_eq!(fake.elapsed(), 0.0);
    }

    /// A world that must not be touched.
    struct Untouchable;

    impl World for Untouchable {
        fn read(&self, path: &str) -> Result<Vec<u8>, OsError> {
            panic!("the machine was read: {path}")
        }
        fn list(&self, path: &str) -> Result<Vec<String>, OsError> {
            panic!("the machine was listed: {path}")
        }
        fn stat(&self, path: &str) -> Result<Stat, OsError> {
            panic!("the machine was asked of {path}")
        }
        fn mkdir(&self, path: &str) -> Result<(), OsError> {
            panic!("a directory was made: {path}")
        }
        fn write(&self, path: &str, _data: &[u8]) -> Result<(), OsError> {
            panic!("a file was written: {path}")
        }
        fn monotonic(&self) -> f64 {
            panic!("the clock was read")
        }
        fn local_time(&self) -> LocalTime {
            panic!("the time was read")
        }
        fn sleep(&self, _seconds: f64) -> Flow {
            panic!("the machine slept")
        }
        fn kill(&self, pid: i32, signal: Signal) -> Result<(), OsError> {
            panic!("a signal was sent: {signal:?} to {pid}")
        }
        fn spawn(&self, name: &'static str, _job: Job) -> Result<(), Job> {
            panic!("a thread was started: {name}")
        }
        fn run_child(&self, child: &Child) -> Result<(), ChildFailed> {
            panic!("a child was started: {:?}", child.argv)
        }
        fn euid(&self) -> u32 {
            panic!("the uid was read")
        }
        fn lock_memory(&self) -> Option<String> {
            panic!("memory was locked")
        }
        fn out(&self, line: &str) -> Result<(), OsError> {
            panic!("a line was printed: {line}")
        }
        fn err(&self, line: &str) -> Result<(), OsError> {
            panic!("a line was printed on stderr: {line}")
        }
    }

    // The plays run with no machine at all: every one of them is over
    // before the machine is first asked for anything, and what it is then
    // asked for first is a read. And a panic in the rehearsal is caught and
    // said, not passed on.
    #[test]
    fn the_plays_touch_no_machine_and_a_panic_is_caught() {
        let world: Arc<dyn World> = Arc::new(Untouchable);
        let probed = std::cell::Cell::new(false);
        assert_eq!(
            rehearse(&world, &|| probed.set(true)),
            Err("it panicked: the machine was read: /proc/meminfo".to_string())
        );
        assert!(!probed.get());
    }

    // Against the machine itself, as far as a test may go: what only looks
    // (reads of this process's own /proc, the clocks, a sleep of no time,
    // signal 0 to this very process) and the three threads, through the
    // service's own `spawn`. No write: `machine`'s one is to /dev/null, and
    // a test writes nowhere but under a directory of its own.
    #[test]
    fn the_machine_itself_can_be_looked_at_and_gives_three_threads() {
        let service = Arc::new(crate::service::Service::leaving_sigint_alone());
        let world: Arc<dyn World> = service.clone();
        let probed = std::cell::Cell::new(0);
        look(&*world, &|| {
            let _ = service.probe_kill();
            probed.set(probed.get() + 1);
        });
        assert_eq!(probed.get(), 1);
        assert_eq!(on_threads(&world), Ok(()));
    }

    // A play that no longer says what it is checked for, and one that
    // panics, are said (the first of them) and cost the rest nothing: the
    // plays after them are run, the machine is looked at, and the three
    // threads are started.
    #[test]
    fn a_play_that_fails_does_not_stop_the_rest() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LATER: AtomicUsize = AtomicUsize::new(0);
        let stale = || Play {
            name: "stale",
            set: runaway,
            argv: &[],
            seconds: 3.0,
            says: &["a line that was reworded"],
            signals: &[(BROWSER, Signal::Term)],
        };
        let panics = || Play {
            name: "panics",
            set: |_| panic!("a play panicked"),
            ..stale()
        };
        let later = Play {
            name: "later",
            set: |scene| {
                LATER.fetch_add(1, Ordering::Relaxed);
                runaway(scene);
            },
            argv: &["--dry-run"],
            seconds: 3.0,
            says: &["dry-run: would SIGTERM"],
            signals: &[],
        };
        let fake = Fake::new();
        for name in THREADS {
            fake.set_thread(name, Thread::Real);
        }
        let world: Arc<dyn World> = fake.clone();
        let probed = std::cell::Cell::new(0);
        let ended = rehearse_with(&[stale(), panics(), later], &world, &|| {
            probed.set(probed.get() + 1);
        });
        fake.join_threads();
        assert_eq!(
            ended,
            Err("the play \"stale\" never said \"a line that was reworded\"".to_string())
        );
        assert_eq!(LATER.load(Ordering::Relaxed), 1, "the play after it");
        assert_eq!(probed.get(), 1, "the machine's calls");
        assert_eq!(fake.count("read /proc/meminfo"), 1);
        for name in THREADS {
            assert_eq!(fake.count(&format!("spawn {name}")), 1);
        }
        assert_eq!(fake.count("list /proc/self/task"), 4);
        assert_eq!(fake.signals(), []);
        assert_eq!(
            (fake.stdout(), fake.stderr()),
            (String::new(), String::new())
        );

        // A panic that comes first is the one that is said.
        let fake = Fake::new();
        for name in THREADS {
            fake.set_thread(name, Thread::Refuse);
        }
        let world: Arc<dyn World> = fake.clone();
        assert_eq!(
            rehearse_with(&[panics(), stale()], &world, &|| {}),
            Err("it panicked: a play panicked".to_string())
        );
        assert_eq!(fake.count("read /proc/meminfo"), 1);
    }

    // The one write goes to the null device and nowhere else: a /dev/null
    // that is anything but that device is left as it is, one that is
    // missing is not made, and the device is written one byte, so that the
    // service's write is run as far as write(2).
    #[test]
    fn the_write_is_made_only_to_the_null_device() {
        // A regular file of that name, as after a `mv` onto it.
        let fake = Fake::new();
        fake.put("/dev/null", b"kept");
        machine(&*fake, &|| {});
        assert_eq!(fake.count("write /dev/null"), 0);
        assert_eq!(fake.bytes("/dev/null"), b"kept");
        // No such name, in a /dev that would take one.
        let fake = Fake::new();
        fake.mkdirs("/dev");
        machine(&*fake, &|| {});
        assert_eq!(fake.count("write /dev/null"), 0);
        assert!(!fake.exists("/dev/null"));
        // A device, and not that one.
        let fake = Fake::new();
        fake.put("/dev/null", b"");
        fake.node("/dev/null", RENDER_NODE);
        machine(&*fake, &|| {});
        assert_eq!(fake.count("write /dev/null"), 0);
        // The device itself.
        let fake = Fake::new();
        fake.put("/dev/null", b"");
        fake.node("/dev/null", DEV_NULL);
        machine(&*fake, &|| {});
        assert_eq!(fake.count("stat /dev/null"), 1);
        assert_eq!(fake.count("write /dev/null"), 1);
        assert_eq!(fake.bytes("/dev/null"), b"\n");
    }

    #[test]
    fn threads_that_cannot_be_had_are_not_waited_for() {
        let fake = Fake::new();
        for name in THREADS {
            fake.set_thread(name, Thread::Refuse);
        }
        let world: Arc<dyn World> = fake.clone();
        let began = std::time::Instant::now();
        assert_eq!(on_threads(&world), Ok(()));
        assert!(began.elapsed() < Duration::from_secs(5));
        assert_eq!(fake.count("list /proc/self/task"), 0);
    }
}
