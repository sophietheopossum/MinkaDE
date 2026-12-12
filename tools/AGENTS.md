# Tools: the GPU watchdog, the sleep guards, the network watch, the Codex jail

Scoped notes for `tools/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

`tools/keysend` is a submodule and `tools/md3e-trial` the widget gallery (see `docs/agents/ui.md`).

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

```sh
# Test the GPU watchdog (tools/gpuwatchdog): a machine in memory, so no signal, no
# notification, no root. The app itself is NEVER run without --once (see above).
cargo test -p gpuwatchdog
```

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
- **Codex runs in a jail made by `tools/codex-jail/`** (12/12/2026, its README): `codex-jail`
  puts Codex in a bubblewrap jail around the repository, with Codex's own sandbox on inside it and
  approvals off, and `codex-host` runs it on the machine itself, asking. The jail must keep the
  network (Codex reaches its model over it; the inner sandbox is what takes it from commands), and
  `test.sh` fails if it does not. What runs is a **copy** in `~/.local/bin`, never a link: the
  jail can write this checkout. After a change, `tools/codex-jail/test.sh`, then
  `install -m 755 tools/codex-jail/{codex-jail,codex-host,ra-jail} ~/.local/bin/`.
  `ra-jail` is rust-analyzer in the same jail with no network (`codex-jail --run --offline`),
  for lspmux to start in place of `/usr/sbin/rust-analyzer`: a language server runs build scripts
  and proc macros on every save, as whoever started it. The jail shares the machine's loopback,
  so with `--net` the model's commands reach local services (the README has the lspmux case).
  The jail is built for a model that does not heed warnings: nothing in it may depend on the
  model being told. Before it opens, what is not committed is copied to
  `~/.cache/codex-jail/snapshots/` (`codex-jail --restore PATH`); every `.git` (unless `--git`),
  the editors' and agents' settings (`.vscode`, `.claude` and the like) and Codex's own
  settings, hooks and plugins are read-only inside. It is a second layer, not a ban: a command
  its sandbox stops can ask Codex's reviewer to run outside it (still in the jail), and what
  the jail does not hold is opened by starting again with an option and `-- resume --last`.
  Test the interactive screen as well as `codex exec`: only the screen stops to ask about hooks.
