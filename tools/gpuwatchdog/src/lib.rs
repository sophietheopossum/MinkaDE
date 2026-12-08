#![doc = include_str!("about.txt")]
//!
//! (The text above is `about.txt`, which `-h` prints too.)
//!
//! # The program
//!
//! This crate is `tools/gpuwatchdog.py` in Rust: an app of MinkaDE's one
//! binary, which systemd runs as root under the name `gpuwatchdog`. It is a
//! faithful port. For the same machine it prints the lines the script
//! printed and writes the captures the script wrote, byte for byte, down to
//! Python's own way of printing a float, a tuple or an error (`py`): the
//! journal and the capture directory are read by people, and by greps that
//! were written against the script. The script's known loose ends are
//! carried over as they were, none of them mended here.
//!
//! What differs, and is meant to:
//!   * The help and the usage line are worded here, and name this program
//!     (`args`).
//!   * A few option values that the script accepted and then died of, or
//!     ran wrongly on, are refused when it starts, and so is an argument
//!     that is not UTF-8 (`args`). A number is read as written: Python
//!     also took one with spaces around it, underscores in it or digits
//!     of another script, and each of those is a usage error here.
//!   * What was an uncaught exception is one line on stderr,
//!     `gpuwatchdog: fatal: ...`, and exit status 1, decided on the main
//!     thread. There is no traceback.
//!   * A panic, which is a mistake in this program, is one line on stderr
//!     as well, `gpuwatchdog: panic: ...`, where Rust's own hook prints
//!     three (`say_panic`).
//!   * stdout is bytes. There is no output encoding to honour.
//!   * Ctrl-C is heard at a sleep (`service`): the loop's, a grace
//!     loop's, and first the sleep of no time that the start-up rehearsal
//!     makes. `--once`, which never sleeps, dies of it as any program does.
//!   * notify-send is given /dev/null for all three of its streams
//!     (`service`).
//!   * Memory is locked another way: on fault, with a rehearsal of every
//!     stage at start-up, where the script locked a whole interpreter
//!     (`service`, `rehearsal`).
//!
//! The watchdog itself is `watch`: the script's functions in the script's
//! order. Everything it asks of the machine it asks through one trait,
//! `world::World`, taken as `&dyn World`. The service's world is
//! `service::Service`, the only code here that calls the C library; the
//! tests' is a machine that exists in memory (`tests/support.rs`), and so
//! is the rehearsal's (`rehearsal`), both on one `tree`.
//!
//! Three things every other app of MinkaDE does are not done here, each
//! for a reason. It is kept running by systemd and not by `minka-keep`,
//! which stops with the compositor. It claims no instance lock: `--once`
//! and a trial run are meant to run beside the service, and a system
//! service has no `$XDG_RUNTIME_DIR` to keep one in. And its lines go to
//! stdout in the script's own form, not through `minka_note::note!`.

mod args;
mod py;
mod py_printable;
mod rehearsal;
mod service;
mod tree;
mod watch;
mod world;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::hint::black_box;
use std::process::ExitCode;
use std::sync::Arc;

use crate::service::Service;
use crate::watch::Outcome;
use crate::world::World;

/// The name this app has in `minka`'s table. The one binary picks its app
/// by the name it was started under, the package makes a link of that name
/// to it, and the unit's `ExecStart=` names that link: all three are this
/// word, and it is also what the journal files the watchdog's lines under.
pub const NAME: &str = "gpuwatchdog";

/// The app. The arguments are read as they were given (`args_os`: one that
/// is not UTF-8 is an error to report, not a panic).
///
/// The order of a start is: huge pages off and SIGXFSZ ignored; the command
/// line; for `--once` its three lines and out. Else the memory lock and the
/// line that reports it, before any thread exists; then the start-up
/// rehearsal, which starts the first threads and prints nothing; then the
/// script's own start-up (the first walk, the fdinfo check, `armed:`) and
/// the loop.
pub fn main() -> ExitCode {
    // First, and whatever comes of it: see `service::disable_thp`.
    service::disable_thp();
    // As the script's interpreter had it: see `service::ignore_sigxfsz`.
    service::ignore_sigxfsz();
    let argv: Vec<OsString> = std::env::args_os().skip(1).collect();
    let service = Arc::new(Service::new());
    let world: Arc<dyn World> = service.clone();
    let stderr = Arc::clone(&world);
    std::panic::set_hook(Box::new(move |panic| say_panic(&*stderr, panic)));
    // The world goes in through black_box, here as in the rehearsal: the
    // loop must be the one copy of code that the rehearsal has run, not a
    // copy made for the service's world alone.
    let outcome = watch::run_rehearsed(black_box(&world), &argv, || {
        rehearsal::at_start_up(black_box(&world), &|| {
            // Signal 0, to this process: nothing is sent, and what the
            // kernel answers does not matter.
            let _ = service.probe_kill();
        })
    });
    ExitCode::from(conclude(&*world, outcome))
}

/// The exit status a run ends with, and the one line a failure leaves.
///
/// The statuses are the script's. 130 is what it left with on Ctrl-C. 1 is
/// what an uncaught exception came to, with a traceback where this prints
/// one line; under the unit's Restart=always any of them starts the
/// watchdog again 5 s later. If stderr itself cannot be written there is
/// nowhere left to say so, and the status is the same. The line is one
/// line: a line break in what failed (a panic's message can hold one) is
/// said as its escape.
fn conclude(w: &dyn World, outcome: Outcome) -> u8 {
    match outcome {
        Outcome::Exit(status) => status,
        Outcome::Stopped => 130,
        Outcome::Failed(what) => {
            let _ = w.err(&format!("{NAME}: fatal: {}", py::printable(&what, "")));
            1
        }
    }
}

/// What a panic leaves on stderr, on the thread that panicked and at once:
/// one line, written whole, that says what it said and where, with what
/// does not print as its escape. Rust's own hook prints three, the message
/// as it came, line breaks and all.
///
/// A walk's panic is then caught and ends the run from the main thread,
/// with the fatal line (`watch::Walker`). Any other goes on as it did: it
/// ends its thread, and the main thread's ends the process with status 101.
/// Nothing here can panic in its turn, which would abort the process, a
/// stage's capture unwritten.
fn say_panic(w: &dyn World, panic: &std::panic::PanicHookInfo<'_>) {
    let what = panic.payload_as_str().unwrap_or("with no message");
    let place = panic.location().map_or_else(String::new, |place| {
        format!(" at {}:{}", place.file(), place.line())
    });
    let _ = w.err(&format!(
        "{NAME}: panic: {}",
        py::printable(&format!("{what}{place}"), "")
    ));
}

#[cfg(test)]
mod exit {
    use super::*;
    use crate::tests::support::Rig;
    use crate::world::{EIO, OsError};

    #[test]
    fn the_exit_statuses_are_the_scripts() {
        let rig = Rig::new();
        assert_eq!(conclude(&*rig.world, Outcome::Exit(0)), 0);
        assert_eq!(conclude(&*rig.world, Outcome::Exit(2)), 2);
        assert_eq!(conclude(&*rig.world, Outcome::Stopped), 130);
        assert_eq!(rig.stderr(), "");
        assert_eq!(
            conclude(
                &*rig.world,
                Outcome::Failed("/proc could not be listed".to_string())
            ),
            1
        );
        assert_eq!(
            rig.stderr(),
            "gpuwatchdog: fatal: /proc could not be listed\n"
        );
        assert_eq!(rig.stdout(), "");
        // With no stderr to say it on, the status is still 1.
        rig.refuse_err(Some(OsError::new(EIO)));
        assert_eq!(
            conclude(&*rig.world, Outcome::Failed("again".to_string())),
            1
        );
        // One line, whatever the failure said.
        let rig = Rig::new();
        let said = "the fd walk panicked: left\nright".to_string();
        assert_eq!(conclude(&*rig.world, Outcome::Failed(said)), 1);
        assert_eq!(
            rig.stderr(),
            "gpuwatchdog: fatal: the fd walk panicked: left\\nright\n"
        );
    }

    // A panic is one line as well, escaped, where Rust's own hook printed
    // three with the message as it came. The hook is the whole process's,
    // so only the panic of this test's own thread is sent to `say_panic`:
    // every other still goes to the hook that was there.
    #[test]
    fn a_panic_is_said_in_one_line() {
        const THREAD: &str = "a panic in one line";
        let rig = Rig::new();
        let world = Arc::clone(&rig.world);
        let before = Arc::new(std::panic::take_hook());
        let other = Arc::clone(&before);
        std::panic::set_hook(Box::new(move |panic| {
            if std::thread::current().name() == Some(THREAD) {
                say_panic(&*world, panic);
            } else {
                other(panic);
            }
        }));
        let line = line!() + 3;
        let ended = std::thread::Builder::new()
            .name(THREAD.to_string())
            .spawn(|| panic!("left\nright\u{1b}[31m"))
            .map(std::thread::JoinHandle::join);
        std::panic::set_hook(Box::new(move |panic| before(panic)));
        assert!(matches!(ended, Ok(Err(_))));
        assert_eq!(
            rig.stderr(),
            // The file as the compiler names it, which is from the top of
            // the workspace it was built in.
            format!(
                "gpuwatchdog: panic: left\\nright\\x1b[31m at {}:{line}\n",
                file!()
            )
        );
        assert_eq!(rig.stdout(), "");
    }

    #[test]
    fn the_name_is_one_word_that_fits_a_comm() {
        assert_eq!(NAME, "gpuwatchdog");
        assert!(NAME.len() <= 15 && NAME.bytes().all(|byte| byte.is_ascii_lowercase()));
    }
}
