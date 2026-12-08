//! The watchdog's world: every way it reaches the machine it runs on.
//!
//! The watchdog takes this as `&dyn World` (or `Arc<dyn World>` where a
//! thread must keep it), never as a generic parameter, so the tests, the
//! service and the start-up rehearsal run the same machine code. For the
//! same reason a function that is entered both from the loop and from the
//! rehearsal is `#[inline(never)]`, and each of its callers hands the world
//! over through `std::hint::black_box`: the optimiser may otherwise make a
//! copy of the function for the one world it can see at a call, and the
//! rehearsal would then warm a copy the loop never runs.
//!
//! The service's world is `service::Service`; the tests' is the fake of
//! `tests/support.rs`; the rehearsal's is the `Scene` of `rehearsal`.

use std::fmt;

use crate::py;

// The errno values the watchdog names: what it makes itself, and what a test
// plants. Linux's numbers, which the tests of `service` hold against libc's.
pub(crate) const EPERM: i32 = 1;
pub(crate) const ENOENT: i32 = 2;
pub(crate) const ESRCH: i32 = 3;
pub(crate) const EINTR: i32 = 4;
pub(crate) const EIO: i32 = 5;
#[cfg(test)]
pub(crate) const ENOMEM: i32 = 12;
pub(crate) const EACCES: i32 = 13;
pub(crate) const EEXIST: i32 = 17;
pub(crate) const ENOTDIR: i32 = 20;
pub(crate) const EISDIR: i32 = 21;
pub(crate) const EINVAL: i32 = 22;
#[cfg(test)]
pub(crate) const ENOSPC: i32 = 28;

/// An OSError as Python carries one: the errno, and the path when the call
/// that failed was given one. Its `Display` is Python's `str(error)`:
/// `[Errno 2] No such file or directory: '/proc/pressure/memory'`, and
/// `[Errno 1] Operation not permitted` when there is no path (a kill, a
/// read or a write of a file that did open). The watchdog prints it in a
/// capture, on stderr and in the log, so the text is part of what it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OsError {
    pub(crate) errno: i32,
    pub(crate) path: Option<String>,
}

impl OsError {
    /// A failure of a call that names no path.
    pub(crate) fn new(errno: i32) -> Self {
        Self { errno, path: None }
    }

    /// A failure of a call that was given `path`: opening a file, listing a
    /// directory, stat, mkdir.
    pub(crate) fn at(errno: i32, path: &str) -> Self {
        Self {
            errno,
            path: Some(path.to_string()),
        }
    }

    /// Python's PermissionError, which is two errnos: EACCES and EPERM.
    pub(crate) fn is_permission(&self) -> bool {
        self.errno == EACCES || self.errno == EPERM
    }
}

impl fmt::Display for OsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[Errno {}] {}", self.errno, py::strerror(self.errno))?;
        if let Some(path) = &self.path {
            write!(f, ": {}", py::repr(path))?;
        }
        Ok(())
    }
}

/// What stat(2) says of a path, as far as the watchdog looks: `st_mode` and
/// `st_rdev`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stat {
    pub(crate) mode: u32,
    pub(crate) rdev: u64,
}

/// The two signals the watchdog sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Signal {
    Term,
    Kill,
}

/// What a sleep answers. `Stop` is the watchdog being asked to end: Ctrl-C
/// in the service's own world (where the script raised KeyboardInterrupt and
/// left with status 130), the end of a run in a test. The loop returns on
/// it, and a critical stage that is inside its grace loop writes its capture
/// first, as the script's `finally` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub(crate) enum Flow {
    Go,
    Stop,
}

/// Local time, broken down: what `time.strftime` formatted from.
/// `utc_offset` is in seconds east of UTC, for `%z`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LocalTime {
    pub(crate) year: i32,
    pub(crate) month: u32,
    pub(crate) day: u32,
    pub(crate) hour: u32,
    pub(crate) minute: u32,
    pub(crate) second: u32,
    pub(crate) utc_offset: i32,
}

// The script's three `time.strftime` formats. Each of its uses read the clock
// anew (the file name, the `when:` line and the log line of one stage can
// straddle a second), so each of these is given a reading of its own.
impl LocalTime {
    /// `%Y-%m-%dT%H:%M:%S`, the head of every log line:
    /// `2026-11-30T04:05:06`. Local time, and no zone.
    pub(crate) fn stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `%Y%m%d-%H%M%S`, in a capture's file name: `20261130-040506`.
    pub(crate) fn file_stamp(&self) -> String {
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `%Y-%m-%dT%H:%M:%S%z`, a capture's `when:` line:
    /// `2026-11-30T04:05:06+0000`, in summer `2026-07-01T06:07:08+0100`.
    /// `%z` is a sign, two digits of hours and two of minutes; the seconds of
    /// an offset are dropped, as the C library drops them.
    pub(crate) fn stamp_with_zone(&self) -> String {
        let sign = if self.utc_offset < 0 { '-' } else { '+' };
        let offset = self.utc_offset.unsigned_abs();
        format!(
            "{}{sign}{:02}{:02}",
            self.stamp(),
            offset / 3600,
            offset % 3600 / 60
        )
    }
}

/// A child process to run to its end: notify-send, as `subprocess.run` was
/// given it. `uid` is the user to run it as (`user=`), `timeout` the seconds
/// after which it is killed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Child {
    pub(crate) argv: Vec<String>,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) uid: Option<u32>,
    pub(crate) timeout: f64,
}

/// Why a child did not run to its end. The watchdog drops it either way: a
/// notification is best effort.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ChildFailed {
    Os(OsError),
    TimedOut,
}

/// What a thread runs.
pub(crate) type Job = Box<dyn FnOnce() + Send + 'static>;

pub(crate) trait World: Send + Sync {
    // ---- reading the machine -------------------------------------------

    /// The whole of a file, as bytes: opened, read to its end and closed.
    /// Every read of /proc is one call, and nothing is kept open between
    /// two. An open that fails names the path in its error; a read that
    /// fails after a good open does not (`/proc/<pid>/stack` opens and then
    /// answers EACCES, which is the `[stack] unavailable:` line of every
    /// capture with a target).
    fn read(&self, path: &str) -> Result<Vec<u8>, OsError>;

    /// The names in a directory, in the order the directory gives them and
    /// without `.` and `..` (`os.listdir`): `/proc`, `/proc/<pid>/fdinfo`,
    /// `/proc/<pid>/task`. The whole listing, or an error that names the path:
    /// never a part of one. A process that goes while its fd table is being
    /// listed is then skipped whole, as the script skipped it, instead of
    /// being counted for the fds that were listed before it went.
    fn list(&self, path: &str) -> Result<Vec<String>, OsError>;

    /// stat(2), following links: `/proc/<pid>/fd/<n>`, the session bus, and
    /// the two questions `os.makedirs` asks of a directory. An error names
    /// the path.
    fn stat(&self, path: &str) -> Result<Stat, OsError>;

    // ---- the capture directory ------------------------------------------

    /// mkdir(2), one level, mode 0o777 less the umask. An error names the
    /// path.
    fn mkdir(&self, path: &str) -> Result<(), OsError>;

    /// Create or truncate `path` and write all of `data`: open(path, "w"),
    /// write, close. Nothing is synced and nothing renamed: a write that
    /// fails part-way leaves the file short. An open that fails names the
    /// path; a write or a close that fails does not.
    fn write(&self, path: &str, data: &[u8]) -> Result<(), OsError>;

    // ---- time -------------------------------------------------------------

    /// CLOCK_MONOTONIC, in seconds: it counts from boot and stands still
    /// while the machine is suspended.
    fn monotonic(&self) -> f64;

    /// The wall clock, as local time.
    fn local_time(&self) -> LocalTime;

    /// Sleep `seconds`, all of them, whatever interrupts. See `Flow`.
    fn sleep(&self, seconds: f64) -> Flow;

    // ---- acting on the machine --------------------------------------------

    /// kill(2). An error names no path.
    fn kill(&self, pid: i32, signal: Signal) -> Result<(), OsError>;

    /// Run `job` on a new, detached thread called `name` ("walk", "capture"
    /// or "notify"). Nothing comes back to wait on: no thread of the
    /// watchdog's is ever joined. `Err` hands the job back when no thread
    /// could be had, for the caller to run or to drop.
    ///
    /// The job may run to its end on the caller's own thread before this
    /// returns (a test does that), so the caller holds no lock across it.
    fn spawn(&self, name: &'static str, job: Job) -> Result<(), Job>;

    /// Run a child to its end or to its timeout, with its output dropped.
    /// It returns when the child has ended, so it is called on a thread of
    /// its own.
    fn run_child(&self, child: &Child) -> Result<(), ChildFailed>;

    /// geteuid(2).
    fn euid(&self) -> u32;

    /// Keep the watchdog's memory in RAM. `None` when it is locked, else why
    /// it is not, in the C library's words (`Cannot allocate memory`). One
    /// attempt, made before the first thread exists.
    fn lock_memory(&self) -> Option<String>;

    // ---- saying so --------------------------------------------------------

    /// One line to stdout, without its newline: written whole, at once. A
    /// write that fails is the caller's to act on (the script's `print`
    /// raised, and that ended it).
    fn out(&self, line: &str) -> Result<(), OsError>;

    /// One line to stderr, without its newline.
    fn err(&self, line: &str) -> Result<(), OsError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    // str(OSError), asked of Python 3.14.10 on 30/11/2026.
    #[test]
    fn an_error_prints_as_python_printed_it() {
        assert_eq!(OsError::new(13).to_string(), "[Errno 13] Permission denied");
        assert_eq!(OsError::new(3).to_string(), "[Errno 3] No such process");
        assert_eq!(
            OsError::new(1).to_string(),
            "[Errno 1] Operation not permitted"
        );
        assert_eq!(
            OsError::new(12).to_string(),
            "[Errno 12] Cannot allocate memory"
        );
        assert_eq!(
            OsError::new(28).to_string(),
            "[Errno 28] No space left on device"
        );
        assert_eq!(
            OsError::at(2, "/proc/4999999/comm").to_string(),
            "[Errno 2] No such file or directory: '/proc/4999999/comm'"
        );
        assert_eq!(
            OsError::at(13, "/proc/1/fdinfo").to_string(),
            "[Errno 13] Permission denied: '/proc/1/fdinfo'"
        );
        assert_eq!(
            OsError::at(20, "/x/afile/captures").to_string(),
            "[Errno 20] Not a directory: '/x/afile/captures'"
        );
        // The path is printed as repr() prints it: an apostrophe takes
        // double quotes, and a backslash is doubled.
        assert_eq!(
            OsError::at(2, "/x/it's missing").to_string(),
            "[Errno 2] No such file or directory: \"/x/it's missing\""
        );
        assert_eq!(
            OsError::at(20, "/x/a\\b").to_string(),
            "[Errno 20] Not a directory: '/x/a\\\\b'"
        );
        assert_eq!(
            OsError::at(2, "").to_string(),
            "[Errno 2] No such file or directory: ''"
        );
    }

    #[test]
    fn a_permission_error_is_two_errnos() {
        assert!(OsError::new(EACCES).is_permission());
        assert!(OsError::at(EPERM, "/proc/1/fdinfo").is_permission());
        assert!(!OsError::new(ENOENT).is_permission());
        assert!(!OsError::new(ESRCH).is_permission());
    }

    fn time(utc_offset: i32) -> LocalTime {
        LocalTime {
            year: 2026,
            month: 11,
            day: 30,
            hour: 4,
            minute: 5,
            second: 6,
            utc_offset,
        }
    }

    // time.strftime() with the script's three formats.
    #[test]
    fn the_three_stamps() {
        let t = time(0);
        assert_eq!(t.stamp(), "2026-11-30T04:05:06");
        assert_eq!(t.file_stamp(), "20261130-040506");
        assert_eq!(t.stamp_with_zone(), "2026-11-30T04:05:06+0000");
        let summer = LocalTime {
            year: 2026,
            month: 7,
            day: 1,
            hour: 6,
            minute: 7,
            second: 8,
            utc_offset: 3600,
        };
        assert_eq!(summer.stamp_with_zone(), "2026-07-01T06:07:08+0100");
        assert_eq!(summer.file_stamp(), "20260701-060708");
        let early = LocalTime {
            year: 1970,
            month: 1,
            day: 2,
            hour: 3,
            minute: 46,
            second: 40,
            utc_offset: 0,
        };
        assert_eq!(early.stamp(), "1970-01-02T03:46:40");
    }

    // %z: asked of Python with TZ='<+0530>-5:30:15' (+0530: the seconds of
    // an offset are dropped) and with a zone west of Greenwich.
    #[test]
    fn the_zone_is_a_sign_hours_and_minutes() {
        assert!(time(19815).stamp_with_zone().ends_with("+0530"));
        assert!(time(-12600).stamp_with_zone().ends_with("-0330"));
        assert!(time(-12615).stamp_with_zone().ends_with("-0330"));
        assert!(time(-18000).stamp_with_zone().ends_with("-0500"));
        assert!(time(50400).stamp_with_zone().ends_with("+1400"));
        assert!(time(-1).stamp_with_zone().ends_with("-0000"));
    }
}
