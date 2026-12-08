//! A directory tree that exists only in memory: files, directories, and the
//! errors a kernel answers for what is not there.
//!
//! Two machines are built on it, and neither is the one the watchdog runs
//! on: the start-up rehearsal's (`rehearsal`), which is part of the program,
//! and the tests' (`tests/support.rs`). Nothing here opens, lists or makes
//! anything on a disk.

use std::collections::BTreeMap;

use crate::world::{EEXIST, EISDIR, ENOENT, ENOTDIR};

pub(crate) enum Node {
    /// Its entries, in the order they were made: what a listing answers.
    Dir(Vec<String>),
    File(Vec<u8>),
    /// A link to nowhere: stat does not find it, mkdir finds it in the way,
    /// and nothing can be made below it.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "only a test plants one: no rehearsed stage needs it"
        )
    )]
    Nowhere,
}

/// The paths of a tree all begin at the root, and none ends in a slash but
/// the root itself: its callers see to that before they come here.
pub(crate) struct Tree {
    pub(crate) nodes: BTreeMap<String, Node>,
}

/// The directory a path is in, and its name there.
pub(crate) fn parent(path: &str) -> (&str, &str) {
    match path.rsplit_once('/') {
        Some(("", name)) => ("/", name),
        Some((up, name)) => (up, name),
        None => ("/", path),
    }
}

impl Tree {
    pub(crate) fn new() -> Self {
        Self {
            nodes: BTreeMap::from([("/".to_string(), Node::Dir(Vec::new()))]),
        }
    }

    /// Why `path` is not there: ENOTDIR below a file, ENOENT otherwise.
    pub(crate) fn missing(&self, path: &str) -> i32 {
        let mut at = path;
        loop {
            at = parent(at).0;
            match self.nodes.get(at) {
                Some(Node::File(_)) => return ENOTDIR,
                Some(Node::Dir(_) | Node::Nowhere) => return ENOENT,
                None if at == "/" => return ENOENT,
                None => {}
            }
        }
    }

    /// Give `path` its place in the listing of the directory it is in.
    pub(crate) fn enter(&mut self, path: &str) -> Result<(), i32> {
        let (up, name) = parent(path);
        match self.nodes.get_mut(up) {
            Some(Node::Dir(entries)) => {
                entries.push(name.to_string());
                Ok(())
            }
            Some(Node::File(_)) => Err(ENOTDIR),
            Some(Node::Nowhere) => Err(ENOENT),
            None => Err(self.missing(path)),
        }
    }

    /// One level, as mkdir(2) makes one.
    pub(crate) fn mkdir(&mut self, path: &str) -> Result<(), i32> {
        if self.nodes.contains_key(path) {
            return Err(EEXIST);
        }
        self.enter(path)?;
        self.nodes.insert(path.to_string(), Node::Dir(Vec::new()));
        Ok(())
    }

    /// `path` and every directory above it that is not there.
    pub(crate) fn mkdirs(&mut self, path: &str) -> Result<(), i32> {
        if self.nodes.contains_key(path) {
            return Ok(());
        }
        let up = parent(path).0;
        if up != path {
            self.mkdirs(up)?;
        }
        self.mkdir(path)
    }

    /// Make a file, or put new bytes in place of the ones it had.
    pub(crate) fn write(&mut self, path: &str, data: &[u8]) -> Result<(), i32> {
        match self.nodes.get_mut(path) {
            Some(Node::File(old)) => {
                *old = data.to_vec();
                return Ok(());
            }
            Some(Node::Dir(_)) => return Err(EISDIR),
            Some(Node::Nowhere) => return Err(ENOENT),
            None => {}
        }
        self.enter(path)?;
        self.nodes
            .insert(path.to_string(), Node::File(data.to_vec()));
        Ok(())
    }

    pub(crate) fn read(&self, path: &str) -> Result<Vec<u8>, i32> {
        match self.nodes.get(path) {
            Some(Node::File(data)) => Ok(data.clone()),
            Some(Node::Dir(_)) => Err(EISDIR),
            Some(Node::Nowhere) => Err(ENOENT),
            None => Err(self.missing(path)),
        }
    }

    /// The whole listing, in the order its entries were made.
    pub(crate) fn list(&self, path: &str) -> Result<Vec<String>, i32> {
        match self.nodes.get(path) {
            Some(Node::Dir(entries)) => Ok(entries.clone()),
            Some(Node::File(_)) => Err(ENOTDIR),
            Some(Node::Nowhere) => Err(ENOENT),
            None => Err(self.missing(path)),
        }
    }

    /// A file, or a directory and all below it. Nothing there is no error.
    pub(crate) fn remove(&mut self, path: &str) {
        let below = format!("{path}/");
        self.nodes
            .retain(|at, _| at != path && !at.starts_with(&below));
        let (up, name) = parent(path);
        if let Some(Node::Dir(entries)) = self.nodes.get_mut(up) {
            entries.retain(|entry| entry != name);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_dir(&self, path: &str) -> bool {
        matches!(self.nodes.get(path), Some(Node::Dir(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_a_directory_and_a_name() {
        assert_eq!(parent("/proc/7/comm"), ("/proc/7", "comm"));
        assert_eq!(parent("/proc"), ("/", "proc"));
        assert_eq!(parent("/"), ("/", ""));
        assert_eq!(parent("bare"), ("/", "bare"));
    }

    #[test]
    fn it_answers_as_a_directory_would() {
        let mut tree = Tree::new();
        assert_eq!(tree.mkdirs("/a/b"), Ok(()));
        assert_eq!(tree.mkdirs("/a/b"), Ok(()));
        assert_eq!(tree.mkdir("/a/b"), Err(EEXIST));
        assert_eq!(tree.mkdir("/x/y"), Err(ENOENT));
        assert_eq!(tree.write("/a/b/second", b"2"), Ok(()));
        assert_eq!(tree.write("/a/b/first", b"1"), Ok(()));
        // In the order they were made, and a file written again keeps its
        // place.
        assert_eq!(tree.write("/a/b/second", b"two"), Ok(()));
        assert_eq!(
            tree.list("/a/b"),
            Ok(vec!["second".to_string(), "first".to_string()])
        );
        assert_eq!(tree.read("/a/b/second"), Ok(b"two".to_vec()));
        assert_eq!(tree.read("/a/b"), Err(EISDIR));
        assert_eq!(tree.read("/a/b/third"), Err(ENOENT));
        assert_eq!(tree.read("/a/b/first/below"), Err(ENOTDIR));
        assert_eq!(tree.list("/a/b/first"), Err(ENOTDIR));
        assert_eq!(tree.write("/a/b", b""), Err(EISDIR));
        assert_eq!(tree.mkdir("/a/b/first/below"), Err(ENOTDIR));
        assert_eq!(tree.mkdirs("/a/b/first/below/deeper"), Err(ENOTDIR));
        assert!(tree.is_dir("/a") && !tree.is_dir("/a/b/first") && !tree.is_dir("/gone"));
        tree.remove("/a/b");
        assert_eq!(tree.list("/a"), Ok(Vec::new()));
        assert_eq!(tree.read("/a/b/first"), Err(ENOENT));
        tree.remove("/never/there");
    }
}
