# minka-save

Scoped notes for `minka-save/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **A file is saved whole or not at all with `minka-save`** (`minka-save/`, 4/12/2026; std only).
  `Save::to(path).keeping(old_permissions).replace(|file| ...)` fills a hidden temporary file
  beside the target (`.<name>.<pid>-<n>.part`, made no wider than the file it replaces), gives it
  the old file's permissions, syncs it, renames it and syncs the directory, and removes it when a
  step fails. `place(fill, put)` leaves the rename to the caller, and `watched` tells a caller's
  test each step that went through. MinkaConf's settings store (`store.rs`, `replace`) and
  MinkaShot's shots (`save.rs`, whose default names never replace a shot) save with it. Which
  file, what a link at the path means and the names stay in each app.
- **`minka_save::write(path, bytes)` is that save for a caller with the whole file in hand**
  (12/12/2026): use it wherever `std::fs::write` to a temporary name and a `rename` would be
  written. MinkaSyu's state and source cache (`check.rs`, `sources.rs`), the shell's list of
  tray items (`tray_rescue.rs`) and MinkaThermal's store (`store.rs`, which keeps mode 0600
  through `keeping`) save with it. Two of those used one fixed temporary name each, which two
  writers at once would have shared. MinkaSyu's `run::write_result` still writes its own
  `.json.part`: `prune_runs` counts a run's files by the name before the first dot, and a
  hidden temporary file has none.
- **A file another app saves is followed with `minka_save::Followed`** (27/12/2026):
  `Followed::new(path)` once, then `changed()` at each poll, and read the file after it says so.
  The first look is always a change, and a file that is not there is one state, told once. The
  shell (settings and MinkaSyu's state), MinkaMon and MinkaThermal's service poll the settings
  through it.
