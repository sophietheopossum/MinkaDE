//! Python, where what the watchdog prints or decides depends on it.
//!
//! The script this crate replaces was Python, and its captures, its log
//! lines and the recipes that grep them were shaped by how Python prints a
//! float, a tuple or an error, by what it calls whitespace, a line and a
//! printable character, and by how it reads a number. Each function here is
//! one of those, named after what it stands for, and its tests hold it to
//! answers taken from the interpreter (CPython 3.14.10, 30/11/2026).
//!
//! What Rust does on its own differs in every one of them: `{}` prints a
//! float as `4` where Python prints `4.0`, `{:?}` quotes a string with
//! double quotes and braces its escapes, `split_whitespace` does not split
//! at U+001C to U+001F, `lines` does not split at a lone carriage return,
//! and `parse` reads neither `+12` nor `1_2` as an integer.

use std::fmt;

use crate::py_printable::NONPRINTABLE;
use crate::world::{EEXIST, OsError, World};

// ---- reading -------------------------------------------------------------

/// What a /proc file says, from its bytes: `open(path, encoding="utf-8",
/// errors="backslashreplace", newline="")`. Every read of /proc goes
/// through here.
///
/// A name in one is whatever bytes its process chose, and the kernel cuts a
/// comm at 15 of them, in the middle of a character if that is where the
/// 15th falls. Read strictly, such a name raised UnicodeDecodeError in the
/// script, which was caught nowhere: one DRM client with one ended the
/// watchdog at every walk, the walk at start-up included, for as long as
/// that client ran. Read loosely (`from_utf8_lossy`), two different names
/// become one. So a byte that is not UTF-8 comes back as its `\xNN` escape,
/// in lower-case hex, which prints anywhere and is the same at every read,
/// as the comparison of a pinned target with what is there now needs. Nor
/// is a carriage return made a newline: "hellfire\r" must not read as
/// hellfire. A byte order mark is not dropped either.
///
/// A backslash that really is in the file stays one backslash, so the bytes
/// `ab\xc3` and `ab` with a byte 0xC3 read the same. That is known, and is
/// why a `--target` may not hold a backslash.
pub(crate) fn text(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        for byte in chunk.invalid() {
            out.push_str("\\x");
            push_hex(&mut out, u32::from(*byte), 2);
        }
    }
    out
}

/// `value` as `digits` lower-case hex digits, the high ones first.
fn push_hex(out: &mut String, value: u32, digits: u32) {
    for place in (0..digits).rev() {
        let nibble = value.checked_shr(place * 4).unwrap_or(0) & 0xf;
        out.push(char::from_digit(nibble, 16).unwrap_or('0'));
    }
}

/// `str.isspace()` of one character: the whitespace of `split()` and
/// `strip()`. 29 characters in Python 3.14, among them U+001C to U+001F,
/// which Rust's `char::is_whitespace` leaves out; NUL and U+200B are not.
pub(crate) fn is_space(c: char) -> bool {
    matches!(
        u32::from(c),
        0x09..=0x0d
            | 0x1c..=0x1f
            | 0x20
            | 0x85
            | 0xa0
            | 0x1680
            | 0x2000..=0x200a
            | 0x2028
            | 0x2029
            | 0x202f
            | 0x205f
            | 0x3000
    )
}

/// `text.split()`: the words between runs of whitespace, never an empty one.
pub(crate) fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_space).filter(|word| !word.is_empty())
}

/// `text.strip()`.
pub(crate) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.splitlines()`. A line ends at `\n`, `\r`, `\r\n` (one end, not
/// two), U+000B, U+000C, U+001C, U+001D, U+001E, U+0085, U+2028 or U+2029,
/// and an end at the very end adds no empty last line. U+001F ends no line,
/// though it is whitespace.
///
/// The kernel prints none of these but `\n` in a meminfo or an fdinfo, but
/// an fdinfo is partly its client's text, and what counts as a line decides
/// which line a key is found on.
pub(crate) fn splitlines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut rest = text.char_indices().peekable();
    while let Some((at, c)) = rest.next() {
        if !matches!(
            u32::from(c),
            0x0a | 0x0b | 0x0c | 0x0d | 0x1c | 0x1d | 0x1e | 0x85 | 0x2028 | 0x2029
        ) {
            continue;
        }
        lines.push(text.get(start..at).unwrap_or_default());
        start = at + c.len_utf8();
        if c == '\r'
            && let Some(&(newline, '\n')) = rest.peek()
        {
            rest.next();
            start = newline + 1;
        }
    }
    if start < text.len() {
        lines.push(text.get(start..).unwrap_or_default());
    }
    lines
}

/// `text.partition(separator)`, less its middle: what is before the first
/// `separator` and what is after it. With none, the whole text and nothing:
/// a meminfo line that is exactly `GPUActive` still has that key.
pub(crate) fn partition(text: &str, separator: char) -> (&str, &str) {
    text.split_once(separator).unwrap_or((text, ""))
}

/// `text.rpartition(separator)[2]`: what follows the last `separator`, and
/// the whole text when there is none. A comm can hold spaces and
/// parentheses, so in a `stat` everything after the last `)` is positional.
pub(crate) fn after_last(text: &str, separator: char) -> &str {
    text.rsplit_once(separator).map_or(text, |(_, tail)| tail)
}

/// `text.removesuffix(suffix)`: one `suffix` off the end, if it is there,
/// and nothing else. Not `trim_end`: stripped of all its whitespace,
/// " floorp " read as floorp, an allowlisted name, and so was a target.
pub(crate) fn removesuffix<'a>(text: &'a str, suffix: &str) -> &'a str {
    text.strip_suffix(suffix).unwrap_or(text)
}

/// `entry.isdigit()`, for a name in /proc: not empty, and ASCII digits
/// only. (Python's is wider, by digits of other scripts that `int()` then
/// takes or refuses; /proc has none.)
pub(crate) fn isdigit(entry: &str) -> bool {
    !entry.is_empty() && entry.bytes().all(|byte| byte.is_ascii_digit())
}

/// `int(token)`, for one word out of `split()` or a name that passed
/// `isdigit()`: an optional sign, then decimal digits with single
/// underscores allowed between them and leading zeros allowed. `None` is
/// Python's ValueError, which the script never caught: it is for the caller
/// to end the watchdog on, not to read as 0.
///
/// Python's integers have no largest one; here a number that does not fit
/// 128 bits is refused. The kernel prints nothing near that.
pub(crate) fn int(token: &str) -> Option<i128> {
    let (negative, digits) = match token.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, token.strip_prefix('+').unwrap_or(token)),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut value: i128 = 0;
    for byte in digits.bytes() {
        match byte {
            b'0'..=b'9' => {
                value = value
                    .checked_mul(10)?
                    .checked_add(i128::from(byte.wrapping_sub(b'0')))?;
            }
            b'_' => {}
            _ => return None,
        }
    }
    Some(if negative {
        value.checked_neg()?
    } else {
        value
    })
}

// ---- printing --------------------------------------------------------------

/// `str(value)` of a float, as an f-string prints an option back
/// (`warn 4.0 GiB/60.0s`): the shortest digits that read back as the same
/// double, always with a decimal point or an exponent, the exponent signed
/// and of at least two digits (`1e+16`, `1e-05`), and `nan`, `inf`, `-inf`.
///
/// Rust's `{:?}` picks the same digits and turns to an exponent at the same
/// two sizes (1e16 and 1e-4), so only the exponent's spelling and the three
/// names differ.
pub(crate) fn float(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    let plain = format!("{value:?}");
    match plain.split_once('e') {
        None => plain,
        Some((mantissa, exponent)) => {
            let (sign, digits) = match exponent.strip_prefix('-') {
                Some(digits) => ('-', digits),
                None => ('+', exponent),
            };
            format!("{mantissa}e{sign}{digits:0>2}")
        }
    }
}

/// `f"{value:.2f}"`, `:.1f` and `:.0f`: the double's exact value rounded to
/// `places` decimals, ties to even, a negative that rounds to zero keeping
/// its sign (`-0.00`), and never an exponent. Rust's `{:.2}` does all of
/// that; it prints `NaN` where Python prints `nan`.
pub(crate) fn fixed(value: f64, places: usize) -> String {
    if value.is_nan() {
        "nan".to_string()
    } else {
        format!("{value:.places$}")
    }
}

/// `str(value)` of a bool: `dry-run: False`. A recipe that counts real
/// interventions greps for exactly that line.
pub(crate) fn bool(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

/// `str(None)`: `target=None`.
pub(crate) const NONE: &str = "None";

/// `str.isprintable()` of one character, by Python 3.14's own table: false
/// for a control, a format character, a separator other than the ASCII
/// space, a surrogate, a private-use or an unassigned code point.
pub(crate) fn is_printable(c: char) -> bool {
    let code = u32::from(c);
    NONPRINTABLE
        .binary_search_by(|&(low, high)| {
            if high < code {
                std::cmp::Ordering::Less
            } else if low > code {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_err()
}

/// `text.isprintable()`: every character prints. True of the empty string.
pub(crate) fn all_printable(text: &str) -> bool {
    text.chars().all(is_printable)
}

/// `repr(c)[1:-1]` of a character that does not print: `\t`, `\n`, `\r`,
/// else `\xNN` up to U+00FF, `\uNNNN` up to U+FFFF and `\UNNNNNNNN` beyond,
/// in lower-case hex.
fn push_escape(out: &mut String, c: char) {
    match c {
        '\t' => out.push_str("\\t"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        _ => {
            let code = u32::from(c);
            let (lead, digits) = match code {
                0..=0xff => ('x', 2),
                0x100..=0xffff => ('u', 4),
                _ => ('U', 8),
            };
            out.push('\\');
            out.push(lead);
            push_hex(out, code, digits);
        }
    }
}

/// The script's `_printable()`: `text` with each character that does not
/// print, other than those in `keep`, as its escape: a newline as `\n`, an
/// escape sequence's ESC as `\x1b`. So no name begins a line of its own in
/// the journal or in a capture's table, and a status whose Name was given a
/// carriage return keeps to its line.
///
/// The escape is the one `repr()` gives. In the script that mattered
/// because it imported no codec, which a first use at a stage would have
/// read from the disk; here the table and this code are in the program
/// itself, which is held in RAM with the rest of it.
///
/// A backslash and both quotes print, so they pass as they are: a name with
/// a backslash in it keeps one backslash.
pub(crate) fn printable(text: &str, keep: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if is_printable(c) || keep.contains(c) {
            out.push(c);
        } else {
            push_escape(&mut out, c);
        }
    }
    out
}

/// `repr(text)` of a str, as a tuple, a list and an error's path print one:
/// in double quotes if it holds an apostrophe and no double quote, else in
/// single quotes; a backslash doubled, the quote in use escaped, and what
/// does not print as its escape.
///
/// So the same name prints three ways, and each is what a grep expects: in
/// a tuple quoted, with every backslash an escape brought doubled
/// (`'Benutzeroberfl\\xc3'`); in a log line's `name(pid)` and in a capture's
/// table bare, with single backslashes.
pub(crate) fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for c in text.chars() {
        if c == '\\' || c == quote {
            out.push('\\');
            out.push(c);
        } else if is_printable(c) {
            out.push(c);
        } else {
            push_escape(&mut out, c);
        }
    }
    out.push(quote);
    out
}

/// `str(items)` of a list of str: `['floorp', 'hellfire']`, and `[]`.
/// (`sorted()` of strs is by code point, which is the order of their UTF-8
/// bytes: Rust's own order of `String`s, and of a `BTreeSet` of them.)
pub(crate) fn list<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> String {
    let mut out = String::from("[");
    for (place, item) in items.into_iter().enumerate() {
        if place > 0 {
            out.push_str(", ");
        }
        out.push_str(&repr(item.as_ref()));
    }
    out.push(']');
    out
}

/// `str((pid, kib, comm))`, the tuple a target is: `(5000003, 8388608,
/// 'floorp')`. The two numbers print as Python prints an int, which is how
/// Rust prints one.
pub(crate) fn tuple(pid: impl fmt::Display, kib: impl fmt::Display, comm: &str) -> String {
    format!("({pid}, {kib}, {})", repr(comm))
}

/// `os.strerror(errno)`: the C library's own words, `Permission denied`,
/// without the ` (os error 13)` that Rust's `io::Error` adds.
pub(crate) fn strerror(errno: i32) -> String {
    crate::service::strerror(errno)
}

// ---- the clock -----------------------------------------------------------------

/// Whether `time.sleep(seconds)` raised OverflowError ("timestamp out of
/// range for C PyTime_t"): the seconds, as nanoseconds, do not fit 64 bits.
/// True from 9223372036.854776 up, and of infinity.
///
/// The script slept `--interval` unchecked, so such an interval ended it at
/// its first pass. A `Duration` holds far more, and a sleep that long would
/// be a watchdog that never reads.
pub(crate) fn sleep_overflows(seconds: f64) -> bool {
    seconds * 1e9 >= 9_223_372_036_854_775_808.0
}

// ---- paths ---------------------------------------------------------------------

/// `os.path.join(directory, name)`: `name` alone when `directory` is empty
/// (or `name` begins at the root), the two as they are when `directory`
/// ends in a slash, else with one slash between. Nothing is normalised: the
/// path is printed in `capture=` as it was built.
pub(crate) fn path_join(directory: &str, name: &str) -> String {
    if name.starts_with('/') || directory.is_empty() {
        name.to_string()
    } else if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// `os.path.split(path)`: what is before the last slash, less its trailing
/// slashes unless it is nothing but slashes, and what is after it.
pub(crate) fn path_split(path: &str) -> (&str, &str) {
    let (head, tail) = match path.rfind('/') {
        Some(slash) => path.split_at_checked(slash + 1).unwrap_or(("", path)),
        None => ("", path),
    };
    let stripped = head.trim_end_matches('/');
    (if stripped.is_empty() { head } else { stripped }, tail)
}

/// `os.path.dirname(path)`. Plain string work: `a/./g.txt` is in `a/.` and
/// `//g.txt` in `//`, where `Path::parent` says `a` and `/`, and an error
/// prints the directory under the name this gives it.
pub(crate) fn dirname(path: &str) -> &str {
    path_split(path).0
}

const S_IFMT: u32 = 0o170000;
const S_IFDIR: u32 = 0o040000;

/// One level of `makedirs`: mkdir, and a failure is none if the directory
/// is there all the same. (EEXIST alone cannot be relied on: the kernel may
/// rank another error first.)
fn mkdir_if_absent(w: &dyn World, name: &str) -> Result<(), OsError> {
    match w.mkdir(name) {
        Ok(()) => Ok(()),
        Err(error) => {
            if w.stat(name).is_ok_and(|node| node.mode & S_IFMT == S_IFDIR) {
                Ok(())
            } else {
                Err(error)
            }
        }
    }
}

/// `os.makedirs(name, exist_ok=True)`: make `name` and every directory
/// above it that is not there, and say which one could not be made. The
/// error names the directory whose own mkdir failed, the shallowest that
/// could not be made, which is not always `name`: that name is what the
/// `capture ... failed:` line prints.
///
/// It is Python's, step for step, since each step shows in that line:
///   * the empty name fails (`[Errno 2] No such file or directory: ''`),
///     where `fs::create_dir_all("")` succeeds and the capture would land
///     in the working directory;
///   * a level above that reports EEXIST without being a directory (a link
///     to nowhere: stat says it is not there, mkdir that it is) is passed
///     over, and the next level's mkdir is the one reported;
///   * a name that ends in `/.` is done once its parent is made.
///
/// Python calls itself for the level above. This walks up and comes back
/// down instead, with the same calls in the same order: the depth is the
/// command line's to choose, and a stack is not.
#[inline(never)]
pub(crate) fn makedirs(w: &dyn World, name: &str) -> Result<(), OsError> {
    // Up: each level whose parent is not there waits for it.
    let mut waiting: Vec<(&str, &str)> = Vec::new();
    let mut level = name;
    loop {
        let (mut head, mut tail) = path_split(level);
        if tail.is_empty() {
            (head, tail) = path_split(head);
        }
        if head.is_empty() || tail.is_empty() || w.stat(head).is_ok() {
            break;
        }
        waiting.push((level, tail));
        level = head;
    }
    // Down again, from the highest level that had to be made.
    let mut made = mkdir_if_absent(w, level);
    while let Some((level, tail)) = waiting.pop() {
        if made.as_ref().is_err_and(|error| error.errno != EEXIST) {
            return made;
        }
        made = if tail == "." {
            Ok(())
        } else {
            mkdir_if_absent(w, level)
        };
    }
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::support::Fake;

    /// A backslash and `code`: an escape as Python writes one, built here in
    /// two parts so that no tool that edits this file can mistake it for
    /// the character it names.
    fn esc(code: &str) -> String {
        format!("\\{code}")
    }

    #[test]
    fn text_keeps_a_byte_that_is_not_utf8_as_its_escape() {
        // A comm cut by the kernel in the middle of a two-byte character.
        assert_eq!(text(b"Benutzeroberfl\xc3"), "Benutzeroberfl\\xc3");
        assert_eq!(text(b"Benutzeroberfl\xc3").chars().count(), 18);
        assert_eq!(text(b"\xff\r"), "\\xff\r");
        assert_eq!(text(b"a\xe2\x82A"), "a\\xe2\\x82A");
        // An encoded surrogate, a sequence cut short before a whole one, and
        // a value above U+10FFFF.
        assert_eq!(text(b"\xed\xa0\x80"), "\\xed\\xa0\\x80");
        assert_eq!(text(b"\xe1\x80\xe1\x80\x80"), "\\xe1\\x80\u{1000}");
        assert_eq!(text(b"\xf4\x90\x80\x80"), "\\xf4\\x90\\x80\\x80");
        // An overlong form.
        assert_eq!(text(b"\xc0\xaf"), "\\xc0\\xaf");
        // A byte order mark is a character like another.
        assert_eq!(text(b"\xef\xbb\xbfx"), "\u{feff}x");
        // A backslash that is in the file stays one backslash.
        assert_eq!(text(b"lit\\xc3"), "lit\\xc3");
        assert_eq!(text(b"lit\\xc3"), text(b"lit\xc3"));
        // No newline is translated.
        assert_eq!(text(b"hellfire\r\n"), "hellfire\r\n");
        assert_eq!(
            text("fen\u{ea}tre \u{20ac}\n".as_bytes()),
            "fen\u{ea}tre \u{20ac}\n"
        );
        assert_eq!(text(b""), "");
    }

    #[test]
    fn whitespace_is_pythons() {
        let spaces: Vec<u32> = (0..=0x10ffff)
            .filter(|&code| char::from_u32(code).is_some_and(is_space))
            .collect();
        assert_eq!(spaces.len(), 29);
        assert_eq!(
            spaces,
            [
                0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x1c, 0x1d, 0x1e, 0x1f, 0x20, 0x85, 0xa0, 0x1680,
                0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005, 0x2006, 0x2007, 0x2008, 0x2009,
                0x200a, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000
            ]
        );
        assert!(!is_space('\0'));
        assert!(!is_space('\u{200b}'));
    }

    fn words(text: &str) -> Vec<&str> {
        split(text).collect()
    }

    #[test]
    fn split_and_strip() {
        assert_eq!(words("  6291456 kB"), ["6291456", "kB"]);
        assert_eq!(
            words("drm-total-gtt:\t307660 KiB"),
            ["drm-total-gtt:", "307660", "KiB"]
        );
        assert_eq!(words(""), [""; 0]);
        assert_eq!(words(" \t "), [""; 0]);
        // U+001F and U+001C split in Python and not in Rust's own
        // split_whitespace; U+200B and NUL split in neither.
        assert_eq!(
            words("a\x1fb\x1cc\u{a0}d\u{200b}e\u{3000}f\0g"),
            ["a", "b", "c", "d\u{200b}e", "f\0g"]
        );
        assert_eq!(strip("\x1f x \u{85}\n"), "x");
        assert_eq!(strip("futex_do_wait"), "futex_do_wait");
        assert_eq!(strip(" \n"), "");
        assert_eq!(strip("\u{200b}x\0"), "\u{200b}x\0");
    }

    #[test]
    fn lines_end_where_python_ends_them() {
        assert_eq!(splitlines("a\r\nb\n\rc\n"), ["a", "b", "", "c"]);
        assert_eq!(splitlines(""), [""; 0]);
        assert_eq!(splitlines("\n"), [""]);
        assert_eq!(splitlines("a\n\nb"), ["a", "", "b"]);
        assert_eq!(splitlines("a\x1cb\u{85}c"), ["a", "b", "c"]);
        assert_eq!(
            splitlines("a\u{2028}b\u{2029}c\x0bd\x0ce\x1df\x1eg\x1fh"),
            ["a", "b", "c", "d", "e", "f", "g\x1fh"]
        );
        assert_eq!(splitlines("a\r"), ["a"]);
        assert_eq!(splitlines("\r\n\r\n"), ["", ""]);
        assert_eq!(splitlines("\r\r\n\n"), ["", "", ""]);
        assert_eq!(splitlines("no end"), ["no end"]);
        assert_eq!(
            splitlines("\u{e9}\n\u{20ac}\r\u{1f600}"),
            ["\u{e9}", "\u{20ac}", "\u{1f600}"]
        );
        assert_eq!(
            splitlines("MemTotal:       16053412 kB\nMemAvailable:   6291456 kB\n"),
            ["MemTotal:       16053412 kB", "MemAvailable:   6291456 kB"]
        );
    }

    #[test]
    fn the_small_string_operations() {
        assert_eq!(
            partition("GPUActive:      1992294 kB", ':'),
            ("GPUActive", "      1992294 kB")
        );
        assert_eq!(partition("a:b:c", ':'), ("a", "b:c"));
        // No colon: the whole line is the key.
        assert_eq!(partition("GPUActive", ':'), ("GPUActive", ""));
        assert_eq!(partition("", ':'), ("", ""));
        assert_eq!(partition(":x", ':'), ("", "x"));

        assert_eq!(after_last("5000001 (a) S (b) S 0 0", ')'), " S 0 0");
        assert_eq!(after_last("no paren", ')'), "no paren");
        assert_eq!(after_last("ends)", ')'), "");
        assert_eq!(after_last("", ')'), "");

        assert_eq!(removesuffix("hellfire\n", "\n"), "hellfire");
        assert_eq!(removesuffix("hellfire\n\n", "\n"), "hellfire\n");
        assert_eq!(removesuffix("hellfire\r\n", "\n"), "hellfire\r");
        assert_eq!(removesuffix(" floorp \n", "\n"), " floorp ");
        assert_eq!(removesuffix("hellfire", "\n"), "hellfire");
        assert_eq!(removesuffix("\n", "\n"), "");
        assert_eq!(removesuffix("", "\n"), "");

        assert!(isdigit("5000001"));
        assert!(isdigit("0"));
        assert!(!isdigit(""));
        assert!(!isdigit("self"));
        assert!(!isdigit("12a"));
        assert!(!isdigit("-1"));
        assert!(!isdigit("1 "));
    }

    #[test]
    fn int_reads_what_python_reads() {
        assert_eq!(int("12"), Some(12));
        assert_eq!(int("+12"), Some(12));
        assert_eq!(int("-12"), Some(-12));
        assert_eq!(int("1_2"), Some(12));
        assert_eq!(int("1_2_3"), Some(123));
        assert_eq!(int("00012"), Some(12));
        assert_eq!(int("-0"), Some(0));
        assert_eq!(int("0"), Some(0));
        assert_eq!(
            int("9999999999999999999999999"),
            Some(9_999_999_999_999_999_999_999_999)
        );
        for refused in [
            "", "-", "+", "1__2", "_12", "12_", "-_1", "12.0", "0x10", "1e3", "12kB", "many",
            "+-5", "-+5", "--5", "1 2", "KiB",
        ] {
            assert_eq!(int(refused), None, "{refused:?}");
        }
        // Not Python's: int() itself takes whitespace around a number. A
        // word out of split() has none, and this takes none.
        assert_eq!(int(" 12"), None);
        assert_eq!(int("12\n"), None);
        // Nor this: beyond 128 bits Python still reads a number.
        assert_eq!(
            int("170141183460469231731687303715884105727"),
            Some(i128::MAX)
        );
        assert_eq!(int("170141183460469231731687303715884105728"), None);
        assert_eq!(
            int("-170141183460469231731687303715884105727"),
            Some(-i128::MAX)
        );
        // A bare number of bytes on an fdinfo line is floor-divided: -1 //
        // 1024 is -1 in Python, where Rust's `/` gives 0.
        assert_eq!((-1_i128).div_euclid(1024), -1);
        assert_eq!((-1025_i128).div_euclid(1024), -2);
        assert_eq!(2047_i128.div_euclid(1024), 1);
    }

    #[test]
    fn a_float_prints_as_python_prints_one() {
        let cases: [(f64, &str); 31] = [
            (4.0, "4.0"),
            (0.5, "0.5"),
            (60.0, "60.0"),
            (1800.0, "1800.0"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (9999999999999998.0, "9999999999999998.0"),
            (1.2345678901234567e19, "1.2345678901234567e+19"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (0.1, "0.1"),
            (0.30000000000000004, "0.30000000000000004"),
            (1e22, "1e+22"),
            (1e100, "1e+100"),
            (-0.0, "-0.0"),
            (0.0, "0.0"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
            (123456789.12345679, "123456789.12345679"),
            (5e-324, "5e-324"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (0.0009999, "0.0009999"),
            (1.6e16, "1.6e+16"),
            (1e21, "1e+21"),
            (1e20, "1e+20"),
            (0.000123, "0.000123"),
            (1234567.0, "1234567.0"),
            (-1e-7, "-1e-07"),
            (2.5, "2.5"),
        ];
        for (value, wanted) in cases {
            assert_eq!(float(value), wanted);
        }
        assert_eq!(float(-f64::NAN), "nan");
        assert_eq!(float(-1.0), "-1.0");
        assert_eq!(float(10.0), "10.0");
        assert_eq!(float(0.001), "0.001");
        assert_eq!(float(6.5), "6.5");
    }

    #[test]
    fn fixed_places_round_as_python_rounds() {
        let gib = 1048576.0;
        assert_eq!(fixed(4466000.0 / gib, 2), "4.26");
        assert_eq!(fixed(3756000.0 / gib, 2), "3.58");
        assert_eq!(fixed(7340036.0 / gib, 2), "7.00");
        assert_eq!(fixed(0.125, 2), "0.12");
        assert_eq!(fixed(0.375, 2), "0.38");
        assert_eq!(fixed(2.675, 2), "2.67");
        assert_eq!(fixed(0.005, 2), "0.01");
        assert_eq!(fixed(0.015, 2), "0.01");
        assert_eq!(fixed(-1.0 / gib, 2), "-0.00");
        assert_eq!(fixed(0.0, 2), "0.00");
        assert_eq!(fixed(f64::NAN, 2), "nan");
        assert_eq!(fixed(f64::INFINITY, 2), "inf");
        assert_eq!(fixed(f64::NEG_INFINITY, 0), "-inf");
        assert_eq!(fixed(7340036.0 / gib, 1), "7.0");
        assert_eq!(fixed(0.25, 1), "0.2");
        assert_eq!(fixed(0.35, 1), "0.3");
        assert_eq!(fixed(0.5, 0), "0");
        assert_eq!(fixed(1.5, 0), "2");
        assert_eq!(fixed(2.5, 0), "2");
        assert_eq!(fixed(60.5, 0), "60");
        assert_eq!(fixed(74.5, 0), "74");
        assert_eq!(fixed(415.5, 0), "416");
        assert_eq!(fixed(415.2, 0), "415");
        assert_eq!(fixed(300.0, 0), "300");
        assert_eq!(fixed(-0.4, 0), "-0");
        assert_eq!(fixed(f64::NAN, 0), "nan");
        assert_eq!(fixed(1e22, 0), "10000000000000000000000");
    }

    #[test]
    fn true_false_and_none() {
        assert_eq!(bool(true), "True");
        assert_eq!(bool(false), "False");
        assert_eq!(NONE, "None");
        assert_eq!(format!("dry-run: {}", bool(false)), "dry-run: False");
    }

    #[test]
    fn the_table_is_python_3_14s() {
        assert_eq!(NONPRINTABLE.len(), 737);
        assert_eq!(NONPRINTABLE.first(), Some(&(0x0000, 0x001f)));
        assert_eq!(NONPRINTABLE.last(), Some(&(0xe01f0, 0x10ffff)));
        // In rising order, and no two ranges touch.
        for pair in NONPRINTABLE.windows(2) {
            let [(low, high), (next, _)] = pair else {
                unreachable!("windows of two")
            };
            assert!(
                low <= high && high + 1 < *next,
                "{low:#x}..{high:#x} then {next:#x}"
            );
        }
        let code_points: u32 = NONPRINTABLE.iter().map(|(low, high)| high - low + 1).sum();
        assert_eq!(code_points, 959_302);
        // A char cannot be one of the 2048 surrogates.
        let chars = (0..=0x10ffff)
            .filter(|&code| char::from_u32(code).is_some_and(|c| !is_printable(c)))
            .count();
        assert_eq!(chars, 957_254);
    }

    #[test]
    fn what_prints_and_what_does_not() {
        for printing in [
            ' ',
            '\\',
            '\'',
            '"',
            '~',
            'a',
            '0',
            '\u{e9}',
            '\u{20ac}',
            '\u{301}',
            '\u{1f600}',
            '\u{20c0}',
            '\u{3042}',
            '\u{377}',
            '\u{e0100}',
        ] {
            assert!(is_printable(printing), "{:#x}", u32::from(printing));
        }
        for hidden in [
            '\0',
            '\t',
            '\n',
            '\r',
            '\u{1b}',
            '\u{1f}',
            '\u{7f}',
            '\u{80}',
            '\u{85}',
            '\u{9f}',
            '\u{a0}',
            '\u{ad}',
            '\u{378}',
            '\u{600}',
            '\u{1680}',
            '\u{180e}',
            '\u{2000}',
            '\u{200b}',
            '\u{200f}',
            '\u{2028}',
            '\u{2029}',
            '\u{202e}',
            '\u{202f}',
            '\u{205f}',
            '\u{2060}',
            '\u{2065}',
            '\u{3000}',
            '\u{feff}',
            '\u{fff9}',
            '\u{ffff}',
            '\u{e000}',
            '\u{f8ff}',
            '\u{20c1}',
            '\u{10940}',
            '\u{110bd}',
            '\u{1d173}',
            '\u{e0001}',
            '\u{e0020}',
            '\u{e007f}',
            '\u{10ffff}',
        ] {
            assert!(!is_printable(hidden), "{:#x}", u32::from(hidden));
        }
        assert!(all_printable(""));
        assert!(all_printable(" floorp "));
        assert!(all_printable("Isolated Web Co"));
        assert!(all_printable("fire\\tfox"));
        assert!(!all_printable("fire\tfox"));
        assert!(!all_printable("nb\u{a0}sp"));
        assert!(!all_printable("a\nb"));
    }

    #[test]
    fn printable_escapes_what_does_not_print() {
        assert_eq!(printable("hellfire", ""), "hellfire");
        assert_eq!(printable("", ""), "");
        assert_eq!(printable("a\nb", ""), "a\\nb");
        assert_eq!(printable("a\nb", "").chars().count(), 4);
        assert_eq!(printable("\x1b[2Jtab\there", ""), "\\x1b[2Jtab\\there");
        assert_eq!(printable("x\u{2028}y", ""), format!("x{}y", esc("u2028")));
        // Spaces print: nothing is trimmed.
        assert_eq!(printable(" floorp ", ""), " floorp ");
        assert_eq!(printable(&text(b"\xff\r"), ""), "\\xff\\r");
        assert_eq!(printable("hellfire\r", ""), "hellfire\\r");
        // A status whose Name began with a carriage return: tabs and
        // newlines are kept, the carriage return is not.
        assert_eq!(
            printable("Name:\t\rdry-run: False\nState:\tS (sleeping)\n", "\t\n"),
            "Name:\t\\rdry-run: False\nState:\tS (sleeping)\n"
        );
        assert_eq!(
            printable(
                "\0\x07\x0b\x1f\x7f\u{80}\u{85}\u{9f}\u{a0}\u{ad}\u{378}\u{200b}\u{feff}\u{ffff}\u{e000}\u{1d173}\u{e0001}\u{10ffff}",
                ""
            ),
            [
                "\\x00\\x07\\x0b\\x1f\\x7f\\x80\\x85\\x9f\\xa0\\xad".to_string(),
                esc("u0378"),
                esc("u200b"),
                esc("ufeff"),
                esc("uffff"),
                esc("ue000"),
                esc("U0001d173"),
                esc("U000e0001"),
                esc("U0010ffff"),
            ]
            .concat()
        );
        // What prints outside ASCII is left alone, and so are a backslash
        // and the quotes.
        assert_eq!(
            printable("fen\u{ea}tre \u{20ac}\u{1f600}", ""),
            "fen\u{ea}tre \u{20ac}\u{1f600}"
        );
        assert_eq!(printable("a\\b'c\"d", ""), "a\\b'c\"d");
        // The script's own check of the function, for the value it gives.
        assert_eq!(
            printable("a\u{1b}\r\u{200b}\u{e0001}\t\n", "\t\n"),
            [
                "a\\x1b\\r".to_string(),
                esc("u200b"),
                esc("U000e0001"),
                "\t\n".to_string()
            ]
            .concat()
        );
    }

    #[test]
    fn repr_of_a_str() {
        assert_eq!(repr("floorp"), "'floorp'");
        assert_eq!(repr(""), "''");
        assert_eq!(repr("a'b"), "\"a'b\"");
        assert_eq!(repr("a\"b"), "'a\"b'");
        assert_eq!(repr("a'b\"c"), "'a\\'b\"c'");
        assert_eq!(repr("fire\\tfox"), "'fire\\\\tfox'");
        assert_eq!(repr("fire\tfox"), "'fire\\tfox'");
        assert_eq!(repr("fen\u{ea}tre"), "'fen\u{ea}tre'");
        assert_eq!(repr("x\u{2028}y"), format!("'x{}y'", esc("u2028")));
        assert_eq!(repr("a\u{1b}b"), "'a\\x1bb'");
        assert_eq!(repr("a\u{a0}b"), "'a\\xa0b'");
        assert_eq!(repr("\u{e0001}"), format!("'{}'", esc("U000e0001")));
        assert_eq!(repr("Benutzeroberfl\\xc3"), "'Benutzeroberfl\\\\xc3'");
        assert_eq!(repr("\\"), "'\\\\'");
        assert_eq!(repr("'"), "\"'\"");
        assert_eq!(repr("\""), "'\"'");
        assert_eq!(repr("''"), "\"''\"");
        assert_eq!(repr("\0"), "'\\x00'");
        assert_eq!(repr("a\nb"), "'a\\nb'");
        assert_eq!(repr(" floorp "), "' floorp '");
    }

    #[test]
    fn a_list_and_a_tuple() {
        assert_eq!(list([""; 0]), "[]");
        assert_eq!(list(["floorp", "hellfire"]), "['floorp', 'hellfire']");
        assert_eq!(list(["hellfire"]), "['hellfire']");
        assert_eq!(list(["", "a\\b"]), "['', 'a\\\\b']");
        assert_eq!(
            list(vec![
                "Isolated Web Co".to_string(),
                "hellfire".to_string(),
                "\u{20ac}".repeat(5)
            ]),
            "['Isolated Web Co', 'hellfire', '\u{20ac}\u{20ac}\u{20ac}\u{20ac}\u{20ac}']"
        );
        // Refused targets as the script printed them: a real tab, then a
        // real backslash.
        assert_eq!(
            list([
                "",
                "Benutzeroberfl\u{e4}",
                "Isolated Web Con",
                "fire\tfox",
                "fire\\tfox"
            ]),
            "['', 'Benutzeroberfl\u{e4}', 'Isolated Web Con', 'fire\\tfox', 'fire\\\\tfox']"
        );
        assert_eq!(
            list(["nb\u{a0}sp", "it's", "q\"q"]),
            "['nb\\xa0sp', \"it's\", 'q\"q']"
        );
        // A set of targets prints sorted, and Rust's order of strings is
        // Python's.
        let targets: std::collections::BTreeSet<&str> =
            ["\u{e9}", "z", "a", "B", "_", "Z", "", "a\tb", "a ", "b"].into();
        assert_eq!(
            list(&targets),
            "['', 'B', 'Z', '_', 'a', 'a\\tb', 'a ', 'b', 'z', '\u{e9}']"
        );

        assert_eq!(
            tuple(5000002, 1775616, "floorp"),
            "(5000002, 1775616, 'floorp')"
        );
        assert_eq!(
            tuple(5000001_i32, 7340036_i128, "hellfire"),
            "(5000001, 7340036, 'hellfire')"
        );
        assert_eq!(
            tuple(5000003, 8388608, "fen\u{ea}tre"),
            "(5000003, 8388608, 'fen\u{ea}tre')"
        );
        assert_eq!(tuple(1, 0, "it's"), "(1, 0, \"it's\")");
        assert_eq!(tuple(7, -1, " floorp "), "(7, -1, ' floorp ')");
    }

    // {pid:>8}, {name:<20} and {kib:>10} are Rust's own, and count
    // characters as Python does, not bytes.
    #[test]
    fn padding_counts_characters() {
        assert_eq!(
            format!("  {:>8} {:<20} {:>10}", 5000002, "shoji_wm", 9437188),
            "   5000002 shoji_wm                9437188"
        );
        assert_eq!(
            format!("{:<20}|", "fen\u{ea}tre"),
            format!("fen\u{ea}tre{}|", " ".repeat(13))
        );
        assert_eq!(
            format!("{:<20}|", "\u{3042}\u{3044}\u{3046}"),
            format!("\u{3042}\u{3044}\u{3046}{}|", " ".repeat(17))
        );
        // Wider than its field: printed whole.
        assert_eq!(
            format!("{:<20}|", "a".repeat(25)),
            format!("{}|", "a".repeat(25))
        );
        assert_eq!(format!("{:>8}|", 1234567890), "1234567890|");
    }

    #[test]
    fn strerror_is_the_c_librarys() {
        assert_eq!(strerror(1), "Operation not permitted");
        assert_eq!(strerror(12), "Cannot allocate memory");
        assert_eq!(strerror(13), "Permission denied");
    }

    // time.sleep(), asked on 30/11/2026: OverflowError from 9223372036.854776
    // up. Below it, down to a deadline the kernel can still keep, the sleep
    // itself answered EINVAL instead, which is no question for arithmetic.
    #[test]
    fn a_sleep_that_python_could_not_count() {
        assert!(!sleep_overflows(0.0));
        assert!(!sleep_overflows(0.5));
        assert!(!sleep_overflows(9.2e9));
        assert!(!sleep_overflows(9223372036.0));
        assert!(!sleep_overflows(9223372036.854775));
        assert!(sleep_overflows(9223372036.854776));
        assert!(sleep_overflows(9223372037.0));
        assert!(sleep_overflows(9.3e9));
        assert!(sleep_overflows(1e300));
        assert!(sleep_overflows(f64::INFINITY));
        assert!(!sleep_overflows(f64::NAN));
        assert!(!sleep_overflows(-1.0));
    }

    #[test]
    fn paths_are_joined_and_split_as_python_does() {
        let joined = |directory| path_join(directory, "g.txt");
        assert_eq!(joined(""), "g.txt");
        assert_eq!(joined("/"), "/g.txt");
        assert_eq!(joined("a"), "a/g.txt");
        assert_eq!(joined("a/"), "a/g.txt");
        assert_eq!(joined("a//"), "a//g.txt");
        assert_eq!(joined("/var/log/gpuwatchdog"), "/var/log/gpuwatchdog/g.txt");
        assert_eq!(joined("."), "./g.txt");
        assert_eq!(joined("/a/."), "/a/./g.txt");
        assert_eq!(path_join("/a", "/b"), "/b");

        let cases = [
            ("", ("", "")),
            ("/", ("/", "")),
            ("//", ("//", "")),
            ("a", ("", "a")),
            ("/a", ("/", "a")),
            ("a/", ("a", "")),
            ("a//", ("a", "")),
            ("a/b", ("a", "b")),
            ("/a/b/", ("/a/b", "")),
            ("//a", ("//", "a")),
            ("a/./g.txt", ("a/.", "g.txt")),
            ("//g.txt", ("//", "g.txt")),
            ("a//g.txt", ("a", "g.txt")),
            ("///a//", ("///a", "")),
        ];
        for (path, wanted) in cases {
            assert_eq!(path_split(path), wanted, "{path:?}");
            assert_eq!(dirname(path), wanted.0, "{path:?}");
        }
        assert_eq!(dirname("gpuwatchdog-19700102-034640-warn.txt"), "");
        assert_eq!(
            dirname("/var/log/gpuwatchdog/gpuwatchdog-x.txt"),
            "/var/log/gpuwatchdog"
        );
        assert_eq!(dirname("/t/caf\u{e9}/g.txt"), "/t/caf\u{e9}");
    }

    /// The calls a makedirs made, less everything before it.
    fn calls_of(fake: &Fake, name: &str) -> (Result<(), String>, Vec<String>) {
        let before = fake.calls().len();
        let made = makedirs(fake, name).map_err(|error| error.to_string());
        (made, fake.calls().split_off(before))
    }

    // os.makedirs(name, exist_ok=True), asked of Python in a scratch
    // directory with a file `afile` in it.
    #[test]
    fn makedirs_names_the_directory_that_could_not_be_made() {
        let fake = Fake::new();
        fake.put("/t/x/afile", "");
        // Three levels to make: asked for from the bottom, made from the top.
        assert_eq!(
            calls_of(&fake, "/t/new1/new2/new3"),
            (
                Ok(()),
                [
                    "stat /t/new1/new2",
                    "stat /t/new1",
                    "stat /t",
                    "mkdir /t/new1",
                    "mkdir /t/new1/new2",
                    "mkdir /t/new1/new2/new3"
                ]
                .map(String::from)
                .to_vec()
            )
        );
        // There already: one mkdir that fails, and one look.
        assert_eq!(
            calls_of(&fake, "/t/new1/new2"),
            (
                Ok(()),
                ["stat /t/new1", "mkdir /t/new1/new2", "stat /t/new1/new2"]
                    .map(String::from)
                    .to_vec()
            )
        );
        // A file in the way, at the name itself and above it.
        assert_eq!(
            calls_of(&fake, "/t/x/afile").0,
            Err("[Errno 17] File exists: '/t/x/afile'".to_string())
        );
        assert_eq!(
            calls_of(&fake, "/t/x/afile/captures").0,
            Err("[Errno 20] Not a directory: '/t/x/afile/captures'".to_string())
        );
        assert_eq!(
            calls_of(&fake, "/t/x/afile/a/b/captures").0,
            Err("[Errno 20] Not a directory: '/t/x/afile/a'".to_string())
        );
        // The empty name: with `--capture-dir=` every capture fails so.
        assert_eq!(
            calls_of(&fake, ""),
            (
                Err("[Errno 2] No such file or directory: ''".to_string()),
                ["mkdir ", "stat "].map(String::from).to_vec()
            )
        );
        // A name ending in `/.` is done once its parent is made.
        assert_eq!(
            calls_of(&fake, "/t/new4/."),
            (
                Ok(()),
                ["stat /t/new4", "stat /t", "mkdir /t/new4"]
                    .map(String::from)
                    .to_vec()
            )
        );
        assert_eq!(
            calls_of(&fake, "/t/x/afile/y/.").0,
            Err("[Errno 20] Not a directory: '/t/x/afile/y'".to_string())
        );
        // The root is there.
        assert_eq!(
            calls_of(&fake, "/"),
            (Ok(()), ["mkdir /", "stat /"].map(String::from).to_vec())
        );
        assert!(fake.exists("/t/new1/new2/new3"));
        assert!(fake.exists("/t/new4"));
        assert!(!fake.exists("/t/x/afile/a"));
    }

    // A level that says EEXIST and is no directory is passed over, and the
    // next mkdir down is the one reported. The one way there is a link to
    // nowhere: stat does not find it, and mkdir finds it in the way.
    // (`service::tests` has the same with a real link.)
    #[test]
    fn makedirs_passes_over_a_level_that_exists_without_being_there() {
        let fake = Fake::new();
        fake.link_to_nowhere("/t/dangling");
        assert_eq!(
            calls_of(&fake, "/t/dangling/a/b"),
            (
                Err("[Errno 2] No such file or directory: '/t/dangling/a'".to_string()),
                [
                    "stat /t/dangling/a",
                    "stat /t/dangling",
                    "stat /t",
                    "mkdir /t/dangling",
                    "stat /t/dangling",
                    "mkdir /t/dangling/a",
                    "stat /t/dangling/a"
                ]
                .map(String::from)
                .to_vec()
            )
        );
        assert_eq!(
            calls_of(&fake, "/t/dangling").0,
            Err("[Errno 17] File exists: '/t/dangling'".to_string())
        );
    }
}
