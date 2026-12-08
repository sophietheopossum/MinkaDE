//! `Attribution` (17) and `LockMemory` (3) of tools/test_gpuwatchdog.py: A01 to
//! A17 and L01 to L03, each under the name it had there less its `test_`.
//!
//! These call the watchdog's functions one at a time. No loop runs, so no
//! clock moves, and every test starts from a machine with no process on it
//! (`Rig::new()`), as the Python's did: several of them assert the whole of
//! what a walk finds.
//!
//! A dict of the script's, `{pid: kib}`, is a `Clients` here: the same pairs
//! as a list, in the order each process was first counted. A tuple
//! `(pid, kib, comm)` is a `Target`, and `{}` from `read_meminfo()` is
//! `Meminfo::default()`.
//!
//! Where a test asserts more than its Python did, the comment beside it
//! says "beyond the Python". Each such value was read out of the script.
//! Those that are Python's own rendering (what a name is read as, what
//! `_printable()` answers, how a tuple and an errno print) were then asked
//! of Python 3.14.10, on 30/11/2026; what the walk asks of the machine, and
//! in what order, is the script's statements against the fake's listings,
//! which are in the order things were made.

use std::collections::BTreeSet;

use super::support::*;
use crate::watch::{self, Clients, Kib, Meminfo, Target};
use crate::world::{ENOMEM, EPERM};
use crate::{py, service};

/// The allowlist, as the watchdog holds it: Python's `{"hellfire"}`.
fn allow(names: &[&str]) -> BTreeSet<String> {
    names.iter().copied().map(String::from).collect()
}

/// The tuple `pick_target()` answered in Python: `(pid, kib, comm)`.
fn chosen(pid: i32, kib: Kib, comm: &str) -> Option<Target> {
    Some(Target {
        pid,
        kib,
        comm: comm.to_string(),
    })
}

// ---- Attribution ----------------------------------------------------------------

// Python: Attribution.test_meminfo
#[test]
fn meminfo() {
    let rig = Rig::new();
    let w = &*rig.world;

    rig.meminfo(Some(0.5), 6.5);
    let mem = watch::read_meminfo(w).expect("a reading");
    assert_eq!(
        (mem.gpu_active, mem.mem_available),
        (Some(524288), Some(6815744))
    );
    // Beyond the Python: the whole reading. Four keys are taken, and
    // GPUReclaim, which the file has too, is not one of them.
    assert_eq!(
        mem,
        Meminfo {
            gpu_active: Some(524288),
            mem_available: Some(6815744),
            mem_total: Some(16053412),
            swap_free: Some(12789040),
        }
    );

    rig.meminfo(None, 6.5);
    let mem = watch::read_meminfo(w).expect("a reading");
    assert_eq!(mem.gpu_active, None);
    // Beyond the Python: the other three are read as before.
    assert_eq!(
        mem,
        Meminfo {
            gpu_active: None,
            mem_available: Some(6815744),
            mem_total: Some(16053412),
            swap_free: Some(12789040),
        }
    );

    rig.remove("/proc/meminfo");
    assert_eq!(watch::read_meminfo(w), Ok(Meminfo::default()));
}

// Python: Attribution.test_start_time_survives_an_awkward_comm
#[test]
fn start_time_survives_an_awkward_comm() {
    let rig = Rig::new();
    let w = &*rig.world;
    for comm in ["Isolated Web Co", "(sd-pam)", "a) S (b"] {
        rig.process(OTHER, comm, &[], 42514);
        assert_eq!(
            watch::start_time(w, OTHER).as_deref(),
            Some("42514"),
            "{comm}"
        );
    }
    rig.exit(OTHER);
    assert_eq!(watch::start_time(w, OTHER), None);
}

// A byte that is not UTF-8 is read as its escape, the same each time. Read
// strictly, it raised an error that nothing caught.
//
// Python: Attribution.test_name_cut_mid_character_is_read
#[test]
fn name_cut_mid_character_is_read() {
    let rig = Rig::new();
    let w = &*rig.world;
    let clients: Clients = vec![(OTHER, 4096)];
    rig.process(OTHER, CUT, &[&drm(29, "4096 KiB", "0")], 42514);
    assert_eq!(watch::comm(w, OTHER), CUT_READ);
    assert_eq!(watch::start_time(w, OTHER).as_deref(), Some("42514"));
    assert!(watch::same_process(w, OTHER, CUT_READ, Some("42514")));
    // Same PID, same start time, another name: not the process pinned.
    assert!(!watch::same_process(
        w,
        OTHER,
        "Benutzeroberfl",
        Some("42514")
    ));
    assert_eq!(watch::gpu_clients(w), Ok(clients.clone()));
    assert_eq!(watch::pick_target(w, &allow(&["hellfire"]), &clients), None);

    // Beyond the Python: the name is the 15 bytes the kernel keeps, so the
    // one read as an escape is the byte the cut left behind.
    assert_eq!(CUT.len(), 15);
    assert_eq!(
        rig.bytes(&format!("/proc/{OTHER}/comm")),
        [CUT, b"\n"].concat()
    );
    // Beyond the Python, which left the other half of the test to the
    // loop's tests: same PID, same name, another start time is not the
    // process pinned either.
    assert!(!watch::same_process(w, OTHER, CUT_READ, Some("42515")));
    // And with no start time pinned nothing is, even a process whose start
    // time cannot be read now: two that are unknown are not two the same.
    rig.remove(&format!("/proc/{OTHER}/stat"));
    assert_eq!(watch::start_time(w, OTHER), None);
    assert_eq!(watch::comm(w, OTHER), CUT_READ);
    assert!(!watch::same_process(w, OTHER, CUT_READ, None));
}

// An allowlisted name with a byte in it that is not UTF-8 is another name.
// A reader that dropped the byte would have made that process a target.
//
// Python: Attribution.test_allowlisted_name_with_a_byte_that_is_not_utf8_is_no_target
#[test]
fn allowlisted_name_with_a_byte_that_is_not_utf8_is_no_target() {
    let rig = Rig::new();
    let w = &*rig.world;
    let clients: Clients = vec![(OTHER, 4096)];
    let names: [(&[u8], &str); 3] = [
        (b"hellfire\xc3", "hellfire\\xc3"),
        (b"\xffhellfire", "\\xffhellfire"),
        (b"hell\xfffire", "hell\\xfffire"),
    ];
    for (raw, read_as) in names {
        rig.process(OTHER, raw, &[&drm(29, "4096 KiB", "0")], 1);
        assert_eq!(
            watch::pick_target(w, &allow(&["hellfire"]), &clients),
            None,
            "{raw:?}"
        );
        // Beyond the Python: what the name is read as. A reader that gave
        // up on such a name and answered nothing would be no target too.
        assert_eq!(watch::comm(w, OTHER), read_as, "{raw:?}");
    }
}

// The kernel ends a comm with one newline, and that is all that may go:
// stripped, each of these read as hellfire and was a target.
//
// Python: Attribution.test_allowlisted_name_with_spaces_or_a_newline_is_no_target
#[test]
fn allowlisted_name_with_spaces_or_a_newline_is_no_target() {
    let rig = Rig::new();
    let w = &*rig.world;
    let clients: Clients = vec![(OTHER, 4096)];
    let names: [(&[u8], &str); 6] = [
        (b" hellfire", " hellfire"),
        (b"hellfire ", "hellfire "),
        (b"\thellfire", "\\thellfire"),
        (b"hellfire\n", "hellfire\\n"),
        (b"hellfire\r", "hellfire\\r"),
        (b"\nhellfire", "\\nhellfire"),
    ];
    for (raw, read_as) in names {
        rig.process(OTHER, raw, &[&drm(29, "4096 KiB", "0")], 1);
        assert_eq!(
            watch::pick_target(w, &allow(&["hellfire"]), &clients),
            None,
            "{raw:?}"
        );
        // Beyond the Python: what the name is read as.
        assert_eq!(watch::comm(w, OTHER), read_as, "{raw:?}");
    }
    rig.process(OTHER, "hellfire", &[&drm(29, "4096 KiB", "0")], 42514);
    assert_eq!(
        watch::pick_target(w, &allow(&["hellfire"]), &clients),
        chosen(OTHER, 4096, "hellfire")
    );
    // Same PID, same start time, renamed since: not the process pinned.
    rig.put(&format!("/proc/{OTHER}/comm"), b"hellfire \n");
    assert!(!watch::same_process(w, OTHER, "hellfire", Some("42514")));
    // Beyond the Python: it is the name that tells them apart. Under the
    // name it has now, it is the process that started then.
    assert!(watch::same_process(w, OTHER, "hellfire ", Some("42514")));
}

// What does not print is read as its escape, so a name keeps to its line.
//
// Python: Attribution.test_name_that_does_not_print_is_read_as_its_escapes
#[test]
fn name_that_does_not_print_is_read_as_its_escapes() {
    let rig = Rig::new();
    let w = &*rig.world;
    let names: [(&[u8], &str); 5] = [
        (b"a\nb", "a\\nb"),
        (b"\x1b[2Jtab\there", "\\x1b[2Jtab\\there"),
        // U+2028, a line separator, as its escape: a backslash, a small u
        // and four hex digits.
        ("x\u{2028}y".as_bytes(), concat!("x\\", "u2028y")),
        (b" floorp ", " floorp "),
        // A byte that is not UTF-8 reads as it does alone.
        (b"\xff\r", "\\xff\\r"),
    ];
    for (raw, read_as) in names {
        rig.process(OTHER, raw, &[], 1);
        assert_eq!(watch::comm(w, OTHER), read_as, "{raw:?}");
    }
}

// A name that is UTF-8 and outside ASCII is read as itself.
//
// Python: Attribution.test_name_outside_ascii_is_read_as_itself
#[test]
fn name_outside_ascii_is_read_as_itself() {
    let rig = Rig::new();
    rig.process(OTHER, "fenêtre", &[&drm(29, "4096 KiB", "0")], 1);
    assert_eq!(watch::comm(&*rig.world, OTHER), "fenêtre");
}

// Nothing in a DRM fdinfo is known to be anything but ASCII: the kernel
// takes a drm-client-name only in printable ASCII (drm_validate_value_string,
// which refused this one on 27/11/2026). The read goes through the same
// reader as the rest all the same, and must not be the one that raises.
//
// Python: Attribution.test_fdinfo_that_is_not_utf8_is_read
#[test]
fn fdinfo_that_is_not_utf8_is_read() {
    let rig = Rig::new();
    let fdinfo = format!("/proc/{BROWSER}/fdinfo/0");
    // The fake's process() takes each fdinfo as text, so the fd is made
    // with the text and its file then given the bytes.
    let text = drm(28, "165828 KiB", "0");
    let named = [text.as_bytes(), b"drm-client-name:\tfen\xeatre\n"].concat();
    rig.process(BROWSER, "hellfire", &[&text], 1);
    rig.put(&fdinfo, &named);
    assert_eq!(watch::gpu_clients(&*rig.world), Ok(vec![(BROWSER, 165828)]));

    // Beyond the Python: those bytes are what the walk read, and they are
    // not UTF-8.
    assert_eq!(rig.opened(), [fdinfo.as_str()]);
    assert_eq!(rig.bytes(&fdinfo), named);
    assert!(String::from_utf8(named).is_err());
}

// Python: Attribution.test_private_is_total_minus_shared
#[test]
fn private_is_total_minus_shared() {
    let rig = Rig::new();
    rig.process(
        BROWSER,
        "hellfire",
        &[&drm(28, "165828 KiB", "37648 KiB")],
        1,
    );
    assert_eq!(watch::gpu_clients(&*rig.world), Ok(vec![(BROWSER, 128180)]));
}

// Python: Attribution.test_client_open_on_several_fds_counts_once
#[test]
fn client_open_on_several_fds_counts_once() {
    let rig = Rig::new();
    let fd = drm(28, "165828 KiB", "0");
    rig.process(BROWSER, "hellfire", &[&fd, &fd, &fd], 1);
    assert_eq!(watch::gpu_clients(&*rig.world), Ok(vec![(BROWSER, 165828)]));
}

// Python: Attribution.test_clients_of_one_process_add_up
#[test]
fn clients_of_one_process_add_up() {
    let rig = Rig::new();
    rig.process(
        BROWSER,
        "hellfire",
        &[
            &drm(28, "1000 KiB", "0"),
            &drm(29, "24 KiB", "0"),
            "pos:\t0\nflags:\t02100002\nmnt_id:\t28\nino:\t9\n",
        ],
        1,
    );
    assert_eq!(watch::gpu_clients(&*rig.world), Ok(vec![(BROWSER, 1024)]));
}

// The kernel prints a whole number of MiB as "672 MiB". Reading every value
// as KiB misread 8 of this desktop's 21 clients on 12/10/2026, these two
// among them: shoji_wm's 329 MiB came out as 0.
//
// Python: Attribution.test_sizes_carry_their_own_unit
#[test]
fn sizes_carry_their_own_unit() {
    let rig = Rig::new();
    rig.process(
        COMPOSITOR,
        "shoji_wm",
        &[&drm(7, "672 MiB", "351200 KiB")],
        1,
    );
    rig.process(BROWSER, "floorp", &[&drm(28, "307660 KiB", "30 MiB")], 1);
    // Python compared two dicts, which have no order to differ in: sorted,
    // the list says what the dict said.
    let mut clients = watch::gpu_clients(&*rig.world).expect("a walk");
    clients.sort_unstable();
    assert_eq!(clients, [(BROWSER, 276940), (COMPOSITOR, 336928)]);
}

// Python: Attribution.test_unreadable_fdinfo_is_skipped_and_reported
#[test]
fn unreadable_fdinfo_is_skipped_and_reported() {
    let rig = Rig::new();
    let w = &*rig.world;
    rig.process(BROWSER, "hellfire", &[&drm(28, "165828 KiB", "0")], 1);
    rig.process(OTHER, "systemd-resolve", &[&drm(29, "4096 KiB", "0")], 1);
    rig.deny(&format!("/proc/{OTHER}/fdinfo"));
    // A process that exited mid-scan is not a permission problem.
    rig.mkdirs(&format!("/proc/{COMPOSITOR}"));
    assert_eq!(watch::gpu_clients(w), Ok(vec![(BROWSER, 165828)]));
    assert_eq!(watch::fdinfo_denied(w), Ok(vec![OTHER]));
}

// fdinfo is not cheap for every fd: an inotify fd prints each watch it
// holds, and on 13/10/2026 two of them were 30 MB of text and 94% of the
// walk. Only a DRM node's fdinfo is opened at all.
//
// Python: Attribution.test_only_a_drm_fd_has_its_fdinfo_read
#[test]
fn only_a_drm_fd_has_its_fdinfo_read() {
    let rig = Rig::new();
    let watches = "pos:\t0\nflags:\t02004000\nmnt_id:\t16\nino:\t2073\n\
                   inotify wd:1 ino:c0a sdev:27 mask:fce ignored_mask:0\n";
    rig.process(
        BROWSER,
        "gitkraken",
        &[watches, &drm(28, "1000 KiB", "0"), "pos:\t0\n"],
        1,
    );
    rig.node(&format!("/proc/{BROWSER}/fd/2"), DEV_NULL);
    assert_eq!(watch::gpu_clients(&*rig.world), Ok(vec![(BROWSER, 1000)]));
    assert_eq!(rig.opened(), [format!("/proc/{BROWSER}/fdinfo/1")]);

    // Beyond the Python: all that the walk asked of the machine, in order.
    // Each fd is asked what it is open on, and only the render node's
    // fdinfo is read: not the anonymous inode's (fd 0), and not that of a
    // character device that is no DRM node (fd 2).
    assert_eq!(
        rig.calls(),
        [
            "list /proc".to_string(),
            format!("list /proc/{BROWSER}/fdinfo"),
            format!("stat /proc/{BROWSER}/fd/0"),
            format!("stat /proc/{BROWSER}/fd/1"),
            format!("read /proc/{BROWSER}/fdinfo/1"),
            format!("stat /proc/{BROWSER}/fd/2"),
        ]
    );
}

// Python: Attribution.test_fd_closed_mid_walk_is_skipped
#[test]
fn fd_closed_mid_walk_is_skipped() {
    let rig = Rig::new();
    rig.process(
        BROWSER,
        "hellfire",
        &[&drm(28, "1000 KiB", "0"), &drm(29, "24 KiB", "0")],
        1,
    );
    rig.forget_node(&format!("/proc/{BROWSER}/fd/1"));
    assert_eq!(watch::gpu_clients(&*rig.world), Ok(vec![(BROWSER, 1000)]));
}

// Python: Attribution.test_only_an_allowlisted_comm_is_a_target
#[test]
fn only_an_allowlisted_comm_is_a_target() {
    let rig = Rig::new();
    let w = &*rig.world;
    rig.process(COMPOSITOR, "shoji_wm", &[&drm(7, "9437188 KiB", "0")], 1);
    rig.process(BROWSER, "hellfire", &[&drm(28, "307660 KiB", "0")], 1);
    let clients = watch::gpu_clients(w).expect("a walk");
    assert_eq!(
        watch::pick_target(w, &allow(&["hellfire"]), &clients),
        chosen(BROWSER, 307660, "hellfire")
    );
    assert_eq!(watch::pick_target(w, &allow(&["floorp"]), &clients), None);
}

// Python: Attribution.test_biggest_allowlisted_holder_wins
#[test]
fn biggest_allowlisted_holder_wins() {
    let rig = Rig::new();
    let w = &*rig.world;
    rig.process(BROWSER, "hellfire", &[&drm(28, "307660 KiB", "0")], 1);
    rig.process(OTHER, "floorp", &[&drm(29, "7340036 KiB", "0")], 1);
    let clients = watch::gpu_clients(w).expect("a walk");
    let target = watch::pick_target(w, &allow(&["hellfire", "floorp"]), &clients);
    assert_eq!(target, chosen(OTHER, 7340036, "floorp"));

    // Beyond the Python: it prints as the tuple it was there.
    assert_eq!(
        target.map(|target| target.to_string()).as_deref(),
        Some("(5000003, 7340036, 'floorp')")
    );
}

// ---- LockMemory -----------------------------------------------------------------
//
// Python ran `lock_memory()` against a stand-in for libc: the real call
// would lock the test run's own memory. Here the lock is one call of the
// world's (`World::lock_memory`), and the stand-in is the fake, which locks
// nothing and notes that it was asked.

// The script's test pinned the script's call, `mlockall(1)`, and said why:
//
//     MCL_CURRENT (1) alone. MCL_FUTURE (2) would lock each later mapping,
//     a new thread's whole stack among them, and MCL_ONFAULT (4) would leave
//     out the code that has not run yet, which is the code a stage runs.
//
// That call is not this program's, and the name below is the script's,
// kept so that the two lists of tests can be compared by machine. Inside
// MinkaDE's one binary MCL_CURRENT alone would bring the allocator's 1 GiB
// reservation into RAM, which is more than the unit lets the service have.
// So the service's world asks for all three (7), in one call: with
// MCL_ONFAULT beside it MCL_FUTURE faults in no stack (28 kB a thread
// against 2196 kB without, measured on 30/11/2026), and the code that has
// not run yet is run once by the start-up rehearsal. Why, at length, is
// said at `Service::lock_memory`.
//
// What carries over is all the Python pinned: the flags of the one call,
// which are held here as the constant the service's world passes, with no
// call made (a real one would lock the test run's own memory, which was the
// Python test's reason for its stand-in); that the lock is asked for once,
// with no second try; and that a lock that held answers None.
//
// Python: LockMemory.test_locks_what_is_mapped_now_and_nothing_later
#[test]
fn locks_what_is_mapped_now_and_nothing_later() {
    // `libc.mlockall.assert_called_once_with(1)`: with 7 here.
    assert_eq!(service::LOCK_FLAGS, 1 | 2 | 4);
    let rig = Rig::new();
    let answer = watch::lock_memory(&*rig.world);
    // ...and once, as far as the fake sees: one call, and it is all that
    // reached the machine.
    assert_eq!(rig.calls(), ["lock_memory"]);
    assert_eq!(answer, None);
}

// Python made libc's mlockall answer -1 with an errno, and `lock_memory()`
// had to answer `os.strerror()` of it. The errno never leaves the service's
// world here: it answers the text, made by `service::strerror`, and the
// watchdog hands that on as it is.
//
// Python: LockMemory.test_refusal_says_why
#[test]
fn refusal_says_why() {
    let rig = Rig::new();
    let refusals = [
        (ENOMEM, "Cannot allocate memory"),
        (EPERM, "Operation not permitted"),
    ];
    for (errno, words) in refusals {
        let why = service::strerror(errno);
        rig.set_lock(Some(&why));
        assert_eq!(
            watch::lock_memory(&*rig.world),
            Some(why.clone()),
            "errno {errno}"
        );
        // Beyond the Python: the words themselves, which are the C
        // library's and end there, with no ` (os error 12)` after them.
        assert_eq!(why, words, "errno {errno}");
    }
    // Beyond the Python: each was asked for once.
    assert_eq!(rig.calls(), ["lock_memory", "lock_memory"]);
}

// Nor does escaping a name import anything, as encoding it did: the codec
// was read from the disk at its first use, at a stage. In an interpreter
// of its own, since this one may hold that codec already.
//
// That was Python's trouble, and its test started an interpreter to look at
// the modules loaded. There is nothing here to import: the table of what
// prints and the code that reads it are part of the program, which the lock
// and the rehearsal keep in RAM with the rest of it, and `py::printable`
// is given no world to read anything through. So the call is kept, with the
// same five characters (a, ESC, a carriage return, U+200B and U+E0001) and
// the same two kept (a tab and a newline), and its value is pinned, which
// the Python did not do.
//
// Python: LockMemory.test_escaping_a_name_imports_nothing
#[test]
fn escaping_a_name_imports_nothing() {
    let name: String = [97, 27, 13, 0x200b, 0xe0001]
        .into_iter()
        .filter_map(char::from_u32)
        .collect();
    assert_eq!(name.chars().count(), 5);
    let keep = "\t\n";

    // Beyond the Python, as is all below: what the call answers.
    assert_eq!(
        py::printable(&name, keep),
        concat!("a\\x1b\\r\\", "u200b\\", "U000e0001")
    );
    // A tab and a newline in `keep` come through as they are, where the
    // carriage return, which is not in it, does not.
    assert_eq!(py::printable("a\tb\nc\r", keep), "a\tb\nc\\r");
    assert_eq!(
        py::printable(&format!("{name}{keep}"), keep),
        concat!("a\\x1b\\r\\", "u200b\\", "U000e0001\t\n")
    );
    // With nothing kept they are escaped like the rest.
    assert_eq!(py::printable("a\tb\nc", ""), "a\\tb\\nc");
}
