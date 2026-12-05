//! What several MinkaDE apps repeat about `~/.config/minka-settings.json`,
//! once: where the file is, which output is a ScreenPad, and how the keys
//! that more than one app reads are read.
//!
//! [`shared`] is a file of the compositor's config (ShojiWM's
//! `examples/default_config/minka/shared.rs`), built here from where it is.
//! The config builds it as `minka::shared`, so what the compositor and the
//! apps must agree on (the file's place, the revision, the defaults, the
//! rules both apply, how a whole number is written) is written once and
//! nothing is copied. What only the apps need is in this file.
//!
//! The crate reads the environment in one function, [`path`], and never the
//! settings file: an app reads its file and hands the value here. It depends
//! on serde_json alone, so the ScreenPad rule is over an output's logical
//! size in plain numbers, and each app has a line from its toolkit `Output`
//! to it.

#[path = "../../ShojiWM/src/shojiwm_rs/examples/default_config/minka/shared.rs"]
pub mod shared;

use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub use shared::workspaces_enabled;

/// The settings file of the home directory `home`:
/// `<home>/.config/minka-settings.json`, where the compositor reads it. For
/// a home that is not the process's own (MinkaThermal is handed its
/// environment, and a test makes one up).
pub fn path_in(home: &Path) -> PathBuf {
    shared::settings_path(home)
}

/// The settings file when `HOME` is `home`. Only `HOME` counts:
/// `XDG_CONFIG_HOME` is not looked at, as in the compositor. Without a home,
/// or with an empty one, there is no such file for an app: the compositor
/// then reads a path under the directory it runs in, which is no place to
/// write to, and nothing an app should take for the settings.
pub fn path_for(home: Option<OsString>) -> Option<PathBuf> {
    let home = home.filter(|home| !home.is_empty())?;
    Some(path_in(Path::new(&home)))
}

/// The settings file of this process: [`path_for`] its `HOME`.
pub fn path() -> Option<PathBuf> {
    path_for(std::env::var_os("HOME"))
}

/// Whether an output of this logical size is a ScreenPad: wide and short
/// (the UX482's is 1920x515). By its shape, never by its connector's name,
/// and by the logical size, not the mode: a ScreenPad at a scale of 2 is
/// still one.
pub fn is_screenpad(width: i32, height: i32) -> bool {
    height <= 600 && width >= 1600
}

/// Which outputs carry the shell: `shell.layout`, which MinkaConf's layout
/// page writes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// The Zenbook Duo's layout while a ScreenPad is connected, the general
    /// one while none is.
    #[default]
    Auto,
    /// The bar, dock and menus on the ScreenPad.
    Duo,
    /// Every output laid out alike.
    General,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Auto, Layout::Duo, Layout::General];

    /// The text the settings hold for it.
    pub const fn name(self) -> &'static str {
        match self {
            Layout::Auto => "auto",
            Layout::Duo => "duo",
            Layout::General => "general",
        }
    }

    /// What `settings` ask for: duo or general when `shell.layout` is
    /// exactly that text, and auto when the key is missing or holds
    /// anything else. MinkaShell's rule and MinkaMon's.
    ///
    /// MinkaConf's layout row reads through this too, so the chip it shows
    /// as chosen is what the shell runs.
    pub fn of(settings: &Value) -> Layout {
        match settings
            .get("shell")
            .and_then(|shell| shell.get("layout"))
            .and_then(Value::as_str)
        {
            Some("duo") => Layout::Duo,
            Some("general") => Layout::General,
            _ => Layout::Auto,
        }
    }
}

/// The wallpaper's path (`shell.wallpaper`), or "" for none, which is also
/// what a missing key and one that is not text read as.
pub fn wallpaper(settings: &Value) -> &str {
    settings
        .get("shell")
        .and_then(|shell| shell.get("wallpaper"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// The compositor's default of an input key ([`shared::INPUT_DEFAULTS`]),
/// for a table that is a constant (MinkaConf's `defaults::DEFAULTS`): a key
/// the compositor has no default for stops the build there, and panics
/// anywhere else.
pub const fn input_default(key: &str) -> shared::Fallback {
    let mut i = 0;
    while i < shared::INPUT_DEFAULTS.len() {
        if same_bytes(shared::INPUT_DEFAULTS[i].0.as_bytes(), key.as_bytes()) {
            return shared::INPUT_DEFAULTS[i].1;
        }
        i += 1;
    }
    panic!("the compositor has no default for this key (shared::INPUT_DEFAULTS)")
}

/// `a == b`, which a constant cannot ask of two strings.
const fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use shared::Fallback;

    #[test]
    fn the_file_is_under_home_and_nowhere_without_one() {
        // A made-up home: nothing here is read.
        let file = PathBuf::from("/home/someone/.config/minka-settings.json");
        assert_eq!(path_in(Path::new("/home/someone")), file);
        assert_eq!(path_for(Some("/home/someone".into())), Some(file));
        assert_eq!(path_for(Some(OsString::new())), None);
        assert_eq!(path_for(None), None);
        // A relative home is taken as it is, as the compositor takes it.
        assert_eq!(
            path_for(Some("made-up".into())),
            Some(PathBuf::from("made-up/.config/minka-settings.json"))
        );
        // The process's own is that of its HOME, whatever it is here.
        assert_eq!(path(), path_for(std::env::var_os("HOME")));
    }

    #[test]
    fn a_screenpad_is_wide_and_short() {
        for (width, height, pad) in [
            (1920, 515, true),
            (1920, 600, true),
            (1600, 600, true),
            (3840, 550, true),
            (1599, 515, false),
            (1920, 601, false),
            (1536, 864, false),
            (515, 1920, false),
            (1920, 1080, false),
            (1280, 720, false),
            (1600, 601, false),
            (1599, 600, false),
        ] {
            assert_eq!(is_screenpad(width, height), pad, "{width}x{height}");
        }
    }

    /// Settings with `value` at `shell.<key>`.
    fn shell(key: &str, value: Value) -> Value {
        json!({ "shell": { key: value } })
    }

    /// What holds no value of a key: settings with no such key, at either
    /// level, and settings that are not an object.
    fn without() -> [Value; 9] {
        [
            json!({}),
            json!({ "shell": {} }),
            json!({ "shell": null }),
            json!({ "shell": "duo" }),
            json!({ "shell": ["duo"] }),
            Value::Null,
            json!("duo"),
            json!(["duo"]),
            json!(7),
        ]
    }

    #[test]
    fn the_layout_is_duo_or_general_by_name_and_auto_otherwise() {
        assert_eq!(Layout::of(&shell("layout", json!("duo"))), Layout::Duo);
        assert_eq!(
            Layout::of(&shell("layout", json!("general"))),
            Layout::General
        );
        assert_eq!(Layout::of(&shell("layout", json!("auto"))), Layout::Auto);
        // Missing.
        for settings in without() {
            assert_eq!(Layout::of(&settings), Layout::Auto, "{settings}");
        }
        // Null, another type, and text that is no layout's name.
        for other in [
            Value::Null,
            json!(true),
            json!(1),
            json!(["duo"]),
            json!({ "duo": true }),
            json!("bogus"),
            json!("Duo"),
            json!(" duo"),
            json!(""),
        ] {
            assert_eq!(
                Layout::of(&shell("layout", other.clone())),
                Layout::Auto,
                "{other}"
            );
        }
        // Each name is read back as its layout, and auto is the default.
        for layout in Layout::ALL {
            assert_eq!(Layout::of(&shell("layout", json!(layout.name()))), layout);
        }
        assert_eq!(Layout::ALL.map(Layout::name), ["auto", "duo", "general"]);
        assert_eq!(Layout::default(), Layout::Auto);
    }

    #[test]
    fn the_wallpaper_is_text_and_anything_else_is_none() {
        assert_eq!(wallpaper(&shell("wallpaper", json!("/w.png"))), "/w.png");
        // Text is taken as it is, blank or not.
        assert_eq!(wallpaper(&shell("wallpaper", json!(" a b "))), " a b ");
        assert_eq!(wallpaper(&shell("wallpaper", json!(""))), "");
        for settings in without() {
            assert_eq!(wallpaper(&settings), "", "{settings}");
        }
        for other in [
            Value::Null,
            json!(false),
            json!(3),
            json!(["/w.png"]),
            json!({ "path": "/w.png" }),
        ] {
            assert_eq!(wallpaper(&shell("wallpaper", other.clone())), "", "{other}");
        }
        // The other keys of `shell` are not looked at.
        assert_eq!(
            wallpaper(&json!({ "shell": { "layout": "duo", "wallpaper": "/w.png" } })),
            "/w.png"
        );
    }

    /// The rule itself is tested where it is written (`shared`); this is
    /// that the crate's name for it is that rule.
    #[test]
    fn virtual_desktops_are_on_unless_false() {
        let enabled = |value: Value| json!({ "workspaces": { "enabled": value } });
        assert!(!workspaces_enabled(&enabled(json!(false))));
        assert!(workspaces_enabled(&enabled(json!(true))));
        // Null and another type.
        for other in [Value::Null, json!(0), json!("false"), json!([])] {
            assert!(workspaces_enabled(&enabled(other.clone())), "{other}");
        }
        // Missing.
        for settings in [json!({}), json!({ "workspaces": {} }), Value::Null] {
            assert!(workspaces_enabled(&settings), "{settings}");
        }
    }

    #[test]
    fn an_input_default_is_the_compositors_by_its_key() {
        for (key, fallback) in shared::INPUT_DEFAULTS {
            assert_eq!(input_default(key), fallback, "{key}");
        }
        // In a constant, as MinkaConf's table asks.
        const SPEED: Fallback = input_default("input.pointerAccel");
        assert_eq!(SPEED, Fallback::Number(0.4));
        assert_eq!(
            input_default("input.touchpad.scrollMethod"),
            Fallback::Text("twoFinger")
        );
        // And it is the value at that key of the compositor's defaults.
        let defaults = shared::defaults();
        for (key, fallback) in shared::INPUT_DEFAULTS {
            let at = key
                .split('.')
                .try_fold(&defaults, |node, part| node.get(part));
            assert_eq!(at, Some(&fallback.value()), "{key}");
        }
    }

    #[test]
    #[should_panic(expected = "the compositor has no default for this key")]
    fn a_key_the_compositor_has_no_default_for_is_a_mistake() {
        input_default("cursor.theme");
    }
}
