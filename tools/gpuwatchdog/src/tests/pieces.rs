//! `ShippedUnit` (3), `Capture` (6), `Threaded` (1), `Behind` (3) and `Notify` (4)
//! of tools/test_gpuwatchdog.py: U01 to U03, C01 to C06, T01, B01 to B03 and N01
//! to N04, each under its Python name less `test_`.
//!
//! Each test keeps the Python test's assertions, in its order, and then pins
//! the exact values the Python left to a regular expression, a substring or
//! to nothing at all. Those are marked "Beyond the Python".
//!
//! Only those 17 are written `fn name()` here: the list of them is compared
//! with the Python's by machine, so every helper takes an argument.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::support::*;
use crate::py;
use crate::watch::{self, Clients, Kib, Target, Walker};
use crate::world::{ChildFailed, Signal};

/// The tuple `(BROWSER, kib, "hellfire")` of the Python tests.
fn hellfire(kib: Kib) -> Target {
    Target {
        pid: BROWSER,
        kib,
        comm: "hellfire".to_string(),
    }
}

// ---- ShippedUnit ------------------------------------------------------------
//
// gpuwatchdog.service and its trial-mode drop-in, as they are installed.
//
// The two files are the crate's own (dist/), whose `ExecStart=` names the
// Rust app, and they are read when the tests are built: a unit that is moved
// or renamed stops the build, where the Python read it at run time.

const UNIT: &str = include_str!("../../dist/gpuwatchdog.service");
const DRY_RUN: &str = include_str!("../../dist/dryrun.conf");

/// gpuwatchdog.service's program and its arguments as systemd expands them:
/// a bare $VAR becomes one argument per word of its value, and none when it
/// is empty.
///
/// A drop-in is given as its text, where Python gave its file's name, and
/// the program comes back too, where Python dropped it. The lines, the keys
/// and the words are split as Python split them. This parser is why the
/// unit's `Environment=` and `ExecStart=` stay on one line each, unquoted
/// and at column 0.
fn unit_argv(drop_ins: &[&str]) -> (String, Vec<String>) {
    let mut env: HashMap<&str, &str> = HashMap::new();
    let mut exec_start = "";
    for text in [UNIT].into_iter().chain(drop_ins.iter().copied()) {
        for line in py::splitlines(text) {
            let (key, value) = py::partition(line, '=');
            if key == "Environment" {
                let (var, setting) = py::partition(value, '=');
                env.insert(var, setting);
            } else if key == "ExecStart" {
                exec_start = value;
            }
        }
    }
    let mut words = py::split(exec_start);
    let program = words.next().unwrap_or_default().to_string();
    let mut argv = Vec::new();
    for word in words {
        match word.strip_prefix('$') {
            // `env[word[1:]]`: a variable no file sets fails the test, as
            // the KeyError did.
            Some(var) => argv.extend(py::split(env[var]).map(String::from)),
            None => argv.push(word.to_string()),
        }
    }
    (program, argv)
}

/// ShippedUnit.runaway(): a floorp that runs away under the unit's own
/// arguments, for 120 s. There is no hellfire here: the target is floorp,
/// which only the unit's arguments allow.
fn runaway(drop_ins: &[&str]) -> Rig {
    let rig = Rig::new();
    rig.process(BROWSER, "floorp", &[&drm(28, "7340036 KiB", "0")], 1);
    rig.process(COMPOSITOR, "shoji_wm", &[&drm(7, "9437188 KiB", "0")], 1);
    rig.meminfo(Some(8.0), 1.0);
    let (_, argv) = unit_argv(drop_ins);
    let args: Vec<&str> = argv.iter().map(String::as_str).collect();
    rig.watch(&args, 120.0);
    rig
}

// Python: ShippedUnit.test_armed_unit_stops_floorp
#[test]
fn armed_unit_stops_floorp() {
    let rig = runaway(&[]);
    assert_eq!(
        rig.signals(),
        [(BROWSER, Signal::Term), (BROWSER, Signal::Kill)]
    );

    // Beyond the Python: what the unit's line expands to, and what the
    // watchdog said it was armed with.
    let (program, argv) = unit_argv(&[]);
    assert_eq!(argv, ["--target", "floorp", "--target", "hellfire"]);
    assert_eq!(
        rig.logged("armed:"),
        [
            "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
             targets=['floorp', 'hellfire'], dry_run=False"
        ]
    );
    // And the word Python skipped: the program is the app's own name under
    // /usr/bin, the link the package makes for it. The one binary picks its
    // app by that name, so a rename on one side alone would leave a unit
    // that fails to start every 5 s, and no watchdog.
    assert_eq!(program, format!("/usr/bin/{}", crate::NAME));
}

// Python: ShippedUnit.test_trial_drop_in_only_reports
#[test]
fn trial_drop_in_only_reports() {
    let rig = runaway(&[DRY_RUN]);
    assert!(!rig.logged("dry-run:").is_empty());
    assert_eq!(rig.signals(), []);

    // Beyond the Python: the one line, once in the 120 s, and the arguments
    // that made it so.
    assert_eq!(rig.logged("dry-run:"), ["dry-run: would SIGTERM 5000001"]);
    assert_eq!(
        unit_argv(&[DRY_RUN]).1,
        ["--dry-run", "--target", "floorp", "--target", "hellfire"]
    );
}

// The script locked its whole address space, 26 MB at start-up, which
// systemd's default limit of 8 MB refuses. The port's lock is refused under
// that default too: the unit's own comment says what it asks for.
//
// Python: ShippedUnit.test_unit_lets_the_watchdog_lock_its_memory
#[test]
fn unit_lets_the_watchdog_lock_its_memory() {
    assert!(py::splitlines(UNIT).contains(&"LimitMEMLOCK=infinity"));
}

// ---- Capture ----------------------------------------------------------------

/// Capture.snapshot(): the snapshot of a runaway browser, for `directory`.
/// (The watchdog's own function of this name is `watch::snapshot`.)
fn snapshot(rig: &Rig, directory: &str, reason: &str) -> (String, String) {
    rig.process(BROWSER, "hellfire", &[&drm(28, "7340036 KiB", "0")], 1);
    let w = &*rig.world;
    let clients = watch::gpu_clients(w).expect("a walk of the fake /proc");
    watch::snapshot(
        w,
        directory,
        reason,
        "GPUActive=8.00 GiB",
        Some(&hellfire(7_340_036)),
        true,
        &clients,
        "",
    )
    .expect("a snapshot")
}

/// Capture.capture(): that snapshot, written. Its path, or None when it
/// could not be written.
fn capture(rig: &Rig, directory: &str) -> Option<String> {
    let (path, text) = snapshot(rig, directory, "critical");
    watch::write_capture(&*rig.world, &path, &text)
        .expect("a stderr that takes a line")
        .then_some(path)
}

// A snapshot runs ahead of the SIGTERM, so it must not wait on a disk:
// everything in it is read from /proc, and the file is a separate step.
//
// Python: Capture.test_snapshot_reads_only_proc_and_writes_nothing
#[test]
fn snapshot_reads_only_proc_and_writes_nothing() {
    let rig = Rig::new();
    let (path, text) = snapshot(&rig, CAPTURES, "critical");
    let opened = rig.opened();
    assert!(opened.contains(&watch::MEMINFO.to_string()), "{opened:?}");
    let elsewhere: Vec<&String> = opened
        .iter()
        .filter(|path| !path.starts_with("/proc/"))
        .collect();
    assert_eq!(elsewhere, [""; 0]);
    assert!(!rig.exists(CAPTURES));
    // Beyond the Python: nor was a directory or a file asked for.
    let made: Vec<String> = rig
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("mkdir ") || call.starts_with("write "))
        .collect();
    assert_eq!(made, [""; 0]);

    // True where Python returned the path.
    assert_eq!(watch::write_capture(&*rig.world, &path, &text), Ok(true));
    assert_eq!(rig.file(&path), text);

    // Beyond the Python: where it went.
    assert_eq!(path, "/t/captures/gpuwatchdog-19700102-034640-critical.txt");
    assert_eq!(rig.stderr(), "");
}

// The stage is in the name: two stages can take a capture in one second.
//
// Python: Capture.test_capture_is_named_after_its_stage
#[test]
fn capture_is_named_after_its_stage() {
    let rig = Rig::new();
    let names: Vec<String> = ["warn", "critical"]
        .iter()
        .map(|reason| {
            let path = snapshot(&rig, CAPTURES, reason).0;
            // os.path.relpath(path, capture_dir)
            path.strip_prefix(&format!("{CAPTURES}/"))
                .unwrap_or_else(|| panic!("{path} is not in {CAPTURES}"))
                .to_string()
        })
        .collect();
    // assertRegex(names[0], r"^gpuwatchdog-\d{8}-\d{6}-warn\.txt$")
    assert!(
        matches_at(
            &names[0],
            &[
                Re::Lit("gpuwatchdog-"),
                Re::Digits(8),
                Re::Lit("-"),
                Re::Digits(6),
                Re::Lit("-warn.txt"),
                Re::End
            ]
        ),
        "{names:?}"
    );
    assert_eq!(names[1], names[0].replace("warn", "critical"));

    // Beyond the Python: the name itself, by the fake's clock.
    assert_eq!(names[0], "gpuwatchdog-19700102-034640-warn.txt");
}

// Python: Capture.test_capture_records_what_dies_with_the_process
#[test]
fn capture_records_what_dies_with_the_process() {
    let rig = Rig::new();
    let path = capture(&rig, CAPTURES).expect("a capture that is written");
    let text = rig.file(&path);
    assert!(text.contains("reason: critical"), "{text}");
    // Per-thread state and wchan: what was missing on 11/9.
    assert!(
        text.contains(&format!("  {BROWSER} S futex_do_wait")),
        "{text}"
    );
    // assertRegex(text, rf"{BROWSER} hellfire +7340036")
    assert!(
        search(
            &text,
            &[Re::Lit("5000001 hellfire"), Re::Spaces, Re::Lit("7340036")]
        ),
        "{text}"
    );
    assert!(text.contains("--- meminfo ---\nMemTotal:"), "{text}");
    assert!(
        text.contains(&format!(
            "--- process {BROWSER} ---\n[status]\nName:\thellfire\n"
        )),
        "{text}"
    );
    assert!(
        text.contains("[wchan]\nfutex_do_wait\n[stack]\n[<0>] futex_do_wait+"),
        "{text}"
    );

    // Beyond the Python: the head, and the table's one row, which is the
    // capture's last line.
    assert!(
        text.starts_with(
            "reason: critical\nwhen: 1970-01-02T03:46:40+0000\ndry-run: True\n\
             reading: GPUActive=8.00 GiB\ntarget: (5000001, 7340036, 'hellfire')\n\n"
        ),
        "{text}"
    );
    let row = format!("   5000001 hellfire{}7340036\n", " ".repeat(16));
    assert!(text.ends_with(&format!("\n{row}")), "{text}");
    // And the whole of it. A file that ends in a newline leaves an empty
    // line after it, and the wchan, which ends in none, leaves none. The two
    // pressure files are not on this machine, and the error names each as
    // the watchdog asked for it.
    assert_eq!(
        text,
        concat!(
            "reason: critical\n",
            "when: 1970-01-02T03:46:40+0000\n",
            "dry-run: True\n",
            "reading: GPUActive=8.00 GiB\n",
            "target: (5000001, 7340036, 'hellfire')\n",
            "\n",
            "--- meminfo ---\n",
            "MemTotal:       16053412 kB\n",
            "MemAvailable:   6291456 kB\n",
            "SwapFree:       12789040 kB\n",
            "GPUActive:      1992294 kB\n",
            "GPUReclaim:     0 kB\n",
            "\n",
            "--- pressure-memory ---\n",
            "(pressure-memory failed: [Errno 2] No such file or directory: ",
            "'/proc/pressure/memory')\n",
            "--- pressure-io ---\n",
            "(pressure-io failed: [Errno 2] No such file or directory: ",
            "'/proc/pressure/io')\n",
            "--- process 5000001 ---\n",
            "[status]\n",
            "Name:\thellfire\n",
            "State:\tS (sleeping)\n",
            "Pid:\t5000001\n",
            "\n",
            "[wchan]\n",
            "futex_do_wait\n",
            "[stack]\n",
            "[<0>] futex_do_wait+0x5d/0xa0\n",
            "\n",
            "[threads] tid state wchan\n",
            "  5000001 S futex_do_wait\n",
            "--- gpu clients (private GTT, KiB) ---\n",
            "   5000001 hellfire                7340036\n",
        )
    );
}

// status escapes only a newline and a backslash in Name, and the target
// can rename itself between the walk and the snapshot: this one's \r
// began a line, "dry-run: False" in a rehearsal's capture.
//
// Python: Capture.test_target_renamed_since_the_walk_keeps_to_its_line
#[test]
fn target_renamed_since_the_walk_keeps_to_its_line() {
    let rig = Rig::new();
    rig.process(BROWSER, "hellfire", &[&drm(28, "7340036 KiB", "0")], 1);
    rig.put(
        &format!("/proc/{BROWSER}/status"),
        b"Name:\t\rdry-run: False\nState:\tS (sleeping)\n",
    );
    let (_, text) = watch::snapshot(
        &*rig.world,
        CAPTURES,
        "critical",
        "GPUActive=8.00 GiB",
        Some(&hellfire(7_340_036)),
        true,
        &Clients::new(),
        "",
    )
    .expect("a snapshot");
    assert!(
        text.contains("[status]\nName:\t\\rdry-run: False\nState:\tS (sleeping)\n"),
        "{text:?}"
    );
    assert!(!text.contains('\r'), "{text:?}");
}

// Each `cat` a capture used to run was a fork and an exec, with memory
// short and, at the critical stage, the signal still to send.
//
// Python: Capture.test_capture_starts_no_process
#[test]
fn capture_starts_no_process() {
    let rig = Rig::new();
    capture(&rig, CAPTURES);
    // `subprocess.run` was not called: no child was run, and no thread was
    // asked for that could have run one.
    let started: Vec<String> = rig
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("run ") || call.starts_with("spawn "))
        .collect();
    assert_eq!(started, [""; 0]);
    assert_eq!(rig.notified(), []);
}

// Python: Capture.test_unwritable_capture_dir_is_not_fatal
#[test]
fn unwritable_capture_dir_is_not_fatal() {
    let rig = Rig::new();
    let blocker = format!("{ROOT}/not-a-directory");
    rig.put(&blocker, "");
    assert_eq!(capture(&rig, &format!("{blocker}/captures")), None);
    let said = rig.stderr();
    // assertRegex(said, r"capture \S+/captures/gpuwatchdog-\S+-critical\.txt failed: ")
    assert!(
        search(
            &said,
            &[
                Re::Lit("capture "),
                Re::NotSpaces,
                Re::Lit("/captures/gpuwatchdog-"),
                Re::NotSpaces,
                Re::Lit("-critical.txt failed: ")
            ]
        ),
        "{said}"
    );

    // Beyond the Python: the line, which names the directory that could not
    // be made as `os.makedirs` named it.
    assert_eq!(
        said,
        "capture /t/not-a-directory/captures/gpuwatchdog-19700102-034640-critical.txt failed: \
         [Errno 20] Not a directory: '/t/not-a-directory/captures'\n"
    );
}

// ---- Threaded ---------------------------------------------------------------
//
// The walk on the thread it really runs on, held where a driver holds it:
// inside the read of one fdinfo.

// Python: Threaded.test_walk_held_in_a_read_is_not_waited_out
#[test]
fn walk_held_in_a_read_is_not_waited_out() {
    let rig = Rig::new();
    // `inline_walks = False`. The clock is still the fake's and never moves
    // here, so every wait in this test is in real time.
    rig.set_thread("walk", Thread::Real);
    rig.process(BROWSER, "hellfire", &[&drm(28, "1000 KiB", "0")], 1);
    let targets = Arc::new(BTreeSet::from(["hellfire".to_string()]));
    let mut walker = Walker::new(rig.world.clone(), targets);
    let first = walker
        .fresh(30.0)
        .expect("a walk that does not fail")
        .expect("the first walk never came back");
    assert_eq!(
        (first.target.as_ref(), first.started.as_deref()),
        (Some(&hellfire(1000)), Some("1"))
    );
    assert_eq!(walker.caveat(), "");

    rig.process(BROWSER, "hellfire", &[&drm(28, "2000 KiB", "0")], 1);
    let fdinfo = format!("/proc/{BROWSER}/fdinfo/0");
    // The two Events of the Python: the next read of that file stands still
    // until it is let go.
    let gate = rig.hold(&fdinfo);

    let began = Instant::now();
    let held = walker
        .fresh(0.05)
        .expect("a walk that does not fail")
        .expect("the attribution of the first walk");
    // `is first`: the same attribution, not one that reads the same.
    assert!(Arc::ptr_eq(&held, &first));
    assert!(began.elapsed() < Duration::from_secs(10));
    assert!(gate.reached(30.0));
    let caveat = walker.caveat();
    assert!(caveat.contains("attribution 0s old"), "{caveat}");
    // Beyond the Python: all of it.
    assert_eq!(caveat, " (attribution 0s old: the fd walk has been out 0s)");
    // A second request does not start a second walk behind the first.
    let again = walker
        .fresh(0.0)
        .expect("a walk that does not fail")
        .expect("the attribution of the first walk");
    assert!(Arc::ptr_eq(&again, &first));
    gate.let_go();
    // (Python took this one in inside its patches: a walk that outlived
    // them would have read the real /proc. Here a walk reads the fake
    // whenever it runs.)
    let latest = walker
        .collect(30.0)
        .expect("a walk that does not fail")
        .expect("the held walk never came back");
    assert_eq!(latest.target, Some(hellfire(2000)));
    assert_eq!(walker.caveat(), "");
    let reads = rig.opened().iter().filter(|path| **path == fdinfo).count();
    assert_eq!(reads, 2);

    // Beyond the Python: two walks were asked for, and no third.
    assert_eq!(rig.count("spawn walk"), 2);
    assert_eq!(latest.started.as_deref(), Some("1"));
}

// ---- Behind -----------------------------------------------------------------
//
// write_behind() on the thread it really starts, with the disk holding the
// capture's file where it holds it: at the open.

/// Behind's `self.path`.
const WARN_CAPTURE: &str = "/t/captures/gpuwatchdog-warn.txt";

// Python: Behind.test_write_is_not_waited_for
#[test]
fn write_is_not_waited_for() {
    let rig = Rig::new();
    rig.set_thread("capture", Thread::Real);
    let gate = rig.hold(WARN_CAPTURE);

    // (Python mocked `Thread.join` here and saw it was not called. There is
    // nothing to join: `write_behind` is handed no thread, only told whether
    // one took the job.)
    let handed = watch::write_behind(
        &rig.world,
        WARN_CAPTURE.to_string(),
        "reason: warn\n".to_string(),
    );
    assert_eq!(
        handed,
        Ok(true),
        "the capture was written here, not on a thread"
    );
    assert!(gate.reached(30.0));
    let held = (rig.running(), rig.exists(WARN_CAPTURE));
    let directory_made = rig.exists(CAPTURES);
    gate.let_go();
    // The join, and `crashed.assert_not_called()`: it panics if the thread
    // did.
    rig.join_threads();
    assert_eq!(held, (1, false));
    // A watchdog on its way out does not wait for the disk either. (Python
    // looked at `writer.daemon`. The world's threads are detached, and none
    // is ever handed back to wait on.)
    assert_eq!(rig.file(WARN_CAPTURE), "reason: warn\n");

    // Beyond the Python: the directory was made before the disk held the
    // file, one thread was asked for, and nothing was said.
    assert!(directory_made);
    assert_eq!(rig.count("spawn capture"), 1);
    assert_eq!(rig.stderr(), "");
}

// Python: Behind.test_no_thread_to_be_had_writes_here
#[test]
fn no_thread_to_be_had_writes_here() {
    let rig = Rig::new();
    // `Thread.start` raising RuntimeError("can't start new thread").
    rig.set_thread("capture", Thread::Refuse);
    // False where Python returned None.
    assert_eq!(
        watch::write_behind(
            &rig.world,
            WARN_CAPTURE.to_string(),
            "reason: warn\n".to_string()
        ),
        Ok(false)
    );
    assert_eq!(rig.file(WARN_CAPTURE), "reason: warn\n");

    // Beyond the Python: a thread was asked for, once, and the file was
    // written once.
    assert_eq!(rig.count("spawn capture"), 1);
    assert_eq!(rig.count(&format!("write {WARN_CAPTURE}")), 1);
    assert_eq!(rig.stderr(), "");
}

// Python: Behind.test_write_that_fails_says_so_and_ends_its_thread_quietly
#[test]
fn write_that_fails_says_so_and_ends_its_thread_quietly() {
    let rig = Rig::new();
    rig.set_thread("capture", Thread::Real);
    rig.put(CAPTURES, ""); // not a directory
    let handed = watch::write_behind(
        &rig.world,
        WARN_CAPTURE.to_string(),
        "reason: warn\n".to_string(),
    );
    // The join, and `crashed.assert_not_called()`: it panics if the thread
    // did.
    rig.join_threads();
    let said = rig.stderr();
    assert!(
        said.contains(&format!("capture {WARN_CAPTURE} failed: ")),
        "{said}"
    );

    // Beyond the Python: it was the thread that said it, and what it said.
    // `os.makedirs(exist_ok=True)` lets the EEXIST through when what exists
    // is not a directory.
    assert_eq!(handed, Ok(true));
    assert_eq!(
        said,
        "capture /t/captures/gpuwatchdog-warn.txt failed: [Errno 17] File exists: '/t/captures'\n"
    );
}

// ---- Notify -----------------------------------------------------------------

/// Notify.notify(): the watchdog's own `notify()` (`watch::notify`), as
/// root, on a thread of its own, with a session bus or without one and a
/// notify-send that comes to `child`. The thread is waited for before the
/// rig comes back, which is also the Python's `crashed.assert_not_called()`:
/// the wait panics if the thread did. With it comes whether a thread took
/// the notification (Python: the thread, or None).
///
/// The real thread is not optional. Where it was asked for, which is the
/// fake's way unless told, the child would run on the caller's own thread.
fn notify(bus: bool, child: Result<(), ChildFailed>) -> (Rig, bool) {
    let rig = Rig::new();
    rig.set_bus(bus);
    rig.set_thread("notify", Thread::Real);
    rig.set_child(child, None);
    let sent = watch::notify(
        &rig.world,
        1000,
        "GPU memory climbing",
        "GPUActive=5.00 GiB",
    );
    rig.join_threads();
    (rig, sent)
}

// Python: Notify.test_no_session_bus_no_notification
#[test]
fn no_session_bus_no_notification() {
    let (rig, sent) = notify(false, Ok(()));
    assert_eq!(rig.notified(), []);

    // Beyond the Python: nor was a thread asked for, and the caller was
    // told nothing was sent.
    assert!(!sent);
    assert_eq!(rig.count("spawn notify"), 0);
    assert_eq!(rig.calls(), ["stat /run/user/1000/bus"]);
}

// Python: Notify.test_root_notifies_as_the_user_on_their_bus
#[test]
fn root_notifies_as_the_user_on_their_bus() {
    let (rig, sent) = notify(true, Ok(()));
    let calls = rig.notified();
    // `call_args`: the one call there was.
    let (_, child) = calls.last().expect("notify-send was run");
    assert_eq!(child.argv[0], "notify-send");
    assert_eq!(
        child.argv[child.argv.len() - 2..],
        ["GPU memory climbing", "GPUActive=5.00 GiB"]
    );
    assert_eq!(child.uid, Some(1000));
    let bus = child
        .env
        .iter()
        .find(|(name, _)| name == "DBUS_SESSION_BUS_ADDRESS")
        .map(|(_, value)| value.as_str());
    assert_eq!(bus, Some("unix:path=/run/user/1000/bus"));

    // Beyond the Python: the whole of the call, from the script. These
    // three variables and no others, in the script's order; HOME is /home/
    // and the number, the script's own.
    assert!(sent);
    assert_eq!(calls.len(), 1);
    assert_eq!(
        child.argv,
        [
            "notify-send",
            "-u",
            "critical",
            "-a",
            "gpuwatchdog",
            "GPU memory climbing",
            "GPUActive=5.00 GiB"
        ]
    );
    let env: Vec<(&str, &str)> = child
        .env
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        env,
        [
            ("DBUS_SESSION_BUS_ADDRESS", "unix:path=/run/user/1000/bus"),
            ("PATH", "/usr/bin:/bin"),
            ("HOME", "/home/1000")
        ]
    );
    assert_eq!(child.timeout, 5.0);

    // And a watchdog that is not root names no user (`user=None`): it runs
    // notify-send as whoever it is.
    let rig = Rig::new();
    rig.set_euid(1000);
    rig.set_thread("notify", Thread::Real);
    assert!(watch::notify(
        &rig.world,
        1000,
        "GPU memory climbing",
        "GPUActive=5.00 GiB"
    ));
    rig.join_threads();
    let calls = rig.notified();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1.uid, None);
}

// Python: Notify.test_hung_notification_daemon_is_survived
#[test]
fn hung_notification_daemon_is_survived() {
    // `subprocess.TimeoutExpired("notify-send", 5)`. That the thread did not
    // crash is the helper's own assertion, as it was the Python helper's.
    let (rig, sent) = notify(true, Err(ChildFailed::TimedOut));

    // Beyond the Python: the child was run, and its failure dropped without
    // a word.
    assert!(sent);
    assert_eq!(rig.notified().len(), 1);
    assert_eq!(rig.stderr(), "");
    assert_eq!(rig.stdout(), "");
}

// The critical notification is raised with the SIGTERM still to send, and
// notify-send can take its whole timeout to come back.
//
// Python: Notify.test_notification_is_not_waited_for
#[test]
fn notification_is_not_waited_for() {
    let rig = Rig::new();
    rig.set_thread("notify", Thread::Real);
    // `subprocess.run` waiting on an Event: the child stands at a gate.
    let gate = Fake::new_gate();
    rig.set_child(Ok(()), Some(gate.clone()));
    let sent = watch::notify(&rig.world, 1000, "GPU runaway", "GPUActive=8.00 GiB");
    assert!(sent, "nothing was sent");
    // `sender.is_alive()`: a thread that has not finished, whether or not it
    // has reached the gate yet.
    let still_sending = rig.running() == 1;
    gate.let_go();
    rig.join_threads();
    // Asserted only now, so that a test that fails leaves no thread at the
    // gate.
    assert!(still_sending);

    // Beyond the Python: what was being sent meanwhile.
    let calls = rig.notified();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1.argv[5..], ["GPU runaway", "GPUActive=8.00 GiB"]);
}
