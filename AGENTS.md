# MinkaDE

Sophie's custom Wayland desktop environment. A ShojiWM (smithay) compositor contains
Quickshell apps & Rust helpers, shares palette and IPC through common
submodules. Runs on Zenbook Duo UX482EG (CachyOS, Intel xe + NVIDIA hybrid,
dual-screen "Duo" mode).

## Components (repo's git submodules)

| Submodule      | Lang                       | Role                                                                                                                                                                                                                 |
|----------------|----------------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| **ShojiWM**    | Rust (smithay) + Rust config | Compositor. **bea4dev's project, not Sophie's** — she maintains patches (e.g. an unmerged HDR pipeline), has good rapport with him, and he is actively developing it. Patching compositor core is fine and is often the only place a fix can live; the caveat is about attribution, not scope. |
| **MinkaShell** | AntiWebUI (Rust)           | Session shell: bar, dock, start menu, calendar/status/battery popovers, notifications. `dist/minkashell` execs `minka-keep minkashell`, which runs it from MinkaDE's one binary (`minka minkashell`), logs to `~/.local/state/minka/minkashell.log`, and restarts it when it dies (after 1, 2, 4, 8, 16, then every 30 s). There is no Quickshell fallback (24/11/2026). |
| **MinkaMon**   | AntiWebUI (Rust)           | System monitor. `sampler-rs/` (`minkamon-sampler`) streams JSON-lines stats; main window is clickable machine schematic opening satellite instrument windows. |
| **MinkaShot**  | AntiWebUI (Rust)           | Screenshot tool. Print arms its daemon: frozen frame + loupe crosshair → region/window capture to `~/Pictures/Screenshots/`. The command line is `minkashot full\|region\|win\|list` (`minka minkashot ...`): no overlay, no input, an exit status for each failure. `win` captures a window's own buffer through the toolkit's ext-image-copy-capture (occlusion-free, no raising). MinkaCap, its own crate until 25/11/2026, became `win` and `list`; the `MinkaCap` name went with the QML daemon that called it (26/11/2026). `minkashot daemon` is the daemon, one per session: it holds `$XDG_RUNTIME_DIR/minkashot.lock`, hears Print and answers `minkashot interactive\|cancel\|status` (exit 5 when none runs). It has the whole overlay: each output frozen under its own layer, drag, loupe, window pick, the compact md3e toolbar (delay, Window, retry, copy to the clipboard as `image/png`), the countdown, and a snackbar when a save or copy fails. The session config starts it through `/usr/lib/minka/minka-keep` (log `~/.local/state/minka/minkashot.log`, restarted like the shell). The QML tree was deleted on 26/11/2026. Packages up to minkade 0.96.0-1 install it (`/usr/share/minka/MinkaShot`) and a `/usr/bin/MinkaCap` link, and 0.96.0 starts neither. |
| **MinkaConf**  | AntiWebUI (Rust)           | Settings window: input, cursor, displays, layout and wallpaper, saved to `~/.config/minka-settings.json` and sent to the session as `settings.apply`, and default apps, set with `xdg-mime`. `minkaconf` (`minka minkaconf`) opens it, one window per session; the start menu's entry runs `/usr/lib/minka/minka-keep --once minkaconf` (log `~/.local/state/minka/minkaconf.log`). The QML tree was deleted on 5/12/2026: MinkaConf's commit 9d8be76 is the last that holds it, which the Rust comments cite by file and line, and the 0.98.0 tag the last that installs it (`/usr/share/minka/MinkaConf`, which its desktop entry no longer starts). |
| **MinkaLedger** | Rust core, Quickshell window, AntiWebUI window in progress | Personal ledger. The core (`minka-ledger`, `MinkaLedger/src`) holds the book (SQLite) and answers NDJSON on its stdio. The window is still Quickshell (`ui/`, what the desktop entry starts). Its port is `MinkaLedger/gui` (`minkaledger`, `minka minkaledger`), in progress since 5/12/2026: the header, the tabs (her pick, 6/12/2026), the overview (ACCOUNTS with selection and the right-click copy menu, BALANCE with legend, hover readout and scenario chips, UPCOMING; 6/12/2026), every date shown as d/M/yyyy, the inputs kit the forms are made of (`gui/src/kit/`: the money and date fields, the account and description pickers, the button pressed twice, which a double click only arms (her pick, 11/12/2026), status lines and snackbars; 7/12/2026), its first three forms (7/12/2026: the payment form on "+ payment", `gui/src/entry/`, for a payment, a chain or a conversion, which Ctrl+Enter records; the new account form under ACCOUNTS' "+ account", `overview/new_account/`; and the occurrence editor, a card between the chart and UPCOMING that a row of UPCOMING opens, `overview/occurrence/`), the form for a new recurring payment ("+ new" on the recurring tab, `gui/src/series/`; presets, a typed rule, stops, an end, the weekend rule and a preview of the dates; 8/12/2026), the scenarios panel on "what if" (`gui/src/scenarios/`: switches shared with the chips, a hypothetical payment added or a payment cancelled, one change taken back out with the core's `scenario.remove_change`; 8/12/2026), the account manager that "edit" in ACCOUNTS opens (`gui/src/manager/`: rename, opening balance, hide or show, and delete pressed twice; 8/12/2026) with emptying the book at its foot (`gui/src/emptying/`: an amber box whose "Empty the book" is off until DELETE is typed exactly), the currencies panel on the new account form's "+ currency…" (`gui/src/currencies/`) and the brief on "brief" (`gui/src/brief/`, with its Save…), the rules list that is the recurring tab (`gui/src/rules/`: groups, filter chips, a search that puts the best match first, an end chooser in place and a card by the pointer; 9/12/2026) with the rule editor in its place (`gui/src/rules/editor/`: a change for good or from a date, checked by a dry run 350 ms after the last change with what saving would do, Save pressed twice where payments are dropped or moved, and undo of the latest change), the payments register that is the payments tab (`gui/src/payments/`: newest first a page at a time, a search, an account filter, ticks and "Link N", a card by the pointer, the editor and the thread beside the list; 10/12/2026), where a payment open or ticked is checked with `txn.get` when the tab shows after another tab wrote, and no row or write acts while its list is stale or another panel's write is unanswered, the back up tab (`gui/src/backup/`: a backup that can be restored, dated and counted so it never replaces a file, and the JSON and CSV copies; 11/12/2026), the import tab (`gui/src/import/`: a bank's CSV chosen or dropped, read by the profile that fits it or the one picked when two or more do, reviewed row by row, committed and reverted; 11/12/2026), every file chosen in the desktop's chooser (`gui/src/kit/choose.rs`, attached only in a real window; a test has a stand-in and a picture none), the graph tab (`gui/src/graph/`: the payments of the last year as visits to accounts pulled into shape by springs, on a GPU canvas; a visit dropped on another links the two payments, forward in time only; a right-click on an arrow splits or rejoins its start or end; the links through a visit, each unlinked by a second press; 11/12/2026), and the model the overview draws from (`gui/src/model/`: the core's replies read in minor units, and UPCOMING's rows, the balance chart's lines and scaling, and the sidebar's figures as the QML worked them out). It opens a book only when one is named (`--db FILE`, `$MINKA_LEDGER_DB` or `--default-book`) and starts the core as a child with that `--db`; with none it shows a page that says so and starts no core. |
| **MinkaFX**    | Rust (wgpu)                | Guido-style overlay process (snap preview, future OSDs).                                                                                                                                                             |
| **Proustite**  | QML singleton + Rust crate | **Shared palette.** Named after "ruby silver" mineral (scarlet that light tarnishes black) — spiritual successor to Eternal Darkness theme. The `proustite` crate gives the AntiWebUI apps the same tokens, read from `Proustite.qml` at build time.                                                                          |
| **MinkaLink**  | QML singleton              | Shared NDJSON IPC client (`ShojiClient`) for ShojiWM socket. QML sibling of MinkaIPC.                                                                                                                                |
| **MinkaIPC**   | Rust                       | Non-blocking NDJSON client crate for the ShojiWM IPC socket, and (`child`) for a child process's stdio.                                                                                                                                                         |
| **bartizan-lsp** | Rust                     | Companion LSP supplying Rust code actions clippy and rust-analyzer leave unfilled (upstream froze IDE assists Dec 2025). A dev tool, not a desktop component. Uses `ra_ap_syntax`, so fixes port to upstream assists later. |
| **MinkaPKG**   | PKGBUILDs                  | Arch packaging for the above.                                                                                                                                                                                        |

`shoji-bar-2` is retired predecessor shell. `xwayland-satellite` is patched
XWayland bridge.

## Theming (Proustite)

- **No literal colors in widgets** — every color goes through `Theme` token. Each
  AntiWebUI app's `theme.rs` adds its own tokens to the `proustite` crate's (MinkaShot's scrim);
  the one QML app still to be ported, MinkaLedger's window, has a `services/Theme.qml` facade
  doing the same (its `seriesPalette`).
- `red` is `#FF0000`; the old MinkaMon `glow` token merged into `red`.
- **Shared submodules are consumed via symlink into a QML app's config root**
  (`MinkaLedger/ui/Proustite -> ../../Proustite`, and `MinkaLink` the same way). Quickshell
  only honours qmldir singleton registration for paths *inside* the shell root, so
  `import "../Proustite"` (the link, from `ui/services/`) works but an import that leaves the
  root (`../../../Proustite` from there) loads files as plain components (undefined tokens).
- **Never name shared singleton after a Qt type** — QtQuick's built-in `Palette`
  silently shadowed our singleton; that's why it's `Proustite`, not `Palette`.

### Visual direction for AntiWebUI apps

Stated by Sophie on 17/11/2026, for apps as they move from Quickshell to AntiWebUI:
**Material 3 Expressive widgets and motion, in the Proustite palette.**

- **Use `anti_webui_md3e` before hand-drawing a control.** The crate is part of the AntiWebUI
  submodule the apps build, so it needs no toolkit bump. `tools/md3e-trial` shows every widget
  (`target/release/md3e-trial`, or `cargo run --release` there).
- **Colours stay Proustite**, not Material's own purple scheme. `proustite::scheme()`
  (`Proustite/src/lib.rs`) maps the Proustite tokens onto Material's colour roles, and every app
  installs it (`proustite::install()`), md3e-trial included. Near-black text on red is fine with her "for
  some parts of ui" (17/11/2026). **Errors are amber** (`warnAmber`) in every app (her pick, 7/12/2026:
  "use yellow (amber?) as the error colour"): the mapping's error roles, MinkaConf's error bars, and
  the error lines of the ledger, MinkaSyu and MinkaShell. Negative money, gauges and the health dot
  are not errors and stay as they are.
- **Red marks what is chosen, never purple** (her pick for every app, 28/11/2026): on or active is
  RED (switch track with a GROUND knob, slider fill and handle, focused field outline), chosen fills
  are RED with GROUND text (chips, a menu's chosen row, the drawer's pill, checked tonal toggles),
  and tracks and unchosen things are LINE (an unchosen tonal toggle's label stays TEXT: muted, it
  read worse to her). Purple that only informs stays
  (MinkaSyu's notes and links, the charging battery). Not hers: the focus ring is TEXT, so it shows
  on a RED item. In md3e, chips, list items and the bar, rail and drawer indicators take the fork's
  `selected_container` and `on_selected_container`, the ring `focus_indicator` (Material's values
  unless set); a menu's chosen row is `tertiary_container`. A checked outlined toggle is TEXT, so a
  choice is a tonal toggle.
- **Widgets she named:** animated buttons, switches and checkboxes, sliders, chips, the animated
  progress bars (she singled these out), shapes, drag and drop, the sortable list and row, the
  navigation animations, and the date and time pickers (wanted for MinkaLedger once it moves).
- **The rest of the crate is welcome too** (cards, dialogs and sheets, menus, text fields, app
  bars, snackbars): "it's fine to use that, in fact it would make sense, making good use of the
  toolkit".
- **Restyle and retire Quickshell (17/11/2026):** "i would like restyling and for quickshell to
  become obsolete please, i think antiwebui has proven itself enough". MinkaShell, MinkaMon and
  MinkaSyu get restyled this way; MinkaLedger, MinkaShot and MinkaConf move to AntiWebUI. Write
  no new QML.
- **No more Quickshell (24/11/2026, her call):** "port the unported apps to antiwebui, no more
  quickshell". MinkaShot is ported and its QML tree deleted (26/11/2026), and so is MinkaConf
  (5/12/2026). MinkaLedger's window is what is left to port, and then every QML tree, fallback
  path and Quickshell dependency goes, MinkaShell's included ("minkashell should not fallback to
  quickshell").
- **Font: Roboto Flex everywhere** (17/11/2026: "let's go with roboto flex everywhere"), for
  all proportional text in MinkaDE's own UI. Monospace text stays monospace. Noto Sans remains
  the fallback, and Noto's CJK and emoji fonts still cover what Roboto Flex lacks.
- **Keep the density.** Material's defaults are roomy and her UIs are information-rich: use the
  small component sizes and keep existing layouts tight.
- **A widget the toolkit lacks:** tell Sophie instead of hand-rolling around it. She may arrange
  a custom AntiWebUI fork (17/11/2026).

**AntiWebUI is the `AntiWebUI/` submodule** (Sophie's fork; `upstream` is bea4dev) since
18/11/2026. Apps depend on it by path (`../AntiWebUI/src/anti-webui`, `.../anti-webui-md3e`), so
they all build one revision, and a missing or awkward widget is fixed there. MinkaShell, MinkaMon,
MinkaSyu, MinkaShot, MinkaConf, MinkaLedger's new window and `tools/md3e-trial` are on it.

**MinkaDE's own Rust crates are one Cargo workspace** (`Cargo.toml` at the top, 23/11/2026), so
they share one `Cargo.lock` and one `target/`, and a dependency is built once for every app that
uses it. Her rule: "if something can be deduplicated, i probably want it".
- **MinkaDE is one binary, `minka`** (`minka/`, 23/11/2026, her call). The apps are libraries,
  and `minka/src/main.rs` links them with the compositor (`shojiwm_minka`, a library crate in
  ShojiWM that builds the config example's files), the portal backend and xwayland-satellite.
  ShojiWM's built-in satellite is patched to the submodule too, so there is one satellite.
  Each process is one app, picked by the name it was started as: `/usr/bin/shoji_wm`,
  `/usr/bin/minkashell` and the rest are links to `/usr/bin/minka`. `minka <name> [args]` runs
  an app for a caller that cannot set argv[0] (a terminal, `/proc/self/exe`), and anything else
  only lists the names. It is still one process per app, so a stalled app cannot stall the
  compositor; what is shared is the code, on disk and in memory.
- **NEVER run a `minka` binary as `shoji_wm`** (a link of that name, or `minka shoji_wm`): it
  starts a compositor, as running a ShojiWM build did on 8/10/2026. Run the app you mean
  (`target/release-fast/minka minkamon`); `minka --names` lists the names and starts nothing.
- **NEVER run `gpuwatchdog` without `--once`** (a link of that name, `minka gpuwatchdog`, or a
  build's): it arms as whoever starts it. Without `--once` it locks memory, starts its loop and
  can SIGTERM and SIGKILL the starting user's process named `hellfire` (as root, anyone's).
  `--dry-run` signals nothing but still raises notifications on her desktop.
  `gpuwatchdog --once` prints one reading and exits.
- **An app that starts another runs the same binary**: MinkaMon's sampler, MinkaSyu's window
  and core, and MinkaThermal's load test start `/proc/self/exe` under the other name. That is
  the build already running, even after an upgrade replaced the file.
- **Installed by the minkade package** (`MinkaPKG/minkade`, `minkarepo publish minkade`, then
  MinkaSyu or `pacman -Syu`), which replaces minka-syu. `packaging/stage-usr.sh` is the one
  description of what lands under `/usr`. The session runs only the package, so a change reaches
  it at the next install and restart; the previous package in pacman's cache is the way back.
  While working, `cargo build --profile release-fast -p minka` (no LTO, incremental) builds
  `target/release-fast/minka`; `minka-keep`, and so the shell's and MinkaMon's launchers, run
  it instead of `/usr/bin/minka` when `MINKA_BIN` names it. The package builds the release
  profile (thin LTO).
- **`gpuwatchdog` is a root service, not a session app** (`tools/gpuwatchdog/`, ported from
  `tools/gpuwatchdog.py` on 4/12/2026; the script and its unit stay in `tools/` until the
  service has been switched over). It watches `GPUActive` and stages a warning, SIGTERM and
  SIGKILL on a process named `floorp` or `hellfire`. `/usr/bin/gpuwatchdog` is a link to minka
  like the rest. The package also installs its unit (`tools/gpuwatchdog/dist/gpuwatchdog.service`,
  as `/usr/lib/systemd/system/gpuwatchdog.service`, enabled by nothing) and a pacman hook that
  restarts a running one after a minkade upgrade (`MinkaPKG/minkade/gpuwatchdog-restart.hook`).
  Both come from the PKGBUILD, the one exception to stage-usr.sh describing `/usr`, so the
  tester tarball carries neither. systemd keeps it running, not minka-keep; it claims no
  instance lock; it logs on stdout in the script's own format, Python renderings such as
  `dry-run: False` included (her grep recipes over `/var/log/gpuwatchdog` use them), not through
  `minka_note`. Its code reaches the machine only through `world::World`, so its tests run
  against a machine that exists in memory, and the package's `check()` runs them.
- **Proustite is a Rust crate too** (`Proustite/`): its `build.rs` reads `Proustite.qml`, so
  the palette is written once for the QML and the AntiWebUI apps. Each app's `theme.rs` keeps
  only its own tokens. `proustite::scheme()` and `proustite::widget_theme()` are the Material
  and toolkit themes every app installs.
- **Profiles and `[patch]` tables live only in the root `Cargo.toml`.** Cargo ignores them in a
  member, and in ShojiWM's workspace when minka builds its crates. The wgpu patch is pinned to
  the revision in `AntiWebUI/Cargo.lock`; the smithay patch mirrors ShojiWM's own. The dev
  profile, which tests build with, keeps line tables only (11/12/2026): panics and backtraces
  have their file and line, a debugger has no variables, and the ledger window's test binary is
  211 MB where full debug info made it 500 MB.
- **A new crate of hers joins `members`**, and a new app joins the table in `minka/src/main.rs`
  as a library with a `pub fn main`. A directory with a crate that is not hers (an upstream
  project, or makepkg sources under MinkaPKG) goes in `exclude`. Otherwise cargo refuses to build
  it ("believes it's in a workspace when it's not").
- **Log with `minka_note::note!`** (`minka-note/`, 24/11/2026). It takes what `eprintln!` takes
  and writes the line with one write(2); `eprintln!` makes one per piece, costs about four times
  as much, and lets another writer to the file split its line. `log::` and `tracing::` macros
  print nothing in the AntiWebUI apps, which install no logger. The compositor and its Rust
  config log with `tracing`.
- **One instance per app with `minka_instance::claim(name)`** (`minka-instance/`, 25/11/2026).
  The holder of `$XDG_RUNTIME_DIR/<name>.lock` writes its PID on every connection, and a second
  launch exits. The holder hears that launch as `Event::TurnedAway`, and
  `minka_instance::request` sends it one line and reads one back. MinkaConf, MinkaSyu and
  MinkaMon answer a launch by raising their window through `minka_ipc::raise`
  (`MinkaIPC/src/raise.rs`), which has the one rule for "in front": a window that is in front is
  not activated, since that would minimise it. `Instance::on_turned_away` runs the raise on a
  thread for MinkaConf and MinkaSyu; MinkaMon keeps its own loop, because on the ScreenPad it
  lifts its layer instead. MinkaConf's window claims `minkaconf` and gives the claim up when the
  window has closed (`Lock::give_up`). After that the process only waits for the default apps
  job that still runs (a pick's `xdg-mime default`, then the `xdg-mime query` runs that read
  what is set); picks that had not started are dropped, each a line in its log, and no
  `xdg-mime default` is started (`pages::defaults::finish`, her decision, 4/12/2026).
  Its desktop entry starts it as `/usr/lib/minka/minka-keep --once minkaconf`, so its notes land
  in `~/.local/state/minka/minkaconf.log`.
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
- **A file is saved whole or not at all with `minka-save`** (`minka-save/`, 4/12/2026; std only).
  `Save::to(path).keeping(old_permissions).replace(|file| ...)` fills a hidden temporary file
  beside the target (`.<name>.<pid>-<n>.part`, made no wider than the file it replaces), gives it
  the old file's permissions, syncs it, renames it and syncs the directory, and removes it when a
  step fails. `place(fill, put)` leaves the rename to the caller, and `watched` tells a caller's
  test each step that went through. MinkaConf's settings store (`store.rs`, `replace`) and
  MinkaShot's shots (`save.rs`, whose default names never replace a shot) save with it. Which
  file, what a link at the path means and the names stay in each app.
- **An app's own core is a child process spoken to with `minka_ipc::child::Client`**
  (`MinkaIPC/src/child.rs`, 5/12/2026; no toolkit). The app builds the `Command` (`/proc/self/exe`
  under the core's name). A thread reads the child's stdout and hands each reply, each broadcast
  and at the end the exit to a sink the app gives, so nothing polls. A request gets an id and a
  callback, an exit answers every request that waits (`Answer::Exited`), and after it a request
  is answered at once (`Answer::NotSent`): nothing is sent twice. The child is never signalled:
  closing its stdin lets it finish the request in hand and end. MinkaSyu's window
  (`MinkaSyu/gui/src/core.rs`) and MinkaLedger's new one (`MinkaLedger/gui/src/core.rs`) use it.
  The words for each failure, and whether the core is started again, stay in the app.
- **MinkaLedger's core answers in the same process through `minka_ledger::Book`**
  (`Book::open(path)`, `Book::call(method, params)`, 5/12/2026): the pipe's methods, through the
  pipe's own function. It is for the window's tests and its headless pictures, which have no
  event loop to wait on a pipe with. Opening a book brings it up to that build's format, so it is
  for throwaway books; a running window talks to the core over its stdio.
- **NEVER start the ledger's core by hand without `--db`** (`minka-ledger`, `minka minka-ledger`):
  with no `--db` and no `$MINKA_LEDGER_DB` it opens Sophie's real book. The window is
  `minkaledger`, one hyphen away, and refuses when no book is named. To look at the window, draw
  it: `minkaledger --shot VIEW FILE.png` takes its data from a `Book` under
  `$XDG_CACHE_HOME/minka-ledger/`, starts no core and claims no lock. Point `XDG_CACHE_HOME`,
  `XDG_DATA_HOME` and `XDG_RUNTIME_DIR` at scratch directories for it.
- **Session apps are kept running by `packaging/minka-keep`** (25/11/2026), installed as
  `/usr/lib/minka/minka-keep`. `minka-keep NAME [ARG...]` runs `minka NAME ARG...` (`$MINKA_BIN`,
  else `/usr/bin/minka`, else a build in the checkout it sits in), logs to
  `~/.local/state/minka/NAME.log` (rolled at 2 MB) and restarts it after 1, 2, 4, 8, 16, then
  every 30 s, until a clean exit or the compositor is gone. `--once` execs the app instead, with
  no restarting. The session config execs it for MinkaShot's daemon, and the shell's and
  MinkaMon's launchers (`dist/minkashell`, `dist/minkamon`, which is also `/usr/bin/minkamon`)
  are wrappers that exec it, `--once` for MinkaMon. They must exec: the keeper takes its parent
  for the compositor. Each wrapper looks for the keeper beside itself first
  (`../../packaging/minka-keep`, the checkout's), then `/usr/lib/minka/minka-keep`: the session
  runs the checkout's launchers with whatever package is installed, and 0.93.0 and older have no
  `/usr/lib/minka/minka-keep`, while an installed launcher comes from the same package as the
  installed keeper. `$MINKA_KEEP` names another keeper, for the packaging tests. With no keeper
  a wrapper notes it in its app's log and exits 127.
- **Upstream workspaces stay separate:** ShojiWM, xwayland-satellite, smithay, AntiWebUI and
  GitComet; minka reaches the crates it needs by path. `.vscode/settings.json` lists them in
  `rust-analyzer.linkedProjects`, because rust-analyzer's discovery stops at the root
  `Cargo.toml`. Claude Code sends the same list, and VS Code's clippy and cache-priming settings,
  through the `rust-analyzer-minka` plugin (`~/.claude/plugins/marketplaces/minka-local`,
  installed at local scope here). The official `rust-analyzer-lsp` and `bartizan` are disabled
  in this checkout: Claude Code gives `.rs` to the first plugin that claims it. The plugin's
  `workspaceFolder` is the MinkaDE root, so every session joins VS Code's lspmux instance and it
  is the same whichever client starts it. The list lives in both places: change them together.
- **Rust dependencies are linked statically**, as in every Rust package on Arch: Rust has no
  stable ABI, and AntiWebUI's own `anti-webui-dylib` says not to ship it. One binary is how
  they are shared instead.

- **Compact sizes exist:** call `anti_webui_md3e::set_density(Density::Compact)` before the first
  view (28 px buttons and icon buttons, 36 px text fields and drawer items, 32 px menu rows, a
  40x24 switch, thin sliders, a 44 px floating toolbar, a 240 px date picker with 32 px cells,
  28 px checkboxes and radio buttons). An app at Standard density can make one checkbox or radio
  button compact with `CheckboxStyle::compact()` or `RadioStyle::compact()`, as MinkaSyu's lists
  do (the fork, 10/12/2026). Chips (32 px), list rows and the search bar have no compact size yet.
- **A headless picture shows the window at rest** (the fork, 6/12/2026): `headless::render_rgba`,
  `render_settled_rgba` and `render_with_popups_rgba` run frames until nothing moves (10 s at
  most, `SETTLING_AT_MOST`), so an indicator or a popup is drawn where it ends up, not where it
  starts. `render_driven_rgba` is for a chosen moment of an animation, which its `drive` reaches
  (MinkaShot's countdown, MinkaConf's `displays-countdown`). What never stops is drawn at the
  bound, so those pictures differ slightly from run to run.
- **An md3e menu can hang from a point** (a context menu): `MenuStyle::at(signal)` with the
  rectangle in window physical pixels, as the ledger's copy menu does (the fork, 6/12/2026).
- **md3e has an autocomplete field and a date field** (the fork, 7/12/2026). `autocomplete_field`
  shows suggestions the caller ranks in a list under the field (`EnterTakes`, `open_on_focus`,
  `open_on_selected`, `max_rows`, `on_take`, `on_close`). `date_field` takes a date typed d/M/yyyy
  or ISO, writes it as its `DateFormat` says, and opens a calendar docked under it
  (`DatePickerStyle::today` and `first_weekday`). A text field can say what is wrong with what is
  typed (`TextFieldStyle::complaint`, or `complaint_once_entered`, which waits for Enter or for the
  field to be left). The ledger's inputs kit is built on them. In a field of one row, an Enter
  held with Ctrl, Alt or the logo key enters nothing and is left to the form around it (the
  ledger's Ctrl+Enter).
- **A popup that grabs nothing can close on a press outside, as a menu does**
  (`Popup::closes_on_press_outside()`, the fork's core, 7/12/2026): the press then does nothing
  else, and the keyboard stays where it was. The autocomplete's list uses it.
- **An md3e button can take the error colours:** `ButtonStyle::error()` (the fork, 8/12/2026)
  puts the scheme's error roles where the button has its primary ones (filled: `error` with
  `on_error`, amber with GROUND in Proustite; tonal: `error_container`; the others: an `error`
  label). It is for an action that cannot be taken back, or the way to one: the ledger's "Empty
  the book" and "empty this book…". A toggle button keeps its own colours.
- **The desktop's file chooser is in the fork** (`anti_webui::shell::file_chooser`, feature
  `shell-file-chooser`, 11/12/2026): `open` and `save` ask xdg-desktop-portal's FileChooser and
  answer a path or `Cancelled`. Its tests run a private dbus-daemon with no service directories.
  A test or a picture must never reach the session's bus, where a portal call opens a chooser on
  her desktop: the ledger attaches the portal only in a real window.
- **The ledger's core refuses to write over the book it has open** (11/12/2026): `export.*`,
  `analysis.brief` given a path and `book.reset`'s backup answer `refused` for the book or its
  `-wal`, `-shm` or `-journal` file (`minka_ledger::books_own_file`, which the window asks too).
- **Links run forward in time** (her pick, 11/12/2026): the ledger's core answers `backwards_link`
  to a `link.create` from a payment dated after the one it leads to, and to a new date in
  `txn.update` or `account.set_opening` that would turn one of the payment's links round. The
  same day is forward, and links already backwards in a book are left alone. The window's graph
  links only forward pairs, and the payments editor and the account manager say a refused date
  in their own words (`gui/src/kit/redate.rs`).
- **An md3e text field can be focused from code:** give it `TextFieldStyle::input_ref(r)` and
  call `r.focus()` (AntiWebUI 2ed16ad, 18/11/2026).
- **The X11 backend no longer comes in uninvited:** in the fork, the workspace's `anti-webui`
  dependency has `default-features = false`, and anti-webui-md3e asks for the defaults only for
  its own examples and tests. Worth offering upstream.
- **Component labels are Roboto Flex** (`typography::FONT_FAMILY`, set on the text node) unless
  the style names another family (the fork, 28/11/2026). `font_family` on `ButtonStyle` and
  `ChipStyle` sets the family of the label, and on `MenuStyle` that of the items. On
  `TextFieldStyle` it sets the family of what is typed or chosen, of the placeholder, prefix and
  suffix, and of a dropdown's menu items; the field's own label and its supporting text stay
  Roboto Flex. Each keeps md3e's size, weight and letter spacing.

## Build / lint / run

```sh
# Lint QML (MinkaLedger's ui/, the one QML app left, until its port lands; from
# that dir). ABSOLUTE path: qt5-declarative owned /usr/bin/qmllint and was removed
# 29/8/2026, so there is no qmllint on PATH at all now. Never pipe this: like cargo below, `| head` makes $? report head, and the
# Qt5 binary that used to be first on PATH failed with a BARE 255 and no message.
# `find`, not globs: an app that keeps its modules in modules/<sub>/ has no `modules/*.qml`
# (fish refuses to run the glob; bash lints a fraction of the files and exits 255).
# `--absolute-path` is hidden from --help but real: without it Qt 6.12 prints a FALSE
# "not declared as singleton in qmldir" for most `pragma Singleton` files (10/10/2026).
# Qt 6.12's TEXT output also drops every warning a file logged before a function or
# binding with a loop in it (the old QML shell printed 17 of its 28): add `--json -` after
# `-I .` for the complete list. Warnings alone exit 0; a syntax error exits 1.
find shell.qml services modules -name '*.qml' \
    -exec /usr/lib/qt6/bin/qmllint --absolute-path -I . {} +

# Check the live Rust config, its tests included, without building (from ShojiWM/)
cargo check -p shojiwm_rs --example default_config --profile test

# Test the Rust config and the compositor core (from ShojiWM/). Hide the live session
# first (mkdir the dir once): a config runtime under test binds the IPC socket named
# after $WAYLAND_DISPLAY and can replace the session's own (15/9/2026). A piped
# `| tail` masks cargo's exit code.
env -u WAYLAND_DISPLAY XDG_RUNTIME_DIR=$HOME/.cache/claude-builds/xdg-test \
    cargo test -p shojiwm_rs --lib --tests --example default_config
env -u WAYLAND_DISPLAY XDG_RUNTIME_DIR=$HOME/.cache/claude-builds/xdg-test \
    cargo test -p shojiwm_lib --lib

# The TypeScript config is the rollback (see "Config paths" below). Type-check it, and
# test its runtime crate, with:
./node_modules/.bin/tsc --noEmit -p packages/config
env -u WAYLAND_DISPLAY XDG_RUNTIME_DIR=$HOME/.cache/claude-builds/xdg-test \
    cargo test -p shoji_wm --lib evaluator

# Build MinkaDE's one binary for trying a change: the compositor, the shell and every app.
# The session runs the installed package, so this changes nothing running; try an app with
# `target/release-fast/minka <name>` (never `shoji_wm`), or set MINKA_BIN to it for the shell's
# and MinkaMon's launchers. `cargo test -p <crate>` tests one app's library.
cargo build --profile release-fast -p minka

# Test the GPU watchdog (tools/gpuwatchdog): a machine in memory, so no signal, no
# notification, no root. The app itself is NEVER run without --once (see above).
cargo test -p gpuwatchdog

# Run the one Quickshell app still to be ported, MinkaLedger's window — ALWAYS with an
# ABSOLUTE path (relative `.` breaks from other cwds), and against a THROWAWAY book,
# never the default one. The default (~/.local/share/minka-ledger/book.db) is Sophie's
# real finances; a probe that writes there leaves accounts and imported statements mixed
# into her data.
env MINKA_LEDGER_BIN=$PWD/target/debug/minka-ledger \
    MINKA_LEDGER_DB=$HOME/.cache/minka-ledger/test.db \
    qs -p /home/seirra/Documents/src/MinkaDE/MinkaLedger/ui
# and for the core alone (target/debug/minka-ledger is the crate's own small binary,
# which exists for its tests and for this; `cargo build -p minka-ledger` makes it):
./target/debug/minka-ledger --db ~/.cache/minka-ledger/test.db    # from MinkaDE/
# The Rust window that is replacing it (MinkaLedger/gui, a skeleton since 5/12/2026) opens a
# book only when one is named. A throwaway book for it as well:
MINKA_LEDGER_DB=$HOME/.cache/minka-ledger/try.db target/release-fast/minka minkaledger

# MinkaLedger ships a NEW CORE METHOD? Her window runs the package's /usr/bin/minka-ledger,
# so a method added and tested against a checkout build answers "no such method: <name>"
# there until the minkade package is published and installed. She must then RESTART
# MinkaLedger: the running core holds the old inode (readlink /proc/<pid>/exe shows
# /usr/bin/minka with a trailing "(deleted)").
minkarepo publish minkade
```

- **The running compositor is not the worktree.** `/usr/bin/shoji_wm` is a link to
  `/usr/bin/minka`, the last minkade package installed, and the session holds that inode for
  its whole life — so HEAD can be days ahead of what is actually running. Check before
  drawing conclusions from source: `pacman -Qi minkade`, `ls -l /usr/bin/minka`,
  `ps -o lstart= -p $(pgrep -x shoji_wm)`, and `readlink /proc/<pid>/exe` (`/usr/bin/minka`
  for every MinkaDE process) — a trailing `(deleted)` means an upgrade has replaced the
  file and the process is still running the old one. Same for `bartizan-lsp`, which the
  editor launches as `/usr/bin/bartizan-lsp`: every change needs the package **and** an LSP
  restart. `gpuwatchdog.service` is restarted by the package's pacman hook after an upgrade;
  `sudo readlink /proc/$(systemctl show -P MainPID gpuwatchdog)/exe` shows which file it runs.
  A `cargo build` or `cargo test` changes nothing that is running.
- **The Rust config cannot reload in place: there is no Super+Shift+R.** An edit to the Rust
  under `ShojiWM/src/shojiwm_rs/examples/default_config/` (not its `assets/`, which are read
  from disk, see below) takes effect only after the minkade package is published and
  installed (VS Code task "minkade: publish package") and a new session. The way back is the
  previous package in pacman's cache. ShojiWM's own `dist/install.sh` is no longer how the
  session is installed: it writes over the package's `/usr/bin/shoji_wm`. The portal comes
  from the package too. Its shaders and icons are read at runtime from
  `ShojiWM/src/shojiwm_rs/examples/default_config/assets` (an asset root compiled in from the
  build path; a build from before the move to it reads `ShojiWM/packages/config`), so keep the
  checkout where it is. `dist/install.sh --dev` without `--rust-config` puts the
  TypeScript build back. That build hot-reloads on
  Super+Shift+R from `packages/config/**`, while `packages/shoji_wm/**` and
  `tools/decoration-runtime.ts` come from the *installed* `/usr/lib/shojiwm`.
- Quickshell **live-reloads on every file save.** A broken intermediate QML save wedges
  the running instance (dead clicks) until restart — keep every save-point valid.
- Component-*file* edits (new/renamed QML components) may need a full restart, not just
  a live-reload. Don't promise live-reload immediacy.

## Config paths & environment

- **Live ShojiWM config = the Rust port in `ShojiWM/src/shojiwm_rs/examples/default_config/`**
  (`main.rs` plus `minka/*.rs`), compiled into the compositor since 6/10/2026 and into
  `minka` (as the `shojiwm_minka` library) since 23/11/2026.
  `ShojiWM/packages/config/src` (TypeScript) is the rollback config: only the TypeScript
  build reads it, through `$SHOJI_CONFIG`, and the Rust build ignores that variable.
- `shojiwm-env.fish` (symlinked to fish conf.d as `shojiwm.fish`) exports the
  repo-checkout overrides for the shell's and MinkaMon's directories and launchers
  (`MINKA_SHELL_DIR`, `MINKA_MON_BIN`, `MINKA_MON_DIR`) and points
  `SHOJI_XWAYLAND_SATELLITE_PATH` at the package's `/usr/lib/minka/xwayland-satellite`.
  The binaries themselves are the package's. It still exports `MINKA_SHOT_DIR`, which nothing
  reads since minkade 0.96.0: the session starts MinkaShot's daemon from minka, and the QML
  tree the variable named was deleted on 26/11/2026.
  Its `SHOJI_CONFIG` line is commented out, for a TypeScript rollback.
- The ShojiWM IPC is an NDJSON Unix socket at
  `$XDG_RUNTIME_DIR/shojiwm-$WAYLAND_DISPLAY.sock`. Query it live with `wayland-info`
  for protocol support (ask the running compositor, don't grep source).
  `{"id":1,"method":"workspaces.get"}` returns every window with its `focused`,
  `maximized` and `minimized` flags — the only way to observe focus from outside, since
  the compositor logs focus changes at `debug!` only. Read in a loop: the server drops a
  half-closed connection, so a bare `socat` often returns nothing. Methods are registered
  in the Rust config's `minka/workspace_ipc.rs` (`server.handle_with_client` and
  `ipc.command`; `settings.*` in `minka/settings.rs`); there is no `windows.list`.
  `outputs.get` (`minka/displays.rs`) gives the outputs as MinkaConf's displays page reads
  them, and `displays.try` / `displays.keep` / `displays.undo` (`minka/tentative.rs`) hold a
  display change on trial, which is undone at its deadline unless it is kept, or when the
  client that asked goes away. A session has these four from config revision 6
  (`MINKA_CONFIG_REVISION` in `minka/shared.rs`, which `minka.revision` answers).
  The apps reach it through MinkaIPC, whose I/O thread hands each event (connected,
  disconnected, a reply, a broadcast) to a sink the app gives it (`IpcClient::spawn_to(path,
  sink)`, 4/12/2026; `IpcEvent::is_for` names the broadcasts an app handles). MinkaShell's,
  MinkaMon's and MinkaConf's sinks, and that of MinkaShot's daemon (`daemon.rs`, `listen`,
  5/12/2026), send them to the UI thread through the toolkit's
  `ui_channel`, so each is handled as it arrives, before the next frame, and none of them polls
  (her "please do not use the 250ms model", 4/12/2026). The shell and MinkaMon make that channel
  in their root (`start_services`), so it outlives every layer and window; their service timers
  (250 ms, 200 ms) keep what is periodic, MinkaMon's `workspaces.get` that renews its
  `windows.rects` lease included. `spawn` is the same thread with a sink into a calloop channel,
  for MinkaFX, whose own loop is a calloop one and takes the channel as an event source.
  `main.rs` only wires the `minka/` modules together, and the order of its `configure_*`
  calls is significant.
- **Session logs in `~/.local/state/shoji_wm/logs` (`latest.log`) are UTC**, while
  `journalctl` and `ls` show local time. Comparing them without converting has produced hours
  of phantom timeline. `$SHOJI_LOG_DIR` overrides the directory. Builds without commit
  `59ea204c`, such as the `shoji_wm.previous` kept by the 20/11/2026 install, still write to
  the old `~/shoji_wm/logs`.
- **Sleep is guarded by pieces installed by hand, kept in `tools/sleep/`** (9/12/2026, its README).
  The sleep hook `98-minka-r8152-detach` takes the USB ethernet dongle off the bus across a sleep
  and makes the sleep light (s2idle) while the dongle is attached: deep sleep with it attached twice
  never woke (22/11 and 8/12/2026). `99-minka-resume-probe` logs each sleep to
  `/var/log/minka-resume-probe.log`. The user unit `minka-lid-guard` runs from the checkout and keeps
  a closed lid from sleeping while the dongle is attached, with a loud beep. The hooks run from
  `/usr/lib/systemd/system-sleep/`, so a change to them takes a `sudo install` again.
- **The USB ethernet dongle's link is watched by `tools/net-watch/`** (10/12/2026): the user unit
  `net-watch` (a copy of the one there) runs it from the checkout. When the router stops answering
  over the dongle while Wi-Fi still reaches it, it records a capture and then turns ethernet off and
  on in connman, which has ended every outage so far. It writes to `~/.local/state/minka/net-watch/`.
- **The compositor keeps its memory in RAM** (27/11/2026; minkade 0.96.0-1 and older do not
  have it): the Rust config sets `ConfigBuilder::pin_memory` (`session::pin_memory()`, off
  when nested), and `shojiwm_rs::memory_pin` then calls
  `mlockall(MCL_CURRENT | MCL_FUTURE | MCL_ONFAULT)` at launch, so a page the compositor has
  used is not read from disk again. It needs `<user> hard memlock unlimited` in a file under
  `/etc/security/limits.d/` (hers goes in `/etc/security/limits.d/50-minka-memlock.conf`) and
  a new login: systemd gives every login 8 MiB, neither the package nor the tarball sets a
  limit, and with a finite limit the compositor locks nothing and says so in one line. Check
  with `prlimit --memlock --pid $(pgrep -x shoji_wm)` (`unlimited` twice),
  `grep Locked /proc/$(pgrep -x shoji_wm)/smaps_rollup` (the RAM held, shared pages counted by
  their share, so it reads below the resident set; `VmLck` in `/proc/<pid>/status` is address
  space, about 2.4 GB, not RAM) and the `shojiwm_rs::memory_pin` line in `latest.log`
  (`memory pinned` or `memory not pinned`). `SHOJI_PIN_MEMORY=off` turns it off, and the
  variable cannot turn it on. Not covered: the first touch of a page, files read or written
  with ordinary system calls (shaders, decoration images, cursor shapes at first use) and GPU
  buffers, which the xe driver may swap out by itself. Left as they are: every process the
  compositor starts inherits the raised soft limit (not the lock), client `wl_shm` pool pages
  the compositor has read stay in RAM while the pool is mapped, and heap an allocator frees
  with `madvise` (mimalloc, glibc's thread arenas) is not handed back to the kernel. A
  `heap-debug` build (`ShojiWM/dist/install.sh --rust-config --debug`) does not pin: with its
  assertions on, mimalloc aborts when it purges freed memory that is locked.

### Before syncing ShojiWM with upstream

- **Upstream commit `83e1127e` (part of PR #221) looks like it can freeze the whole compositor.**
  It makes the keyboard-focus hook read the pointer while smithay still holds the pointer's lock.
  Likely trigger: open a menu in Floorp or a Qt or GTK app, press any key while it is open, then
  close it with the mouse. Found by reading the code on 17/11/2026 and checked in three passes;
  nobody has reproduced it. `main` does not have this code, and a rebase or merge brings it in
  without a conflict. Patch or drop that commit before syncing. bea4dev has not been told.
- **A plain rebase drops merge commits.** `acce509d` (the shoji-island merge of 5/11/2026) holds
  hand-made conflict resolutions in `handlers/compositor.rs` and `input.rs`.
- **The running compositor reads shaders and icons from this checkout**, and upstream moved some
  of them, so do a sync in a separate worktree, not in the live one.

## Conventions

- **Dates: `d/M/yyyy`, leading zeros stripped** (e.g. `7/7/2026`).
- Keep the **bar's IPC health dot** — deliberate design detail. It is one disc for both apps that
  show it, `proustite::session_dot` (`Proustite/src/lib.rs`): MinkaShell's bar and Duo side
  column (`bar::health_dot`) and MinkaConf's column, which adds its caption (`frame.rs`,
  `health`).
- **Sophie commits edits in real time via GitKraken.** HEAD moves under you;
  every save-point may become a commit. she may format proposed edits
  ("user modified your proposed changes" = intentional; re-read before editing the region again).
- When restarting session apps from the tool shell, **scrub the env first**
  (`SHELL=/bin/fish`, drop `CLAUDE*`/`CODEX*`/`AI_AGENT*`, cwd `$HOME`) — a leaked bash SHELL
  makes her terminals open bash instead of fish. Kill test instances by **exact PID**,
  never `pkill -f "qs -p ."` (the `.` is a regex wildcard that matched her live shell).