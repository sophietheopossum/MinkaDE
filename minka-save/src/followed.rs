//! The reader's side of a save: a file that is read again only once it has
//! changed.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::SystemTime;

/// A file somebody else saves, looked at now and then and read only when
/// [`Followed::changed`] says so.
///
/// It goes by the time the file was last written, which a save by rename
/// moves as a write in place does. A file that is not there is a state like
/// any other: that it went is told once, and so is that it came back.
pub struct Followed {
    path: Option<PathBuf>,
    /// What the last look found; `None` before the first.
    seen: Cell<Option<Option<SystemTime>>>,
}

impl Followed {
    /// The file at `path`. With no path (no home directory to find it under)
    /// there is nothing to read, and it never changes.
    pub fn new(path: Option<PathBuf>) -> Followed {
        Followed {
            path,
            seen: Cell::new(None),
        }
    }

    /// Whether it is another file than at the last look; true at the first.
    /// Read the file after this, not before: what is saved in between is then
    /// read twice at worst, and never missed.
    pub fn changed(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        let written = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        self.seen.replace(Some(written)) != Some(written)
    }
}
