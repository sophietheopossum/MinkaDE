# minka-dirs

Scoped notes for `minka-dirs/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **Where a directory under the home is, and where the runtime directory is, come from
  `minka-dirs`** (`minka-dirs/`, 13/12/2026; std only). It has the XDG Base Directory spec's rule
  (her pick, 13/12/2026): a variable counts only when it holds an absolute path. One that is
  unset, empty or relative is passed over for the default under the home (`~/.local/share`,
  `~/.config`, `~/.local/state`, `~/.cache`), and the runtime directory has no default. `HOME` is
  held to the same rule: with none there is no directory, and the password database is not asked.
  `minka_dirs::state_home()` and the others read the process's environment. `Dirs::of(&var)`
  reads one that is handed in: a test's, MinkaThermal's `Paths::from_env`, the ledger window's
  `World`.
- **Who asks it.** minka-instance (the lock) and MinkaIPC (the session socket) ask for the
  runtime directory. So do the shell (MinkaSyu's state, WirePlumber's stream properties, the list
  of tray items), MinkaShot (`~/Pictures/Screenshots`), MinkaSyu's core and window, MinkaThermal
  (`paths.rs` and the window's log) and the ledger (the default book, the chooser's places, a
  picture's books). Before it each had a rule of its own, and they disagreed about an empty
  value, a relative one and a missing home.
- **Two callers keep a place for when there is no home**, the one they always had: MinkaSyu's
  core (`./.local/state`, `./.cache`) and the ledger's default book (`./.local/share`).
  Everywhere else no home means no path.
- **`minka-settings` does not ask it.** The settings file is under `HOME` whatever
  `XDG_CONFIG_HOME` says, as the compositor has it, and an app and the compositor must agree
  (`minka-settings/AGENTS.md`). MinkaConf's wallpaper and cursor folders take the `HOME` they are
  handed.
