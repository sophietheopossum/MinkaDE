//! Where a user's files go, worked out one way for every app.
//!
//! The directories are those of the XDG Base Directory Specification, and
//! so is the rule: a variable counts only when it holds an absolute path.
//! One that is unset, empty or relative is passed over, and the directory
//! is then the specification's default under the home directory. The
//! runtime directory has no default.
//!
//! `HOME` is held to the same rule. Without one that is an absolute path
//! there is no home and no directory under it: the password database is not
//! asked, and nothing is put under the directory the app happens to run in.
//!
//! The functions of this crate read the process's environment. [`Dirs::of`]
//! reads one that is handed in, for a test and for a caller that was itself
//! handed its environment.
//!
//! What goes in a directory, and what an app does when there is none, stay
//! in the app. One path is not worked out here: the settings file is under
//! `HOME` whatever `XDG_CONFIG_HOME` says, as the compositor has it, and
//! `minka-settings` has that rule.

use std::ffi::OsString;
use std::path::PathBuf;

/// The directories of one environment.
#[derive(Clone, Copy)]
pub struct Dirs<'a> {
    var: &'a dyn Fn(&str) -> Option<OsString>,
}

impl<'a> Dirs<'a> {
    /// The directories of the environment that `var` looks a name up in.
    pub fn of(var: &'a dyn Fn(&str) -> Option<OsString>) -> Self {
        Dirs { var }
    }

    /// The home directory: `HOME`.
    pub fn home(&self) -> Option<PathBuf> {
        self.absolute("HOME")
    }

    /// Where an app keeps its own data: `XDG_DATA_HOME`, else
    /// `~/.local/share`.
    pub fn data_home(&self) -> Option<PathBuf> {
        self.base("XDG_DATA_HOME", ".local/share")
    }

    /// Where settings are: `XDG_CONFIG_HOME`, else `~/.config`.
    pub fn config_home(&self) -> Option<PathBuf> {
        self.base("XDG_CONFIG_HOME", ".config")
    }

    /// Where an app keeps what it was doing, and its logs: `XDG_STATE_HOME`,
    /// else `~/.local/state`.
    pub fn state_home(&self) -> Option<PathBuf> {
        self.base("XDG_STATE_HOME", ".local/state")
    }

    /// Where an app keeps what it can make again: `XDG_CACHE_HOME`, else
    /// `~/.cache`.
    pub fn cache_home(&self) -> Option<PathBuf> {
        self.base("XDG_CACHE_HOME", ".cache")
    }

    /// Where the session's sockets and locks are: `XDG_RUNTIME_DIR`, which
    /// has no default.
    pub fn runtime_dir(&self) -> Option<PathBuf> {
        self.absolute("XDG_RUNTIME_DIR")
    }

    fn base(&self, variable: &str, under_home: &str) -> Option<PathBuf> {
        self.absolute(variable)
            .or_else(|| Some(self.home()?.join(under_home)))
    }

    /// What the variable holds, if that is an absolute path. An empty value
    /// is not one.
    fn absolute(&self, variable: &str) -> Option<PathBuf> {
        (self.var)(variable)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    }
}

fn process_var(variable: &str) -> Option<OsString> {
    std::env::var_os(variable)
}

/// The directories of this process's environment, read at each call.
pub fn session() -> Dirs<'static> {
    Dirs::of(&process_var)
}

/// [`Dirs::home`] of this process.
pub fn home() -> Option<PathBuf> {
    session().home()
}

/// [`Dirs::data_home`] of this process.
pub fn data_home() -> Option<PathBuf> {
    session().data_home()
}

/// [`Dirs::config_home`] of this process.
pub fn config_home() -> Option<PathBuf> {
    session().config_home()
}

/// [`Dirs::state_home`] of this process.
pub fn state_home() -> Option<PathBuf> {
    session().state_home()
}

/// [`Dirs::cache_home`] of this process.
pub fn cache_home() -> Option<PathBuf> {
    session().cache_home()
}

/// [`Dirs::runtime_dir`] of this process.
pub fn runtime_dir() -> Option<PathBuf> {
    session().runtime_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `ask` gets from the directories of an environment that holds
    /// only `vars`.
    fn with<T>(vars: &[(&str, &str)], ask: impl Fn(Dirs) -> T) -> T {
        let var = |name: &str| {
            let (_, value) = vars.iter().find(|(key, _)| *key == name)?;
            Some(OsString::from(value))
        };
        ask(Dirs::of(&var))
    }

    fn path(text: &str) -> Option<PathBuf> {
        Some(PathBuf::from(text))
    }

    #[test]
    fn each_directory_has_its_default_under_home() {
        let home = [("HOME", "/home/someone")];
        assert_eq!(with(&home, |dirs| dirs.home()), path("/home/someone"));
        assert_eq!(
            with(&home, |dirs| dirs.data_home()),
            path("/home/someone/.local/share")
        );
        assert_eq!(
            with(&home, |dirs| dirs.config_home()),
            path("/home/someone/.config")
        );
        assert_eq!(
            with(&home, |dirs| dirs.state_home()),
            path("/home/someone/.local/state")
        );
        assert_eq!(
            with(&home, |dirs| dirs.cache_home()),
            path("/home/someone/.cache")
        );
        assert_eq!(with(&home, |dirs| dirs.runtime_dir()), None);
    }

    #[test]
    fn a_variable_that_holds_an_absolute_path_is_the_directory() {
        let vars = [
            ("HOME", "/home/someone"),
            ("XDG_DATA_HOME", "/elsewhere/data"),
            ("XDG_CONFIG_HOME", "/elsewhere/config"),
            ("XDG_STATE_HOME", "/elsewhere/state"),
            ("XDG_CACHE_HOME", "/elsewhere/cache"),
            ("XDG_RUNTIME_DIR", "/run/user/1000"),
        ];
        assert_eq!(
            with(&vars, |dirs| dirs.data_home()),
            path("/elsewhere/data")
        );
        assert_eq!(
            with(&vars, |dirs| dirs.config_home()),
            path("/elsewhere/config")
        );
        assert_eq!(
            with(&vars, |dirs| dirs.state_home()),
            path("/elsewhere/state")
        );
        assert_eq!(
            with(&vars, |dirs| dirs.cache_home()),
            path("/elsewhere/cache")
        );
        assert_eq!(
            with(&vars, |dirs| dirs.runtime_dir()),
            path("/run/user/1000")
        );
        // And it needs no home.
        assert_eq!(
            with(&vars[1..], |dirs| dirs.data_home()),
            path("/elsewhere/data")
        );
    }

    #[test]
    fn an_empty_or_relative_variable_is_passed_over() {
        for value in ["", "state", "./state", "~/state"] {
            let vars = [
                ("HOME", "/home/someone"),
                ("XDG_DATA_HOME", value),
                ("XDG_CONFIG_HOME", value),
                ("XDG_STATE_HOME", value),
                ("XDG_CACHE_HOME", value),
                ("XDG_RUNTIME_DIR", value),
            ];
            assert_eq!(
                with(&vars, |dirs| dirs.data_home()),
                path("/home/someone/.local/share"),
                "{value:?}"
            );
            assert_eq!(
                with(&vars, |dirs| dirs.config_home()),
                path("/home/someone/.config"),
                "{value:?}"
            );
            assert_eq!(
                with(&vars, |dirs| dirs.state_home()),
                path("/home/someone/.local/state"),
                "{value:?}"
            );
            assert_eq!(
                with(&vars, |dirs| dirs.cache_home()),
                path("/home/someone/.cache"),
                "{value:?}"
            );
            assert_eq!(with(&vars, |dirs| dirs.runtime_dir()), None, "{value:?}");
        }
    }

    #[test]
    fn without_an_absolute_home_only_a_variable_gives_a_directory() {
        for home in [None, Some(""), Some("home/someone"), Some(".")] {
            let mut vars = vec![("XDG_CACHE_HOME", "/elsewhere/cache")];
            vars.extend(home.map(|home| ("HOME", home)));
            assert_eq!(with(&vars, |dirs| dirs.home()), None, "{home:?}");
            assert_eq!(with(&vars, |dirs| dirs.state_home()), None, "{home:?}");
            assert_eq!(
                with(&vars, |dirs| dirs.cache_home()),
                path("/elsewhere/cache"),
                "{home:?}"
            );
        }
    }

    #[test]
    fn the_session_is_this_processs_environment() {
        // Read only: whatever the test runs with, both ways agree on it.
        assert_eq!(home(), Dirs::of(&process_var).home());
        assert_eq!(state_home(), Dirs::of(&process_var).state_home());
        assert_eq!(runtime_dir(), Dirs::of(&process_var).runtime_dir());
    }
}
