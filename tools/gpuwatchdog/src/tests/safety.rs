//! `Escalation`, third part (16): E33 to E48 of tools/test_gpuwatchdog.py.
//! The loop's safety rules: one stage per cooldown, the identity of a
//! target at each signal, a signal the kernel refuses, what a start says of
//! the machine and of the targets it was given, `--once`, and the memory
//! lock's place in a start.
//!
//! Each test keeps the Python test's assertions, in its order, and then pins
//! the exact values the Python left to a substring, a tolerance or "is not
//! empty". Those are marked "Beyond the Python": they were worked out from
//! the script by hand, so where one does not hold it is the Python
//! assertion that decides.

use super::support::*;
use crate::watch::Outcome;
use crate::world::{EPERM, OsError, Signal};

/// The first and the last line of a default start, at time 0. Between them
/// is what the start-up walk found, which depends on the test.
const LOCKED: &str = "memory locked";
const ARMED: &str = "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                     targets=['hellfire'], dry_run=False";

/// When each log line that is exactly `line` was said.
fn said_at(rig: &Rig, line: &str) -> Vec<f64> {
    rig.journal()
        .into_iter()
        .filter(|(_, message)| message == line)
        .map(|(at, _)| at)
        .collect()
}

// Python: Escalation.test_one_intervention_per_cooldown
#[test]
fn one_intervention_per_cooldown() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(|fake| {
        // relaunched_and_runs_away_again
        fake.exit(BROWSER);
        fake.process(OTHER, "hellfire", &[&drm(29, "7340036 KiB", "0")], 1);
        fake.ignore_term();
    });
    rig.watch(&[], 400.0);

    let (signals, sent_at) = (rig.signals(), rig.sent_at());
    assert_eq!(
        signals[..2],
        [(BROWSER, Signal::Term), (OTHER, Signal::Term)]
    );
    assert!(sent_at[1] - sent_at[0] >= 300.0, "{sent_at:?}");

    // Beyond the Python: the cooldown counts from the end of the first
    // stage, which is the look that found the browser gone (16.0 s), not
    // from its SIGTERM; and the relaunched browser, which ignores its own,
    // is killed after the grace.
    assert_eq!(
        signals,
        [
            (BROWSER, Signal::Term),
            (OTHER, Signal::Term),
            (OTHER, Signal::Kill)
        ]
    );
    assert_eq!(sent_at, [15.5, 316.0, 326.0]);
    assert_eq!(
        rig.logged("CRITICAL"),
        [
            "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) holding \
             7.00 GiB capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt",
            "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000003) holding \
             7.00 GiB capture=/t/captures/gpuwatchdog-19700102-035156-critical.txt",
        ]
    );
    assert_eq!(rig.logged_at("CRITICAL"), [15.5, 316.0]);
    assert_eq!(said_at(&rig, "hellfire(5000001) exited on SIGTERM"), [16.0]);
    assert_eq!(
        said_at(&rig, "hellfire(5000003) ignored SIGTERM for 10.0s; SIGKILL"),
        [326.0]
    );
    // Each stage that signalled cleared the warn hold with the rest, and
    // the plateau never ended, so it warned again 60 s after each: of the
    // relaunched browser, and then of nobody.
    assert_eq!(rig.logged_at("WARN "), [76.5, 386.5]);
    assert_eq!(
        rig.captured(),
        [
            "reason: critical",
            "reason: warn",
            "reason: critical",
            "reason: warn"
        ]
    );
}

// Python: Escalation.test_pid_recycled_before_sigterm_is_not_signalled
#[test]
fn pid_recycled_before_sigterm_is_not_signalled() {
    let rig = Rig::escalation();
    // The notification is raised between choosing the target and
    // signalling it, and at 20 s only the critical one has been raised.
    rig.on_notify(|fake| fake.process(BROWSER, "hellfire", &[&drm(29, "204800 KiB", "0")], 2));
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&[], 20.0);

    assert!(!rig.logged("CRITICAL").is_empty());
    assert_eq!(rig.signals(), []);
    // A stage that stands down still leaves its capture.
    assert_eq!(rig.captured(), ["reason: critical"]);

    // Beyond the Python: the stage said whom it had chosen, raised its one
    // notification, and then said why it sent nothing.
    assert_eq!(
        rig.logged("CRITICAL"),
        [
            "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) holding \
             7.00 GiB capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt"
        ]
    );
    assert_eq!(rig.logged_at("CRITICAL"), [15.5]);
    let notified = rig.notified();
    assert_eq!(notified.len(), 1);
    assert_eq!(notified[0].0, 15.5);
    assert_eq!(notified[0].1.argv[5], "GPU runaway: restarting hellfire");
    assert_eq!(
        said_at(
            &rig,
            "target 5000001 changed identity before signalling; standing down"
        ),
        [15.5]
    );
    // The capture is of the process the walk chose, read before the
    // notification: the newcomer of the same name holds 204800 KiB.
    let capture = rig.capture();
    assert!(
        capture.contains("\ntarget: (5000001, 7340036, 'hellfire')\n"),
        "{capture}"
    );
    assert!(
        capture.ends_with("\n   5000001 hellfire                7340036\n"),
        "{capture}"
    );
}

// Python: Escalation.test_target_whose_start_time_is_unreadable_is_not_signalled
#[test]
fn target_whose_start_time_is_unreadable_is_not_signalled() {
    let rig = Rig::escalation();
    rig.remove(&format!("/proc/{BROWSER}/stat"));
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&[], 120.0);

    assert!(!rig.logged("CRITICAL").is_empty());
    assert_eq!(rig.signals(), []);

    // Beyond the Python: one stage in the 120 s (the next is a cooldown
    // away), which named the target the walk chose and then stood down.
    assert_eq!(
        rig.logged("CRITICAL"),
        [
            "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) holding \
             7.00 GiB capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt"
        ]
    );
    assert_eq!(rig.logged_at("CRITICAL"), [15.5]);
    assert_eq!(
        said_at(
            &rig,
            "target 5000001 changed identity before signalling; standing down"
        ),
        [15.5]
    );
    // A stage that did not signal leaves the warn hold running.
    assert_eq!(rig.logged_at("WARN "), [60.5]);
    assert_eq!(rig.captured(), ["reason: critical", "reason: warn"]);
}

// Same comm, new start time: a comm check alone would kill the newcomer.
//
// Python: Escalation.test_pid_recycled_during_the_grace_is_not_killed
#[test]
fn pid_recycled_during_the_grace_is_not_killed() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(|fake| {
        // relaunched
        fake.meminfo(Some(1.9), 6.0);
        fake.process(BROWSER, "hellfire", &[&drm(29, "204800 KiB", "0")], 2);
    });
    rig.watch(&[], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);

    // Beyond the Python: the target was found gone at the grace loop's
    // first look, half a second after its SIGTERM.
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(said_at(&rig, "hellfire(5000001) exited on SIGTERM"), [16.0]);
    assert_eq!(rig.captured(), ["reason: critical"]);
}

// The monotonic clock counts from boot, so "never acted" and "never beat"
// must not be 0.0: that made the first --cooldown seconds of uptime a
// cooldown, and held the first heartbeat back to 30 minutes.
//
// Python: Escalation.test_runaway_just_after_boot
#[test]
fn runaway_just_after_boot() {
    let rig = Rig::escalation();
    rig.boot(20.0);
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert!(!rig.logged("alive:").is_empty());

    // Beyond the Python: the first reading beat, the hold ran its 15 s from
    // that reading, and the capture is named by a clock 35 s old.
    assert_eq!(rig.logged_at("alive:"), [0.5]);
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(
        rig.capture_names(),
        ["gpuwatchdog-19700101-000035-critical.txt"]
    );
}

// Python: Escalation.test_refused_signal_does_not_stop_the_watchdog
#[test]
fn refused_signal_does_not_stop_the_watchdog() {
    let rig = Rig::escalation();
    rig.refuse_kill(OsError::new(EPERM));
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&[], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert!(rig.captured().contains(&"reason: critical".to_string()));

    // Beyond the Python: what was said of the refusal, and the watchdog
    // going on to the warn stage of the same plateau.
    assert_eq!(
        said_at(
            &rig,
            "SIGTERM 5000001 failed: [Errno 1] Operation not permitted"
        ),
        [15.5]
    );
    assert_eq!(rig.captured(), ["reason: critical", "reason: warn"]);
    assert_eq!(rig.logged_at("WARN "), [60.5]);
}

// Only the SIGKILL is refused: the stage ends as it does when one is sent.
//
// Python: Escalation.test_refused_sigkill_does_not_stop_the_watchdog
#[test]
fn refused_sigkill_does_not_stop_the_watchdog() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    // refuse_the_next
    rig.on_term(|fake| fake.refuse_kill(OsError::new(EPERM)));
    rig.watch(&[], 40.0);

    assert_eq!(
        rig.signals(),
        [(BROWSER, Signal::Term), (BROWSER, Signal::Kill)]
    );
    assert!(!rig.logged(&format!("SIGKILL {BROWSER} failed")).is_empty());
    assert_eq!(rig.captured(), ["reason: critical"]);

    // Beyond the Python: the line, and when each thing was said and sent.
    assert_eq!(rig.sent_at(), [15.5, 25.5]);
    assert_eq!(
        said_at(&rig, "hellfire(5000001) ignored SIGTERM for 10.0s; SIGKILL"),
        [25.5]
    );
    assert_eq!(
        said_at(
            &rig,
            "SIGKILL 5000001 failed: [Errno 1] Operation not permitted"
        ),
        [25.5]
    );
}

// Python: Escalation.test_missing_ptrace_capability_is_announced
#[test]
fn missing_ptrace_capability_is_announced() {
    let rig = Rig::escalation();
    rig.process(OTHER, "systemd-resolve", &[], 1);
    rig.deny(&format!("/proc/{OTHER}/fdinfo"));
    rig.watch(&[], 1.0);

    let warnings = rig.logged("WARNING");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("CAP_SYS_PTRACE"), "{warnings:?}");

    // Beyond the Python: the line, and that it stands where the count of
    // DRM clients would have stood.
    assert_eq!(
        warnings[0],
        "WARNING: fdinfo unreadable for 1 processes (e.g. systemd-resolve(5000003)) -- their \
         GPU memory cannot be attributed. CAP_SYS_PTRACE is missing."
    );
    assert_eq!(rig.logged("attribution ok"), [""; 0]);
    assert_eq!(rig.logged("armed:"), [ARMED]);
}

// The journal makes an entry of each line: printed as it is, this name
// (15 bytes) wrote one that reads as the watchdog's heartbeat.
//
// Python: Escalation.test_name_in_a_log_line_keeps_to_it
#[test]
fn name_in_a_log_line_keeps_to_it() {
    let rig = Rig::escalation();
    rig.process(OTHER, b"x\nalive: forged", &[], 1);
    rig.deny(&format!("/proc/{OTHER}/fdinfo"));
    rig.watch(&[], 1.0);

    let warnings = rig.logged("WARNING");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains("(e.g. x\\nalive: forged(5000003))"),
        "{warnings:?}"
    );
    let broken: Vec<String> = rig
        .journal()
        .into_iter()
        .map(|(_, message)| message)
        .filter(|message| message.contains('\n'))
        .collect();
    assert_eq!(broken, [""; 0]);

    // Beyond the Python: the line, and the one heartbeat there was, which
    // is the watchdog's own.
    assert_eq!(
        warnings[0],
        "WARNING: fdinfo unreadable for 1 processes (e.g. x\\nalive: forged(5000003)) -- their \
         GPU memory cannot be attributed. CAP_SYS_PTRACE is missing."
    );
    assert_eq!(
        rig.logged("alive:"),
        ["alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire"]
    );
}

// A target is compared with the name as read, escapes and all. One that
// does not print never matched its own process, one with a backslash in
// it could match another (this one, a tab read as \t), one past 15 bytes
// never matches at all (Benutzeroberflä is 15 characters and 16 bytes),
// and an empty one matches each process whose name cannot be read: each
// is left out, and said so. 15 bytes, the most a comm holds, are a target.
//
// Python: Escalation.test_target_that_cannot_match_as_written_is_left_out_loudly
#[test]
fn target_that_cannot_match_as_written_is_left_out_loudly() {
    let rig = Rig::escalation();
    rig.process(OTHER, b"fire\tfox", &[&drm(29, "8388608 KiB", "0")], 1);
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(
        &[
            "--target",
            "hellfire",
            "--target",
            "fire\\tfox",
            "--target",
            "fire\tfox",
            "--target",
            "Isolated Web Con",
            "--target",
            "Isolated Web Co",
            "--target",
            "Benutzeroberflä",
            "--target",
            "€€€€€",
            "--target",
            "",
        ],
        120.0,
    );

    let warnings = rig.logged("WARNING");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].contains(
            "ignoring --target ['', 'Benutzeroberflä', 'Isolated Web Con', \
             'fire\\tfox', 'fire\\\\tfox']"
        ),
        "{warnings:?}"
    );
    let armed = rig.logged("armed");
    assert!(
        armed[0].contains("targets=['Isolated Web Co', 'hellfire', '€€€€€']"),
        "{armed:?}"
    );
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);

    // Beyond the Python: both lines whole, and the warning as the first
    // thing said, ahead of the lock's line. The bigger holder, whose name
    // reads as one of the targets left out, was passed over.
    assert_eq!(
        rig.journal()[..4],
        [
            (
                0.0,
                "WARNING: ignoring --target ['', 'Benutzeroberflä', 'Isolated Web Con', \
                 'fire\\tfox', 'fire\\\\tfox']: a target must be a name that prints, has no \
                 backslash and fits in the 15 bytes the kernel keeps of a name"
                    .to_string()
            ),
            (0.0, LOCKED.to_string()),
            (0.0, "attribution ok: 3 DRM clients visible".to_string()),
            (
                0.0,
                "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                 targets=['Isolated Web Co', 'hellfire', '€€€€€'], dry_run=False"
                    .to_string()
            ),
        ]
    );
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(said_at(&rig, "hellfire(5000001) exited on SIGTERM"), [16.0]);
}

// A name outside ASCII is a target like any other.
//
// Python: Escalation.test_target_outside_ascii_is_armed_and_signalled
#[test]
fn target_outside_ascii_is_armed_and_signalled() {
    let rig = Rig::escalation();
    rig.process(OTHER, "fenêtre", &[&drm(29, "8388608 KiB", "0")], 1);
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(|fake| {
        // quits
        fake.exit(OTHER);
        fake.meminfo(Some(1.9), 6.0);
    });
    rig.watch(&["--target", "hellfire", "--target", "fenêtre"], 120.0);

    assert_eq!(rig.logged("WARNING"), [""; 0]);
    assert_eq!(rig.signals(), [(OTHER, Signal::Term)]);

    // Beyond the Python: the name as it was armed, logged and notified, and
    // the bigger of the two allowlisted holders as the one chosen.
    assert_eq!(
        rig.logged("armed:"),
        [
            "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
             targets=['fenêtre', 'hellfire'], dry_run=False"
        ]
    );
    assert_eq!(
        rig.logged("CRITICAL"),
        [
            "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=fenêtre(5000003) holding \
             8.00 GiB capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt"
        ]
    );
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(said_at(&rig, "fenêtre(5000003) exited on SIGTERM"), [16.0]);
    let notified = rig.notified();
    assert_eq!(notified.len(), 1);
    assert_eq!(notified[0].1.argv[5], "GPU runaway: restarting fenêtre");
    assert_eq!(
        notified[0].1.argv[6],
        "GPUActive=8.00 GiB MemAvailable=1.00 GiB\n\
         fenêtre holds 8.0 GiB. Sending SIGTERM so the session is saved."
    );
}

// What the output cannot carry is printed as its escape: a print that
// raised, on a terminal or a journal stream that is not UTF-8, ended it.
//
// The Python test stood on `sys.stdout.reconfigure(errors="backslashreplace")`
// and an ASCII TextIOWrapper, and looked for `'fen\xeatre'` in the
// terminal's bytes. There is no output encoding here: a line is handed to
// the world as it is and written as its UTF-8 bytes, so no line can fail to
// encode and there is no escaped form to find. What is kept is the test's
// point: the line is printed whatever the name holds, and printing it does
// not end the run.
//
// Python: Escalation.test_once_on_an_ascii_terminal
#[test]
fn once_on_an_ascii_terminal() {
    let rig = Rig::escalation();
    rig.process(OTHER, "fenêtre", &[&drm(29, "8388608 KiB", "0")], 1);

    assert_eq!(
        rig.main(&["--once", "--target", "fenêtre"]),
        Outcome::Exit(0)
    );
    let stdout = rig.stdout();
    assert!(
        stdout.ends_with("largest target: (5000003, 8388608, 'fenêtre')\n"),
        "{stdout}"
    );

    // Beyond the Python: all that was printed, and nothing on stderr.
    assert_eq!(
        stdout,
        "GPUActive: 1.90 GiB\nMemAvailable: 6.00 GiB\n\
         largest target: (5000003, 8388608, 'fenêtre')\n"
    );
    assert_eq!(rig.stderr(), "");
}

// Before the first thread: once one has run, glibc's arenas put the
// address space past any small limit, and a walk is a thread.
//
// The Python test put a Mock in place of `lock_memory` and one in place of
// `gpu_clients`, each adding its name to one list. Here the fake keeps one
// list of every call that reached the machine.
//
// Python: Escalation.test_memory_is_locked_before_the_first_walk
#[test]
fn memory_is_locked_before_the_first_walk() {
    let rig = Rig::escalation();
    rig.watch(&[], 1.0);

    let calls = rig.calls();
    let first = |what: &str| calls.iter().position(|call| call.starts_with(what));
    let lock = first("lock_memory").expect("the lock was never asked for");
    let thread = first("spawn ").expect("no thread was ever asked for");
    let walk = first("list /proc").expect("/proc was never walked");
    assert!(lock < thread && lock < walk, "{calls:?}");
    assert_eq!(rig.count("lock_memory"), 1);
    assert_eq!(rig.logged("memory locked"), ["memory locked"]);

    // Beyond the Python: the lock is the first thing asked of the machine,
    // the walk's thread the second, and the walk's listing of /proc the
    // third. And the whole of what a healthy second says.
    assert_eq!(calls[..3], ["lock_memory", "spawn walk", "list /proc"]);
    assert_eq!(
        rig.journal(),
        [
            (0.0, LOCKED.to_string()),
            (0.0, "attribution ok: 2 DRM clients visible".to_string()),
            (0.0, ARMED.to_string()),
            (
                0.5,
                "alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire"
                    .to_string()
            ),
        ]
    );
}

// Python: Escalation.test_memory_that_cannot_be_locked_costs_only_a_line
#[test]
fn memory_that_cannot_be_locked_costs_only_a_line() {
    let rig = Rig::escalation();
    rig.set_lock(Some("Cannot allocate memory"));
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    let notes = rig.logged("note: memory not locked (Cannot allocate memory)");
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].contains("LimitMEMLOCK=infinity"), "{notes:?}");
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);

    // Beyond the Python: the line whole, as the first thing said and in
    // place of the other; one attempt at the lock; and the stage on time.
    assert_eq!(
        rig.journal()[..3],
        [
            (
                0.0,
                "note: memory not locked (Cannot allocate memory), so a stage may wait on the \
                 disk for its own code; the unit sets LimitMEMLOCK=infinity for this"
                    .to_string()
            ),
            (0.0, "attribution ok: 2 DRM clients visible".to_string()),
            (0.0, ARMED.to_string()),
        ]
    );
    assert_eq!(rig.logged(LOCKED), [""; 0]);
    assert_eq!(rig.count("lock_memory"), 1);
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(said_at(&rig, "hellfire(5000001) exited on SIGTERM"), [16.0]);
}

// Python: Escalation.test_boot_before_any_drm_client_is_not_a_warning
#[test]
fn boot_before_any_drm_client_is_not_a_warning() {
    let rig = Rig::escalation();
    rig.exit(BROWSER);
    rig.exit(COMPOSITOR);
    rig.process(OTHER, "systemd-resolve", &[], 1);
    rig.watch(&[], 1.0);

    assert_eq!(rig.logged("WARNING"), [""; 0]);

    // Beyond the Python: what is said instead, and the heartbeat of a
    // machine nobody holds anything on.
    assert_eq!(
        rig.journal(),
        [
            (0.0, LOCKED.to_string()),
            (
                0.0,
                "attribution ok: fdinfo readable, no DRM clients yet".to_string()
            ),
            (0.0, ARMED.to_string()),
            (
                0.5,
                "alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=none".to_string()
            ),
        ]
    );
}

// Python: Escalation.test_once_prints_a_reading_and_exits
#[test]
fn once_prints_a_reading_and_exits() {
    let rig = Rig::escalation();

    assert_eq!(rig.main(&["--once"]), Outcome::Exit(0));
    let stdout = rig.stdout();
    assert!(stdout.contains("GPUActive: 1.90 GiB"), "{stdout}");
    assert!(stdout.contains("hellfire"), "{stdout}");
    assert_eq!(rig.count("lock_memory"), 0);

    // Beyond the Python: three lines with no time stamp; and the machine
    // was only read: no thread, no sleep, nothing made, written or run.
    assert_eq!(
        stdout,
        "GPUActive: 1.90 GiB\nMemAvailable: 6.00 GiB\n\
         largest target: (5000001, 7340036, 'hellfire')\n"
    );
    assert_eq!(rig.stderr(), "");
    assert_eq!(rig.elapsed(), 0.0);
    let calls = rig.calls();
    let beyond_reading: Vec<&String> = calls
        .iter()
        .filter(|call| {
            !(call.starts_with("read ") || call.starts_with("list ") || call.starts_with("stat "))
        })
        .collect();
    assert!(beyond_reading.is_empty(), "{beyond_reading:?}");
}
