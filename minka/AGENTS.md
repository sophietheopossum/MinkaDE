# The workspace and the one binary

Scoped notes for `minka/`. The root `AGENTS.md` applies here as well, and says how these files
are organised.

Read this before changing the root `Cargo.toml`, adding a crate or an app, or touching how the
apps are linked into `minka`.

**MinkaDE's own Rust crates are one Cargo workspace** (`Cargo.toml` at the top, 23/11/2026), so
they share one `Cargo.lock` and one `target/`, and a dependency is built once for every app that
uses it. Her rule: "if something can be deduplicated, i probably want it".
- **MinkaDE is one binary, `minka`** (`minka/`, 23/11/2026, her call). The apps are libraries,
  and `minka/src/main.rs` links them with the compositor (`shojiwm_minka`, a library crate in
  ShojiWM that builds the config example's files), the portal backend and xwayland-satellite.
  ShojiWM's built-in satellite is patched to the submodule too, so there is one satellite.
  Only the submodule's `main` has the `cli` module minka calls: with a PR branch checked out
  there, minka does not compile.
  Each process is one app, picked by the name it was started as: `/usr/bin/shoji_wm`,
  `/usr/bin/minkashell` and the rest are links to `/usr/bin/minka`. `minka <name> [args]` runs
  an app for a caller that cannot set argv[0] (a terminal, `/proc/self/exe`), and anything else
  only lists the names. It is still one process per app, so a stalled app cannot stall the
  compositor; what is shared is the code, on disk and in memory.
- **An app that starts another runs the same binary**: MinkaMon's sampler, MinkaSyu's window
  and core, and MinkaThermal's load test start `/proc/self/exe` under the other name. That is
  the build already running, even after an upgrade replaced the file.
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

## Build

```sh
# Build MinkaDE's one binary for trying a change: the compositor, the shell and every app.
# The session runs the installed package, so this changes nothing running; try an app with
# `target/release-fast/minka <name>` (never `shoji_wm`), or set MINKA_BIN to it for the shell's
# and MinkaMon's launchers. `cargo test -p <crate>` tests one app's library.
cargo build --profile release-fast -p minka
```
