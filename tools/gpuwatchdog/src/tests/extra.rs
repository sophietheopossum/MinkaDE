//! What the script's 85 tests do not pin and a faithful port must still keep.
//!
//! Two parts. The first is the script's own behaviour where its suite left
//! it open. That suite put Mocks in place of `log()` and `notify()`, ran as
//! root, built its /proc in a directory whose listings have no order to rely
//! on, could read every file it wanted and called `main()`, never the
//! process: a port could pass all 85 and still differ in each of those
//! places. The second part is what only the port has: how a run ends when
//! it fails, a walk whose thread dies, and the rehearsal's place in a start.
//!
//! The values of the first part are the script's, worked out from its
//! source. Where one is Python's own rendering (a float, a tuple, an
//! errno's text, the padding of a row) it was asked of Python 3.14.10 on
//! 30/11/2026. The line a failure leaves is the port's own wording, where
//! the script left a traceback.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::support::*;
use crate::args;
use crate::watch::{self, Fatal, Outcome, Target};
use crate::world::{
    Child, ChildFailed, EACCES, EIO, ENOSPC, Flow, Job, LocalTime, OsError, Signal, Stat, World,
};

const LOCKED: &str = "memory locked";
const TWO_CLIENTS: &str = "attribution ok: 2 DRM clients visible";
const ARMED: &str = "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                     targets=['hellfire'], dry_run=False";
const NOT_ROOT: &str = "note: not root -- it can only signal processes this user owns, \
                        which is enough for a rehearsal but not for the service";
/// The heartbeat and the critical stage of a runaway the browser holds, the
/// stage at the first moment it can come: 15.5 s.
const ALIVE: &str = "alive: GPUActive=8.00 GiB MemAvailable=1.00 GiB held=7.00 GiB by hellfire";
const CRITICAL: &str = "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) \
                        holding 7.00 GiB capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt";
/// The meminfo of a machine nobody has touched, and the two lines a capture
/// has for the pressure files the fake has none of.
const MEMINFO: &str = "MemTotal:       16053412 kB\nMemAvailable:   6291456 kB\n\
                       SwapFree:       12789040 kB\nGPUActive:      1992294 kB\n\
                       GPUReclaim:     0 kB\n";
const NO_PRESSURE: &str = "--- pressure-memory ---\n\
     (pressure-memory failed: [Errno 2] No such file or directory: '/proc/pressure/memory')\n\
     --- pressure-io ---\n\
     (pressure-io failed: [Errno 2] No such file or directory: '/proc/pressure/io')\n";

fn words(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// A journal to hold `rig.journal()` against: when each line was said, in
/// seconds of the run, and the line less its time stamp.
fn said(lines: &[(f64, &str)]) -> Vec<(f64, String)> {
    lines
        .iter()
        .map(|&(at, line)| (at, line.to_string()))
        .collect()
}

/// The allowlist, as the watchdog holds it.
fn allow(names: &[&str]) -> BTreeSet<String> {
    names.iter().copied().map(String::from).collect()
}

/// The browser of `Rig::escalation()`, as the walk there picks it.
fn the_browser() -> Target {
    Target {
        pid: BROWSER,
        kib: 7_340_036,
        comm: "hellfire".to_string(),
    }
}

/// The snapshot of a critical stage on the browser, out of a walk made now.
fn snapshot_of_the_browser(rig: &Rig) -> String {
    let w = &*rig.world;
    let clients = watch::gpu_clients(w).expect("a walk");
    watch::snapshot(
        w,
        CAPTURES,
        "critical",
        "GPUActive=8.00 GiB MemAvailable=1.00 GiB",
        Some(&the_browser()),
        false,
        &clients,
        "",
    )
    .expect("a snapshot")
    .1
}

/// What a capture has between two of its headings.
#[track_caller]
fn between<'a>(capture: &'a str, from: &str, to: &str) -> &'a str {
    capture
        .split_once(from)
        .and_then(|(_, rest)| rest.split_once(to))
        .unwrap_or_else(|| panic!("no {from:?} before {to:?} in {capture}"))
        .0
}

// ---- THE SCRIPT'S, where its own tests left it open -----------------------------

// Every line of the log begins with the wall clock in local time, with no
// zone, and one space. A capture's name is the same clock, and its `when:`
// line has the zone as well. The script's suite never saw a stamp: it put a
// recorder in place of `log()` and read no `when:` line.
#[test]
fn every_stamp_is_local_time() {
    for (offset, stamp, file, zone) in [
        (0, "1970-01-02T03:46:40", "19700102-034640", "+0000"),
        (3600, "1970-01-02T04:46:40", "19700102-044640", "+0100"),
        (-12600, "1970-01-02T00:16:40", "19700102-001640", "-0330"),
    ] {
        let rig = Rig::escalation();
        rig.set_utc_offset(offset);
        rig.meminfo(Some(5.0), 6.0);
        rig.watch(&["--warn-hold", "0", "--heartbeat", "0"], 1.0);
        assert_eq!(
            rig.stdout(),
            format!(
                "{stamp} memory locked\n\
                 {stamp} attribution ok: 2 DRM clients visible\n\
                 {stamp} armed: warn 4.0 GiB/0.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                 targets=['hellfire'], dry_run=False\n\
                 {stamp} WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB \
                 target=(5000001, 7340036, 'hellfire') \
                 capture=/t/captures/gpuwatchdog-{file}-warn.txt\n"
            ),
            "{zone}"
        );
        assert_eq!(
            rig.capture_names(),
            [format!("gpuwatchdog-{file}-warn.txt")]
        );
        let capture = rig.capture();
        assert!(
            capture.starts_with(&format!(
                "reason: warn\nwhen: {stamp}{zone}\ndry-run: False\n"
            )),
            "{capture}"
        );
    }

    // The clock is read for each line: a second on, the stamp is a second on.
    let rig = Rig::escalation();
    rig.watch(&["--heartbeat", "1"], 2.0);
    let alive = "alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire";
    assert_eq!(
        rig.stdout(),
        format!(
            "1970-01-02T03:46:40 {LOCKED}\n\
             1970-01-02T03:46:40 {TWO_CLIENTS}\n\
             1970-01-02T03:46:40 armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + \
             avail<=2.0 GiB/15.0s, targets=['hellfire'], dry_run=False\n\
             1970-01-02T03:46:40 {alive}\n\
             1970-01-02T03:46:41 {alive}\n"
        )
    );
}

// The script's suite ran as root throughout (`os.geteuid` was patched to 0).
// Not root, the watchdog says so unless it is only rehearsing, does not
// look for a missing capability (the look is root's: for anybody else a
// refusal is another user's process and nothing is wrong), words an empty
// walk as a warning, and runs notify-send as whoever it is.
#[test]
fn a_watchdog_that_is_not_root_says_so_and_skips_the_probe() {
    // With nothing to see: a process whose fdinfo is refused is there, and
    // as root it would have been the CAP_SYS_PTRACE warning.
    let rig = Rig::new();
    rig.set_euid(1000);
    rig.process(OTHER, "systemd-resolve", &[], 1);
    rig.deny(&format!("/proc/{OTHER}/fdinfo"));
    rig.watch(&[], 1.0);
    assert_eq!(
        rig.journal(),
        said(&[
            (0.0, LOCKED),
            (0.0, NOT_ROOT),
            (
                0.0,
                "WARNING: no DRM clients visible -- not root, so only this user's \
                 processes can be attributed"
            ),
            (0.0, ARMED),
            (
                0.5,
                "alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=none"
            ),
        ])
    );
    // /proc was listed by the two walks (the start's and the heartbeat's)
    // and by nothing else, and so was the directory that is refused.
    assert_eq!(rig.count("list /proc"), 2);
    assert_eq!(rig.count(&format!("list /proc/{OTHER}/fdinfo")), 2);

    // A rehearsal is not told it is not root, and what it can see is said
    // as root's is.
    let rig = Rig::escalation();
    rig.set_euid(1000);
    rig.watch(&["--dry-run"], 1.0);
    assert_eq!(
        rig.journal(),
        said(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (
                0.0,
                "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                 targets=['hellfire'], dry_run=True"
            ),
            (
                0.5,
                "alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire"
            ),
        ])
    );

    // Armed, it says so first, and its notification names no user.
    let rig = Rig::escalation();
    rig.set_euid(1000);
    rig.meminfo(Some(5.0), 6.0);
    rig.watch(&["--warn-hold", "0", "--heartbeat", "0"], 1.0);
    assert_eq!(
        rig.journal(),
        said(&[
            (0.0, LOCKED),
            (0.0, NOT_ROOT),
            (0.0, TWO_CLIENTS),
            (
                0.0,
                "armed: warn 4.0 GiB/0.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                 targets=['hellfire'], dry_run=False"
            ),
            (
                0.5,
                "WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB \
                 target=(5000001, 7340036, 'hellfire') \
                 capture=/t/captures/gpuwatchdog-19700102-034640-warn.txt"
            ),
        ])
    );
    let notified = rig.notified();
    assert_eq!(notified.len(), 1);
    let (at, child) = &notified[0];
    assert_eq!(*at, 0.5);
    assert_eq!(child.uid, None);
    assert_eq!(
        child.argv,
        [
            "notify-send",
            "-u",
            "critical",
            "-a",
            "gpuwatchdog",
            "GPU memory climbing",
            "GPUActive=5.00 GiB MemAvailable=6.00 GiB\nHolding: hellfire"
        ]
    );
    assert_eq!(
        child.env,
        [
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/home/1000")
        ]
        .map(|(name, value)| (name.to_string(), value.to_string()))
    );
    assert_eq!(rig.count("list /proc"), 2);
}

// With no thread to be had a walk runs in the loop, to its end, and nothing
// is said of it; a notification is not sent at all, and nothing is said of
// that either: the signal matters more. The script's suite ran every walk
// in the loop and had a Mock for `notify()`.
#[test]
fn with_no_thread_a_walk_runs_in_the_loop_and_a_notification_is_dropped() {
    let whole = said(&[
        (0.0, LOCKED),
        (0.0, TWO_CLIENTS),
        (0.0, ARMED),
        (0.5, ALIVE),
        (15.5, CRITICAL),
        (16.0, "hellfire(5000001) exited on SIGTERM"),
    ]);

    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.set_thread("walk", Thread::Refuse);
    rig.on_term(quits);
    rig.watch(&[], 20.0);
    assert_eq!(rig.journal(), whole);
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(rig.sent_at(), [15.5]);
    // A thread was asked for at each walk: the start's, the heartbeat's,
    // the one of 10.5 s that keeps the attribution recent, the stage's.
    // And each walked all the same: four listings of /proc, and the look
    // for a missing capability.
    assert_eq!(rig.count("spawn walk"), 4);
    assert_eq!(rig.count("list /proc"), 4 + 1);
    assert_eq!(rig.stderr(), "");

    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.set_thread("notify", Thread::Refuse);
    rig.on_term(quits);
    rig.watch(&[], 20.0);
    assert_eq!(rig.journal(), whole);
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(rig.sent_at(), [15.5]);
    // The bus was looked for and a thread asked for, once, and no child
    // was run.
    assert_eq!(rig.count("stat /run/user/1000/bus"), 1);
    assert_eq!(rig.count("spawn notify"), 1);
    assert_eq!(rig.notified(), []);
    assert_eq!(rig.stderr(), "");
}

// The order of a walk is behaviour, as a dict's was: a client open in two
// processes is charged to the one /proc lists first (which is why PID 1
// shows the compositor's memory in every real capture), and of two
// allowlisted processes that hold the same, the first is the target. The
// script's suite built its /proc in a temp dir, whose listings come in no
// order to rely on, and so kept away from both.
#[test]
fn the_order_of_a_walk_decides_who_is_charged_and_who_is_chosen() {
    let held = drm(7, "9437188 KiB", "0");
    for (first, second) in [(OTHER, COMPOSITOR), (COMPOSITOR, OTHER)] {
        let rig = Rig::new();
        rig.process(first, "systemd", &[&held], 1);
        rig.process(second, "shoji_wm", &[&held], 1);
        // The second has no entry at all: it holds nothing of its own.
        assert_eq!(
            watch::gpu_clients(&*rig.world),
            Ok(vec![(first, 9_437_188)])
        );
    }

    // A client is its device and its id, each as the text it was printed
    // as: 103 and 0103 are two clients, and so is 103 on another device.
    let rig = Rig::new();
    let (a, b, c) = (
        drm(103, "1 MiB", "0"),
        drm(103, "1 MiB", "0").replace("drm-client-id:\t103", "drm-client-id:\t0103"),
        drm(103, "1 MiB", "0").replace("0000:00:02.0", "0000:01:00.0"),
    );
    rig.process(BROWSER, "hellfire", &[&a, &b, &c, &a], 1);
    assert_eq!(watch::gpu_clients(&*rig.world), Ok(vec![(BROWSER, 3072)]));

    // Two that hold the same: the first in the walk's order, whichever has
    // the lower PID.
    let rig = Rig::new();
    let w = &*rig.world;
    rig.process(OTHER, "floorp", &[&drm(29, "4096 KiB", "0")], 1);
    rig.process(BROWSER, "hellfire", &[&drm(28, "4096 KiB", "0")], 1);
    let clients = watch::gpu_clients(w).expect("a walk");
    assert_eq!(clients, [(OTHER, 4096), (BROWSER, 4096)]);
    let both = allow(&["floorp", "hellfire"]);
    assert_eq!(
        watch::pick_target(w, &both, &clients).map(|target| target.to_string()),
        Some("(5000003, 4096, 'floorp')".to_string())
    );
    // A target that holds nothing can be picked: it is the name that makes
    // a target, not the figure.
    assert_eq!(
        watch::pick_target(w, &both, &vec![(BROWSER, 0)]).map(|target| target.to_string()),
        Some("(5000001, 0, 'hellfire')".to_string())
    );
}

// A capture's table is by size, largest first, rows of one size in the
// walk's order, and twelve rows at most.
#[test]
fn a_captures_table_is_twelve_rows_largest_first() {
    let rig = Rig::new();
    let w = &*rig.world;
    let sizes = [100, 300, 200, 300, 50, 10, 10, 10, 10, 10, 10, 10, 10, 10];
    for ((pid, client), kib) in (5_000_010..).zip(40..).zip(sizes) {
        let name = format!("p{}", pid - 5_000_010);
        rig.process(pid, &name, &[&drm(client, &format!("{kib} KiB"), "0")], 1);
    }
    let clients = watch::gpu_clients(w).expect("a walk");
    assert_eq!(clients.len(), 14);
    assert_eq!(
        clients[..6],
        [
            (5_000_010, 100),
            (5_000_011, 300),
            (5_000_012, 200),
            (5_000_013, 300),
            (5_000_014, 50),
            (5_000_015, 10)
        ]
    );
    let (_, text) = watch::snapshot(
        w,
        CAPTURES,
        "warn",
        "GPUActive=5.00 GiB",
        None,
        true,
        &clients,
        "",
    )
    .expect("a snapshot");
    let (_, table) = text
        .split_once("--- gpu clients (private GTT, KiB) ---\n")
        .expect("a table");
    let rows: Vec<Vec<&str>> = table
        .lines()
        .map(|row| row.split_whitespace().collect())
        .collect();
    assert_eq!(
        rows,
        [
            ["5000011", "p1", "300"],
            ["5000013", "p3", "300"],
            ["5000012", "p2", "200"],
            ["5000010", "p0", "100"],
            ["5000014", "p4", "50"],
            ["5000015", "p5", "10"],
            ["5000016", "p6", "10"],
            ["5000017", "p7", "10"],
            ["5000018", "p8", "10"],
            ["5000019", "p9", "10"],
            ["5000020", "p10", "10"],
            ["5000021", "p11", "10"],
        ]
    );
    // And a row as it is laid out: the PID to the right of 8 columns, the
    // name to the left of 20, the size to the right of 10.
    assert_eq!(
        table.lines().next(),
        Some(format!("   5000011 p1{}300", " ".repeat(26)).as_str())
    );
    // With no target there is no section for a process: the table follows
    // the pressure files.
    assert!(
        text.starts_with(&format!(
            "reason: warn\nwhen: 1970-01-02T03:46:40+0000\ndry-run: True\n\
             reading: GPUActive=5.00 GiB\ntarget: None\n\n--- meminfo ---\n{MEMINFO}\n\
             {NO_PRESSURE}--- gpu clients (private GTT, KiB) ---\n"
        )),
        "{text}"
    );
}

// A target's threads come in the order of their names as text, as
// `sorted()` put them: 10 before 5000001 before 9. A thread that goes
// while it is read is left out without a word, and one that waits on
// nothing has a dash. What a file says is in the capture whole, with the
// empty line its own last newline leaves.
#[test]
fn a_targets_threads_are_sorted_as_text() {
    let rig = Rig::escalation();
    let task = format!("/proc/{BROWSER}/task");
    rig.thread(BROWSER, 9, "worker");
    rig.thread(BROWSER, 10, "worker");
    // Gone between its stat and its wchan, and gone before its stat.
    rig.thread(BROWSER, 7, "going");
    rig.remove(&format!("{task}/7/wchan"));
    rig.thread(BROWSER, 6, "gone");
    rig.remove(&format!("{task}/6/stat"));
    // Waiting on nothing, and a name with a paren and spaces in it.
    rig.thread(BROWSER, 8, "a) R (b");
    rig.put(&format!("{task}/8/wchan"), " \n");
    let pressure = "some avg10=0.25 avg60=2.00 avg300=2.50 total=1073741824\n\
                    full avg10=0.12 avg60=1.75 avg300=2.25 total=536870912\n";
    rig.put("/proc/pressure/memory", pressure);
    rig.put("/proc/pressure/io", pressure);

    let text = snapshot_of_the_browser(&rig);
    assert_eq!(
        between(
            &text,
            "[threads] tid state wchan\n",
            "--- gpu clients (private GTT, KiB) ---\n"
        ),
        "  10 S futex_do_wait\n  5000001 S futex_do_wait\n  8 S -\n  9 S futex_do_wait\n"
    );
    assert_eq!(
        between(&text, "--- meminfo ---\n", "--- process 5000001 ---\n"),
        format!(
            "{MEMINFO}\n--- pressure-memory ---\n{pressure}\n--- pressure-io ---\n{pressure}\n"
        )
    );
}

// What cannot be read of a target is said in its place, as the error
// Python made of it. An open that fails names the file; a read that fails
// once the file is open names none, and that one is in every capture the
// service has written of a target: /proc/<pid>/stack opens for anybody and
// then wants a capability the unit does not give. The script's suite could
// read every file it made.
#[test]
fn what_cannot_be_read_of_a_target_is_said_in_its_place() {
    let rig = Rig::escalation();
    rig.remove(&format!("/proc/{BROWSER}/status"));
    rig.refuse_read(&format!("/proc/{BROWSER}/stack"), EACCES);
    rig.deny(&format!("/proc/{BROWSER}/task"));
    let text = snapshot_of_the_browser(&rig);
    assert!(
        text.contains(
            "\n[stack] unavailable: [Errno 13] Permission denied\n[threads] tid state wchan\n"
        ),
        "{text}"
    );
    assert_eq!(
        text,
        format!(
            "reason: critical\n\
             when: 1970-01-02T03:46:40+0000\n\
             dry-run: False\n\
             reading: GPUActive=8.00 GiB MemAvailable=1.00 GiB\n\
             target: (5000001, 7340036, 'hellfire')\n\
             \n\
             --- meminfo ---\n\
             {MEMINFO}\n\
             {NO_PRESSURE}\
             --- process 5000001 ---\n\
             [status] unavailable: [Errno 2] No such file or directory: '/proc/5000001/status'\n\
             [wchan]\n\
             futex_do_wait\n\
             [stack] unavailable: [Errno 13] Permission denied\n\
             [threads] tid state wchan\n\
             \x20 (unavailable: [Errno 13] Permission denied: '/proc/5000001/task')\n\
             --- gpu clients (private GTT, KiB) ---\n\
             \x20  5000002 shoji_wm                9437188\n\
             \x20  5000001 hellfire                7340036\n"
        )
    );

    // A target that went between the walk and the snapshot: nothing of it
    // can be opened, and its row of the table has no name.
    let rig = Rig::escalation();
    let clients = watch::gpu_clients(&*rig.world).expect("a walk");
    rig.exit(BROWSER);
    let (_, text) = watch::snapshot(
        &*rig.world,
        CAPTURES,
        "critical",
        "GPUActive=8.00 GiB MemAvailable=1.00 GiB",
        Some(&the_browser()),
        false,
        &clients,
        "",
    )
    .expect("a snapshot");
    assert_eq!(
        between(&text, "--- process 5000001 ---\n", "   5000002 shoji_wm"),
        "[status] unavailable: [Errno 2] No such file or directory: '/proc/5000001/status'\n\
         [wchan] unavailable: [Errno 2] No such file or directory: '/proc/5000001/wchan'\n\
         [stack] unavailable: [Errno 2] No such file or directory: '/proc/5000001/stack'\n\
         [threads] tid state wchan\n\
         \x20 (unavailable: [Errno 2] No such file or directory: '/proc/5000001/task')\n\
         --- gpu clients (private GTT, KiB) ---\n"
    );
    assert!(
        text.ends_with(&format!("\n   5000001{}7340036\n", " ".repeat(25))),
        "{text}"
    );
}

// A disk that fills fails the write, not the open: the error names no file,
// the line on stderr does, the file is left as the open made it, and the
// watchdog goes on. The script's suite failed only the directory.
#[test]
fn a_disk_that_fills_costs_the_capture_and_nothing_else() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.refuse_write(ENOSPC);
    rig.on_term(quits);
    rig.watch(&["--heartbeat", "0"], 20.0);
    assert_eq!(
        rig.stderr(),
        "capture /t/captures/gpuwatchdog-19700102-034655-critical.txt failed: \
         [Errno 28] No space left on device\n"
    );
    assert_eq!(
        rig.file("/t/captures/gpuwatchdog-19700102-034655-critical.txt"),
        ""
    );
    // Neither the signal nor the rest of the run waited on it.
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(
        rig.journal(),
        said(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (15.5, CRITICAL),
            (16.0, "hellfire(5000001) exited on SIGTERM"),
        ])
    );
    assert_eq!(rig.elapsed(), 20.5);
}

// A size is read as the script read it: in its own unit, a bare number as
// bytes and floored, any other unit as 1, words past the third ignored,
// and a client that shares more than its total held to nothing, with an
// entry all the same.
#[test]
fn a_size_is_read_as_the_script_read_it() {
    for (total, shared, private) in [
        ("1 GiB", "0", 1_048_576),
        ("5 kB", "0", 5),
        ("5 kib", "0", 5),
        ("2047", "0", 1),
        ("1024", "1023", 1),
        ("-1", "0", 0),
        ("-2048", "-4097", 3),
        ("30 MiB", "307660 KiB", 0),
        ("+12 KiB", "1_0 KiB", 2),
        ("672 MiB extra words", "0", 688_128),
    ] {
        let rig = Rig::new();
        rig.process(BROWSER, "hellfire", &[&drm(28, total, shared)], 1);
        assert_eq!(
            watch::gpu_clients(&*rig.world),
            Ok(vec![(BROWSER, private)]),
            "{total:?} less {shared:?}"
        );
    }

    // The key is looked for anywhere in the text, and then at the head of
    // a line: an fdinfo with it in the middle of a line is a client with no
    // id and no size, whose process has its entry all the same. A key given
    // twice is read as its last line.
    let rig = Rig::new();
    rig.process(OTHER, "other", &["pos:\t0\nnote: drm-client-id: 5\n"], 1);
    rig.process(
        BROWSER,
        "hellfire",
        &["drm-client-id:\t1\ndrm-total-gtt:\t8 KiB\ndrm-total-gtt:\t4 KiB\n"],
        1,
    );
    assert_eq!(
        watch::gpu_clients(&*rig.world),
        Ok(vec![(OTHER, 0), (BROWSER, 4)])
    );
}

// A number that is not one ends the watchdog, wherever it is met: in a
// meminfo, in an fdinfo, at the start, in the loop, for `--once`. So does a
// /proc that cannot be listed, and a thread's stat with nothing after its
// name. The script's suite has one of these (a size, in a walk of the
// loop); each was an exception nobody caught, and to take the number for 0
// instead would be a silent misjudgment of who holds the memory.
#[test]
fn a_number_that_is_not_one_ends_the_watchdog() {
    // In a meminfo: one of the four keys with no number, or with a word
    // that is none. A line that is the key and nothing else has that key.
    for (text, what) in [
        (
            "GPUActive:\n",
            "/proc/meminfo: no number on the line 'GPUActive:'",
        ),
        (
            "SwapFree\n",
            "/proc/meminfo: no number on the line 'SwapFree'",
        ),
        (
            "MemTotal:       0x10 kB\n",
            "/proc/meminfo: '0x10' is not a number, on the line 'MemTotal:       0x10 kB'",
        ),
        (
            "MemAvailable:   6291456.0 kB\n",
            "/proc/meminfo: '6291456.0' is not a number, on the line \
             'MemAvailable:   6291456.0 kB'",
        ),
    ] {
        let rig = Rig::new();
        rig.put("/proc/meminfo", text);
        assert_eq!(
            watch::read_meminfo(&*rig.world),
            Err(Fatal(what.to_string())),
            "{text:?}"
        );
    }
    // What is no key is passed by, whatever is on its line; a key is read
    // at its last line; and Python's `int()` takes a sign and underscores.
    let rig = Rig::new();
    rig.put(
        "/proc/meminfo",
        "GPUActive : many kB\n GPUActive: many kB\nGPUActiveX: many\nmany\n\
         GPUActive:      1 kB\nGPUActive:      +1_2 kB\nMemAvailable: -3\n",
    );
    let mem = watch::read_meminfo(&*rig.world).expect("a reading");
    assert_eq!((mem.gpu_active, mem.mem_available), (Some(12), Some(-3)));

    // In the loop: the reading that meets it is the run's last.
    let rig = Rig::escalation();
    rig.at(10.0, |fake| {
        fake.put(
            "/proc/meminfo",
            "MemTotal:       16053412 kB\nMemAvailable:   many kB\nGPUActive:      1992294 kB\n",
        );
    });
    assert_eq!(
        rig.run(&[], 60.0),
        Outcome::Failed(
            "/proc/meminfo: 'many' is not a number, on the line 'MemAvailable:   many kB'"
                .to_string()
        )
    );
    assert_eq!(rig.elapsed(), 10.0);
    assert_eq!(rig.logged("alive:").len(), 1);

    // In an fdinfo: a key with no value, a size with none, a size with no
    // space before it. At the start it is the first walk that meets it,
    // after the lock's line and before any other.
    for (lines, what) in [
        ("drm-client-id:\n", "no value on the line 'drm-client-id:'"),
        (
            "drm-client-id:\t28\ndrm-pdev:\n",
            "no value on the line 'drm-pdev:'",
        ),
        (
            "drm-client-id:\t28\ndrm-shared-gtt:\n",
            "no size on the line 'drm-shared-gtt:'",
        ),
        (
            "drm-client-id:\t28\ndrm-total-gtt:672 KiB\n",
            "'KiB' is not a number, on the line 'drm-total-gtt:672 KiB'",
        ),
    ] {
        let rig = Rig::new();
        rig.process(BROWSER, "hellfire", &[lines], 1);
        let what = format!("/proc/5000001/fdinfo/0: {what}");
        assert_eq!(
            watch::gpu_clients(&*rig.world),
            Err(Fatal(what.clone())),
            "{lines:?}"
        );
        assert_eq!(rig.run(&[], 60.0), Outcome::Failed(what), "{lines:?}");
        assert_eq!(rig.journal(), said(&[(0.0, LOCKED)]), "{lines:?}");
        assert_eq!(rig.elapsed(), 0.0, "{lines:?}");
    }
    // Every line is read before the client is looked up: a size that
    // cannot be read is met even on an fd that is a client already counted.
    let rig = Rig::new();
    rig.process(
        BROWSER,
        "hellfire",
        &[&drm(28, "4 KiB", "0"), &drm(28, "many KiB", "0")],
        1,
    );
    assert_eq!(
        watch::gpu_clients(&*rig.world),
        Err(Fatal(
            "/proc/5000001/fdinfo/1: 'many' is not a number, on the line \
             'drm-total-gtt:\\tmany KiB'"
                .to_string()
        ))
    );

    // A /proc that cannot be listed, at the start and for `--once`, whose
    // first two lines are out by then.
    let rig = Rig::escalation();
    rig.deny("/proc");
    let unlisted = "/proc could not be listed: [Errno 13] Permission denied: '/proc'";
    assert_eq!(rig.run(&[], 60.0), Outcome::Failed(unlisted.to_string()));
    assert_eq!(rig.journal(), said(&[(0.0, LOCKED)]));
    let rig = Rig::escalation();
    rig.deny("/proc");
    assert_eq!(rig.main(&["--once"]), Outcome::Failed(unlisted.to_string()));
    assert_eq!(
        rig.stdout(),
        "GPUActive: 1.90 GiB\nMemAvailable: 6.00 GiB\n"
    );

    // A thread of the target whose stat has nothing after its name: the
    // stage's snapshot is what meets it, ahead of the CRITICAL line, the
    // notification and the signal, and no capture is left.
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.put(
        &format!("/proc/{BROWSER}/task/{BROWSER}/stat"),
        "5000001 (hellfire)\n",
    );
    assert_eq!(
        rig.run(&["--heartbeat", "0"], 60.0),
        Outcome::Failed(
            "/proc/5000001/task/5000001/stat: no state after the name, in \
             '5000001 (hellfire)\\n'"
                .to_string()
        )
    );
    assert_eq!(rig.elapsed(), 15.5);
    assert_eq!(
        rig.journal(),
        said(&[(0.0, LOCKED), (0.0, TWO_CLIENTS), (0.0, ARMED)])
    );
    assert_eq!(rig.signals(), []);
    assert_eq!(rig.notified(), []);
    assert_eq!(rig.captured(), [""; 0]);
}

// `--once` on machines the script's suite never showed it: a kernel with
// no GPUActive, a meminfo with no MemAvailable or none to read at all,
// nobody on the allowlist. And it warns of a target it leaves out, in a
// line of the log, before its three lines.
#[test]
fn once_says_what_is_absent() {
    let rig = Rig::new();
    rig.meminfo(None, 6.0);
    assert_eq!(rig.main(&["--once"]), Outcome::Exit(0));
    assert_eq!(
        rig.stdout(),
        "GPUActive: absent\nMemAvailable: 6.00 GiB\nlargest target: none\n"
    );

    let rig = Rig::new();
    rig.put(
        "/proc/meminfo",
        "MemTotal:       16053412 kB\nGPUActive:      1992294 kB\n",
    );
    assert_eq!(rig.main(&["--once"]), Outcome::Exit(0));
    assert_eq!(
        rig.stdout(),
        "GPUActive: 1.90 GiB\nMemAvailable: 0.00 GiB\nlargest target: none\n"
    );

    let rig = Rig::new();
    rig.remove("/proc/meminfo");
    assert_eq!(rig.main(&["--once"]), Outcome::Exit(0));
    assert_eq!(
        rig.stdout(),
        "GPUActive: absent\nMemAvailable: 0.00 GiB\nlargest target: none\n"
    );

    // Every target given is left out, and the default is not put back:
    // the browser is there and is nobody's target. The other options are
    // taken and change nothing.
    let rig = Rig::escalation();
    assert_eq!(
        rig.main(&["--dry-run", "--once", "--target", "a\\b", "--interval", "9"]),
        Outcome::Exit(0)
    );
    assert_eq!(
        rig.stdout(),
        "1970-01-02T03:46:40 WARNING: ignoring --target ['a\\\\b']: a target must be a name \
         that prints, has no backslash and fits in the 15 bytes the kernel keeps of a name\n\
         GPUActive: 1.90 GiB\nMemAvailable: 6.00 GiB\nlargest target: none\n"
    );
    assert_eq!(rig.stderr(), "");
    assert_eq!(rig.count("lock_memory"), 0);
}

// The command line as a run sees it. (How it is read, option by option, is
// held in `args`: every default, each form of a value, each error.) The
// script's suite has no test of the parser, and one of its tests stands on
// the last `--capture-dir` being the one that counts.
#[test]
fn the_command_line_reaches_the_run() {
    // The last of an option given twice, and a prefix only one option
    // begins with.
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.watch(
        &[
            "--capture-dir",
            "/t/first",
            "--warn-hold=0",
            "--capture-dir=/t/last",
            "--heartbeat",
            "0",
            "--dry",
        ],
        1.0,
    );
    assert_eq!(
        rig.logged("armed:"),
        [
            "armed: warn 4.0 GiB/0.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
             targets=['hellfire'], dry_run=True"
        ]
    );
    assert_eq!(
        rig.logged("WARN "),
        ["WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB \
             target=(5000001, 7340036, 'hellfire') \
             capture=/t/last/gpuwatchdog-19700102-034640-warn.txt"]
    );
    assert!(rig.exists("/t/last/gpuwatchdog-19700102-034640-warn.txt"));
    assert!(!rig.exists("/t/first") && !rig.exists(CAPTURES));

    let rig = Rig::escalation();
    assert_eq!(rig.main(&["--onc"]), Outcome::Exit(0));
    assert_eq!(rig.stdout().lines().count(), 3);

    // A line that is refused: status 2, the usage and one line on stderr,
    // and nothing done.
    let rig = Rig::escalation();
    assert_eq!(rig.main(&["--once", "--warn-hold"]), Outcome::Exit(2));
    assert_eq!(
        rig.stderr(),
        format!(
            "{}\ngpuwatchdog: error: argument --warn-hold: expected one argument\n",
            args::USAGE
        )
    );
    assert_eq!(rig.stdout(), "");
    assert_eq!(rig.calls(), [""; 0]);
}

// The status a run leaves with. The script's suite called `main()`, and
// never saw one.
#[test]
fn a_run_ends_with_the_scripts_status() {
    let status = |rig: &Rig, outcome: Outcome| crate::conclude(&*rig.world, outcome);

    // Stopped at a sleep, which is Ctrl-C in the service: 130, and nothing
    // said.
    let rig = Rig::escalation();
    let outcome = rig.run(&[], 1.0);
    assert_eq!(status(&rig, outcome), 130);
    assert_eq!(rig.stderr(), "");

    // `--once` and the help: 0. A line that is refused: 2.
    for (line, wanted) in [
        (&["--once"][..], 0),
        (&["--help"], 0),
        (&["--bogus"], 2),
        (&["--interval", "nan"], 2),
    ] {
        let rig = Rig::escalation();
        let outcome = rig.main(line);
        assert_eq!(status(&rig, outcome), wanted, "{line:?}");
    }

    // What was an exception nobody caught: 1, and one line on stderr that
    // says what failed.
    let rig = Rig::escalation();
    rig.deny("/proc");
    let outcome = rig.run(&[], 1.0);
    assert_eq!(status(&rig, outcome), 1);
    assert_eq!(
        rig.stderr(),
        "gpuwatchdog: fatal: /proc could not be listed: [Errno 13] Permission denied: '/proc'\n"
    );
    assert_eq!(rig.logged(LOCKED), [LOCKED]);
}

// A stage with no attribution young enough says so once for its plateau,
// however many readings it then waits through, and once again for the
// next plateau. The script's suite has one plateau.
#[test]
fn a_plateau_with_no_attribution_is_said_once_and_the_next_one_again() {
    let rig = Rig::escalation();
    rig.at(1.0, |fake| fake.stall());
    rig.at(400.0, |fake| fake.meminfo(Some(8.0), 1.0));
    // MemAvailable comes back for ten seconds: still above the warn line,
    // and the critical plateau is over.
    rig.at(430.0, |fake| fake.meminfo(Some(8.0), 6.0));
    rig.at(440.0, |fake| fake.meminfo(Some(8.0), 1.0));
    rig.watch(&["--heartbeat", "0", "--walk-wait", "0"], 458.0);

    assert_eq!(
        rig.journal(),
        said(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (
                415.0,
                "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB but no attribution newer than \
                 300s (attribution 415s old: the fd walk has been out 15s); signalling once a \
                 walk is back"
            ),
            (
                455.0,
                "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB but no attribution newer than \
                 300s (attribution 455s old: the fd walk has been out 55s); signalling once a \
                 walk is back"
            ),
        ])
    );
    // The walk that has stood still since 400 s is the only one out all
    // that time, and a stage that goes blind takes no capture and tells
    // nobody.
    assert_eq!(rig.count("spawn walk"), 2);
    assert_eq!(rig.signals(), []);
    assert_eq!(rig.notified(), []);
    assert_eq!(rig.captured(), [""; 0]);
    assert_eq!(rig.elapsed(), 458.5);
}

// A hold is over at the reading that reaches it, not at the one after: the
// warn stage at exactly its hold after the first reading above the line,
// the critical stage likewise, and the next stage at exactly the cooldown
// after the last. (At the defaults that is the 60.5 s and the 15.5 s the
// script's tests are pinned to in `stages.rs`, where the script's own
// allowed a second either way.)
#[test]
fn a_hold_is_over_at_the_reading_that_reaches_it() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(
        &[
            "--dry-run",
            "--heartbeat",
            "0",
            "--warn-hold",
            "0.5",
            "--crit-hold",
            "0.5",
            "--cooldown",
            "1",
        ],
        3.0,
    );
    // The first reading above both lines is at 0.5 s.
    assert_eq!(rig.logged_at("WARN "), [1.0]);
    assert_eq!(rig.logged_at("CRITICAL"), [1.0, 2.0, 3.0]);
    assert_eq!(
        rig.logged_at("dry-run: would SIGTERM 5000001"),
        [1.0, 2.0, 3.0]
    );
    assert_eq!(
        rig.capture_names(),
        [
            "gpuwatchdog-19700102-034641-critical.txt",
            "gpuwatchdog-19700102-034641-warn.txt",
            "gpuwatchdog-19700102-034642-critical.txt",
            "gpuwatchdog-19700102-034643-critical.txt"
        ]
    );
    assert_eq!(rig.signals(), []);
}

// ---- THIS FILE'S OWN: what only the port has ------------------------------------
//
// Each of these is behaviour the script did not have in this form, so no
// Python test could hold it: a walk whose thread dies, a line that cannot
// be printed and a failure that cannot be said, the rehearsal's place in a
// start, where an interval no sleep can be given ends the run, and the
// name that ties the unit to the app.

/// The rig's fake, but for a driver that panics in the fifth walk's first
/// read of an fdinfo. (Counted, not timed: a walk on a thread of its own
/// reads while the loop's clock goes on.) Each walk reads two, the
/// browser's and the compositor's.
struct Panics(Arc<Fake>, AtomicUsize);

impl World for Panics {
    fn read(&self, path: &str) -> Result<Vec<u8>, OsError> {
        if path.ends_with("/fdinfo/0") && self.1.fetch_add(1, Ordering::SeqCst) == 8 {
            panic!("the driver let go of nothing");
        }
        self.0.read(path)
    }
    fn list(&self, path: &str) -> Result<Vec<String>, OsError> {
        self.0.list(path)
    }
    fn stat(&self, path: &str) -> Result<Stat, OsError> {
        self.0.stat(path)
    }
    fn mkdir(&self, path: &str) -> Result<(), OsError> {
        self.0.mkdir(path)
    }
    fn write(&self, path: &str, data: &[u8]) -> Result<(), OsError> {
        self.0.write(path, data)
    }
    fn monotonic(&self) -> f64 {
        self.0.monotonic()
    }
    fn local_time(&self) -> LocalTime {
        self.0.local_time()
    }
    fn sleep(&self, seconds: f64) -> Flow {
        self.0.sleep(seconds)
    }
    fn kill(&self, pid: i32, signal: Signal) -> Result<(), OsError> {
        self.0.kill(pid, signal)
    }
    fn spawn(&self, name: &'static str, job: Job) -> Result<(), Job> {
        self.0.spawn(name, job)
    }
    fn run_child(&self, child: &Child) -> Result<(), ChildFailed> {
        self.0.run_child(child)
    }
    fn euid(&self) -> u32 {
        self.0.euid()
    }
    fn lock_memory(&self) -> Option<String> {
        self.0.lock_memory()
    }
    fn out(&self, line: &str) -> Result<(), OsError> {
        self.0.out(line)
    }
    fn err(&self, line: &str) -> Result<(), OsError> {
        self.0.err(line)
    }
}

// A walk whose thread panics is a walk that failed: the watchdog ends at
// its next look, with one line that says so. The script's walk caught
// everything and always answered; a thread here that only unwound would
// leave the walker waiting for ever, on an attribution that only ages.
#[test]
fn a_walk_that_panics_ends_the_watchdog() {
    // On a thread of its own, where it was asked for, and on the loop when
    // no thread is to be had: the same end each way.
    for how in [Thread::Real, Thread::Inline, Thread::Refuse] {
        let rig = Rig::escalation();
        rig.meminfo(Some(5.0), 6.0);
        rig.set_thread("walk", how);
        let world: Arc<dyn World> = Arc::new(Panics(rig.fake.clone(), AtomicUsize::new(0)));
        rig.stop_after(120.0);
        // Every walk here is a heartbeat's, which waits for its walk: long
        // enough (in real time) that one on a real thread is always back,
        // so that the run is the same each time and each way.
        let outcome = watch::run(
            &world,
            &words(&[
                "--capture-dir",
                CAPTURES,
                "--heartbeat",
                "5",
                "--walk-wait",
                "30",
            ]),
        );
        assert_eq!(
            outcome,
            Outcome::Failed("the fd walk panicked: the driver let go of nothing".to_string()),
            "{how:?}"
        );
        // Walks: start-up, then the heartbeats' at 0.5 s, 5.5 s, 10.5 s and
        // 15.5 s. That fifth one meets the panic, and the heartbeat that
        // asked for it meets the walk.
        assert_eq!(rig.elapsed(), 15.5, "{how:?}");
        assert_eq!(rig.logged("alive:").len(), 3, "{how:?}");
        assert_eq!(rig.signals(), [], "{how:?}");
        assert_eq!(rig.stderr(), "", "{how:?}");
    }
}

// A line that cannot be printed ends the watchdog, as a `print` that raised
// ended the script; and inside a critical stage the capture is written
// first, as the script's `finally` wrote it.
#[test]
fn a_line_that_cannot_be_logged_ends_the_watchdog_with_its_capture_written() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    // stdout goes at 20 s: the SIGTERM is sent at 15.5 s, and the first line
    // after it is the verdict, at 25.5 s.
    rig.at(20.0, |fake| fake.refuse_out(Some(OsError::new(EIO))));
    assert_eq!(
        rig.run(&[], 600.0),
        Outcome::Failed(
            "a line could not be written to stdout: [Errno 5] Input/output error".to_string()
        )
    );
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(rig.elapsed(), 25.5);
    assert_eq!(rig.captured(), ["reason: critical"]);
    assert_eq!(rig.stderr(), "");

    // At the start it is the first line that fails, before any thread.
    let rig = Rig::escalation();
    rig.refuse_out(Some(OsError::new(EIO)));
    assert!(matches!(rig.run(&[], 60.0), Outcome::Failed(_)));
    assert_eq!(rig.calls(), ["lock_memory"]);

    // And for --once it is the first of the three.
    let rig = Rig::escalation();
    rig.refuse_out(Some(OsError::new(EIO)));
    assert!(matches!(rig.main(&["--once"]), Outcome::Failed(_)));
    assert_eq!(rig.count("list /proc"), 0);
}

// A capture that cannot be written says so on stderr and the watchdog goes
// on. When stderr cannot be told either, the script's exception had nowhere
// to go but up: on the main thread that ended the script, and on a
// capture's own thread it ended that thread alone.
#[test]
fn a_capture_failure_that_cannot_be_said() {
    let path = format!("{CAPTURES}/gpuwatchdog-19700102-034640-warn.txt");
    let text = "reason: warn\n";

    let rig = Rig::new();
    rig.refuse_write(ENOSPC);
    assert_eq!(watch::write_capture(&*rig.world, &path, text), Ok(false));
    assert_eq!(
        rig.stderr(),
        format!("capture {path} failed: [Errno 28] No space left on device\n")
    );

    let rig = Rig::new();
    rig.refuse_write(ENOSPC);
    rig.refuse_err(Some(OsError::new(EIO)));
    assert_eq!(
        watch::write_capture(&*rig.world, &path, text),
        Err(Fatal(format!(
            "capture {path} failed ([Errno 28] No space left on device) and stderr could not \
             be told: [Errno 5] Input/output error"
        )))
    );

    // Handed to a thread, the same failure is the thread's alone...
    let rig = Rig::new();
    rig.refuse_write(ENOSPC);
    rig.refuse_err(Some(OsError::new(EIO)));
    rig.set_thread("capture", Thread::Inline);
    assert_eq!(
        watch::write_behind(&rig.world, path.clone(), text.to_string()),
        Ok(true)
    );

    // ...and with no thread to be had it is the loop's, as it was.
    let rig = Rig::new();
    rig.refuse_write(ENOSPC);
    rig.refuse_err(Some(OsError::new(EIO)));
    rig.set_thread("capture", Thread::Refuse);
    assert!(matches!(
        watch::write_behind(&rig.world, path.clone(), text.to_string()),
        Err(Fatal(_))
    ));
}

// The rehearsal has one place in a start: after the lock and its line,
// before the first thread and the first walk. It has none in `--once`, in
// the help or after a command line that was refused, and when it fails the
// watchdog says so in one line and goes on.
#[test]
fn the_rehearsal_has_its_place_in_a_start() {
    let usual = words(&["--capture-dir", CAPTURES]);

    let rig = Rig::escalation();
    let seen: RefCell<Vec<(Vec<String>, String)>> = RefCell::new(Vec::new());
    rig.stop_after(1.0);
    let outcome = watch::run_rehearsed(&rig.world, &usual, || {
        seen.borrow_mut().push((rig.calls(), rig.stdout()));
        Ok(())
    });
    assert_eq!(outcome, Outcome::Stopped);
    let seen = seen.into_inner();
    assert_eq!(seen.len(), 1, "the rehearsal runs once");
    // The lock was asked for and reported, and nothing else had happened.
    let (calls, stdout) = &seen[0];
    assert_eq!(*calls, ["lock_memory"]);
    assert_eq!(stdout.lines().count(), 1);
    assert!(stdout.ends_with(" memory locked\n"), "{stdout}");
    // The walk and the rest of the start came after it.
    assert_eq!(rig.count("spawn walk"), 2);
    assert_eq!(rig.logged("armed:").len(), 1);
    assert_eq!(rig.stderr(), "");

    // It runs whether or not the lock held, and what it could not do is
    // said once, on stderr, and the start goes on.
    let rig = Rig::new();
    rig.set_lock(Some("Cannot allocate memory"));
    rig.stop_after(1.0);
    let ran = RefCell::new(0);
    let outcome = watch::run_rehearsed(&rig.world, &usual, || {
        *ran.borrow_mut() += 1;
        Err("the play \"x\" never said \"y\"".to_string())
    });
    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!(ran.into_inner(), 1);
    assert_eq!(
        rig.stderr(),
        "gpuwatchdog: note: the start-up rehearsal failed (the play \"x\" never said \"y\"), \
         so a first stage may wait on the disk for its own code\n"
    );
    assert_eq!(rig.logged("note: memory not locked").len(), 1);
    assert_eq!(rig.logged("armed:").len(), 1);

    // Never for --once, the help, or a line that was refused.
    for line in [&["--once"][..], &["-h"], &["--interval", "nan"]] {
        let rig = Rig::new();
        let outcome = watch::run_rehearsed(&rig.world, &words(line), || {
            panic!("rehearsed for {line:?}")
        });
        assert!(matches!(outcome, Outcome::Exit(_)), "{line:?}");
    }
}

// An interval longer than a sleep can be is finite, so the command line
// lets it through, and it is fatal where the script's `time.sleep` raised:
// at the first sleep, after the armed line.
#[test]
fn an_interval_too_long_to_sleep_is_fatal_at_the_first_sleep() {
    let rig = Rig::escalation();
    assert_eq!(
        rig.run(&["--interval", "1e10"], 60.0),
        Outcome::Failed("--interval 10000000000.0 is longer than a sleep can be".to_string())
    );
    assert_eq!(rig.logged("armed:").len(), 1);
    assert_eq!(rig.elapsed(), 0.0);
    // One that a sleep can still be given.
    let rig = Rig::escalation();
    assert_eq!(rig.run(&["--interval", "9e9"], 60.0), Outcome::Stopped);
}

// The unit starts the app by the one name everything agrees on: the name
// in `minka`'s table, the package's link of that name, and the program word
// of `ExecStart=`. A rename on one side alone would leave a unit that fails
// to start every 5 s, and no watchdog. (What the unit's arguments do, with
// and without the drop-in, is `pieces.rs`'s: U01 to U03.)
#[test]
fn the_unit_starts_the_app_by_its_name() {
    let unit = include_str!("../../dist/gpuwatchdog.service");
    let drop_in = include_str!("../../dist/dryrun.conf");
    let lines_of = |text: &'static str, key: &str| -> Vec<&'static str> {
        text.lines()
            .filter(|line| line.split_once('=').is_some_and(|(name, _)| name == key))
            .collect()
    };
    // One line each, at column 0 and unquoted: the tests that expand the
    // unit as systemd does read them so.
    assert_eq!(
        lines_of(unit, "ExecStart"),
        [format!(
            "ExecStart=/usr/bin/{} $GPUWATCHDOG_MODE --target floorp --target hellfire",
            crate::NAME
        )]
    );
    assert_eq!(
        lines_of(unit, "Environment"),
        ["Environment=GPUWATCHDOG_MODE="]
    );
    assert_eq!(
        lines_of(drop_in, "Environment"),
        ["Environment=GPUWATCHDOG_MODE=--dry-run"]
    );
    assert_eq!(lines_of(drop_in, "ExecStart"), [""; 0]);
    assert_eq!(lines_of(unit, "LimitMEMLOCK"), ["LimitMEMLOCK=infinity"]);
    // The script was its own manual, and the unit pointed at its file.
    // `--help` is the manual now.
    assert_eq!(lines_of(unit, "Documentation"), [""; 0]);
    // Neither file still speaks of the script or of where it was installed.
    for text in [unit, drop_in] {
        assert!(!text.contains("gpuwatchdog.py") && !text.contains("/usr/local/"));
    }
}
