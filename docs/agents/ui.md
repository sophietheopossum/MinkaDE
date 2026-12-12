# What every MinkaDE window looks like

Notes for any work that changes what an AntiWebUI app draws: MinkaShell, MinkaMon, MinkaSyu,
MinkaShot, MinkaConf, MinkaLedger's window (`MinkaLedger/gui`) and `tools/md3e-trial`. The toolkit's
own notes, widget by widget, are in `docs/agents/antiwebui.md`.

## Theming (Proustite)

**Shared palette.** Named after "ruby silver" mineral (scarlet that light tarnishes black) —
spiritual successor to Eternal Darkness theme. The `proustite` crate gives the AntiWebUI apps
the same tokens, read from `Proustite.qml` at build time.

- **No literal colors in widgets** — every color goes through `Theme` token. Each
  AntiWebUI app's `theme.rs` adds its own tokens to the `proustite` crate's (MinkaShot's scrim);
  MinkaLedger's old QML window, the last QML in the tree, has a `services/Theme.qml` facade
  doing the same (its `seriesPalette`).
- `red` is `#FF0000`; the old MinkaMon `glow` token merged into `red`.
- **Proustite is a Rust crate too** (`Proustite/`): its `build.rs` reads `Proustite.qml`, so
  the palette is written once for the QML and the AntiWebUI apps. Each app's `theme.rs` keeps
  only its own tokens. `proustite::scheme()` and `proustite::widget_theme()` are the Material
  and toolkit themes every app installs.

## Visual direction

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
  (5/12/2026). MinkaLedger's window is ported too, and what the package starts since 12/12/2026,
  when the package stopped installing any QML and depending on Quickshell. Its QML tree, with
  `Proustite.qml` and MinkaLink, is deleted once the Rust window has replaced it on her desktop
  (`MinkaLedger/AGENTS.md`). ("minkashell should not fallback to quickshell".)
- **Font: Roboto Flex everywhere** (17/11/2026: "let's go with roboto flex everywhere"), for
  all proportional text in MinkaDE's own UI. Monospace text stays monospace. Noto Sans remains
  the fallback, and Noto's CJK and emoji fonts still cover what Roboto Flex lacks.
- **Keep the density.** Material's defaults are roomy and her UIs are information-rich: use the
  small component sizes and keep existing layouts tight.
- **A widget the toolkit lacks:** tell Sophie instead of hand-rolling around it. She may arrange
  a custom AntiWebUI fork (17/11/2026).

## Details kept on purpose

- Keep the **bar's IPC health dot** — deliberate design detail. It is one disc for both apps that
  show it, `proustite::session_dot` (`Proustite/src/lib.rs`): MinkaShell's bar and Duo side
  column (`bar::health_dot`) and MinkaConf's column, which adds its caption (`frame.rs`,
  `health`).
