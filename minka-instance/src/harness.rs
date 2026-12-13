//! For the tests of an app that claims: the app in a process of its own
//! that holds its lock, and a launch beside it.
//!
//! A test cannot hold the lock and be turned away by it in one process as
//! the app is: the claim is the process's. So the test binary is run again
//! ([`again`]) for one test of the app's own, which is the app's command
//! line with stand-ins for its window and asks [`role`] what to be. A
//! [`Holder`] is such a child that stays where the window would run, and
//! [`launched`] runs one to its end.
//!
//! The app's test gives each child its environment: a runtime directory and
//! a home of the test's, and whatever else the app reads, so that nothing
//! of the session the tests run in reaches it.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Lines, Write};
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// What a child process is told to be, and with which arguments, one to a
/// line.
const ROLE: &str = "MINKA_TEST_ROLE";
const ARGS: &str = "MINKA_TEST_ARGS";

/// What this process was run again as ([`again`]): its role and its
/// arguments. `None` in a test run of its own, where the test that asks has
/// nothing to do.
pub fn role() -> Option<(String, Vec<OsString>)> {
    let role = std::env::var(ROLE).ok()?;
    let list = std::env::var(ARGS).unwrap_or_default();
    Some((role, list.lines().map(OsString::from).collect()))
}

/// This test binary again, for the test named `test` alone, as `role` with
/// `args`. That test asks [`role`]. The caller adds the environment.
pub fn again(test: &str, role: &str, args: &[&str]) -> Command {
    let mut command = Command::new(std::env::current_exe().expect("the test binary's path"));
    command
        .args(["--exact", test, "--nocapture"])
        .env(ROLE, role)
        .env(ARGS, args.join("\n"));
    command
}

/// An app that holds its lock, in a process of its own. Dropping it closes
/// its window.
pub struct Holder {
    child: Child,
    stdin: Option<ChildStdin>,
    /// What it says. Kept open, so nothing it says later is written to a
    /// closed pipe.
    said: Lines<BufReader<ChildStdout>>,
}

impl Holder {
    /// Starts `command` and waits until it has said a line that holds
    /// `opened`, which it says once its window would be open. `lock` is the
    /// lock it holds by then.
    pub fn start(command: &mut Command, opened: &str, lock: &Path) -> Holder {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the test binary starts again");
        let stdin = child.stdin.take();
        let mut said = BufReader::new(child.stdout.take().expect("its stdout")).lines();
        assert!(
            said.any(|line| line.unwrap().contains(opened)),
            "the holder ended before its window would open: {:?}",
            child.wait()
        );
        assert!(
            std::fs::symlink_metadata(lock).is_ok_and(|meta| meta.file_type().is_socket()),
            "{lock:?} is not held"
        );
        Holder { child, stdin, said }
    }

    /// Sends it `line`, and returns when it has said a line that holds
    /// `then`.
    pub fn tell(&mut self, line: &str, then: &str) {
        let stdin = self.stdin.as_mut().expect("its stdin is open");
        stdin.write_all(format!("{line}\n").as_bytes()).unwrap();
        stdin.flush().unwrap();
        assert!(
            self.said.any(|line| line.unwrap().contains(then)),
            "the holder ended before it said {then:?}: {:?}",
            self.child.wait()
        );
    }

    /// Closes its stdin, which closes its window or ends its wait, and
    /// gives its exit status.
    pub fn close(mut self) -> Option<i32> {
        drop(self.stdin.take());
        self.child.wait().unwrap().code()
    }
}

impl Drop for Holder {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

/// Runs a child to its end: its exit status, what it said and what it
/// noted.
pub fn launched(command: &mut Command) -> (Option<i32>, String, String) {
    let done = command
        .stdin(Stdio::null())
        .output()
        .expect("the test binary starts again");
    (
        done.status.code(),
        String::from_utf8_lossy(&done.stdout).into_owned(),
        String::from_utf8_lossy(&done.stderr).into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Claim;
    use std::io::Read;
    use std::path::PathBuf;

    /// The lock the children claim.
    const NAME: &str = "harness-test";
    const HOLDING: &str = "harness-test: holding";
    const TOLD: &str = "harness-test: told";

    /// Not a test of its own: what [`again`] runs this test binary again
    /// for, and nothing without a role. It claims [`NAME`] in the runtime
    /// directory the test gave it. "hold" then stays until its stdin
    /// closes, and says so when it is sent a line first. "launch" ends at
    /// once, with status 3 when it was turned away. "count" claims nothing
    /// and ends with the number of its arguments.
    #[test]
    fn in_a_child() {
        let Some((role, args)) = role() else {
            return;
        };
        let status = match role.as_str() {
            "count" => args.len() as i32,
            "hold" => match crate::claim(NAME) {
                Claim::Primary(_held) => {
                    println!("{HOLDING}");
                    let mut line = String::new();
                    let _ = std::io::stdin().read_line(&mut line);
                    if !line.is_empty() {
                        println!("{TOLD} {}", line.trim());
                        let _ = std::io::stdin().read_to_end(&mut Vec::new());
                    }
                    0
                }
                Claim::Duplicate => 9,
            },
            "launch" => match crate::claim(NAME) {
                Claim::Primary(_) => 0,
                Claim::Duplicate => 3,
            },
            _ => 9,
        };
        std::process::exit(status);
    }

    /// A runtime directory of the test's, removed after.
    struct Runtime(PathBuf);

    impl Runtime {
        fn new(name: &str) -> Runtime {
            let dir = std::env::temp_dir().join(format!("mih-{}-{name}", std::process::id()));
            std::fs::create_dir(&dir).unwrap();
            Runtime(dir)
        }

        fn child(&self, role: &str, args: &[&str]) -> Command {
            let mut command = again("harness::tests::in_a_child", role, args);
            command.env("XDG_RUNTIME_DIR", &self.0);
            command
        }

        fn lock(&self) -> PathBuf {
            self.0.join(format!("{NAME}.lock"))
        }
    }

    impl Drop for Runtime {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_child_is_given_its_role_and_its_arguments() {
        let runtime = Runtime::new("count");
        let (status, _, noted) = launched(&mut runtime.child("count", &["--db", "a book.db"]));
        assert_eq!(status, Some(2), "{noted}");
        let (status, _, noted) = launched(&mut runtime.child("count", &[]));
        assert_eq!(status, Some(0), "{noted}");
    }

    #[test]
    fn a_holder_holds_its_lock_until_it_is_closed() {
        let runtime = Runtime::new("hold");
        let holder = Holder::start(&mut runtime.child("hold", &[]), HOLDING, &runtime.lock());
        let (status, _, noted) = launched(&mut runtime.child("launch", &[]));
        assert_eq!(status, Some(3), "{noted}");
        assert_eq!(holder.close(), Some(0));
        // Its claim went with it.
        let (status, _, noted) = launched(&mut runtime.child("launch", &[]));
        assert_eq!(status, Some(0), "{noted}");
    }

    #[test]
    fn a_holder_that_is_told_a_line_says_what_follows() {
        let runtime = Runtime::new("tell");
        let mut holder = Holder::start(&mut runtime.child("hold", &[]), HOLDING, &runtime.lock());
        holder.tell("close", &format!("{TOLD} close"));
        // Still there, and still the holder.
        let (status, _, noted) = launched(&mut runtime.child("launch", &[]));
        assert_eq!(status, Some(3), "{noted}");
        assert_eq!(holder.close(), Some(0));
    }
}
