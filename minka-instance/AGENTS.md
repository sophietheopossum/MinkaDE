# minka-instance

Scoped notes for `minka-instance/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **One instance per app with `minka_instance::claim(name)`** (`minka-instance/`, 25/11/2026).
  The holder of `$XDG_RUNTIME_DIR/<name>.lock` writes its PID on every connection, and a second
  launch exits. The holder hears that launch as `Event::TurnedAway`, and
  `minka_instance::request` sends it one line and reads one back. MinkaConf, MinkaSyu, the
  ledger and MinkaMon answer a launch by raising their window through `minka_ipc::raise`
  (`MinkaIPC/src/raise.rs`), which has the one rule for "in front": a window that is in front is
  not activated, since that would minimise it. An app with one window hands its claim to
  `Instance::raise_on_launch(socket, app, app_id)` (13/12/2026), which makes each raise on a
  thread of its own and notes one that did not work: MinkaConf, MinkaSyu's window and the
  ledger's each had a copy of it. MinkaMon has its own answer (`Instance::on_turned_away` into a
  `ui_channel`, `answer_launches` in its `state.rs`), because on the ScreenPad it lifts its layer
  instead. What MinkaConf does with its claim once its window has closed is in
  `MinkaConf/AGENTS.md`.
- **An app's tests of its second launch are written with `minka_instance::harness`** (the
  `harness` feature, asked for under `[dev-dependencies]`; 13/12/2026). A test cannot hold the
  lock and be turned away by it in one process, so the test binary is run again for one test of
  the app's (`again`, which that test answers with `role`). `Holder` is such a child that stays
  where the window would run, and `launched` runs one to its end. MinkaConf's and the ledger
  window's `instance.rs` use it. Each gives its children a runtime directory and a home of the
  test's, so nothing of the session reaches them.
