//! The command line: the script's seventeen options, their defaults, and
//! argparse's way of reading them.
//!
//! The unit, its drop-in and every recipe written for the script must go on
//! meaning what they meant, so this reads a command line as argparse read
//! it, down to the corners nobody uses on purpose:
//!   * `--name VALUE` and `--name=VALUE`; a scalar option given twice keeps
//!     the last, `--target` keeps them all;
//!   * any prefix of a long option that only one option begins with
//!     (`--dry`, `--warn-g=5`), and an error that names the candidates when
//!     more than one does;
//!   * a word that begins with `-` is a value only when it is `-` itself,
//!     looks like a negative number (`-1`, `-.5`), has a space in it or is
//!     attached with `=`: `--interval -inf` is an option missing its value;
//!   * an error is raised where it stands, and the first ends the run,
//!     except that words nobody takes (`--bogus`, a stray word, `--` and
//!     all after it) are only set aside and reported together at the end.
//!     So `-h` before the first error prints the help, whatever follows.
//!
//! Where it differs from the script, on purpose:
//!   * The wording of the help and of the usage line is this program's own,
//!     at one width, where argparse's followed the terminal.
//!   * A number is read as Rust reads one, plus, for `--uid`, what
//!     `py::int` reads. Python's `float()` and `int()` also took spaces
//!     around a number, underscores between a float's digits and the
//!     digits of other scripts; none of those is taken here.
//!   * An argument that is not UTF-8 is an error. Python carried its bytes
//!     through as lone surrogates.
//!   * Values the script accepted and then ran wrongly on, or died of at
//!     their first use, are refused at once: a NaN for any number of
//!     seconds or GiB, an `--interval` that is negative or infinite (the
//!     first sleep raised), a `--walk-wait` beyond what a wait can be given
//!     (the first wait for a walk raised). Every other value passes
//!     unchecked, as it did: a hold of 0 or of -1, an infinite cooldown, a
//!     list of targets of which none can match.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt as _;

use crate::py;

/// Where captures go unless `--capture-dir` says otherwise.
pub(crate) const DEFAULT_CAPTURE_DIR: &str = "/var/log/gpuwatchdog";

/// The longest wait Python would start (`threading.TIMEOUT_MAX`, in
/// seconds): a `--walk-wait` above it ended the script at its first wait
/// for a walk that was not back.
const WAIT_MAX: f64 = 9_223_372_036.0;

/// What the command line asked for. The defaults are tuned to the machine
/// the watchdog was written on (16 GB, Intel xe): see the crate's own text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Args {
    /// seconds between GPUActive reads
    pub(crate) interval: f64,
    pub(crate) warn_gib: f64,
    /// seconds above --warn-gib before warning
    pub(crate) warn_hold: f64,
    pub(crate) crit_gib: f64,
    /// MemAvailable must also be at or below this
    pub(crate) crit_avail_gib: f64,
    /// seconds above the critical line before acting
    pub(crate) crit_hold: f64,
    /// seconds to wait for SIGTERM to work before SIGKILL
    pub(crate) term_grace: f64,
    /// seconds after acting before acting again
    pub(crate) cooldown: f64,
    /// comm allowed to be signalled, as given and in the order given. None
    /// when `--target` was never given, which is not the same as given and
    /// empty: only then does the default, hellfire, apply.
    pub(crate) target: Option<Vec<String>>,
    /// seconds a stage waits for its fd walk before going ahead on the last
    /// attribution
    pub(crate) walk_wait: f64,
    /// seconds between fd walks while GPUActive is above --warn-gib, so
    /// that attribution is recent; 0 walks only at a stage
    pub(crate) walk_every: f64,
    /// the oldest attribution, in seconds, that a critical stage will
    /// signal on
    pub(crate) attribution_max_age: f64,
    /// seconds between liveness lines; 0 disables. A watchdog that is
    /// silent when healthy cannot be told from a dead one, and the line
    /// doubles as a GPUActive trace
    pub(crate) heartbeat: f64,
    /// uid to notify. Any integer, as the script took any: one that is no
    /// user's has no session bus, and so no notification.
    pub(crate) uid: i128,
    pub(crate) capture_dir: String,
    /// never signal; report what would have happened
    pub(crate) dry_run: bool,
    /// print one reading and exit
    pub(crate) once: bool,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            interval: 0.5,
            warn_gib: 4.0,
            warn_hold: 60.0,
            crit_gib: 7.0,
            crit_avail_gib: 2.0,
            crit_hold: 15.0,
            term_grace: 10.0,
            cooldown: 300.0,
            target: None,
            walk_wait: 2.0,
            walk_every: 10.0,
            attribution_max_age: 300.0,
            heartbeat: 1800.0,
            uid: 1000,
            capture_dir: DEFAULT_CAPTURE_DIR.to_string(),
            dry_run: false,
            once: false,
        }
    }
}

/// What a command line comes to.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Parsed {
    /// Run with these.
    Run(Args),
    /// `-h` or `--help` came before any error: print `help()` on stdout and
    /// leave with status 0, having done nothing else.
    Help,
    /// An error, as the text that follows `gpuwatchdog: error: `: print
    /// `USAGE` and that line on stderr and leave with status 2, having done
    /// nothing else.
    Refused(String),
}

/// The line a refused command line ends with.
pub(crate) fn error_line(message: &str) -> String {
    format!("gpuwatchdog: error: {message}")
}

/// What a refused command line is answered with, before `error_line`.
pub(crate) const USAGE: &str = "\
usage: gpuwatchdog [-h] [--interval INTERVAL] [--warn-gib WARN_GIB]
                   [--warn-hold WARN_HOLD] [--crit-gib CRIT_GIB]
                   [--crit-avail-gib CRIT_AVAIL_GIB] [--crit-hold CRIT_HOLD]
                   [--term-grace TERM_GRACE] [--cooldown COOLDOWN]
                   [--target TARGET] [--walk-wait WALK_WAIT]
                   [--walk-every WALK_EVERY]
                   [--attribution-max-age ATTRIBUTION_MAX_AGE]
                   [--heartbeat HEARTBEAT] [--uid UID]
                   [--capture-dir CAPTURE_DIR] [--dry-run] [--once]";

/// What the watchdog is and why, as `-h` says it and as the crate's own
/// documentation begins.
const ABOUT: &str = include_str!("about.txt");

const OPTIONS_HELP: &str = "\
options:
  -h, --help            show this help message and exit
  --interval INTERVAL   seconds between GPUActive reads (default 0.5)
  --warn-gib WARN_GIB
  --warn-hold WARN_HOLD
                        seconds above --warn-gib before warning
  --crit-gib CRIT_GIB
  --crit-avail-gib CRIT_AVAIL_GIB
                        MemAvailable must also be at or below this
  --crit-hold CRIT_HOLD
                        seconds above the critical line before acting
  --term-grace TERM_GRACE
                        seconds to wait for SIGTERM to work before SIGKILL
  --cooldown COOLDOWN   seconds after acting before acting again
  --target TARGET       comm allowed to be signalled (repeatable)
  --walk-wait WALK_WAIT
                        seconds a stage waits for its fd walk before going
                        ahead on the last attribution
  --walk-every WALK_EVERY
                        seconds between fd walks while GPUActive is above
                        --warn-gib, so that attribution is recent; 0 walks
                        only at a stage
  --attribution-max-age ATTRIBUTION_MAX_AGE
                        the oldest attribution, in seconds, that a critical
                        stage will signal on
  --heartbeat HEARTBEAT
                        seconds between liveness lines; 0 disables. A watchdog
                        that is silent when healthy cannot be told from a dead
                        one, and the line doubles as a GPUActive trace
  --uid UID             uid to notify
  --capture-dir CAPTURE_DIR
  --dry-run             never signal; report what would have happened
  --once                print one reading and exit";

/// What `-h` prints: the usage, what the watchdog is, and each option.
pub(crate) fn help() -> String {
    format!("{USAGE}\n\n{ABOUT}\n{OPTIONS_HELP}")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opt {
    Help,
    Interval,
    WarnGib,
    WarnHold,
    CritGib,
    CritAvailGib,
    CritHold,
    TermGrace,
    Cooldown,
    Target,
    WalkWait,
    WalkEvery,
    AttributionMaxAge,
    Heartbeat,
    Uid,
    CaptureDir,
    DryRun,
    Once,
}

/// Every option string, in the order the script declared them: a prefix
/// that several begin with is answered with its candidates in this order.
const OPTIONS: [(&str, Opt); 19] = [
    ("-h", Opt::Help),
    ("--help", Opt::Help),
    ("--interval", Opt::Interval),
    ("--warn-gib", Opt::WarnGib),
    ("--warn-hold", Opt::WarnHold),
    ("--crit-gib", Opt::CritGib),
    ("--crit-avail-gib", Opt::CritAvailGib),
    ("--crit-hold", Opt::CritHold),
    ("--term-grace", Opt::TermGrace),
    ("--cooldown", Opt::Cooldown),
    ("--target", Opt::Target),
    ("--walk-wait", Opt::WalkWait),
    ("--walk-every", Opt::WalkEvery),
    ("--attribution-max-age", Opt::AttributionMaxAge),
    ("--heartbeat", Opt::Heartbeat),
    ("--uid", Opt::Uid),
    ("--capture-dir", Opt::CaptureDir),
    ("--dry-run", Opt::DryRun),
    ("--once", Opt::Once),
];

impl Opt {
    /// The option of exactly this string.
    fn exactly(string: &str) -> Option<Opt> {
        OPTIONS
            .iter()
            .find(|(declared, _)| *declared == string)
            .map(|(_, opt)| *opt)
    }

    /// As an error names it: by its strings, whatever prefix was typed.
    fn name(self) -> &'static str {
        if self == Opt::Help {
            return "-h/--help";
        }
        OPTIONS
            .iter()
            .find(|(_, opt)| *opt == self)
            .map_or("", |(declared, _)| declared)
    }

    /// Whether it stands alone, where the others take one value.
    fn is_flag(self) -> bool {
        matches!(self, Opt::Help | Opt::DryRun | Opt::Once)
    }
}

impl Args {
    /// The number an option sets, for the twelve that set one.
    fn float_mut(&mut self, opt: Opt) -> Option<&mut f64> {
        Some(match opt {
            Opt::Interval => &mut self.interval,
            Opt::WarnGib => &mut self.warn_gib,
            Opt::WarnHold => &mut self.warn_hold,
            Opt::CritGib => &mut self.crit_gib,
            Opt::CritAvailGib => &mut self.crit_avail_gib,
            Opt::CritHold => &mut self.crit_hold,
            Opt::TermGrace => &mut self.term_grace,
            Opt::Cooldown => &mut self.cooldown,
            Opt::WalkWait => &mut self.walk_wait,
            Opt::WalkEvery => &mut self.walk_every,
            Opt::AttributionMaxAge => &mut self.attribution_max_age,
            Opt::Heartbeat => &mut self.heartbeat,
            Opt::Help | Opt::Target | Opt::Uid | Opt::CaptureDir | Opt::DryRun | Opt::Once => {
                return None;
            }
        })
    }

    /// Give an option its value.
    fn take(&mut self, opt: Opt, value: &str) -> Result<(), String> {
        if let Some(number) = self.float_mut(opt) {
            *number = value.parse().map_err(|_| {
                format!(
                    "argument {}: invalid float value: {}",
                    opt.name(),
                    py::repr(value)
                )
            })?;
            return Ok(());
        }
        match opt {
            Opt::Uid => {
                self.uid = py::int(value).ok_or_else(|| {
                    format!(
                        "argument {}: invalid int value: {}",
                        opt.name(),
                        py::repr(value)
                    )
                })?;
            }
            Opt::Target => self.target.get_or_insert_default().push(value.to_string()),
            Opt::CaptureDir => self.capture_dir = value.to_string(),
            // A flag takes none, and the numbers are done above.
            _ => {}
        }
        Ok(())
    }

    /// The values the script took and could not run on: see the top of this
    /// file. Looked at once the whole line is read, so that an option given
    /// twice is judged by the value it ends with, as it ran with that one.
    fn check(&mut self) -> Result<(), String> {
        for (_, opt) in OPTIONS {
            if self.float_mut(opt).is_some_and(|number| number.is_nan()) {
                return Err(format!(
                    "argument {}: nan is not a number to wait or weigh by",
                    opt.name()
                ));
            }
        }
        if !self.interval.is_finite() || self.interval < 0.0 {
            return Err(format!(
                "argument --interval: {} is no time to sleep: it must be finite and not negative",
                py::float(self.interval)
            ));
        }
        if self.walk_wait > WAIT_MAX {
            return Err(format!(
                "argument --walk-wait: {} is longer than a wait can be: at most {} seconds",
                py::float(self.walk_wait),
                py::float(WAIT_MAX)
            ));
        }
        Ok(())
    }
}

/// What one word of the command line is, by itself.
#[derive(Debug, PartialEq)]
enum Word<'a> {
    /// No option: the value of the option before it, or nobody's.
    Plain,
    /// It looks like an option, and no option is called that.
    Unknown,
    /// A prefix that these options all begin with.
    Ambiguous(Vec<&'static str>),
    /// An option, by its name or by a prefix only it begins with, and what
    /// was attached to it with `=`.
    Option { opt: Opt, attached: Option<&'a str> },
    /// `-h` with something written straight after it, which is that.
    HelpAnd(&'a str),
}

/// `-1`, `-.5`, `-5x`: what begins as a negative number is a value and not
/// an option. (argparse's test is `-\.?\d` at the start of the word, and
/// its `\d` is any script's digit; an ASCII digit is asked for here.)
fn negative_number_like(word: &str) -> bool {
    match word.as_bytes() {
        [b'-', b'.', digit, ..] | [b'-', digit, ..] => digit.is_ascii_digit(),
        _ => false,
    }
}

/// argparse's `_parse_optional`, for a parser with these options and no
/// positional argument.
fn classify(word: &str) -> Word<'_> {
    if !word.starts_with('-') {
        return Word::Plain;
    }
    if let Some(opt) = Opt::exactly(word) {
        return Word::Option {
            opt,
            attached: None,
        };
    }
    if word == "-" {
        return Word::Plain;
    }
    let (before, attached) = match word.split_once('=') {
        Some((before, attached)) => (before, Some(attached)),
        None => (word, None),
    };
    if attached.is_some()
        && let Some(opt) = Opt::exactly(before)
    {
        return Word::Option { opt, attached };
    }
    // Prefixes. A word with two dashes is the prefix of every option that
    // begins with what stands before its `=`. So is a word with one, and it
    // is also a one-letter option with the rest written straight after:
    // `-h` is the only one there is.
    let one_dash = !word.starts_with("--");
    let mut begun: Vec<(&'static str, Opt, bool)> = Vec::new();
    for (declared, opt) in OPTIONS {
        if one_dash && word.get(..2) == Some(declared) {
            begun.push((declared, opt, true));
        } else if declared.starts_with(before) {
            begun.push((declared, opt, false));
        }
    }
    match begun.as_slice() {
        [] => {}
        [(_, _, true)] => return Word::HelpAnd(word.get(2..).unwrap_or_default()),
        [(_, opt, false)] => {
            return Word::Option {
                opt: *opt,
                attached,
            };
        }
        several => {
            return Word::Ambiguous(several.iter().map(|(declared, _, _)| *declared).collect());
        }
    }
    if negative_number_like(word) || word.contains(' ') {
        Word::Plain
    } else {
        Word::Unknown
    }
}

/// An argument as text, or the error it is not to be.
fn utf8(word: &OsStr) -> Result<&str, String> {
    word.to_str().ok_or_else(|| {
        format!(
            "an argument is not UTF-8: {}",
            py::repr(&py::text(word.as_bytes()))
        )
    })
}

fn ignored(opt: Opt, attached: &str) -> String {
    format!(
        "argument {}: ignored explicit argument {}",
        opt.name(),
        py::repr(attached)
    )
}

/// `-h` with `rest` written straight after it. argparse reads one-letter
/// options out of such a cluster: the help is printed unless what follows
/// is refused first.
fn help_and(mut rest: &str) -> Result<(), String> {
    loop {
        if rest.starts_with('-') {
            return Err(ignored(Opt::Help, rest));
        }
        // Any letter but another `h` is nobody's, and nobody's stops no help.
        let Some(after) = rest.strip_prefix('h') else {
            return Ok(());
        };
        if after.is_empty() {
            return Ok(());
        }
        if let Some(attached) = after.strip_prefix('=') {
            return Err(ignored(Opt::Help, attached));
        }
        rest = after;
    }
}

/// Read the arguments that follow the program's name.
pub(crate) fn parse(argv: &[OsString]) -> Parsed {
    match read(argv) {
        Ok(Some(args)) => Parsed::Run(args),
        Ok(None) => Parsed::Help,
        Err(message) => Parsed::Refused(message),
    }
}

/// `Ok(None)` is the help asked for.
fn read(argv: &[OsString]) -> Result<Option<Args>, String> {
    let mut args = Args::default();
    let mut nobodys: Vec<&str> = Vec::new();
    let mut words = argv.iter().peekable();
    while let Some(word) = words.next() {
        let word = utf8(word)?;
        if word == "--" {
            // No option takes it or anything after it, and there is no
            // positional argument for them to be.
            nobodys.push(word);
            for rest in words.by_ref() {
                nobodys.push(utf8(rest)?);
            }
            break;
        }
        let (opt, attached) = match classify(word) {
            Word::Plain | Word::Unknown => {
                nobodys.push(word);
                continue;
            }
            Word::Ambiguous(candidates) => {
                return Err(format!(
                    "ambiguous option: {word} could match {}",
                    candidates.join(", ")
                ));
            }
            Word::HelpAnd(rest) => {
                help_and(rest)?;
                return Ok(None);
            }
            Word::Option { opt, attached } => (opt, attached),
        };
        if opt.is_flag() {
            if let Some(attached) = attached {
                return Err(ignored(opt, attached));
            }
            match opt {
                Opt::Help => return Ok(None),
                Opt::DryRun => args.dry_run = true,
                _ => args.once = true,
            }
            continue;
        }
        let value = match attached {
            Some(value) => value,
            None => {
                // The next word, if it is one a value can be.
                let value = match words.peek().copied() {
                    Some(next) => utf8(next)?,
                    None => "--",
                };
                if value == "--" || classify(value) != Word::Plain {
                    return Err(format!("argument {}: expected one argument", opt.name()));
                }
                words.next();
                value
            }
        };
        args.take(opt, value)?;
    }
    if !nobodys.is_empty() {
        return Err(format!("unrecognized arguments: {}", nobodys.join(" ")));
    }
    args.check()?;
    Ok(Some(args))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(words: &[&str]) -> Parsed {
        let argv: Vec<OsString> = words.iter().map(OsString::from).collect();
        parse(&argv)
    }

    /// The arguments a line that is accepted comes to.
    #[track_caller]
    fn args(words: &[&str]) -> Args {
        match parsed(words) {
            Parsed::Run(args) => args,
            other => panic!("{words:?} came to {other:?}"),
        }
    }

    /// The message a line is refused with.
    #[track_caller]
    fn refused(words: &[&str]) -> String {
        match parsed(words) {
            Parsed::Refused(message) => message,
            other => panic!("{words:?} came to {other:?}"),
        }
    }

    const EVERY_LONG_OPTION: &str = "--help, --interval, --warn-gib, --warn-hold, --crit-gib, \
        --crit-avail-gib, --crit-hold, --term-grace, --cooldown, --target, --walk-wait, \
        --walk-every, --attribution-max-age, --heartbeat, --uid, --capture-dir, --dry-run, --once";

    #[test]
    fn the_defaults_are_the_scripts() {
        let defaults = args(&[]);
        assert_eq!(defaults, Args::default());
        assert_eq!(defaults.interval, 0.5);
        assert_eq!(defaults.warn_gib, 4.0);
        assert_eq!(defaults.warn_hold, 60.0);
        assert_eq!(defaults.crit_gib, 7.0);
        assert_eq!(defaults.crit_avail_gib, 2.0);
        assert_eq!(defaults.crit_hold, 15.0);
        assert_eq!(defaults.term_grace, 10.0);
        assert_eq!(defaults.cooldown, 300.0);
        assert_eq!(defaults.target, None);
        assert_eq!(defaults.walk_wait, 2.0);
        assert_eq!(defaults.walk_every, 10.0);
        assert_eq!(defaults.attribution_max_age, 300.0);
        assert_eq!(defaults.heartbeat, 1800.0);
        assert_eq!(defaults.uid, 1000);
        assert_eq!(defaults.capture_dir, "/var/log/gpuwatchdog");
        assert!(!defaults.dry_run);
        assert!(!defaults.once);
    }

    /// An option that takes a number, and how to read what it set.
    type Number = (&'static str, fn(&Args) -> f64);

    /// The twelve of them.
    fn numbers() -> [Number; 12] {
        [
            ("--interval", |a| a.interval),
            ("--warn-gib", |a| a.warn_gib),
            ("--warn-hold", |a| a.warn_hold),
            ("--crit-gib", |a| a.crit_gib),
            ("--crit-avail-gib", |a| a.crit_avail_gib),
            ("--crit-hold", |a| a.crit_hold),
            ("--term-grace", |a| a.term_grace),
            ("--cooldown", |a| a.cooldown),
            ("--walk-wait", |a| a.walk_wait),
            ("--walk-every", |a| a.walk_every),
            ("--attribution-max-age", |a| a.attribution_max_age),
            ("--heartbeat", |a| a.heartbeat),
        ]
    }

    #[test]
    fn each_number_sets_its_own_and_nothing_else() {
        for (name, read) in numbers() {
            let attached = format!("{name}=42.5");
            for words in [vec![name, "42.5"], vec![attached.as_str()]] {
                let given = args(&words);
                assert_eq!(read(&given), 42.5, "{words:?}");
                let mut put_back = given.clone();
                *put_back
                    .float_mut(Opt::exactly(name).expect("an option"))
                    .expect("a number") = read(&Args::default());
                assert_eq!(
                    put_back,
                    Args::default(),
                    "{words:?} set something else too"
                );
            }
            // One value, and it must be a number.
            assert_eq!(
                refused(&[name]),
                format!("argument {name}: expected one argument")
            );
            assert_eq!(
                refused(&[name, "many"]),
                format!("argument {name}: invalid float value: 'many'")
            );
            assert_eq!(
                refused(&[&format!("{name}=")]),
                format!("argument {name}: invalid float value: ''")
            );
        }
    }

    #[test]
    fn the_other_options() {
        assert_eq!(args(&["--uid", "1001"]).uid, 1001);
        assert_eq!(args(&["--uid=0"]).uid, 0);
        assert_eq!(
            args(&["--capture-dir", "/t/captures"]).capture_dir,
            "/t/captures"
        );
        assert_eq!(args(&["--capture-dir=rel"]).capture_dir, "rel");
        // Empty is a value: of a directory, and of a target.
        assert_eq!(args(&["--capture-dir="]).capture_dir, "");
        assert_eq!(args(&["--capture-dir", ""]).capture_dir, "");
        assert_eq!(args(&["--target="]).target, Some(vec![String::new()]));
        assert_eq!(args(&["--target", ""]).target, Some(vec![String::new()]));
        assert!(args(&["--dry-run"]).dry_run);
        assert!(args(&["--once"]).once);
        let both = args(&["--once", "--dry-run", "--dry-run"]);
        assert!(both.once && both.dry_run);

        assert_eq!(refused(&["--uid"]), "argument --uid: expected one argument");
        assert_eq!(
            refused(&["--target"]),
            "argument --target: expected one argument"
        );
        assert_eq!(
            refused(&["--capture-dir"]),
            "argument --capture-dir: expected one argument"
        );
        // A flag takes nothing, not even nothing.
        assert_eq!(
            refused(&["--dry-run=1"]),
            "argument --dry-run: ignored explicit argument '1'"
        );
        assert_eq!(
            refused(&["--dry-run="]),
            "argument --dry-run: ignored explicit argument ''"
        );
        assert_eq!(
            refused(&["--once=1"]),
            "argument --once: ignored explicit argument '1'"
        );
        assert_eq!(
            refused(&["--help=1"]),
            "argument -h/--help: ignored explicit argument '1'"
        );
        assert_eq!(
            refused(&["-h=1"]),
            "argument -h/--help: ignored explicit argument '1'"
        );
        assert_eq!(
            refused(&["-h="]),
            "argument -h/--help: ignored explicit argument ''"
        );
    }

    #[test]
    fn the_unit_and_its_drop_in() {
        let armed = args(&["--target", "floorp", "--target", "hellfire"]);
        assert_eq!(
            armed.target,
            Some(vec!["floorp".to_string(), "hellfire".to_string()])
        );
        assert!(!armed.dry_run);
        let trial = args(&["--dry-run", "--target", "floorp", "--target", "hellfire"]);
        assert!(trial.dry_run);
        assert_eq!(trial.target, armed.target);
    }

    #[test]
    fn given_twice() {
        // A scalar keeps the last; the tests' own --capture-dir relies on it.
        assert_eq!(args(&["--interval", "1", "--interval", "2"]).interval, 2.0);
        assert_eq!(
            args(&["--capture-dir", "/a", "--capture-dir=/b"]).capture_dir,
            "/b"
        );
        assert_eq!(args(&["--uid", "1", "--uid", "2"]).uid, 2);
        // --target keeps them all, as given: the set is the watchdog's to make.
        assert_eq!(
            args(&["--target", "a", "--target", "b", "--target=a"]).target,
            Some(vec!["a".to_string(), "b".to_string(), "a".to_string()])
        );
        assert_eq!(
            args(&["--target=", "--target", ""]).target,
            Some(vec![String::new(); 2])
        );
    }

    #[test]
    fn a_value_that_begins_with_a_dash() {
        assert_eq!(args(&["--warn-hold", "-1"]).warn_hold, -1.0);
        assert_eq!(args(&["--warn-hold", "-.5"]).warn_hold, -0.5);
        assert_eq!(args(&["--warn-hold", "-1e5"]).warn_hold, -100000.0);
        assert_eq!(args(&["--uid", "-1"]).uid, -1);
        assert_eq!(args(&["--target", "-"]).target, Some(vec!["-".to_string()]));
        assert_eq!(
            args(&["--target", "-5x"]).target,
            Some(vec!["-5x".to_string()])
        );
        assert_eq!(
            args(&["--target", "-.5x"]).target,
            Some(vec!["-.5x".to_string()])
        );
        assert_eq!(
            args(&["--target", "-x y"]).target,
            Some(vec!["-x y".to_string()])
        );
        assert_eq!(
            args(&["--target", " -x"]).target,
            Some(vec![" -x".to_string()])
        );
        assert_eq!(
            args(&["--target", "Isolated Web Co"]).target,
            Some(vec!["Isolated Web Co".to_string()])
        );
        // Attached, anything is a value.
        assert_eq!(args(&["--target=-x"]).target, Some(vec!["-x".to_string()]));
        assert_eq!(args(&["--target=--"]).target, Some(vec!["--".to_string()]));
        assert_eq!(
            args(&["--target=--once"]).target,
            Some(vec!["--once".to_string()])
        );
        assert_eq!(
            args(&["--target=a=b"]).target,
            Some(vec!["a=b".to_string()])
        );
        assert_eq!(args(&["--cooldown=-inf"]).cooldown, f64::NEG_INFINITY);
        // Apart, what looks like an option is one, and the value is missing.
        assert_eq!(
            refused(&["--target", "-x"]),
            "argument --target: expected one argument"
        );
        assert_eq!(
            refused(&["--target", "-.x"]),
            "argument --target: expected one argument"
        );
        assert_eq!(
            refused(&["--cooldown", "-inf"]),
            "argument --cooldown: expected one argument"
        );
        assert_eq!(
            refused(&["--interval", "--once"]),
            "argument --interval: expected one argument"
        );
        assert_eq!(
            refused(&["--interval", "-h"]),
            "argument --interval: expected one argument"
        );
        assert_eq!(
            refused(&["--target", "-hx"]),
            "argument --target: expected one argument"
        );
        assert_eq!(
            refused(&["--target", "--target"]),
            "argument --target: expected one argument"
        );
        assert_eq!(
            refused(&["--target", "--"]),
            "argument --target: expected one argument"
        );
        assert_eq!(
            refused(&["--interval", "--", "5"]),
            "argument --interval: expected one argument"
        );
        // A value it is, and no number.
        assert_eq!(
            refused(&["--interval", "-"]),
            "argument --interval: invalid float value: '-'"
        );
        assert_eq!(
            refused(&["--interval", "-5x"]),
            "argument --interval: invalid float value: '-5x'"
        );
    }

    #[test]
    fn numbers_are_read_as_python_read_them() {
        let number = |text: &str| args(&[&format!("--warn-hold={text}")]).warn_hold;
        for (text, value) in [
            ("5", 5.0),
            ("+5", 5.0),
            (".5", 0.5),
            ("5.", 5.0),
            ("1.e5", 100000.0),
            ("1e3", 1000.0),
            ("1E-3", 0.001),
            ("1e+5", 100000.0),
            ("-.5e-3", -0.0005),
            ("0", 0.0),
            ("1e400", f64::INFINITY),
            ("-1e400", f64::NEG_INFINITY),
            ("1e-400", 0.0),
            ("inf", f64::INFINITY),
            ("+inf", f64::INFINITY),
            ("INF", f64::INFINITY),
            ("Infinity", f64::INFINITY),
            ("iNfInItY", f64::INFINITY),
            ("-Infinity", f64::NEG_INFINITY),
        ] {
            assert_eq!(number(text), value, "{text}");
        }
        assert!(number("-0").is_sign_negative() && number("-0") == 0.0);
        assert!(number("-0.0").is_sign_negative());
        for text in [
            "", "0x10", "1,5", "1e", "1e+", "e5", ".", "+.", "+-1", "--5", "1d5", "1f", "infinit",
            "in f", "nan(1)", "0b1", "1 2", "1\0", "many",
        ] {
            assert_eq!(
                refused(&[&format!("--warn-hold={text}")]),
                format!(
                    "argument --warn-hold: invalid float value: {}",
                    py::repr(text)
                ),
            );
        }
        // Python's float() took these three as well; they are refused here.
        for text in [" 1 ", "1_000", "\u{661}\u{662}"] {
            assert!(refused(&[&format!("--warn-hold={text}")]).contains("invalid float value"));
        }

        // --uid is an int.
        for (text, value) in [("+5", 5), ("0012", 12), ("1_0", 10), ("-0", 0), ("-1", -1)] {
            assert_eq!(args(&[&format!("--uid={text}")]).uid, value, "{text}");
        }
        assert_eq!(
            args(&["--uid", "99999999999999999999"]).uid,
            99_999_999_999_999_999_999
        );
        for text in ["1.5", "", "0x10", "1e3", "-", "q", "1__0", "_1"] {
            assert_eq!(
                refused(&[&format!("--uid={text}")]),
                format!("argument --uid: invalid int value: {}", py::repr(text)),
            );
        }
        // Python's int() took spaces around the number, and a number of any
        // size; here neither.
        assert_eq!(
            refused(&["--uid", " 7 "]),
            "argument --uid: invalid int value: ' 7 '"
        );
        assert_eq!(
            refused(&["--uid", "340282366920938463463374607431768211456"]),
            "argument --uid: invalid int value: '340282366920938463463374607431768211456'"
        );
    }

    #[test]
    fn a_prefix_only_one_option_begins_with() {
        assert!(args(&["--dry"]).dry_run);
        assert!(args(&["--d"]).dry_run);
        assert!(args(&["--onc"]).once);
        assert!(args(&["--o"]).once);
        assert_eq!(args(&["--warn-g", "5"]).warn_gib, 5.0);
        assert_eq!(args(&["--warn-g=5"]).warn_gib, 5.0);
        assert_eq!(args(&["--warn-h", "5"]).warn_hold, 5.0);
        assert_eq!(args(&["--i", "5"]).interval, 5.0);
        assert_eq!(args(&["--hea", "3"]).heartbeat, 3.0);
        assert_eq!(args(&["--ta", "x"]).target, Some(vec!["x".to_string()]));
        assert_eq!(args(&["--ta=a=b"]).target, Some(vec!["a=b".to_string()]));
        assert_eq!(args(&["--te", "1"]).term_grace, 1.0);
        assert_eq!(args(&["--crit-g", "1"]).crit_gib, 1.0);
        assert_eq!(args(&["--crit-a", "1"]).crit_avail_gib, 1.0);
        assert_eq!(args(&["--crit-h", "1"]).crit_hold, 1.0);
        assert_eq!(args(&["--co", "1"]).cooldown, 1.0);
        assert_eq!(args(&["--ca", "x"]).capture_dir, "x");
        assert_eq!(args(&["--u", "5"]).uid, 5);
        assert_eq!(args(&["--a", "5"]).attribution_max_age, 5.0);
        assert_eq!(args(&["--walk-w", "1"]).walk_wait, 1.0);
        assert_eq!(args(&["--walk-e", "1"]).walk_every, 1.0);
        assert_eq!(parsed(&["--hel"]), Parsed::Help);
        // The error names the option, not what was typed.
        assert_eq!(
            refused(&["--dry=1"]),
            "argument --dry-run: ignored explicit argument '1'"
        );
        assert_eq!(
            refused(&["--i", "x"]),
            "argument --interval: invalid float value: 'x'"
        );
        assert_eq!(refused(&["--u"]), "argument --uid: expected one argument");
        // Longer than an option is no prefix of it, and case counts.
        assert_eq!(
            refused(&["--dry-runx"]),
            "unrecognized arguments: --dry-runx"
        );
        assert_eq!(
            refused(&["--interval5"]),
            "unrecognized arguments: --interval5"
        );
        assert_eq!(
            refused(&["--intervalx=5"]),
            "unrecognized arguments: --intervalx=5"
        );
        assert_eq!(refused(&["--UID", "5"]), "unrecognized arguments: --UID 5");
    }

    #[test]
    fn a_prefix_several_options_begin_with() {
        let could = |typed: &str, candidates: &str| {
            assert_eq!(
                refused(&[typed, "5"]),
                format!("ambiguous option: {typed} could match {candidates}")
            );
        };
        could("--warn", "--warn-gib, --warn-hold");
        could("--warn=5", "--warn-gib, --warn-hold");
        could("--w", "--warn-gib, --warn-hold, --walk-wait, --walk-every");
        could("--wal", "--walk-wait, --walk-every");
        could("--he", "--help, --heartbeat");
        could("--h", "--help, --heartbeat");
        could(
            "--c",
            "--crit-gib, --crit-avail-gib, --crit-hold, --cooldown, --capture-dir",
        );
        could("--cr", "--crit-gib, --crit-avail-gib, --crit-hold");
        could("--crit-", "--crit-gib, --crit-avail-gib, --crit-hold");
        could("--t", "--term-grace, --target");
        could("--=5", EVERY_LONG_OPTION);
        could("-=5", &format!("-h, {EVERY_LONG_OPTION}"));
        could("-=", &format!("-h, {EVERY_LONG_OPTION}"));
    }

    #[test]
    fn what_nobody_takes_is_reported_last_and_together() {
        for (words, nobodys) in [
            (vec!["--bogus"], "--bogus"),
            (vec!["extra"], "extra"),
            (vec!["--"], "--"),
            (vec!["--", "foo"], "-- foo"),
            (vec!["--once", "--", "--interval", "5"], "-- --interval 5"),
            (vec!["--", "-h"], "-- -h"),
            (vec!["--bogus", "--", "-h"], "--bogus -- -h"),
            (vec!["--bogus", "5"], "--bogus 5"),
            (vec!["--bogus=5"], "--bogus=5"),
            (vec!["-target", "x"], "-target x"),
            (vec!["-"], "-"),
            (vec![""], ""),
            (vec!["a b"], "a b"),
            (vec!["-5"], "-5"),
            (vec!["-x"], "-x"),
            (vec!["-xh"], "-xh"),
            (vec!["-H"], "-H"),
            (vec!["-x y"], "-x y"),
            (vec!["---x"], "---x"),
            (vec!["--target x"], "--target x"),
            (vec!["--tar x=1"], "--tar x=1"),
            (vec!["--interval", "1", "2"], "2"),
            (
                vec![
                    "--interval",
                    "5",
                    "extra",
                    "--bogus=1",
                    "-x",
                    "-5",
                    "",
                    "a b",
                    "--",
                    "--once",
                ],
                "extra --bogus=1 -x -5  a b -- --once",
            ),
        ] {
            assert_eq!(
                refused(&words),
                format!("unrecognized arguments: {nobodys}"),
                "{words:?}"
            );
        }
        // An error that stands on the line comes before them.
        assert_eq!(
            refused(&["--bogus", "--interval", "x"]),
            "argument --interval: invalid float value: 'x'"
        );
        assert_eq!(
            refused(&["extra", "--uid", "q"]),
            "argument --uid: invalid int value: 'q'"
        );
        assert_eq!(
            refused(&["extra", "--w", "5"]).split(':').next(),
            Some("ambiguous option")
        );
    }

    #[test]
    fn help_before_the_first_error() {
        for words in [
            vec!["-h"],
            vec!["--help"],
            vec!["--hel"],
            vec!["--bogus", "-h"],
            vec!["-x", "-h"],
            vec!["-h", "--w", "5"],
            vec!["-h", "--interval", "x"],
            vec!["--interval", "1", "-h", "extra"],
            vec!["-h", "--"],
            vec!["-h", "-h"],
            vec!["--once", "--dry-run", "--target", "floorp", "-h"],
            // A value that would be refused once the line was read.
            vec!["--interval", "nan", "-h"],
            vec!["--interval=-1", "--help"],
            // -h with letters written after it.
            vec!["-hx"],
            vec!["-help"],
            vec!["-hh"],
            vec!["-h5"],
            vec!["-hx=1"],
        ] {
            assert_eq!(parsed(&words), Parsed::Help, "{words:?}");
        }
        assert_eq!(
            refused(&["--w", "5", "-h"]),
            "ambiguous option: --w could match --warn-gib, --warn-hold, --walk-wait, --walk-every"
        );
        assert_eq!(
            refused(&["--interval", "x", "-h"]),
            "argument --interval: invalid float value: 'x'"
        );
        assert_eq!(
            refused(&["--dry-run=1", "-h"]),
            "argument --dry-run: ignored explicit argument '1'"
        );
        assert_eq!(refused(&["--", "-h"]), "unrecognized arguments: -- -h");
        assert_eq!(
            refused(&["-h-x"]),
            "argument -h/--help: ignored explicit argument '-x'"
        );
        assert_eq!(
            refused(&["-hh-x"]),
            "argument -h/--help: ignored explicit argument '-x'"
        );
        assert_eq!(
            refused(&["-hh="]),
            "argument -h/--help: ignored explicit argument ''"
        );
        assert_eq!(
            refused(&["-hh=1"]),
            "argument -h/--help: ignored explicit argument '1'"
        );
    }

    // The values the script took and could not run on. Each is this
    // program's own refusal: the script went on to its first sleep or wait
    // and died there, or ran with a comparison that is never true.
    #[test]
    fn values_the_script_could_not_run_on_are_refused() {
        for (name, _) in numbers() {
            for nan in ["nan", "NaN", "-nan", "+nan"] {
                let message = refused(&[&format!("{name}={nan}")]);
                assert!(
                    message.starts_with(&format!("argument {name}: nan ")),
                    "{message}"
                );
            }
        }
        for interval in ["-1", "-0.5", "-1e-300", "inf", "-inf", "1e400"] {
            let message = refused(&[&format!("--interval={interval}")]);
            assert!(message.starts_with("argument --interval: "), "{message}");
        }
        assert_eq!(
            refused(&["--interval=-1"]),
            "argument --interval: -1.0 is no time to sleep: it must be finite and not negative"
        );
        for wait in ["inf", "9223372037", "9.3e9", "1e300"] {
            let message = refused(&[&format!("--walk-wait={wait}")]);
            assert!(message.starts_with("argument --walk-wait: "), "{message}");
        }
        assert_eq!(
            refused(&["--walk-wait=inf"]),
            "argument --walk-wait: inf is longer than a wait can be: at most 9223372036.0 seconds"
        );
        // Judged by the value it ends with.
        assert_eq!(
            args(&["--interval", "nan", "--interval", "0.5"]).interval,
            0.5
        );
        assert_eq!(args(&["--walk-wait=inf", "--walk-wait=2"]).walk_wait, 2.0);
        assert!(
            refused(&["--interval", "1", "--interval=nan"])
                .starts_with("argument --interval: nan ")
        );
        // And after what argparse itself would have said.
        assert_eq!(
            refused(&["--interval=-1", "extra"]),
            "unrecognized arguments: extra"
        );
    }

    // Everything else the script took, it still takes: no value is checked
    // for sense.
    #[test]
    fn every_other_value_passes() {
        assert_eq!(args(&["--interval", "0"]).interval, 0.0);
        assert_eq!(args(&["--interval", "-0.0"]).interval, 0.0);
        assert_eq!(args(&["--interval", "9e9"]).interval, 9e9);
        assert_eq!(args(&["--walk-wait", "0"]).walk_wait, 0.0);
        assert_eq!(args(&["--walk-wait", "-5"]).walk_wait, -5.0);
        assert_eq!(args(&["--walk-wait=-inf"]).walk_wait, f64::NEG_INFINITY);
        assert_eq!(args(&["--walk-wait", "9223372036"]).walk_wait, 9223372036.0);
        assert_eq!(args(&["--heartbeat", "0"]).heartbeat, 0.0);
        assert_eq!(args(&["--walk-every", "0"]).walk_every, 0.0);
        for (name, read) in numbers() {
            if name == "--interval" {
                continue;
            }
            assert_eq!(read(&args(&[name, "-1"])), -1.0, "{name}");
            assert_eq!(read(&args(&[name, "0"])), 0.0, "{name}");
            assert_eq!(
                read(&args(&[&format!("{name}=-inf")])),
                f64::NEG_INFINITY,
                "{name}"
            );
            if name != "--walk-wait" {
                assert_eq!(read(&args(&[name, "inf"])), f64::INFINITY, "{name}");
            }
        }
        assert_eq!(args(&["--uid", "-1"]).uid, -1);
        // Targets that cannot match are the watchdog's to leave out, loudly.
        let odd = [
            "",
            "Isolated Web Con",
            "fire\tfox",
            "fire\\tfox",
            "\u{20ac}\u{20ac}\u{20ac}",
        ];
        let mut words = Vec::new();
        for target in odd {
            words.extend(["--target", target]);
        }
        assert_eq!(args(&words).target, Some(odd.map(String::from).to_vec()));
    }

    #[test]
    fn an_argument_that_is_not_utf8_is_refused() {
        let parsed_of = |words: &[&[u8]]| {
            let argv: Vec<OsString> = words
                .iter()
                .map(|word| OsStr::from_bytes(word).to_os_string())
                .collect();
            parse(&argv)
        };
        let message = "an argument is not UTF-8: 'fl\\\\xffrp'".to_string();
        assert_eq!(
            parsed_of(&[b"--target", b"fl\xffrp"]),
            Parsed::Refused(message.clone())
        );
        assert_eq!(
            parsed_of(&[b"--target=fl\xffrp"]),
            Parsed::Refused("an argument is not UTF-8: '--target=fl\\\\xffrp'".to_string())
        );
        assert_eq!(parsed_of(&[b"fl\xffrp"]), Parsed::Refused(message.clone()));
        assert_eq!(
            parsed_of(&[b"--", b"fl\xffrp"]),
            Parsed::Refused(message.clone())
        );
        assert_eq!(
            parsed_of(&[b"--capture-dir", b"fl\xffrp", b"--once"]),
            Parsed::Refused(message.clone())
        );
        // Where it stands: the help asked for before it is given, and an
        // error before it is the error.
        assert_eq!(parsed_of(&[b"-h", b"fl\xffrp"]), Parsed::Help);
        assert_eq!(
            parsed_of(&[b"--interval", b"x", b"fl\xffrp"]),
            Parsed::Refused("argument --interval: invalid float value: 'x'".to_string())
        );
        assert_eq!(
            parsed_of(&[b"fl\xffrp", b"--interval", b"x"]),
            Parsed::Refused(message)
        );
        // What is UTF-8 passes, whatever it is.
        let euro = "\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}";
        assert_eq!(
            args(&["--target", euro]).target,
            Some(vec![euro.to_string()])
        );
        assert_eq!(
            args(&["--target", "fen\u{ea}tre"]).target,
            Some(vec!["fen\u{ea}tre".to_string()])
        );
    }

    #[test]
    fn the_help_names_every_option_and_this_program() {
        let help = help();
        for (declared, _) in OPTIONS {
            // The usage names the help by its short form alone, as argparse's did.
            let in_usage = declared == "--help" || USAGE.contains(&format!("[{declared}"));
            assert!(in_usage, "{declared} is not in the usage");
            // An entry begins two spaces in; what an option does, far more.
            let listed = OPTIONS_HELP.lines().any(|line| {
                line.strip_prefix("  -")
                    .is_some_and(|_| line.split([' ', ',']).any(|word| word == declared))
            });
            assert!(listed, "{declared} is not in the help");
        }
        assert!(USAGE.starts_with("usage: gpuwatchdog [-h]"));
        assert!(help.starts_with(USAGE));
        assert!(help.contains(
            "\n\ngpuwatchdog - stop a GPU memory runaway before the kernel picks the victim.\n"
        ));
        assert!(
            help.contains("\n  gpuwatchdog --once                  print one reading and exit\n")
        );
        assert!(
            help.contains(
                "\n\noptions:\n  -h, --help            show this help message and exit\n"
            )
        );
        assert!(help.ends_with("  --once                print one reading and exit"));
        // The script's own name is gone, and nothing is wider than argparse
        // made it.
        assert!(!help.contains(".py"));
        for line in help.lines() {
            assert!(line.chars().count() <= 80, "{line}");
            assert!(py::all_printable(line), "{line:?}");
        }
        assert_eq!(
            error_line("unrecognized arguments: --bogus"),
            "gpuwatchdog: error: unrecognized arguments: --bogus"
        );
    }
}
