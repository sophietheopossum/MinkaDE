//! `Escalation`, first part (16): E01 to E04 and E07 to E18 of
//! tools/test_gpuwatchdog.py.
//!
//! The loop, at the script's defaults. The compositor holds more than the
//! browser throughout, so every signal asserted here is also a check that the
//! biggest holder was passed over for the allowlisted one.
//!
//! Each test keeps the script's test under its name: the same machine, the
//! same run, and its assertions in their order. What follows "Beyond the
//! Python" in a test is what the script's test left to a tolerance, a
//! substring or a pattern, pinned to the value the script gives on this
//! machine: its clock starts at 100000 s, which the wall clock reads as
//! 1970-01-02T03:46:40 UTC, a reading is taken every half second, and every
//! time here is exact in binary.

use super::support::*;
use crate::world::Signal;

/// The whole of what a run said: the three lines of its start, with
/// `clients` DRM clients on the machine, and then `rest`.
fn journal_of(clients: usize, rest: &[(f64, &str)]) -> Vec<(f64, String)> {
    let mut journal = vec![
        (0.0, "memory locked".to_string()),
        (
            0.0,
            format!("attribution ok: {clients} DRM clients visible"),
        ),
        (
            0.0,
            "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
             targets=['hellfire'], dry_run=False"
                .to_string(),
        ),
    ];
    journal.extend(rest.iter().map(|(at, line)| (*at, line.to_string())));
    journal
}

/// The file a log line names: the script's tests'
/// `line.partition("capture=")[2].split()[0]`.
#[track_caller]
fn file_named(line: &str) -> &str {
    line.split_once("capture=")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .unwrap_or_else(|| panic!("no capture is named in {line:?}"))
}

/// The script's tests' `rf"{COMPOSITOR} shoji_wm +9437188\n"`: the
/// compositor's row of a capture's table.
const COMPOSITOR_ROW: [Re<'static>; 3] = [
    Re::Lit("5000002 shoji_wm"),
    Re::Spaces,
    Re::Lit("9437188\n"),
];

/// Where `call` first is among the calls that reached the machine.
#[track_caller]
fn position(calls: &[String], call: &str) -> usize {
    calls
        .iter()
        .position(|made| made == call)
        .unwrap_or_else(|| panic!("{call:?} was never made: {calls:#?}"))
}

/// The whole of a capture that has the browser as its target, on the machine
/// `Rig::escalation()` makes. The tabs are the kernel's, in `status`. The two
/// `failed` lines are there because this machine has no /proc/pressure (the
/// script's suite had them too, naming its temp dir). A row of the table is
/// `"  {pid:>8} {comm:<20} {kib:>10}"`: three spaces before a 7-digit PID,
/// and 16 between an 8-letter name and a 7-digit size.
fn capture_of_the_browser(
    reason: &str,
    when: &str,
    reading: &str,
    available: u64,
    gpu_active: u64,
) -> String {
    format!(
        concat!(
            "reason: {reason}\n",
            "when: {when}\n",
            "dry-run: False\n",
            "reading: {reading}\n",
            "target: (5000001, 7340036, 'hellfire')\n",
            "\n",
            "--- meminfo ---\n",
            "MemTotal:       16053412 kB\n",
            "MemAvailable:   {available} kB\n",
            "SwapFree:       12789040 kB\n",
            "GPUActive:      {gpu_active} kB\n",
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
            "   5000002 shoji_wm                9437188\n",
            "   5000001 hellfire                7340036\n",
        ),
        reason = reason,
        when = when,
        reading = reading,
        available = available,
        gpu_active = gpu_active,
    )
}

// The first reading's heartbeat, on a machine whose browser holds its 7 GiB:
// above both lines, and above the warn line alone.
const ALIVE_8_1: &str = "alive: GPUActive=8.00 GiB MemAvailable=1.00 GiB held=7.00 GiB by hellfire";
const ALIVE_5_6: &str = "alive: GPUActive=5.00 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire";

/// The critical stage's line when it is reached at the first moment it can
/// be, 15.5 s into a run that began above both lines.
const CRITICAL_AT_15_5: &str = "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB \
     target=hellfire(5000001) holding 7.00 GiB \
     capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt";

// Python: Escalation.test_healthy_desktop_is_left_alone
#[test]
fn healthy_desktop_is_left_alone() {
    let rig = Rig::escalation();
    rig.watch(&[], 3600.0);

    assert_eq!(rig.signals(), []);
    assert_eq!(rig.captured(), [""; 0]);
    // notify.assert_not_called()
    assert!(rig.notified().is_empty());
    // Silent when healthy must still be distinguishable from dead.
    assert!(!rig.logged("alive:").is_empty());

    // Beyond the Python: the whole of what was said, and when. The first
    // reading beats, and then one in every 1800 s.
    assert_eq!(rig.logged_at("alive:"), [0.5, 1800.5]);
    let alive = "alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire";
    assert_eq!(
        rig.journal(),
        journal_of(2, &[(0.5, alive), (1800.5, alive)])
    );
    // The Python's `notify` was a Mock that was never called. Here the real
    // one would have looked for the session bus first, and asked for a
    // thread.
    assert_eq!(rig.count("stat /run/user/1000/bus"), 0);
    assert_eq!(rig.count("spawn notify"), 0);
    // Below the warn line nothing is walked but for a heartbeat: the walk
    // of the start and one for each of the two.
    assert_eq!(rig.count("spawn walk"), 3);
    assert_eq!(rig.elapsed(), 3600.5);
    assert_eq!(rig.stderr(), "");
}

// Python: Escalation.test_kernel_without_gpuactive_idles
#[test]
fn kernel_without_gpuactive_idles() {
    let rig = Rig::escalation();
    rig.meminfo(None, 1.0);
    rig.watch(&[], 600.0);

    assert_eq!(rig.signals(), []);

    // Beyond the Python: the three lines of the start and no more. There is
    // no `alive:` line: the heartbeat comes after the look for GPUActive.
    assert_eq!(rig.journal(), journal_of(2, &[]));
    assert_eq!(rig.captured(), [""; 0]);
    assert!(rig.notified().is_empty());
    assert_eq!(rig.count("spawn walk"), 1);
    assert_eq!(rig.elapsed(), 600.5);
    assert_eq!(rig.stderr(), "");
}

// Python: Escalation.test_plateau_warns_once_after_the_hold
#[test]
fn plateau_warns_once_after_the_hold() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.watch(&[], 600.0);

    let warned = rig.logged_at("WARN ");
    assert_eq!(warned.len(), 1);
    assert_near(warned[0], 60.0, 1.0);
    assert_eq!(rig.captured(), ["reason: warn"]);
    assert_eq!(rig.notified().len(), 1);
    assert_eq!(rig.signals(), []);
    // What the warn capture is for: who holds the memory and what its
    // threads are doing, beside everything else that holds some.
    let text = rig.capture();
    assert!(text.contains("\ndry-run: False\n"), "{text}");
    assert!(
        text.contains(&format!("\ntarget: ({BROWSER}, 7340036, 'hellfire')\n")),
        "{text}"
    );
    assert!(
        text.contains(&format!("  {BROWSER} S futex_do_wait\n")),
        "{text}"
    );
    // assertRegex(text, rf"{COMPOSITOR} shoji_wm +9437188\n")
    assert!(search(&text, &COMPOSITOR_ROW), "{text}");

    // Beyond the Python: the hold is 60 s from the first reading, at 0.5 s.
    assert_eq!(warned, [60.5]);
    // The pattern's row, as it is.
    assert!(
        text.contains("\n   5000002 shoji_wm                9437188\n"),
        "{text}"
    );
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (0.5, ALIVE_5_6),
                (
                    60.5,
                    "WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB \
                     target=(5000001, 7340036, 'hellfire') \
                     capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
                ),
            ]
        )
    );
    // notify(1000, "GPU memory climbing", ...)
    let (at, sent) = &rig.notified()[0];
    assert_eq!(*at, 60.5);
    assert_eq!(sent.argv[5], "GPU memory climbing");
    assert_eq!(
        sent.argv[6],
        "GPUActive=5.00 GiB MemAvailable=6.00 GiB\nHolding: hellfire"
    );
    // The capture, whole.
    assert_eq!(
        rig.capture_names(),
        ["gpuwatchdog-19700102-034740-warn.txt"]
    );
    assert_eq!(
        text,
        capture_of_the_browser(
            "warn",
            "1970-01-02T03:47:40+0000",
            "GPUActive=5.00 GiB MemAvailable=6.00 GiB",
            6_291_456,
            5_242_880,
        )
    );
    assert_eq!(rig.stderr(), "");
}

// The capture that says who holds the memory when no allowlisted process
// does is the one most worth having.
//
// Python: Escalation.test_warn_with_no_allowlisted_holder_still_leaves_its_capture
#[test]
fn warn_with_no_allowlisted_holder_still_leaves_its_capture() {
    let rig = Rig::escalation();
    rig.exit(BROWSER);
    rig.meminfo(Some(5.0), 6.0);
    rig.watch(&[], 70.0);

    assert_eq!(rig.captured(), ["reason: warn"]);
    let text = rig.capture();
    assert!(text.contains("target: None\n"), "{text}");
    // assertRegex(text, rf"{COMPOSITOR} shoji_wm +9437188\n")
    assert!(search(&text, &COMPOSITOR_ROW), "{text}");

    // Beyond the Python: what was said, with nobody named in it.
    assert_eq!(
        rig.journal(),
        journal_of(
            1,
            &[
                (
                    0.5,
                    "alive: GPUActive=5.00 GiB MemAvailable=6.00 GiB held=none"
                ),
                (
                    60.5,
                    "WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB target=None \
                     capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
                ),
            ]
        )
    );
    assert_eq!(rig.notified().len(), 1);
    assert_eq!(
        rig.notified()[0].1.argv[6],
        "GPUActive=5.00 GiB MemAvailable=6.00 GiB\nHolding: unknown"
    );
    // The capture has its head, no section for a process, and ends with the
    // table's one row.
    assert!(
        text.starts_with(concat!(
            "reason: warn\n",
            "when: 1970-01-02T03:47:40+0000\n",
            "dry-run: False\n",
            "reading: GPUActive=5.00 GiB MemAvailable=6.00 GiB\n",
            "target: None\n",
            "\n",
            "--- meminfo ---\n",
        )),
        "{text}"
    );
    assert!(!text.contains("--- process"), "{text}");
    assert!(
        text.ends_with(concat!(
            "'/proc/pressure/io')\n",
            "--- gpu clients (private GTT, KiB) ---\n",
            "   5000002 shoji_wm                9437188\n",
        )),
        "{text}"
    );
    assert_eq!(rig.signals(), []);
    assert_eq!(rig.stderr(), "");
}

// Python: Escalation.test_dip_below_the_line_restarts_the_hold
#[test]
fn dip_below_the_line_restarts_the_hold() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.at(50.0, |fake| fake.meminfo(Some(3.9), 6.0));
    rig.at(51.0, |fake| fake.meminfo(Some(5.0), 6.0));
    rig.watch(&[], 100.0);

    assert_eq!(rig.logged("WARN "), [""; 0]);

    // Beyond the Python: nothing was said after the first heartbeat, and
    // nothing done. The hold began again at 51 s and would have ended at
    // 111 s, past the end of this run.
    assert_eq!(rig.journal(), journal_of(2, &[(0.5, ALIVE_5_6)]));
    assert_eq!(rig.captured(), [""; 0]);
    assert!(rig.notified().is_empty());
    assert_eq!(rig.signals(), []);
    assert_eq!(rig.elapsed(), 100.5);
}

// Python: Escalation.test_critical_needs_low_memavailable_too
#[test]
fn critical_needs_low_memavailable_too() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 6.0);
    rig.watch(&[], 600.0);

    assert_eq!(rig.logged("CRITICAL"), [""; 0]);
    assert_eq!(rig.signals(), []);

    // Beyond the Python: above the warn line all the same, so one WARN.
    assert_eq!(rig.logged_at("WARN "), [60.5]);
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (
                    0.5,
                    "alive: GPUActive=8.00 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire"
                ),
                (
                    60.5,
                    "WARN GPUActive=8.00 GiB MemAvailable=6.00 GiB \
                     target=(5000001, 7340036, 'hellfire') \
                     capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
                ),
            ]
        )
    );
    assert_eq!(rig.captured(), ["reason: warn"]);
    assert_eq!(rig.stderr(), "");
}

// Python: Escalation.test_runaway_gets_sigterm_and_time_to_save
#[test]
fn runaway_gets_sigterm_and_time_to_save() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_near(rig.sent_at()[0], 15.0, 1.0);
    assert_eq!(rig.captured(), ["reason: critical"]);

    // Beyond the Python: the hold is 15 s from the first reading, and the
    // grace loop's first look, half a second on, finds the browser gone.
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(rig.logged_at("hellfire(5000001) exited on SIGTERM"), [16.0]);
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (0.5, ALIVE_8_1),
                (15.5, CRITICAL_AT_15_5),
                (16.0, "hellfire(5000001) exited on SIGTERM"),
            ]
        )
    );
    assert_eq!(
        rig.capture_names(),
        ["gpuwatchdog-19700102-034655-critical.txt"]
    );
    let (at, sent) = &rig.notified()[0];
    assert_eq!(*at, 15.5);
    assert_eq!(sent.argv[5], "GPU runaway: restarting hellfire");
    assert_eq!(
        sent.argv[6],
        "GPUActive=8.00 GiB MemAvailable=1.00 GiB\n\
         hellfire holds 7.0 GiB. Sending SIGTERM so the session is saved."
    );
    assert_eq!(rig.notified().len(), 1);
    assert_eq!(rig.stderr(), "");
}

// Python: Escalation.test_ignored_sigterm_gets_sigkill_after_the_grace
#[test]
fn ignored_sigterm_gets_sigkill_after_the_grace() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&[], 120.0);

    assert_eq!(
        rig.signals(),
        [(BROWSER, Signal::Term), (BROWSER, Signal::Kill)]
    );
    let sent_at = rig.sent_at();
    assert_near(sent_at[1] - sent_at[0], 10.0, 1.0);

    // Beyond the Python: the grace is 10 s to the reading. And the plateau
    // goes on with nobody to name: a new hold from 26 s, so a WARN at 86 s,
    // and no second critical stage inside the cooldown.
    assert_eq!(sent_at, [15.5, 25.5]);
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (0.5, ALIVE_8_1),
                (15.5, CRITICAL_AT_15_5),
                (25.5, "hellfire(5000001) ignored SIGTERM for 10.0s; SIGKILL"),
                (
                    86.0,
                    "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB target=None \
                     capture=/t/captures/gpuwatchdog-19700102-034806-warn.txt"
                ),
            ]
        )
    );
    assert_eq!(rig.captured(), ["reason: critical", "reason: warn"]);
    assert_eq!(
        rig.capture_names(),
        [
            "gpuwatchdog-19700102-034655-critical.txt",
            "gpuwatchdog-19700102-034806-warn.txt"
        ]
    );
    assert_eq!(rig.stderr(), "");
}

// What a capture records dies with the target, so it is read ahead of the
// SIGTERM: the browser is gone by the time the file is written.
//
// Python: Escalation.test_capture_is_read_before_the_sigterm_and_written_after
#[test]
fn capture_is_read_before_the_sigterm_and_written_after() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(rig.on_disk(), [None]);
    let text = rig.capture();
    assert!(text.contains("reason: critical"), "{text}");
    assert!(
        text.contains(&format!("  {BROWSER} S futex_do_wait")),
        "{text}"
    );

    // Beyond the Python: the capture, whole. All of it is the machine of
    // before the signal: 8 GiB and 1 GiB, where the files said 1.9 and 6 by
    // the time it was written, and a process that was no longer there.
    assert_eq!(
        text,
        capture_of_the_browser(
            "critical",
            "1970-01-02T03:46:55+0000",
            "GPUActive=8.00 GiB MemAvailable=1.00 GiB",
            1_048_576,
            8_388_608,
        )
    );
    // And the order itself: read, signal, directory, file.
    let calls = rig.calls();
    let read = position(&calls, "read /proc/5000001/status");
    let term = position(&calls, "kill 5000001 Term");
    let made = position(&calls, "mkdir /t/captures");
    let written = position(
        &calls,
        "write /t/captures/gpuwatchdog-19700102-034655-critical.txt",
    );
    assert!(
        read < term && term < made && made < written,
        "{read} {term} {made} {written}"
    );
    assert_eq!(rig.stderr(), "");
}

// A target that ignores the SIGTERM is still there to be read at the
// SIGKILL, but not as the stage found it.
//
// Python: Escalation.test_capture_of_a_target_that_ignores_sigterm_is_from_before_it
#[test]
fn capture_of_a_target_that_ignores_sigterm_is_from_before_it() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(|fake| {
        fake.put(&format!("/proc/{BROWSER}/task/{BROWSER}/wchan"), "do_exit");
    });
    rig.watch(&[], 40.0);

    assert_eq!(
        rig.signals(),
        [(BROWSER, Signal::Term), (BROWSER, Signal::Kill)]
    );
    let text = rig.capture();
    assert!(
        text.contains(&format!("  {BROWSER} S futex_do_wait")),
        "{text}"
    );

    // Beyond the Python: nothing of what the target became is in it, and
    // all of what it was is.
    assert!(!text.contains("do_exit"), "{text}");
    assert_eq!(
        text,
        capture_of_the_browser(
            "critical",
            "1970-01-02T03:46:55+0000",
            "GPUActive=8.00 GiB MemAvailable=1.00 GiB",
            1_048_576,
            8_388_608,
        )
    );
    assert_eq!(rig.sent_at(), [15.5, 25.5]);
    // Neither signal found a capture directory: the file came after both.
    assert_eq!(rig.on_disk(), [None, None]);
}

// A run that ends inside the grace leaves the stage by a stop (by an
// exception in the script, whose test gave this one its name), with the
// SIGTERM sent and the SIGKILL not: the capture is written all the same.
//
// Python: Escalation.test_stage_left_by_an_exception_still_leaves_its_capture
#[test]
fn stage_left_by_an_exception_still_leaves_its_capture() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&[], 20.0); // the stop comes out of the grace loop's sleep

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(rig.captured(), ["reason: critical"]);

    // Beyond the Python: the SIGTERM went at 15.5 s and the run ended at
    // the grace loop's tenth sleep, with no verdict on the target said.
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(rig.elapsed(), 20.5);
    assert_eq!(
        rig.journal(),
        journal_of(2, &[(0.5, ALIVE_8_1), (15.5, CRITICAL_AT_15_5)])
    );
    // The file was the last thing done, after the stop.
    let calls = rig.calls();
    assert_eq!(
        calls.last().map(String::as_str),
        Some("write /t/captures/gpuwatchdog-19700102-034655-critical.txt")
    );
    assert_eq!(rig.on_disk(), [None]);
    assert_eq!(
        rig.capture(),
        capture_of_the_browser(
            "critical",
            "1970-01-02T03:46:55+0000",
            "GPUActive=8.00 GiB MemAvailable=1.00 GiB",
            1_048_576,
            8_388_608,
        )
    );
    assert_eq!(rig.stderr(), "");
}

// The capture's file is the one step of a stage that waits on the disk, and
// it used to come first: a disk that held it for 30 s sent the SIGTERM 30 s
// late.
//
// Python: Escalation.test_stalled_disk_does_not_hold_the_signals_back
#[test]
fn stalled_disk_does_not_hold_the_signals_back() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.set_disk_stall(30.0);
    rig.watch(&[], 40.0);

    assert_eq!(
        rig.signals(),
        [(BROWSER, Signal::Term), (BROWSER, Signal::Kill)]
    );
    let sent_at = rig.sent_at();
    assert_near(sent_at[0], 15.0, 1.0);
    assert_near(sent_at[1], 25.0, 1.0);
    assert_eq!(rig.on_disk(), [None, None]);
    assert_eq!(rig.captured(), ["reason: critical"]);
    // The CRITICAL line named the file 10 s before it was written.
    let names = rig.capture_names();
    assert_eq!(names.len(), 1);
    let critical = rig.logged("CRITICAL");
    assert!(
        critical[0].contains(&format!("capture={CAPTURES}/{}", names[0])),
        "{critical:?}"
    );

    // Beyond the Python: the whole of what was said, and when.
    assert_eq!(sent_at, [15.5, 25.5]);
    assert_eq!(names, ["gpuwatchdog-19700102-034655-critical.txt"]);
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (0.5, ALIVE_8_1),
                (15.5, CRITICAL_AT_15_5),
                (25.5, "hellfire(5000001) ignored SIGTERM for 10.0s; SIGKILL"),
            ]
        )
    );
    // The write began at 25.5 s and the disk held it for 30: the run ended
    // at the first sleep after it.
    assert_eq!(rig.elapsed(), 56.0);
    let (at, sent) = &rig.notified()[0];
    assert_eq!(*at, 15.5);
    assert_eq!(sent.argv[5], "GPU runaway: restarting hellfire");
    assert_eq!(
        sent.argv[6],
        "GPUActive=8.00 GiB MemAvailable=1.00 GiB\n\
         hellfire holds 7.0 GiB. Sending SIGTERM so the session is saved."
    );
    assert_eq!(rig.stderr(), "");
}

// The log has named the file by the time its write fails, so the failure
// is a line of its own that names it too, and it costs neither signal.
//
// Python: Escalation.test_capture_that_cannot_be_written_costs_no_signal
#[test]
fn capture_that_cannot_be_written_costs_no_signal() {
    let rig = Rig::escalation();
    let blocker = format!("{ROOT}/not-a-directory");
    rig.put(&blocker, "");
    rig.meminfo(Some(8.0), 1.0);
    // The later --capture-dir wins. What the script's test took from a
    // redirected stderr is the fake's stderr here.
    rig.watch(&["--capture-dir", &format!("{blocker}/captures")], 40.0);

    assert_eq!(
        rig.signals(),
        [(BROWSER, Signal::Term), (BROWSER, Signal::Kill)]
    );
    let critical = rig.logged("CRITICAL");
    assert_eq!(critical.len(), 1, "{critical:?}");
    let named = file_named(&critical[0]);
    let said = rig.stderr();
    assert!(
        said.contains(&format!("capture {named} failed: ")),
        "{said}"
    );

    // Beyond the Python: the line, whole and alone. The path in the error
    // is the directory that could not be made, not the file.
    assert_eq!(
        critical[0],
        "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) \
         holding 7.00 GiB \
         capture=/t/not-a-directory/captures/gpuwatchdog-19700102-034655-critical.txt"
    );
    assert_eq!(
        said,
        "capture /t/not-a-directory/captures/gpuwatchdog-19700102-034655-critical.txt \
         failed: [Errno 20] Not a directory: '/t/not-a-directory/captures'\n"
    );
    assert_eq!(rig.sent_at(), [15.5, 25.5]);
    // The directory was tried once, after the second signal, and with none
    // made no file was tried.
    let calls = rig.calls();
    assert_eq!(rig.count("mkdir /t/not-a-directory/captures"), 1);
    assert!(
        position(&calls, "kill 5000001 Kill")
            < position(&calls, "mkdir /t/not-a-directory/captures")
    );
    assert!(
        !calls.iter().any(|call| call.starts_with("write ")),
        "{calls:#?}"
    );
    assert_eq!(rig.captured(), [""; 0]);
    assert_eq!(rig.elapsed(), 40.5);
}

// The warn stage's capture was written from the loop, which took no
// reading until the disk let go of the file. With the critical line
// crossed 50 s in and that write held for 30 s, the SIGTERM went out at
// 91 s where 65 s was due.
//
// Python: Escalation.test_stalled_disk_at_the_warn_stage_does_not_stop_the_readings
#[test]
fn stalled_disk_at_the_warn_stage_does_not_stop_the_readings() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.at(50.0, |fake| fake.meminfo(Some(8.0), 1.0));
    rig.set_disk_stall(30.0);
    rig.on_term(quits);
    rig.watch(&[], 140.0);

    let warned = rig.logged_at("WARN ");
    assert_eq!(warned.len(), 1);
    assert_near(warned[0], 60.0, 1.0);
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_near(rig.sent_at()[0], 65.0, 1.0);
    // Neither capture was on the disk yet, and both are in the end.
    assert_eq!(rig.on_disk(), [None]);
    assert_eq!(rig.captured(), ["reason: warn", "reason: critical"]);
    // The WARN line named its file before it was written.
    let names = rig.capture_names();
    let warn = rig.logged("WARN ");
    assert_eq!(
        file_named(&warn[0]),
        format!("{CAPTURES}/{}", names.iter().min().unwrap())
    );

    // Beyond the Python: the times to the reading, and the names.
    assert_eq!(warned, [60.5]);
    assert_eq!(rig.sent_at(), [65.0]);
    assert_eq!(
        names,
        [
            "gpuwatchdog-19700102-034740-warn.txt",
            "gpuwatchdog-19700102-034745-critical.txt"
        ]
    );
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (0.5, ALIVE_5_6),
                (
                    60.5,
                    "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                     target=(5000001, 7340036, 'hellfire') \
                     capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
                ),
                (
                    65.0,
                    "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                     target=hellfire(5000001) holding 7.00 GiB \
                     capture=/t/captures/gpuwatchdog-19700102-034745-critical.txt"
                ),
                (65.5, "hellfire(5000001) exited on SIGTERM"),
            ]
        )
    );
    let notified: Vec<f64> = rig.notified().iter().map(|(at, _)| *at).collect();
    assert_eq!(notified, [60.5, 65.0]);
    // The warn capture was handed over first and landed last: the disk had
    // it until 90.5 s, and the first sleep past that is the one after the
    // critical capture's own 30 s, from 65.5 s to 95.5 s.
    let written: Vec<String> = rig
        .opened()
        .into_iter()
        .filter(|path| path.starts_with(CAPTURES))
        .collect();
    assert_eq!(
        written,
        [
            "/t/captures/gpuwatchdog-19700102-034745-critical.txt",
            "/t/captures/gpuwatchdog-19700102-034740-warn.txt"
        ]
    );
    assert_eq!(rig.elapsed(), 140.5);
    assert_eq!(rig.stderr(), "");
}

// With no thread to be had the warn capture is written from the loop, as
// it used to be: the one corner where the disk can still hold a SIGTERM
// back. The WARN line and the notification go out ahead of the write.
//
// Python: Escalation.test_no_thread_for_the_warn_capture_writes_it_last_from_the_loop
#[test]
fn no_thread_for_the_warn_capture_writes_it_last_from_the_loop() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.at(50.0, |fake| fake.meminfo(Some(8.0), 1.0));
    rig.set_disk_stall(30.0);
    rig.on_term(quits);
    // The script's test put the real write_behind() back and made
    // Thread.start raise. Here the real one always runs, and the machine
    // has no thread for it. The time of each notification is kept by the
    // fake, where the script's test hung a recorder on its Mock.
    rig.set_thread("capture", Thread::Refuse);
    rig.watch(&[], 140.0);

    let warned = rig.logged_at("WARN ");
    assert_eq!(warned.len(), 1);
    assert_near(warned[0], 60.0, 1.0);
    let notified_at: Vec<f64> = rig.notified().iter().map(|(at, _)| *at).collect();
    assert_near(notified_at[0], 60.0, 1.0);
    assert_near(rig.sent_at()[0], 91.0, 1.0);
    assert_eq!(rig.captured(), ["reason: warn", "reason: critical"]);

    // Beyond the Python: the times to the reading. The write began at
    // 60.5 s and held the loop to 90.5 s, so the reading that found the
    // critical hold long over is the one at 91 s.
    assert_eq!(warned, [60.5]);
    assert_eq!(notified_at, [60.5, 91.0]);
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(rig.sent_at(), [91.0]);
    // This time the warn capture was on the disk when the signal went.
    assert_eq!(rig.on_disk(), [Some(vec!["reason: warn".to_string()])]);
    assert_eq!(
        rig.capture_names(),
        [
            "gpuwatchdog-19700102-034740-warn.txt",
            "gpuwatchdog-19700102-034811-critical.txt"
        ]
    );
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (0.5, ALIVE_5_6),
                (
                    60.5,
                    "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                     target=(5000001, 7340036, 'hellfire') \
                     capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
                ),
                (
                    91.0,
                    "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                     target=hellfire(5000001) holding 7.00 GiB \
                     capture=/t/captures/gpuwatchdog-19700102-034811-critical.txt"
                ),
                (91.5, "hellfire(5000001) exited on SIGTERM"),
            ]
        )
    );
    // A thread was asked for once, for the warn capture, and the file was
    // written after the notification had been sent.
    let calls = rig.calls();
    assert_eq!(rig.count("spawn capture"), 1);
    assert!(
        position(&calls, "run notify-send")
            < position(
                &calls,
                "write /t/captures/gpuwatchdog-19700102-034740-warn.txt"
            )
    );
    // The critical capture's write held the loop from 91.5 s to 121.5 s.
    assert_eq!(rig.elapsed(), 140.5);
    assert_eq!(rig.stderr(), "");
}

// A warn and a critical capture taken by one reading had one name between
// them, and the critical one replaced the other.
//
// Python: Escalation.test_warn_and_critical_captures_of_one_reading_are_both_kept
#[test]
fn warn_and_critical_captures_of_one_reading_are_both_kept() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.at(45.5, |fake| fake.meminfo(Some(8.0), 1.0));
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    assert_eq!(rig.logged_at("WARN "), rig.logged_at("CRITICAL"));
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(rig.captured(), ["reason: critical", "reason: warn"]);

    // Beyond the Python: the one reading is the one at 60.5 s, where the
    // warn hold (from 0.5 s) and the critical hold (from 45.5 s) end
    // together, and the two files differ in the stage alone.
    assert_eq!(rig.logged_at("WARN "), [60.5]);
    assert_eq!(rig.logged_at("CRITICAL"), [60.5]);
    assert_eq!(
        rig.capture_names(),
        [
            "gpuwatchdog-19700102-034740-critical.txt",
            "gpuwatchdog-19700102-034740-warn.txt"
        ]
    );
    assert_eq!(
        rig.journal(),
        journal_of(
            2,
            &[
                (0.5, ALIVE_5_6),
                (
                    60.5,
                    "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                     target=(5000001, 7340036, 'hellfire') \
                     capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
                ),
                (
                    60.5,
                    "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                     target=hellfire(5000001) holding 7.00 GiB \
                     capture=/t/captures/gpuwatchdog-19700102-034740-critical.txt"
                ),
                (61.0, "hellfire(5000001) exited on SIGTERM"),
            ]
        )
    );
    assert_eq!(rig.sent_at(), [60.5]);
    assert_eq!(rig.on_disk(), [None]);
    let notified: Vec<f64> = rig.notified().iter().map(|(at, _)| *at).collect();
    assert_eq!(notified, [60.5, 60.5]);
    assert_eq!(rig.stderr(), "");
}
