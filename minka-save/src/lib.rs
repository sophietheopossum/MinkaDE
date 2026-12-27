//! A file written whole or not at all, for every MinkaDE app that saves one.
//!
//! What is saved goes to a temporary file beside the target, hidden and
//! plainly not finished (`.<name>.<pid>-<n>.part`), made with a mode no
//! wider than the file it replaces. That file is filled, given the old
//! file's permissions and synced to the disk; then it is renamed to the
//! name, and the directory is synced after it. A reader of the name sees the
//! old file or the new one, never part of one. A step that fails leaves the
//! old file as it was and no temporary file behind.
//!
//! MinkaConf saves its settings file this way ([`Save::replace`]), and
//! MinkaShot a shot: [`Save::replace`] for a path that was given, and
//! [`Save::place`] for a default name, which must not replace an earlier
//! shot. A caller that has the whole file in hand, as MinkaSyu has its state
//! and the shell its list of tray items, saves it with [`write`]. What is one
//! app's own stays in the app: which file it is, what a
//! link at the path means, whether an old file that may not be written is
//! replaced, and the names a shot may take.
//!
//! An app that reads what another one saves (the shell and MinkaMon read
//! MinkaConf's settings) looks at the file now and then, and reads it when
//! [`Followed`] says it has changed.
//!
//! std only. Nothing is logged: every failure is the `io::Error` the caller
//! gets.

mod followed;

pub use followed::Followed;

use std::ffi::OsStr;
use std::fs::{File, OpenOptions, Permissions};
use std::io;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// A step of a save that went through. [`Save::watched`] is told each one as
/// it is taken, and they are taken in the order they are written in here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// What is saved is in the temporary file.
    Filled,
    /// And on the disk.
    Synced,
    /// The temporary file has the name it was saved for.
    Renamed,
    /// And the directory that says so is on the disk.
    DirectorySynced,
}

/// One save to the file at a path: made with [`Save::to`], and done by
/// [`Save::replace`] or [`Save::place`].
pub struct Save<'a> {
    path: &'a Path,
    old: Option<Permissions>,
    saw: Option<&'a mut dyn FnMut(Step)>,
}

impl<'a> Save<'a> {
    /// A save to `path`. The temporary file is made in the directory of
    /// `path`, so the rename never leaves a file system.
    ///
    /// A link at `path` is not followed: the rename puts the file in the
    /// link's place. A caller that wants a link to stay a link saves to
    /// where it leads, as MinkaConf and MinkaShot do.
    pub fn to(path: &'a Path) -> Self {
        Save {
            path,
            old: None,
            saw: None,
        }
    }

    /// The permissions of the file this save replaces. The new file takes
    /// them, as far as the file system allows (FAT has one mode for all),
    /// and the temporary file is no wider than them from the start: whoever
    /// opens the temporary file can read what is written to it later.
    ///
    /// `None` is for a name with no file yet, and is what a save has unless
    /// it is told: the new file is then made as any new file is (0o666,
    /// less the umask).
    pub fn keeping(mut self, old: Option<Permissions>) -> Self {
        self.old = old;
        self
    }

    /// Tells `saw` each step that goes through, as it is taken. A step that
    /// fails is not told, and no step follows it. This is for a caller's
    /// tests, which cannot see a sync on the disk: MinkaConf's count the
    /// saves with it and see the order of their steps.
    pub fn watched(mut self, saw: &'a mut dyn FnMut(Step)) -> Self {
        self.saw = Some(saw);
        self
    }

    /// Puts what `fill` writes in the file at the path, in place of a file
    /// that is there. `fill` must write all of it or fail: what it leaves
    /// in the file is what is renamed.
    pub fn replace(self, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        let path = self.path;
        self.place(fill, |temp| std::fs::rename(temp, path))
    }

    /// Puts what `fill` writes in a file that `put` names. `put` is handed
    /// the temporary file once it is filled and synced; it renames it, to
    /// the path or to another name in the same directory, and what it
    /// returns is what the save returns. If `put` fails the temporary file
    /// is removed, as after any other step that fails.
    ///
    /// MinkaShot's default names are placed through this: its `put` takes
    /// the first name that is free, with a rename that never replaces a
    /// file.
    pub fn place<T>(
        self,
        fill: impl FnOnce(&mut File) -> io::Result<()>,
        put: impl FnOnce(&Path) -> io::Result<T>,
    ) -> io::Result<T> {
        let Save { path, old, mut saw } = self;
        let dir = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => Path::new("."),
        };
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "names no file"))?;
        // No wider than the file it replaces, from the start.
        let mode = old.as_ref().map_or(0o666, |old| old.mode() & 0o777);
        let (temp, mut file) = create_temp(dir, name, mode).map_err(|e| {
            // The error names the directory: the path itself was not written.
            io::Error::new(
                e.kind(),
                format!("cannot make a temporary file in {}: {e}", dir.display()),
            )
        })?;
        let saved = (|| -> io::Result<T> {
            took(&mut saw, Step::Filled, fill(&mut file))?;
            if let Some(old) = &old {
                // As far as the file system allows.
                let _ = file.set_permissions(old.clone());
            }
            // An error the disk only reports on write-back comes here, not
            // at close. The sync itself leaves nothing a test can look at:
            // what a test sees is that this step is taken, after the fill
            // and before the rename.
            took(&mut saw, Step::Synced, file.sync_all())?;
            drop(file);
            let placed = took(&mut saw, Step::Renamed, put(&temp))?;
            // The rename itself, on the disk; the file is whole either way,
            // so a directory that cannot be opened or synced is no error.
            if let Ok(dir) = File::open(dir) {
                let _ = took(&mut saw, Step::DirectorySynced, dir.sync_all());
            }
            Ok(placed)
        })();
        if saved.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        saved
    }
}

/// Saves `bytes` as the file at `path`: [`Save::replace`] for a caller that
/// has the whole file in hand. As `std::fs::write` is called, and with what
/// that leaves out: a reader never sees half of it, two writers never share
/// a temporary file, and the old file stays if the write fails.
pub fn write(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    use std::io::Write;
    Save::to(path).replace(|file| file.write_all(bytes.as_ref()))
}

/// Hands on what a step gave, and tells the watcher the step if it went
/// through.
fn took<T>(
    saw: &mut Option<&mut dyn FnMut(Step)>,
    step: Step,
    done: io::Result<T>,
) -> io::Result<T> {
    if done.is_ok()
        && let Some(saw) = saw
    {
        saw(step);
    }
    done
}

/// A new file in `dir`, hidden and plainly not a finished file:
/// `.<name>.<pid>-<n>.part`, made with `mode` (less the umask). `n` is the
/// first of 0 to 100 whose name is free: a name that is taken is someone
/// else's file, and is left alone.
fn create_temp(dir: &Path, name: &OsStr, mode: u32) -> io::Result<(PathBuf, File)> {
    let name = name.to_string_lossy();
    let pid = std::process::id();
    let mut n = 0u32;
    loop {
        let temp = dir.join(format!(".{name}.{pid}-{n}.part"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temp)
        {
            Ok(file) => return Ok((temp, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests;
