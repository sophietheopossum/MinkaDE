# ShojiWM, the compositor (`ShojiWM/`)

Notes for work in `ShojiWM/`, on the compositor or on its Rust config. ShojiWM is **bea4dev's
project, not Sophie's**, so it holds no notes file of its own: they are here.

Compositor. **bea4dev's project, not Sophie's** — she maintains patches (e.g. an unmerged HDR
pipeline), has good rapport with him, and he is actively developing it. Patching compositor core
is fine and is often the only place a fix can live; the caveat is about attribution, not scope.

## Check and test

```sh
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

## Config paths and environment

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
  (1 s) keep what is periodic. MinkaMon's `workspaces.get`, which renews its `windows.rects`
  lease and is the only way to hear of a dragged tab, has a timer of its own (200 ms) that runs
  only while a satellite is open (27/12/2026). `spawn` is the same thread with a sink into a calloop channel,
  for MinkaFX, whose own loop is a calloop one and takes the channel as an event source.
  `main.rs` only wires the `minka/` modules together, and the order of its `configure_*`
  calls is significant.
- **Session logs in `~/.local/state/shoji_wm/logs` (`latest.log`) are UTC**, while
  `journalctl` and `ls` show local time. Comparing them without converting has produced hours
  of phantom timeline. `$SHOJI_LOG_DIR` overrides the directory. Builds without commit
  `59ea204c`, such as the `shoji_wm.previous` kept by the 20/11/2026 install, still write to
  the old `~/shoji_wm/logs`.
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

