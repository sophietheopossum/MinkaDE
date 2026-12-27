//! The save, step by step, in directories of its own under the system's
//! temporary directory. Nothing here names a file of anyone's.

use super::*;
use std::cell::RefCell;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::time::{Duration, SystemTime};

/// A directory of its own for one test, removed when the test is done. It is
/// named after the process and the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir =
            std::env::temp_dir().join(format!("minka-save-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    /// A file of this test, holding `bytes`.
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn names(&self) -> Vec<String> {
        names(&self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The permission bits of the file at `path`.
fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().mode() & 0o7777
}

/// The name of this process's `n`th temporary file for `name`.
fn part(name: &str, n: u32) -> String {
    format!(".{name}.{}-{n}.part", std::process::id())
}

const ALL: [Step; 4] = [
    Step::Filled,
    Step::Synced,
    Step::Renamed,
    Step::DirectorySynced,
];

/// The proof of the order, which MinkaConf's tests also see through
/// [`Save::watched`]: the steps are told in order, and at each one the
/// directory is as that step leaves it. The file is synced while the old
/// file still has the name, and the name changes hands only after.
#[test]
fn a_save_fills_syncs_renames_and_then_syncs_the_directory() {
    let s = Scratch::new("order");
    let path = s.file("settings.json", b"old");
    let temp = s.0.join(part("settings.json", 0));
    // What each step saw: the names in the directory, the bytes under the
    // name, and the bytes in the temporary file if it is there.
    let mut seen = Vec::new();
    let mut saw = |step: Step| {
        seen.push((
            step,
            names(&s.0),
            std::fs::read(&path).unwrap(),
            std::fs::read(&temp).ok(),
        ));
    };
    Save::to(&path)
        .watched(&mut saw)
        .replace(|file| file.write_all(b"new bytes"))
        .unwrap();
    let both = vec![part("settings.json", 0), "settings.json".to_owned()];
    let one = vec!["settings.json".to_owned()];
    assert_eq!(
        seen,
        [
            // Filled and synced beside the old file, which is whole.
            (
                Step::Filled,
                both.clone(),
                b"old".to_vec(),
                Some(b"new bytes".to_vec())
            ),
            (
                Step::Synced,
                both,
                b"old".to_vec(),
                Some(b"new bytes".to_vec())
            ),
            // Renamed: the name has the new bytes and the temporary file
            // is no more.
            (Step::Renamed, one.clone(), b"new bytes".to_vec(), None),
            (Step::DirectorySynced, one, b"new bytes".to_vec(), None),
        ]
    );
    // Every save takes them all, a save to a new name too.
    let mut steps = Vec::new();
    let mut saw = |step| steps.push(step);
    Save::to(&s.0.join("other.json"))
        .watched(&mut saw)
        .replace(|file| file.write_all(b"{}"))
        .unwrap();
    assert_eq!(steps, ALL);
    // And one that is not watched is the same save.
    Save::to(&path)
        .replace(|file| file.write_all(b"newer"))
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"newer");
    assert_eq!(s.names(), ["other.json", "settings.json"]);
}

/// What does the rename is handed a file that is already filled and synced,
/// whoever it is: the crate's own rename in `replace`, or a caller's.
#[test]
fn the_rename_is_handed_a_file_that_is_filled_and_synced() {
    let s = Scratch::new("put");
    let path = s.0.join("shot.png");
    let steps = RefCell::new(Vec::new());
    let mut saw = |step| steps.borrow_mut().push(step);
    let placed = Save::to(&path)
        .watched(&mut saw)
        .place(
            |file| file.write_all(b"png"),
            |temp| {
                assert_eq!(*steps.borrow(), [Step::Filled, Step::Synced]);
                assert_eq!(temp, s.0.join(part("shot.png", 0)));
                assert_eq!(std::fs::read(temp).unwrap(), b"png");
                // Another name beside the path, as MinkaShot's free names.
                let beside = s.0.join("shot-1.png");
                std::fs::rename(temp, &beside)?;
                Ok(beside)
            },
        )
        .unwrap();
    // The save returns what the rename returned.
    assert_eq!(placed, s.0.join("shot-1.png"));
    assert_eq!(std::fs::read(&placed).unwrap(), b"png");
    assert_eq!(s.names(), ["shot-1.png"]);
    assert_eq!(*steps.borrow(), ALL);
}

#[test]
fn the_temporary_file_is_hidden_beside_the_target_and_named_after_it() {
    let s = Scratch::new("temp-name");
    let path = s.file("minka-settings.json", b"old");
    let mut during = Vec::new();
    Save::to(&path)
        .replace(|file| {
            during = s.names();
            file.write_all(b"new")
        })
        .unwrap();
    // `.<name>.<pid>-<n>.part`, from 0.
    assert_eq!(
        during,
        [
            format!(".minka-settings.json.{}-0.part", std::process::id()),
            "minka-settings.json".to_owned()
        ]
    );
    assert_eq!(s.names(), ["minka-settings.json"]);
}

#[test]
fn a_temporary_name_that_is_taken_is_left_alone() {
    let s = Scratch::new("temp-taken");
    let path = s.file("shot.png", b"old");
    // The names a save takes first, held by files of something else.
    for n in 0..=99 {
        s.file(&part("shot.png", n), b"not this save's");
    }
    let held = s.names();
    let mut during = Vec::new();
    Save::to(&path)
        .replace(|file| {
            during = s.names();
            file.write_all(b"new")
        })
        .unwrap();
    // The save went by the next name, and that file has the name now.
    assert!(during.contains(&part("shot.png", 100)), "{during:?}");
    assert_eq!(during.len(), held.len() + 1);
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    assert_eq!(s.names(), held);
    for n in 0..=99 {
        let other = std::fs::read(s.0.join(part("shot.png", n))).unwrap();
        assert_eq!(other, b"not this save's", "{n}");
    }

    // 100 is the last one tried. With that taken too there is no save, the
    // error says where no temporary file could be made, and every file is
    // as it was.
    s.file(&part("shot.png", 100), b"not this save's");
    let held = s.names();
    let mut filled = false;
    let failed = Save::to(&path)
        .replace(|_| {
            filled = true;
            Ok(())
        })
        .unwrap_err();
    assert_eq!(failed.kind(), io::ErrorKind::AlreadyExists);
    let why = failed.to_string();
    let start = format!("cannot make a temporary file in {}: ", s.0.display());
    assert!(why.starts_with(&start), "{why}");
    assert!(!filled);
    assert_eq!(s.names(), held);
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
}

/// What is saved never sits in a file that more people may open than the
/// one it replaces: the temporary file is made with that file's mode, seen
/// here while it is being filled.
#[test]
fn the_temporary_file_is_no_wider_than_the_file_it_replaces() {
    let s = Scratch::new("temp-mode");
    for old in [0o600, 0o640, 0o400, 0o444, 0o644, 0o666] {
        let path = s.file(&format!("file-{old:o}"), b"old");
        std::fs::set_permissions(&path, Permissions::from_mode(old)).unwrap();
        let kept = std::fs::metadata(&path).unwrap().permissions();
        let mut during = None;
        Save::to(&path)
            .keeping(Some(kept))
            .replace(|file| {
                during = Some(file.metadata()?.mode() & 0o7777);
                file.write_all(b"new")
            })
            .unwrap();
        let during = during.unwrap();
        // No bit the old file does not have, whatever the umask is.
        assert_eq!(during & !old, 0, "{during:o} for {old:o}");
        // And nobody but the owner for a file that only its owner may open.
        if old & 0o077 == 0 {
            assert_eq!(during & 0o077, 0, "{during:o} for {old:o}");
        }
        // The new file has the old one's permissions, bit for bit: the
        // bits the umask took from the temporary file are put back.
        assert_eq!(mode(&path), old, "{old:o}");
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }
}

/// With no file to replace, the temporary file is made as any new file is
/// (0o666 less the umask), and so the new file is too.
#[test]
fn a_file_that_replaces_none_is_made_as_any_new_file_is() {
    let s = Scratch::new("new-mode");
    let plain = mode(&s.file("plain", b""));
    let path = s.0.join("new");
    let mut during = None;
    Save::to(&path)
        .replace(|file| {
            during = Some(file.metadata()?.mode() & 0o7777);
            file.write_all(b"new")
        })
        .unwrap();
    assert_eq!(during, Some(plain), "{during:?} {plain}");
    assert_eq!(mode(&path), plain);
    // A file that is there and whose permissions the caller did not hand
    // over is replaced by such a file as well: the mode is the caller's to
    // keep.
    let private = s.file("private", b"old");
    std::fs::set_permissions(&private, Permissions::from_mode(0o600)).unwrap();
    Save::to(&private)
        .keeping(None)
        .replace(|file| file.write_all(b"new"))
        .unwrap();
    assert_eq!(mode(&private), plain);
}

#[test]
fn the_new_file_is_another_file_and_a_reader_of_the_old_one_keeps_it() {
    let s = Scratch::new("replaced");
    let path = s.file("shot.png", b"old");
    let old = std::fs::metadata(&path).unwrap().ino();
    let mut reader = File::open(&path).unwrap();
    Save::to(&path)
        .replace(|file| file.write_all(b"new bytes"))
        .unwrap();
    // Replaced, not written over.
    assert_ne!(std::fs::metadata(&path).unwrap().ino(), old);
    assert_eq!(std::fs::read(&path).unwrap(), b"new bytes");
    let mut still = Vec::new();
    io::Read::read_to_end(&mut reader, &mut still).unwrap();
    assert_eq!(still, b"old");
    assert_eq!(s.names(), ["shot.png"]);
}

#[test]
fn a_fill_that_fails_leaves_the_old_file_and_no_temporary_file() {
    let s = Scratch::new("failed-fill");
    let path = s.file("minka-settings.json", b"{\n  \"cursor\": {}\n}\n");
    std::fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();
    let before = std::fs::metadata(&path).unwrap();
    let mut steps = Vec::new();
    let mut saw = |step| steps.push(step);
    // The bytes stop part of the way, as on a disk that is full.
    let failed = Save::to(&path)
        .keeping(Some(before.permissions()))
        .watched(&mut saw)
        .replace(|file| {
            file.write_all(b"{\n  \"cursor\": {")?;
            Err(io::Error::other("no room for the rest"))
        })
        .unwrap_err();
    // The error is the fill's own.
    assert_eq!(failed.to_string(), "no room for the rest");
    // The short file was not renamed: the file under the name is the one it
    // was, with its bytes and its mode, and the temporary file is gone.
    let after = std::fs::metadata(&path).unwrap();
    assert_eq!(after.ino(), before.ino());
    assert_eq!(after.mode(), before.mode());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"{\n  \"cursor\": {}\n}\n".to_vec()
    );
    assert_eq!(s.names(), ["minka-settings.json"]);
    // No step went through, so none was told.
    assert!(steps.is_empty(), "{steps:?}");
}

#[test]
fn a_rename_that_fails_leaves_no_temporary_file() {
    let s = Scratch::new("failed-rename");
    // A file cannot take the name of a directory: the rename fails, after
    // the bytes were written and synced.
    let taken = s.0.join("taken");
    std::fs::create_dir(&taken).unwrap();
    let mut steps = Vec::new();
    let mut saw = |step| steps.push(step);
    let failed = Save::to(&taken)
        .watched(&mut saw)
        .replace(|file| file.write_all(b"bytes"));
    assert!(failed.is_err());
    assert_eq!(steps, [Step::Filled, Step::Synced]);
    assert_eq!(s.names(), ["taken"]);
    assert!(std::fs::read_dir(&taken).unwrap().next().is_none());

    // A caller's rename that fails: its error is the save's, and the
    // temporary file it was handed is removed.
    let path = s.file("shot.png", b"first");
    let mut steps = Vec::new();
    let mut saw = |step| steps.push(step);
    let mut handed = None;
    let failed = Save::to(&path)
        .watched(&mut saw)
        .place(
            |file| file.write_all(b"second"),
            |temp| -> io::Result<PathBuf> {
                handed = Some(temp.to_owned());
                Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "every name beside it is taken",
                ))
            },
        )
        .unwrap_err();
    assert_eq!(failed.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(failed.to_string(), "every name beside it is taken");
    assert_eq!(steps, [Step::Filled, Step::Synced]);
    assert_eq!(handed, Some(s.0.join(part("shot.png", 0))));
    assert_eq!(s.names(), ["shot.png", "taken"]);
    assert_eq!(std::fs::read(&path).unwrap(), b"first");
}

#[test]
fn a_directory_that_is_not_there_is_named_in_the_error() {
    let s = Scratch::new("no-directory");
    let missing = s.0.join("missing");
    let mut filled = false;
    let mut steps = Vec::new();
    let mut saw = |step| steps.push(step);
    let failed = Save::to(&missing.join("shot.png"))
        .watched(&mut saw)
        .replace(|_| {
            filled = true;
            Ok(())
        })
        .unwrap_err();
    // The kind is the system's, and the text says what could not be made
    // and where, before the system's own words.
    assert_eq!(failed.kind(), io::ErrorKind::NotFound);
    let system = io::Error::from_raw_os_error(2);
    assert_eq!(
        failed.to_string(),
        format!(
            "cannot make a temporary file in {}: {system}",
            missing.display()
        )
    );
    // Nothing was made, filled or told.
    assert!(!filled);
    assert!(steps.is_empty(), "{steps:?}");
    assert!(s.names().is_empty(), "{:?}", s.names());
}

/// A path with no last part names no file. It is refused before anything is
/// made, so nothing lands in the directory the test runs in.
#[test]
fn a_path_that_names_no_file_is_refused() {
    for path in ["/", "..", "a/.."] {
        let mut filled = false;
        let failed = Save::to(Path::new(path))
            .replace(|_| {
                filled = true;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(failed.kind(), io::ErrorKind::InvalidInput, "{path}");
        assert_eq!(failed.to_string(), "names no file", "{path}");
        assert!(!filled, "{path}");
    }
}

/// `write` is a whole save of the bytes it is given: over a file that is
/// there or to a new name, with nothing left beside it.
#[test]
fn write_saves_the_bytes_whole_and_leaves_nothing_beside_them() {
    let s = Scratch::new("write");
    let path = s.file("state.json", b"old and longer");
    write(&path, "new").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    write(&s.0.join("list"), b"a\tb\n").unwrap();
    assert_eq!(std::fs::read(s.0.join("list")).unwrap(), b"a\tb\n");
    assert_eq!(s.names(), ["list", "state.json"]);

    // A directory that is not there: an error, and nothing is made.
    assert!(write(&s.0.join("absent/state.json"), "new").is_err());
    assert_eq!(s.names(), ["list", "state.json"]);
}

/// A link at the path is not followed: the file takes the link's place, and
/// the file the link led to is as it was. (The apps save to where the link
/// leads, each by its own rule.)
#[test]
fn a_link_at_the_path_is_replaced_not_followed() {
    let s = Scratch::new("link");
    let real = s.file("real.json", b"old");
    let link = s.0.join("link.json");
    std::os::unix::fs::symlink("real.json", &link).unwrap();
    Save::to(&link)
        .replace(|file| file.write_all(b"new"))
        .unwrap();
    assert!(!link.is_symlink());
    assert_eq!(std::fs::read(&link).unwrap(), b"new");
    assert_eq!(std::fs::read(&real).unwrap(), b"old");
    assert_eq!(s.names(), ["link.json", "real.json"]);
}

#[test]
fn a_followed_file_is_read_at_the_first_look_and_then_once_for_each_change() {
    let dir = Scratch::new("followed");
    let path = dir.file("settings.json", b"1");
    let followed = Followed::new(Some(path.clone()));
    assert!(followed.changed(), "the first look");
    assert!(!followed.changed());
    // Times of its own, so that the test does not hang on how fine the file
    // system's clock is. An older file is another file too.
    for seconds in [2_000, 1_000] {
        let written = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(written)
            .unwrap();
        assert!(followed.changed(), "written at {seconds}");
        assert!(!followed.changed());
    }
    write(&path, "2").unwrap();
    assert!(followed.changed(), "saved whole");
    assert!(!followed.changed());
}

#[test]
fn a_followed_file_that_is_not_there_is_told_of_once() {
    let dir = Scratch::new("followed-gone");
    let path = dir.0.join("settings.json");
    let followed = Followed::new(Some(path.clone()));
    assert!(
        followed.changed(),
        "the first look, though there is no file"
    );
    assert!(!followed.changed());
    std::fs::write(&path, "1").unwrap();
    assert!(followed.changed(), "it came");
    std::fs::remove_file(&path).unwrap();
    assert!(followed.changed(), "it went");
    assert!(!followed.changed());
    // Nowhere to look: nothing to read, not even once.
    assert!(!Followed::new(None).changed());
}
