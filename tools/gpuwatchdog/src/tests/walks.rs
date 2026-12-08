//! `Escalation`, second part (16): E05, E06 and E19 to E32 of
//! `tools/test_gpuwatchdog.py`. What a stage does about its walk: one that
//! is out, one that never came back, one that fails, one whose answer has
//! grown old; and what a name out of /proc may do to a capture.
//!
//! Each test keeps the Python test's assertions, in its order, and then
//! pins what the Python left to a tolerance, a pattern or a substring. Those
//! values are worked out from the script, a reading every 0.5 s from 0.5 s
//! on: they are marked "Beyond the Python".
//!
//! Every walk here runs where it was asked for, or stands still: none is on
//! a thread of its own. A test with a walk that stands still passes
//! `--walk-wait 0`, as the Python did, since the wait for a walk is in real
//! time whatever the clock is.

use super::support::*;
use crate::watch::Outcome;
use crate::world::Signal;

const LOCKED: &str = "memory locked";
const TWO_CLIENTS: &str = "attribution ok: 2 DRM clients visible";
const THREE_CLIENTS: &str = "attribution ok: 3 DRM clients visible";
const NOT_BACK: &str =
    "WARNING: the first fd walk is not back after 0.0s; nothing can be attributed until it is";
const ARMED: &str = "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                     targets=['hellfire'], dry_run=False";
const REHEARSING: &str = "armed: warn 4.0 GiB/60.0s, critical 7.0 GiB + avail<=2.0 GiB/15.0s, \
                          targets=['hellfire'], dry_run=True";
/// The heartbeat of a runaway that the browser holds.
const ALIVE: &str = "alive: GPUActive=8.00 GiB MemAvailable=1.00 GiB held=7.00 GiB by hellfire";
/// The critical stage's line for that runaway, at 15.5 s.
const CRITICAL: &str = "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) \
                        holding 7.00 GiB capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt";
const EXITED: &str = "hellfire(5000001) exited on SIGTERM";
const WOULD: &str = "dry-run: would SIGTERM 5000001";
/// A stage on the attribution of 10.5 s, at 15.5 s, its own walk out.
const FIVE_OLD: &str = " (attribution 5s old: the fd walk has been out 0s)";

/// A journal to hold `rig.journal()` against: when each line was said, in
/// seconds of the run, and the line less its time stamp.
fn lines(said: &[(f64, &str)]) -> Vec<(f64, String)> {
    said.iter()
        .map(|&(at, line)| (at, line.to_string()))
        .collect()
}

/// The rows of a capture's table of GPU clients: all that follows its
/// heading.
fn table(capture: &str) -> Vec<&str> {
    let (_, rows) = capture
        .split_once("--- gpu clients (private GTT, KiB) ---\n")
        .expect("a table of GPU clients");
    rows.lines().collect()
}

/// The lines of a capture that begin with `head`.
fn begun<'a>(capture: &'a str, head: &str) -> Vec<&'a str> {
    capture
        .lines()
        .filter(|line| line.starts_with(head))
        .collect()
}

/// The Python test's one pattern here:
///
/// ```text
/// target: \(5000001, 7340036, 'hellfire'\) \(attribution \d+s old: the fd walk has been out \d+s\)\n
/// ```
const SAYS_HOW_OLD: [Re<'static>; 5] = [
    Re::Lit("target: (5000001, 7340036, 'hellfire') (attribution "),
    Re::SomeDigits,
    Re::Lit("s old: the fd walk has been out "),
    Re::SomeDigits,
    Re::Lit("s)\n"),
];

/// `needle in haystack`, of bytes.
fn holds(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

// A warn stage with no walk ever back says so, in its line and in its
// capture, and does not wait for one.
//
// Python: Escalation.test_warn_with_no_attribution_yet_says_so_and_goes_on
#[test]
fn warn_with_no_attribution_yet_says_so_and_goes_on() {
    let rig = Rig::escalation();
    rig.stall();
    rig.meminfo(Some(5.0), 6.0);
    rig.watch(&["--walk-wait", "0"], 70.0);

    // "WARN " with its space: without it the WARNING of the start is one
    // of them.
    let warned = rig.logged("WARN ");
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(warned[0].contains("target=None"), "{}", warned[0]);
    let capture = rig.capture();
    assert!(
        capture.contains("target: None (no attribution: the fd walk has been out "),
        "{capture}"
    );

    // Beyond the Python: the whole of what was said, and when. 0.5 s out
    // prints as 0s and 60.5 s as 60s: `:.0f` rounds a half to the even
    // digit.
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, NOT_BACK),
            (0.0, ARMED),
            (
                0.5,
                "alive: GPUActive=5.00 GiB MemAvailable=6.00 GiB held=none \
                 (no attribution: the fd walk has been out 0s)"
            ),
            (
                60.5,
                "WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB target=None \
                 capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt \
                 (no attribution: the fd walk has been out 60s)"
            ),
        ])
    );
    // The capture, whole: no process to show, and a table with no row in
    // it, since no walk has said who holds anything. (The two `failed`
    // lines are the fake's, which has no /proc/pressure.)
    assert_eq!(
        capture,
        "reason: warn\n\
         when: 1970-01-02T03:47:40+0000\n\
         dry-run: False\n\
         reading: GPUActive=5.00 GiB MemAvailable=6.00 GiB\n\
         target: None (no attribution: the fd walk has been out 60s)\n\
         \n\
         --- meminfo ---\n\
         MemTotal:       16053412 kB\n\
         MemAvailable:   6291456 kB\n\
         SwapFree:       12789040 kB\n\
         GPUActive:      5242880 kB\n\
         GPUReclaim:     0 kB\n\
         \n\
         --- pressure-memory ---\n\
         (pressure-memory failed: [Errno 2] No such file or directory: '/proc/pressure/memory')\n\
         --- pressure-io ---\n\
         (pressure-io failed: [Errno 2] No such file or directory: '/proc/pressure/io')\n\
         --- gpu clients (private GTT, KiB) ---\n"
    );
    let notified = rig.notified();
    assert_eq!(notified.len(), 1);
    assert_eq!(notified[0].0, 60.5);
    assert_eq!(notified[0].1.argv[5], "GPU memory climbing");
    assert_eq!(
        notified[0].1.argv[6],
        "GPUActive=5.00 GiB MemAvailable=6.00 GiB\nHolding: unknown"
    );
    // One walk at a time: none was asked for behind the one that is out,
    // by the heartbeat, by the readings above the warn line or by the stage.
    assert_eq!(rig.count("spawn walk"), 1);
    assert_eq!(rig.signals(), []);
    assert_eq!(rig.elapsed(), 70.5);
    assert_eq!(rig.stderr(), "");
}

// A warn stage whose own walk is out goes by the last attribution that
// did arrive, and its capture says how old that is.
//
// Python: Escalation.test_warn_capture_says_how_old_its_attribution_is
#[test]
fn warn_capture_says_how_old_its_attribution_is() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.at(12.0, |fake| fake.stall());
    rig.watch(&["--walk-wait", "0"], 70.0);

    let capture = rig.capture();
    assert!(search(&capture, &SAYS_HOW_OLD), "{capture}");

    // Beyond the Python: the line itself. The last walk back began at
    // 10.5 s, the one that is out at 20.5 s, and the stage is at 60.5 s.
    assert_eq!(
        begun(&capture, "target: "),
        ["target: (5000001, 7340036, 'hellfire') \
          (attribution 50s old: the fd walk has been out 40s)"]
    );
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (
                0.5,
                "alive: GPUActive=5.00 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire"
            ),
            (
                60.5,
                "WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB \
                 target=(5000001, 7340036, 'hellfire') \
                 capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt \
                 (attribution 50s old: the fd walk has been out 40s)"
            ),
        ])
    );
    // The table is that walk's: what the choice of a target saw.
    assert_eq!(
        table(&capture),
        [
            format!("   5000002 shoji_wm{}9437188", " ".repeat(16)),
            format!("   5000001 hellfire{}7340036", " ".repeat(16)),
        ]
    );
    // Walks: the start's, the heartbeat's at 0.5 s, and one at 10.5 s and
    // one at 20.5 s to keep the attribution recent. The last stands still,
    // and none is asked for behind it.
    assert_eq!(rig.count("spawn walk"), 4);
    assert_eq!(
        rig.notified()[0].1.argv[6],
        "GPUActive=5.00 GiB MemAvailable=6.00 GiB\nHolding: hellfire"
    );
    assert_eq!(rig.signals(), []);
    assert_eq!(rig.stderr(), "");
}

// One DRM client whose name was cut in the middle of a character ended the
// watchdog at its start-up walk, and at every restart after that.
//
// Python: Escalation.test_client_with_a_name_cut_mid_character_does_not_end_the_watchdog
#[test]
fn client_with_a_name_cut_mid_character_does_not_end_the_watchdog() {
    let rig = Rig::escalation();
    rig.process(OTHER, CUT, &[&drm(29, "4096 KiB", "0")], 1);
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    assert_eq!(rig.logged("attribution ok"), [THREE_CLIENTS]);
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_near(rig.sent_at()[0], 15.0, 1.0);
    let capture = rig.capture();
    assert!(
        capture.contains(&format!("{OTHER} {CUT_READ} ")),
        "{capture}"
    );

    // Beyond the Python: the whole of what was said, and when.
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, THREE_CLIENTS),
            (0.0, ARMED),
            (0.5, ALIVE),
            (15.5, CRITICAL),
            (16.0, EXITED),
        ])
    );
    // The table: largest first, and the cut name as its 18 characters,
    // filled to 20 like any other.
    assert_eq!(
        table(&capture),
        [
            format!("   5000002 shoji_wm{}9437188", " ".repeat(16)),
            format!("   5000001 hellfire{}7340036", " ".repeat(16)),
            format!("   5000003 Benutzeroberfl\\xc3{}4096", " ".repeat(9)),
        ]
    );
    assert_eq!(rig.stderr(), "");
}

// ...and a thread of the target with such a name ended it at the critical
// stage's snapshot: ahead of the CRITICAL line, the notification and the
// SIGTERM, so the journal showed nothing of the stage but the traceback.
//
// Python: Escalation.test_target_thread_with_a_name_cut_mid_character_costs_no_signal
#[test]
fn target_thread_with_a_name_cut_mid_character_costs_no_signal() {
    let rig = Rig::escalation();
    rig.thread(BROWSER, BROWSER + 1, CUT);
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_near(rig.sent_at()[0], 15.0, 1.0);
    let capture = rig.capture();
    assert!(
        capture.contains(&format!("  {} S futex_do_wait", BROWSER + 1)),
        "{capture}"
    );

    // Beyond the Python: both threads are in the capture, in the order of
    // their names, and the stage ran whole.
    assert_eq!(rig.sent_at(), [15.5]);
    assert!(
        capture.contains(
            "[threads] tid state wchan\n\
             \x20 5000001 S futex_do_wait\n\
             \x20 5000002 S futex_do_wait\n\
             --- gpu clients (private GTT, KiB) ---\n"
        ),
        "{capture}"
    );
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (0.5, ALIVE),
            (15.5, CRITICAL),
            (16.0, EXITED),
        ])
    );
    assert_eq!(rig.notified().len(), 1);
    assert_eq!(rig.stderr(), "");
}

// A name outside ASCII goes into the capture as itself, in UTF-8.
//
// Python: Escalation.test_name_outside_ascii_reaches_the_capture_as_utf8
#[test]
fn name_outside_ascii_reaches_the_capture_as_utf8() {
    let rig = Rig::escalation();
    rig.process(OTHER, "fenêtre", &[&drm(29, "4096 KiB", "0")], 1);
    rig.meminfo(Some(8.0), 1.0);
    rig.on_term(quits);
    rig.watch(&[], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    let names = rig.capture_names();
    assert_eq!(names.len(), 1, "{names:?}");
    let bytes = rig.bytes(&format!("{CAPTURES}/{}", names[0]));
    assert!(holds(&bytes, format!("{OTHER} fenêtre ").as_bytes()));

    // Beyond the Python: the row. The name is filled to 20 characters, not
    // to 20 bytes: 13 for the seven of the name, one between the columns,
    // six before the four digits.
    assert_eq!(names, ["gpuwatchdog-19700102-034655-critical.txt"]);
    assert_eq!(
        table(&rig.capture()),
        [
            format!("   5000002 shoji_wm{}9437188", " ".repeat(16)),
            format!("   5000001 hellfire{}7340036", " ".repeat(16)),
            format!("   5000003 fenêtre{}4096", " ".repeat(20)),
        ]
    );
    assert_eq!(rig.logged("attribution ok"), [THREE_CLIENTS]);
    assert_eq!(rig.sent_at(), [15.5]);
    assert_eq!(rig.stderr(), "");
}

// A name is whatever its process chose, newlines included. Now that only
// the kernel's newline goes, this one (15 bytes, all a comm holds) would,
// printed as it is, begin a line of the table with the header of a stage
// that signalled. A count of those by the line's start would take it for
// one; one by whole lines (`grep -x`) would not.
//
// Python: Escalation.test_client_name_cannot_add_a_line_to_the_capture
#[test]
fn client_name_cannot_add_a_line_to_the_capture() {
    let rig = Rig::escalation();
    rig.process(OTHER, b"\ndry-run: False", &[&drm(29, "4096 KiB", "0")], 1);
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&["--dry-run"], 120.0);

    assert_eq!(rig.captured(), ["reason: critical", "reason: warn"]);
    for name in rig.capture_names() {
        let text = rig.file(&format!("{CAPTURES}/{name}"));
        assert!(!text.contains("\ndry-run: False"), "{name}");
        assert!(
            text.contains(&format!("{OTHER} \\ndry-run: False ")),
            "{name}"
        );
    }

    // Beyond the Python: the count by the line's start, which is one in
    // each capture, and the row the name is kept to (16 characters as it
    // is printed).
    assert_eq!(
        rig.capture_names(),
        [
            "gpuwatchdog-19700102-034655-critical.txt",
            "gpuwatchdog-19700102-034740-warn.txt"
        ]
    );
    for name in rig.capture_names() {
        let text = rig.file(&format!("{CAPTURES}/{name}"));
        assert_eq!(begun(&text, "dry-run:"), ["dry-run: True"], "{name}");
        assert_eq!(
            table(&text),
            [
                format!("   5000002 shoji_wm{}9437188", " ".repeat(16)),
                format!("   5000001 hellfire{}7340036", " ".repeat(16)),
                format!("   5000003 \\ndry-run: False{}4096", " ".repeat(11)),
            ],
            "{name}"
        );
    }
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, THREE_CLIENTS),
            (0.0, REHEARSING),
            (0.5, ALIVE),
            (15.5, CRITICAL),
            (15.5, WOULD),
            (
                60.5,
                "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                 target=(5000001, 7340036, 'hellfire') \
                 capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
            ),
        ])
    );
    assert_eq!(rig.signals(), []);
}

// `--dry-run` does everything except signal.
//
// Python: Escalation.test_dry_run_reports_and_never_signals
#[test]
fn dry_run_reports_and_never_signals() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&["--dry-run"], 600.0);

    assert_eq!(rig.signals(), []);
    assert!(!rig.logged("dry-run:").is_empty());
    let captured = rig.captured();
    assert!(
        captured.contains(&"reason: critical".to_string()),
        "{captured:?}"
    );
    // Each capture says it was a rehearsal, the warn one among them.
    assert!(
        captured.contains(&"reason: warn".to_string()),
        "{captured:?}"
    );
    for name in rig.capture_names() {
        assert!(
            rig.file(&format!("{CAPTURES}/{name}"))
                .contains("\ndry-run: True\n"),
            "{name}"
        );
    }

    // Beyond the Python: the whole of what was said, and when. A stage that
    // only reports starts the cooldown too, so the next is 300 s on; and it
    // leaves the plateau's state alone, so there is one warning.
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, REHEARSING),
            (0.5, ALIVE),
            (15.5, CRITICAL),
            (15.5, WOULD),
            (
                60.5,
                "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                 target=(5000001, 7340036, 'hellfire') \
                 capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
            ),
            (
                315.5,
                "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) \
                 holding 7.00 GiB \
                 capture=/t/captures/gpuwatchdog-19700102-035155-critical.txt"
            ),
            (315.5, WOULD),
        ])
    );
    assert_eq!(
        captured,
        ["reason: critical", "reason: warn", "reason: critical"]
    );
    assert_eq!(
        rig.capture_names(),
        [
            "gpuwatchdog-19700102-034655-critical.txt",
            "gpuwatchdog-19700102-034740-warn.txt",
            "gpuwatchdog-19700102-035155-critical.txt"
        ]
    );
    // The notifications are part of "everything": one for each stage.
    let told: Vec<(f64, String)> = rig
        .notified()
        .into_iter()
        .map(|(at, child)| (at, child.argv[5].clone()))
        .collect();
    assert_eq!(
        told,
        lines(&[
            (15.5, "GPU runaway: restarting hellfire"),
            (60.5, "GPU memory climbing"),
            (315.5, "GPU runaway: restarting hellfire"),
        ])
    );
    assert_eq!(rig.elapsed(), 600.5);
    assert_eq!(rig.stderr(), "");
}

// A stage walks every fd on the machine while memory is short and, at the
// critical one, with the signal still to send: once, not once to pick the
// target and again for the capture's table.
//
// Python: Escalation.test_each_stage_walks_the_fds_once
#[test]
fn each_stage_walks_the_fds_once() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(
        &["--dry-run", "--heartbeat", "0", "--walk-every", "0"],
        70.0,
    );

    assert_eq!(rig.captured(), ["reason: critical", "reason: warn"]);
    // ...and the third is the self-check at startup.
    //
    // The Python counted the calls of gpu_clients(): 3. A walk lists /proc
    // once, and so does the look for a missing capability at the start, as
    // root: 4 listings. The listing is what is counted, not the threads
    // asked for: a second walk made by the capture itself, which this
    // guards against, would ask for none.
    assert_eq!(rig.count("list /proc"), 3 + 1);

    // Beyond the Python: each of the three was asked of the walker, and
    // nothing else was said or done.
    assert_eq!(rig.count("spawn walk"), 3);
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, REHEARSING),
            (15.5, CRITICAL),
            (15.5, WOULD),
            (
                60.5,
                "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB \
                 target=(5000001, 7340036, 'hellfire') \
                 capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
            ),
        ])
    );
    assert_eq!(rig.signals(), []);
}

// Above the warn line a walk every 10 s keeps the attribution recent, for
// the stage whose own walk does not come back. Below it there is none.
//
// Python: Escalation.test_attribution_is_kept_recent_only_above_the_warn_line
#[test]
fn attribution_is_kept_recent_only_above_the_warn_line() {
    let rig = Rig::escalation();
    // As in each_stage_walks_the_fds_once: the Python counted the calls of
    // gpu_clients(), and here it is the listings of /proc, one more for
    // each start.
    rig.watch(&["--heartbeat", "0"], 300.0);
    assert_eq!(rig.count("list /proc"), 1 + 1);
    rig.meminfo(Some(5.0), 6.0);
    rig.watch(&["--heartbeat", "0"], 55.0);
    assert_eq!(rig.count("list /proc"), 1 + 1 + 5 + 2);

    // Beyond the Python: the second run is a second start, 300.5 s into
    // the first one's clock, and its walks are its start's and those of
    // 310.5 s, 320.5 s, 330.5 s, 340.5 s and 350.5 s. The plateau is 55 s
    // old at the end, so no stage has walked.
    assert_eq!(rig.count("spawn walk"), 1 + 1 + 5);
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (300.5, LOCKED),
            (300.5, TWO_CLIENTS),
            (300.5, ARMED),
        ])
    );
    assert_eq!(rig.elapsed(), 356.0);
    assert_eq!(rig.captured(), [""; 0]);
}

// What 13/10/2026 would have cost with the watchdog armed: the driver
// holds every fdinfo read for a minute or two, and the stage that waited
// for its walk sent the SIGTERM that much late.
//
// Python: Escalation.test_stalled_walk_does_not_hold_the_sigterm_back
#[test]
fn stalled_walk_does_not_hold_the_sigterm_back() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.at(12.0, |fake| fake.stall());
    rig.on_term(quits);
    rig.watch(&["--walk-wait", "0"], 120.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_near(rig.sent_at()[0], 15.0, 1.0);
    let critical = rig.logged("CRITICAL");
    assert_eq!(critical.len(), 1, "{critical:?}");
    // The walk of 10 s is the newest that came back; the one of 15 s is out.
    assert!(
        critical[0].contains("hellfire(5000001) holding 7.00 GiB"),
        "{}",
        critical[0]
    );
    assert!(
        critical[0].contains("(attribution 5s old: the fd walk has been out 0s)"),
        "{}",
        critical[0]
    );
    let capture = rig.capture();
    assert!(capture.contains("(attribution 5s old"), "{capture}");

    // Beyond the Python: the whole of what was said, and when.
    assert_eq!(rig.sent_at(), [15.5]);
    let on_the_last = format!("{CRITICAL}{FIVE_OLD}");
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (0.5, ALIVE),
            (15.5, on_the_last.as_str()),
            (16.0, EXITED),
        ])
    );
    assert_eq!(
        begun(&capture, "target: "),
        [format!("target: (5000001, 7340036, 'hellfire'){FIVE_OLD}")]
    );
    // Nothing was on the disk when the signal went.
    assert_eq!(rig.on_disk(), [None]);
    // Walks: the start's, the heartbeat's, one at 10.5 s to keep the
    // attribution recent, and the stage's own, which stands still.
    assert_eq!(rig.count("spawn walk"), 4);
    assert_eq!(rig.stderr(), "");
}

// The loop goes on reading GPUActive while a walk is out: the warning and
// the critical stage both come when they are due.
//
// Python: Escalation.test_stalled_walk_does_not_stop_the_readings
#[test]
fn stalled_walk_does_not_stop_the_readings() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.at(12.0, |fake| fake.stall());
    rig.at(70.0, |fake| fake.meminfo(Some(8.0), 1.0));
    rig.on_term(quits);
    rig.watch(&["--walk-wait", "0"], 120.0);

    let warning = rig.logged_at("WARN ");
    assert_eq!(warning.len(), 1, "{warning:?}");
    assert_near(warning[0], 60.0, 1.0);
    assert_near(rig.sent_at()[0], 85.0, 1.0);

    // Beyond the Python: the whole of what was said, and when. Both stages
    // go by the walk of 10.5 s; the one out since 20.5 s never comes back.
    // 74.5 s and 64.5 s print as 74s and 64s: a half rounds to the even
    // digit.
    assert_eq!(warning, [60.5]);
    assert_eq!(rig.sent_at(), [85.0]);
    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (
                0.5,
                "alive: GPUActive=5.00 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire"
            ),
            (
                60.5,
                "WARN GPUActive=5.00 GiB MemAvailable=6.00 GiB \
                 target=(5000001, 7340036, 'hellfire') \
                 capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt \
                 (attribution 50s old: the fd walk has been out 40s)"
            ),
            (
                85.0,
                "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) \
                 holding 7.00 GiB \
                 capture=/t/captures/gpuwatchdog-19700102-034805-critical.txt \
                 (attribution 74s old: the fd walk has been out 64s)"
            ),
            (85.5, EXITED),
        ])
    );
    assert_eq!(rig.captured(), ["reason: warn", "reason: critical"]);
    // The warn capture was on the disk when the signal went, and the
    // critical one not yet.
    assert_eq!(rig.on_disk(), [Some(vec!["reason: warn".to_string()])]);
    assert_eq!(rig.count("spawn walk"), 4);
    assert_eq!(rig.stderr(), "");
}

// The start time is pinned by the walk, with the PID. Read at the stage,
// it vouched for whatever held the PID by then.
//
// Python: Escalation.test_pid_recycled_since_the_walk_is_not_signalled
#[test]
fn pid_recycled_since_the_walk_is_not_signalled() {
    let rig = Rig::escalation();
    rig.meminfo(Some(8.0), 1.0);
    rig.at(12.0, |fake| fake.stall());
    rig.at(13.0, |fake| {
        fake.process(BROWSER, "hellfire", &[&drm(29, "204800 KiB", "0")], 2);
    });
    rig.watch(&["--walk-wait", "0"], 20.0);

    assert!(!rig.logged("CRITICAL").is_empty());
    assert!(
        !rig.logged(&format!("target {BROWSER} changed identity"))
            .is_empty()
    );
    assert_eq!(rig.signals(), []);

    // Beyond the Python: the whole of what was said, and when. The stage
    // names its target and raises its notification before it looks at who
    // holds the PID now, and then stands down, once.
    let on_the_last = format!("{CRITICAL}{FIVE_OLD}");
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (0.5, ALIVE),
            (15.5, on_the_last.as_str()),
            (
                15.5,
                "target 5000001 changed identity before signalling; standing down"
            ),
        ])
    );
    // The capture is written all the same, and its table is the walk's:
    // the 7 GiB the choice saw, not the 200 MiB the PID holds now.
    assert_eq!(rig.captured(), ["reason: critical"]);
    let capture = rig.capture();
    assert_eq!(
        begun(&capture, "target: "),
        [format!("target: (5000001, 7340036, 'hellfire'){FIVE_OLD}")]
    );
    assert_eq!(
        table(&capture),
        [
            format!("   5000002 shoji_wm{}9437188", " ".repeat(16)),
            format!("   5000001 hellfire{}7340036", " ".repeat(16)),
        ]
    );
    assert_eq!(rig.notified().len(), 1);
    assert_eq!(rig.elapsed(), 20.5);
    assert_eq!(rig.stderr(), "");
}

// Nothing was walked while GPUActive was low, and no walk has come back
// since it rose: the start-up attribution is too old to pick a victim by.
//
// Python: Escalation.test_attribution_too_old_waits_for_a_walk_and_then_acts
#[test]
fn attribution_too_old_waits_for_a_walk_and_then_acts() {
    let rig = Rig::escalation();
    rig.at(1.0, |fake| fake.stall());
    rig.at(400.0, |fake| fake.meminfo(Some(8.0), 1.0));
    rig.at(450.0, |fake| fake.release());
    rig.on_term(quits);
    rig.watch(&["--heartbeat", "0", "--walk-wait", "0"], 500.0);

    assert_eq!(rig.signals(), [(BROWSER, Signal::Term)]);
    assert_near(rig.sent_at()[0], 450.0, 1.0);
    let critical = rig.logged("CRITICAL");
    assert_eq!(critical.len(), 2, "{critical:?}");
    let (blind, acted) = (&critical[0], &critical[1]);
    assert!(
        blind.contains(
            "but no attribution newer than 300s (attribution 415s old: \
             the fd walk has been out 15s); signalling once a walk is back"
        ),
        "{blind}"
    );
    assert!(
        acted.contains("hellfire(5000001) holding 7.00 GiB"),
        "{acted}"
    );

    // Beyond the Python: when each was said, and in full.
    assert_eq!(rig.logged_at("CRITICAL"), [415.0, 450.0]);
    assert_eq!(
        *blind,
        "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB but no attribution newer than 300s \
         (attribution 415s old: the fd walk has been out 15s); signalling once a walk is back"
    );
    assert_eq!(
        *acted,
        "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB target=hellfire(5000001) holding \
         7.00 GiB capture=/t/captures/gpuwatchdog-19700102-035410-critical.txt"
    );
    assert_eq!(rig.sent_at(), [450.0]);
    assert_eq!(rig.logged(EXITED).len(), 1);
    // The walk that stood still from 400 s was the only one out all that
    // time: the walker asked for no second one behind it. Walks: start-up,
    // 400 s (held), and at 450 s one to keep recent and one for the stage.
    assert_eq!(rig.count("spawn walk"), 4);
    assert_eq!(rig.captured(), ["reason: critical"]);
    assert!(
        rig.capture()
            .contains("\ntarget: (5000001, 7340036, 'hellfire')\n")
    );
}

// A first walk that is not back when the start is over is said, and no
// attribution is claimed.
//
// Python: Escalation.test_walk_out_since_startup_is_announced
#[test]
fn walk_out_since_startup_is_announced() {
    let rig = Rig::escalation();
    rig.stall();
    rig.watch(&["--walk-wait", "0"], 1.0);

    let warning = rig.logged("WARNING");
    assert_eq!(warning.len(), 1, "{warning:?}");
    assert!(
        warning[0].contains("the first fd walk is not back"),
        "{}",
        warning[0]
    );
    assert_eq!(rig.logged("attribution ok"), [""; 0]);

    // Beyond the Python: the whole of what was said, and when. The
    // heartbeat does not wait for the walk either.
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, NOT_BACK),
            (0.0, ARMED),
            (
                0.5,
                "alive: GPUActive=1.90 GiB MemAvailable=6.00 GiB held=none \
                 (no attribution: the fd walk has been out 0s)"
            ),
        ])
    );
    // The look for a missing capability is made all the same: it is the
    // one listing of /proc, the walk having made none.
    assert_eq!(rig.count("list /proc"), 1);
    assert_eq!(rig.count("spawn walk"), 1);
    assert_eq!(rig.elapsed(), 1.5);
}

// An error inside a walk is not swallowed where the walk runs: it ends the
// watchdog, as it did when the walk ran in the loop.
//
// Python: Escalation.test_walk_that_fails_ends_the_watchdog_as_it_did
#[test]
fn walk_that_fails_ends_the_watchdog_as_it_did() {
    let rig = Rig::escalation();
    rig.meminfo(Some(5.0), 6.0);
    rig.at(30.0, |fake| {
        fake.put(
            &format!("/proc/{BROWSER}/fdinfo/0"),
            drm(28, "many KiB", "0"),
        );
    });
    // The Python expected ValueError out of main(). Here the run ends in
    // a failure, which the process says in one line and leaves with 1.
    let outcome = rig.run(&[], 120.0);
    assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
    assert!(rig.elapsed() < 60.0);

    // Beyond the Python: the walk of 30.5 s is the one that fails, and the
    // failure is met at 40.5 s, when the next walk is asked for and that
    // one is taken in.
    assert_eq!(rig.elapsed(), 40.5);
    // The line is the port's own wording, where the script left a
    // traceback: the file, the word that is no number, and its line.
    assert_eq!(
        outcome,
        Outcome::Failed(
            "/proc/5000001/fdinfo/0: 'many' is not a number, \
             on the line 'drm-total-gtt:\\tmany KiB'"
                .to_string()
        )
    );
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, TWO_CLIENTS),
            (0.0, ARMED),
            (
                0.5,
                "alive: GPUActive=5.00 GiB MemAvailable=6.00 GiB held=7.00 GiB by hellfire"
            ),
        ])
    );
    // Walks: the start's, the heartbeat's, and those of 10.5 s, 20.5 s and
    // 30.5 s. The one of 40.5 s was never begun.
    assert_eq!(rig.count("spawn walk"), 5);
    assert_eq!(rig.signals(), []);
    assert_eq!(rig.captured(), [""; 0]);
}

// With no allowlisted holder the critical stage logs, captures and signals
// nobody: the compositor, which holds the most, above all.
//
// Python: Escalation.test_no_allowlisted_holder_means_no_signal
#[test]
fn no_allowlisted_holder_means_no_signal() {
    let rig = Rig::escalation();
    rig.exit(BROWSER);
    rig.meminfo(Some(8.0), 1.0);
    rig.watch(&[], 600.0);

    assert!(!rig.logged("CRITICAL").is_empty());
    assert_eq!(rig.signals(), []);
    let captured = rig.captured();
    assert!(
        captured.contains(&"reason: critical".to_string()),
        "{captured:?}"
    );

    // Beyond the Python: the whole of what was said, and when. The stage
    // starts the cooldown though it sent nothing, so the next is 300 s on.
    assert_eq!(
        rig.journal(),
        lines(&[
            (0.0, LOCKED),
            (0.0, "attribution ok: 1 DRM clients visible"),
            (0.0, ARMED),
            (
                0.5,
                "alive: GPUActive=8.00 GiB MemAvailable=1.00 GiB held=none"
            ),
            (
                15.5,
                "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB but no target in ['hellfire'] \
                 holds GPU memory; not signalling. \
                 capture=/t/captures/gpuwatchdog-19700102-034655-critical.txt"
            ),
            (
                60.5,
                "WARN GPUActive=8.00 GiB MemAvailable=1.00 GiB target=None \
                 capture=/t/captures/gpuwatchdog-19700102-034740-warn.txt"
            ),
            (
                315.5,
                "CRITICAL GPUActive=8.00 GiB MemAvailable=1.00 GiB but no target in ['hellfire'] \
                 holds GPU memory; not signalling. \
                 capture=/t/captures/gpuwatchdog-19700102-035155-critical.txt"
            ),
        ])
    );
    assert_eq!(
        captured,
        ["reason: critical", "reason: warn", "reason: critical"]
    );
    // Each capture says who does hold the memory, and names no target.
    for name in rig.capture_names() {
        let text = rig.file(&format!("{CAPTURES}/{name}"));
        assert_eq!(begun(&text, "target: "), ["target: None"], "{name}");
        assert_eq!(
            table(&text),
            [format!("   5000002 shoji_wm{}9437188", " ".repeat(16))],
            "{name}"
        );
    }
    // The one notification is the warn stage's: a critical stage with
    // nobody to signal raises none.
    let notified = rig.notified();
    assert_eq!(notified.len(), 1);
    assert_eq!(notified[0].0, 60.5);
    assert_eq!(
        notified[0].1.argv[6],
        "GPUActive=8.00 GiB MemAvailable=1.00 GiB\nHolding: unknown"
    );
    assert_eq!(rig.stderr(), "");
}
