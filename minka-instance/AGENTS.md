# minka-instance

Scoped notes for `minka-instance/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **One instance per app with `minka_instance::claim(name)`** (`minka-instance/`, 25/11/2026).
  The holder of `$XDG_RUNTIME_DIR/<name>.lock` writes its PID on every connection, and a second
  launch exits. The holder hears that launch as `Event::TurnedAway`, and
  `minka_instance::request` sends it one line and reads one back. MinkaConf, MinkaSyu and
  MinkaMon answer a launch by raising their window through `minka_ipc::raise`
  (`MinkaIPC/src/raise.rs`), which has the one rule for "in front": a window that is in front is
  not activated, since that would minimise it. `Instance::on_turned_away` runs the raise on a
  thread for MinkaConf and MinkaSyu; MinkaMon keeps its own loop, because on the ScreenPad it
  lifts its layer instead. What MinkaConf does with its claim once its window has closed is in
  `MinkaConf/AGENTS.md`.
