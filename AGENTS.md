# MinkaDE

Sophie's custom Wayland desktop environment. A ShojiWM (smithay) compositor with a session shell
and apps written in Rust on the AntiWebUI toolkit, sharing a palette and IPC through common
submodules. The last QML in the tree is MinkaLedger's old Quickshell window: no longer installed
(12/12/2026), and deleted once the Rust window has replaced it on her desktop. Runs on a
Zenbook Duo UX482EG (CachyOS, Intel xe + NVIDIA hybrid, dual-screen "Duo" mode).

## How these notes are organised

This file is the root of a set of scoped notes. It holds only what applies everywhere. What
applies to one part of the tree is in an `AGENTS.md` inside that part: the table under
"Where the notes are" lists them all.

- **Before you read, change, build or run anything under a directory, read the `AGENTS.md` in it
  and in each directory between it and this one.** Where two disagree, the one deeper in the tree
  wins. Some harnesses load these files by themselves as you work in a directory. If yours does
  not, open them yourself.
- **After your context is compacted or summarised, read them again.** Only this root file is sure
  to be loaded again.
- A directory with no `AGENTS.md` has no notes beyond its parents'. Three submodules are forks of
  other people's projects and hold no notes file: their notes are in `docs/agents/`, with the
  notes that span several apps.
- Each `AGENTS.md` has a one-line `CLAUDE.md` beside it (`@AGENTS.md`). That is how Claude Code
  loads it, the first time it opens a file there. Keep the pair together, and write notes only in
  `AGENTS.md`.
- When you learn something the next agent needs, write it in the `AGENTS.md` nearest the code it
  is about, not here. Keep this file short: every agent reads all of it in every session.
- Handover notes between agents are the untracked `HANDOFF*.md` files beside this one
  (`HANDOFF-CODEX.md` is addressed to Codex, `HANDOFF-CLAUDE.md` to Claude). They say what is in
  progress. These files say what is true of the code.

## Never

These hold whatever directory you are in.

- **NEVER run a `minka` binary as `shoji_wm`** (a link of that name, or `minka shoji_wm`): it
  starts a compositor, as running a ShojiWM build did on 8/10/2026. Run the app you mean
  (`target/release-fast/minka minkamon`); `minka --names` lists the names and starts nothing.
- **NEVER run `gpuwatchdog` without `--once`** (a link of that name, `minka gpuwatchdog`, or a
  build's): it arms as whoever starts it. Without `--once` it locks memory, starts its loop and
  can SIGTERM and SIGKILL the starting user's process named `hellfire` (as root, anyone's).
  `--dry-run` signals nothing but still raises notifications on her desktop.
  `gpuwatchdog --once` prints one reading and exits.
- **NEVER start the ledger's core or its window with `--default-book`, or without a throwaway
  book named** (`minka-ledger`, `minkaledger`, `minka <either>`). The default book is
  `~/.local/share/minka-ledger/book.db`, Sophie's real finances: never open, copy or query that
  file. Both refuse when no book is named (the core since 12/12/2026), and `--default-book` is
  how the start menu opens the real one. A core built before that day opens the real book when
  started bare, and `/usr/bin/minka-ledger` is such a build until the next package is installed.
  Throwaway books and how to look at the window are in `MinkaLedger/AGENTS.md`.
- **A test, a probe or a picture never reaches her session**: not its D-Bus (a portal call opens
  a chooser on her desktop), not the compositor's socket, not a window on her screen. Before any
  ShojiWM test, hide the live session as `docs/agents/shojiwm.md` shows: a config runtime under
  test binds the IPC socket named after `$WAYLAND_DISPLAY` and can replace the session's own.
- **The running session is the installed package, not this checkout.** `/usr/bin/minka` is the
  last minkade package installed, and the session holds that file for its whole life, so HEAD can
  be days ahead of what runs. A `cargo build` or `cargo test` changes nothing that is running.
  Check before drawing conclusions from source (`packaging/AGENTS.md`).
- **Never pipe `cargo` into `head` or `tail`**: the exit status becomes the pipe's.

## Components

Each is a git submodule unless marked.

| Directory | What it is |
|-----------|------------|
| `ShojiWM/` | The compositor (Rust, smithay) and its Rust config. **bea4dev's project, not Sophie's**: she maintains patches, and attribution matters. |
| `MinkaShell/` | Session shell: bar, dock, start menu, popovers, notifications. |
| `MinkaMon/` | System monitor, with its sampler. |
| `MinkaShot/` | Screenshot tool: the Print daemon and the `minkashot` commands. |
| `MinkaConf/` | Settings window. |
| `MinkaLedger/` | Personal ledger: a Rust core and its AntiWebUI window. The Quickshell window it replaced (`ui/`) is still in the tree, installed no more. |
| `MinkaSyu/` | Package updates: a window and its core. |
| `MinkaThermal/` | Cooling watch and its load test. |
| `MinkaFX/` | Guido-style overlay process (Rust, wgpu). Not started since 2/1/2027, when the ShojiWM config took over its snap preview; kept for future OSDs. |
| `Proustite/` | **Shared palette**: a QML singleton and the `proustite` crate, one source for both. |
| `MinkaLink/` | QML singleton: NDJSON IPC client for the one QML window left. QML sibling of MinkaIPC. |
| `MinkaIPC/` | Rust client crate for the ShojiWM IPC socket and for a child process's stdio. |
| `AntiWebUI/` | The UI toolkit and its Material 3 Expressive widgets. Sophie's fork; `upstream` is bea4dev. |
| `bartizan-lsp/` | Companion LSP supplying Rust code actions clippy and rust-analyzer leave unfilled (upstream froze IDE assists Dec 2025). A dev tool, not a desktop component. Uses `ra_ap_syntax`, so fixes port to upstream assists later. |
| `MinkaPKG/` | Arch packaging (PKGBUILDs) for the above. |
| `xwayland-satellite/` | Patched XWayland bridge. |
| `shoji-bar-2/` | Retired predecessor shell. |
| `minka/`, `minka-note/`, `minka-instance/`, `minka-settings/`, `minka-save/`, `minka-time/`, `minka-dirs/`, `minka-cli/` | Not submodules: the one binary and the small crates every app shares. |
| `packaging/`, `tools/` | Not submodules: what lands under `/usr`, and the services installed by hand. |

## Working in the tree

- **MinkaDE's own Rust crates are one Cargo workspace** with one `Cargo.lock` and one `target/`,
  and **MinkaDE is one binary, `minka`**: the apps are libraries, and each process is one app,
  picked by the name it was started as. Profiles and `[patch]` tables live only in the root
  `Cargo.toml`. Adding a crate or an app: `minka/AGENTS.md`.
- Build it with `cargo build --profile release-fast -p minka`, and try an app with
  `target/release-fast/minka <name>` (never `shoji_wm`). `cargo test -p <crate>` tests one app's
  library.
- Her rule: "if something can be deduplicated, i probably want it". Before writing one of these,
  use the crate that has it:
  - a log line: `minka_note::note!`, never `eprintln!`, `log::` or `tracing::` in an app
    (`minka-note/AGENTS.md`);
  - one instance per app, and raising the window that is open: `minka_instance::claim(name)`
    and `Instance::raise_on_launch` (`minka-instance/AGENTS.md`);
  - anything about `~/.config/minka-settings.json` that an app and the compositor's config must
    agree on: `minka-settings` (`minka-settings/AGENTS.md`);
  - a file saved whole or not at all, or one that is read again once it has changed:
    `minka-save` (`minka-save/AGENTS.md`);
  - a day counted from a date or back, a month's length, a weekday, a date written `d/M/yyyy`:
    `minka-time` (`minka-time/AGENTS.md`);
  - where the state, cache, config, data or runtime directory is, or the home: `minka-dirs`,
    never `std::env::var("HOME")` or an `XDG_` variable read in the app (`minka-dirs/AGENTS.md`);
  - a flag's value, a file's name or a picture's scale read from a command line: `minka-cli`
    (`minka-cli/AGENTS.md`);
  - a program started and left to run (a notification, another app's window):
    `minka_ipc::child::detach`, which waits for it (`MinkaIPC/AGENTS.md`);
  - the ShojiWM socket, or an app's own core as a child process: `MinkaIPC/AGENTS.md`.
- **Anything drawn** follows `docs/agents/ui.md`: no literal colours, Proustite's palette, the
  toolkit's Material 3 Expressive widgets before anything hand-drawn, errors in amber, red for
  what is chosen. Write no new QML.

## Where the notes are

| Working on | Read |
|------------|------|
| The root `Cargo.toml`, `minka/`, a new crate or app, rust-analyzer's project list | `minka/AGENTS.md` |
| `packaging/`, the minkade package, launchers and the keeper, what the session really runs | `packaging/AGENTS.md` |
| `tools/`: the GPU watchdog, the sleep guards, the network watch, the jail Codex runs in | `tools/AGENTS.md` |
| `minka-note/`, `minka-instance/`, `minka-settings/`, `minka-save/`, `minka-time/`, `minka-dirs/`, `minka-cli/` | the `AGENTS.md` in each |
| `MinkaIPC/` | `MinkaIPC/AGENTS.md` |
| `MinkaLedger/`: the core, the new window, the old QML window, throwaway books | `MinkaLedger/AGENTS.md` |
| `MinkaShell/`, `MinkaMon/`, `MinkaShot/`, `MinkaConf/` | the `AGENTS.md` in each |
| What any window draws, in any app | `docs/agents/ui.md` |
| `AntiWebUI/`, or a widget or toolkit call from an app | `docs/agents/antiwebui.md` |
| `ShojiWM/`: the compositor, its Rust config, its IPC socket, session logs, syncing with upstream | `docs/agents/shojiwm.md` |

## Conventions

- **Dates: `d/M/yyyy`, leading zeros stripped** (e.g. `7/7/2026`).
- **Sophie commits edits in real time via GitKraken.** HEAD moves under you;
  every save-point may become a commit. she may format proposed edits
  ("user modified your proposed changes" = intentional; re-read before editing the region again).
- When restarting session apps from the tool shell, **scrub the env first**
  (`SHELL=/bin/fish`, drop `CLAUDE*`/`CODEX*`/`AI_AGENT*`, cwd `$HOME`) — a leaked bash SHELL
  makes her terminals open bash instead of fish. Kill test instances by **exact PID**,
  never `pkill -f "qs -p ."` (the `.` is a regex wildcard that matched her live shell).
