# Packaging, launchers and what the session runs

Scoped notes for `packaging/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

- **Installed by the minkade package** (`MinkaPKG/minkade`, `minkarepo publish minkade`, then
  MinkaSyu or `pacman -Syu`), which replaces minka-syu. `packaging/stage-usr.sh` is the one
  description of what lands under `/usr`. The session runs only the package, so a change reaches
  it at the next install and restart; the previous package in pacman's cache is the way back.
  While working, `cargo build --profile release-fast -p minka` (no LTO, incremental) builds
  `target/release-fast/minka`; `minka-keep`, and so the shell's and MinkaMon's launchers, run
  it instead of `/usr/bin/minka` when `MINKA_BIN` names it. The package builds the release
  profile (thin LTO).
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
- **What is running is the package, not the worktree.** How to tell which file a process runs
  (`pacman -Qi minkade`, `readlink /proc/<pid>/exe` and its trailing `(deleted)`), and why the Rust
  config needs a new session, are in `docs/agents/shojiwm.md`.
- **Agent notes stay out of `/usr`**: `stage-usr.sh` leaves each app tree's `AGENTS.md` and
  `CLAUDE.md` behind, and the packaging tests check it.
