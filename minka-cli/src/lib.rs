//! The pieces of a command line that MinkaDE's windowed apps read the same
//! way.
//!
//! Each app reads its own flags in its own loop and has its own usage. What
//! is the same is here: the word after a flag ([`value`]), a flag given
//! twice ([`once`]), an argument that has to be text ([`text`]), a file's
//! name ([`file`]) and the scale of a picture ([`scale`]). An error is a
//! sentence for the app's log, which the app says with its usage.

use std::ffi::{OsStr, OsString};
use std::ops::RangeInclusive;
use std::path::PathBuf;

/// The scales a picture of a window (`--shot`) can be drawn at: from half
/// its logical size to four times.
pub const SCALES: RangeInclusive<f64> = 0.5..=4.0;

/// What follows `flag`, which has to be there. `what` says what that is,
/// after "needs": "a page and a file".
pub fn value<'a>(
    rest: &mut impl Iterator<Item = &'a OsString>,
    flag: &str,
    what: &str,
) -> Result<&'a OsString, String> {
    rest.next().ok_or_else(|| format!("{flag} needs {what}"))
}

/// An argument as text. `what` names it in the error: "page" gives "the
/// page is not UTF-8".
pub fn text(given: &OsStr, what: &str) -> Result<String, String> {
    given
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("the {what} is not UTF-8"))
}

/// An error if `flag` was `given` before.
pub fn once(given: bool, flag: &str) -> Result<(), String> {
    if given {
        Err(format!("{flag} is given twice"))
    } else {
        Ok(())
    }
}

/// The file an argument names. An empty name is an error (`empty`), and so
/// is a name spelt as a flag, with one dash or with two (`needs`, and then
/// what was given). That is a file left out with the next flag in its
/// place, and taking it for the file would also lose the flag: for
/// MinkaConf's `--settings --no-apply` that flag is safe mode itself. A
/// dash alone is a name.
pub fn file(given: &OsStr, empty: &str, needs: &str) -> Result<PathBuf, String> {
    if given.is_empty() {
        return Err(empty.into());
    }
    let bytes = given.as_encoded_bytes();
    if bytes.len() > 1 && bytes[0] == b'-' {
        let shown = given.to_string_lossy();
        return Err(format!(
            "{needs}, and {shown:?} is spelt as a flag (a file of that name is ./{shown})"
        ));
    }
    Ok(PathBuf::from(given))
}

/// The scale `--scale` was given: a number in [`SCALES`].
pub fn scale(given: &str) -> Result<f64, String> {
    given
        .parse::<f64>()
        .ok()
        .filter(|scale| SCALES.contains(scale))
        .ok_or_else(|| {
            format!(
                "--scale takes a number from {} to {}, not {given:?}",
                SCALES.start(),
                SCALES.end()
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStringExt;

    fn os(text: &str) -> OsString {
        OsString::from(text)
    }

    #[test]
    fn a_flags_value_is_the_next_argument_and_has_to_be_there() {
        let args = [os("page"), os("out.png")];
        let mut rest = args.iter();
        assert_eq!(
            value(&mut rest, "--shot", "a page and a file"),
            Ok(&args[0])
        );
        assert_eq!(
            value(&mut rest, "--shot", "a file after the page"),
            Ok(&args[1])
        );
        assert_eq!(
            value(&mut rest, "--shot", "a file after the page"),
            Err("--shot needs a file after the page".into())
        );
    }

    #[test]
    fn an_argument_that_is_not_utf8_is_not_text() {
        assert_eq!(text(&os("input"), "page"), Ok("input".into()));
        let not_utf8 = OsString::from_vec(vec![b'a', 0xff]);
        assert_eq!(text(&not_utf8, "page"), Err("the page is not UTF-8".into()));
    }

    #[test]
    fn a_flag_is_given_once() {
        assert_eq!(once(false, "--scale"), Ok(()));
        assert_eq!(once(true, "--scale"), Err("--scale is given twice".into()));
    }

    #[test]
    fn a_files_name_is_not_empty_and_not_spelt_as_a_flag() {
        let named = |given: &str| file(&os(given), "the name is empty", "--db needs a file");
        assert_eq!(named("a.db"), Ok(PathBuf::from("a.db")));
        assert_eq!(named("./-a.db"), Ok(PathBuf::from("./-a.db")));
        // A dash alone is a name.
        assert_eq!(named("-"), Ok(PathBuf::from("-")));
        assert_eq!(named(""), Err("the name is empty".into()));
        for flag in ["--no-apply", "-no-apply", "--"] {
            assert_eq!(
                named(flag),
                Err(format!(
                    "--db needs a file, and {flag:?} is spelt as a flag (a file of that name \
                     is ./{flag})"
                ))
            );
        }
    }

    #[test]
    fn a_scale_is_a_number_from_a_half_to_four() {
        assert_eq!(scale("0.5"), Ok(0.5));
        assert_eq!(scale("1.25"), Ok(1.25));
        assert_eq!(scale("4"), Ok(4.0));
        for given in ["0.49", "4.1", "0", "-1", "NaN", "inf", "two", ""] {
            assert_eq!(
                scale(given),
                Err(format!(
                    "--scale takes a number from 0.5 to 4, not {given:?}"
                ))
            );
        }
    }
}
