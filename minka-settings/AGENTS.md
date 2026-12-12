# minka-settings

Scoped notes for `minka-settings/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **What the apps and the compositor's config agree on about `~/.config/minka-settings.json` is
  in `minka-settings`** (`minka-settings/`, 4/12/2026; serde_json only, no toolkit): the file's
  path (`path()`, `path_for(home)`, `path_in(home)`), the ScreenPad rule (`is_screenpad(width,
  height)`, over the logical size) and the readers of `shell.layout` (`Layout::of`),
  `shell.wallpaper` and `workspaces.enabled`. Its `shared` module is a file of the config,
  `ShojiWM/src/shojiwm_rs/examples/default_config/minka/shared.rs`, built by path the way
  shojiwm_minka builds the config's main.rs: the config revision (`MINKA_CONFIG_REVISION`, which
  MinkaConf's `REVISION` is), the input defaults, the dock's names, the cursor fallback and
  rules, and the number rule (`whole_number`: a float that is whole and below 2^53 in size is
  written as an integer; the config's `js_numbers` walks a reply with it, and MinkaConf's store
  keeps its numbers by it in `tidy`). That file stays std and serde_json only (no `crate::`,
  `super::` or `tracing`). A rule both sides apply is changed there, not copied into an app.
