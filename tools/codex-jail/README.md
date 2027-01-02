# codex-jail, ra-jail and codex-host

Launchers for the Codex CLI, and for rust-analyzer beside it, written on 12/12/2026 for
codex-cli 0.174.0 and bubblewrap 0.13.

- **`codex-jail`** runs Codex with no approval prompts, inside a jail around the git repository
  you are in. It is the everyday one.
- **`ra-jail`** runs rust-analyzer in the same jail, with no network. A language server builds
  and runs what is in the project the moment a file is saved, so without this the jail around
  Codex ends at the first save.
- **`codex-host`** runs Codex on the machine itself, with no jail, and Codex asks before each
  command that needs more than its own sandbox gives. It is for the rare job the jail cannot hold:
  `systemctl`, packages, edits across the host.

## Install

```sh
install -m 755 tools/codex-jail/codex-jail tools/codex-jail/codex-host tools/codex-jail/ra-jail ~/.local/bin/
```

Install **copies, never links**. The jail can write this checkout, so a link would let whatever
runs in the jail rewrite its own jailer. After a change here, read the diff, then install again.

## Use

```sh
cd ~/Documents/src/MinkaDE
codex-jail                         # the interactive session, jailed
codex-jail "fix the failing test"  # with a first prompt
codex-jail exec "..."              # Codex's own subcommands work the same way
codex-jail --net                   # the model's commands may use the network
codex-jail --ro ~/Documents/notes --rw ~/.config/kitty
codex-jail --inspect-host          # /sys, /var/log and the package database, read-only
codex-jail --shell                 # a shell in the jail, to look around
codex-jail --print                 # the command it would run
codex-jail --run --offline -- cargo test -p minka-save   # another program in the jail, no Codex
codex-jail --snapshots             # the copies kept of what was not committed
codex-jail --restore notes/todo.md # put a file or a directory back from the newest copy
```

Jail options come first. The first argument that is not one, or `--`, starts Codex's own.

## rust-analyzer in the jail

rust-analyzer runs `cargo check` on every save, and with it every build script and proc macro in
the workspace. Started the usual way it does that as you: with your home, your session's D-Bus
and your SSH agent in reach, before you have read a line of what an agent wrote. That is true of
any agent that edits the checkout, jailed or not.

`ra-jail` is `codex-jail --run --offline --superproject --quiet -- rust-analyzer`: the same
jail, without Codex and its login, with no network at all, around the outermost repository (a
crate in a submodule is built from the workspace above it). It also tells rust-analyzer's
allocator to give freed memory back at once (`_RJEM_MALLOC_CONF`). What rust-analyzer runs can write
the repository and its `target/`, read cargo's home, and reach nothing else.

It is for a rust-analyzer started by lspmux, which starts the server in the workspace's
directory. To switch over, name it as the server in the shim (`~/.local/bin/rust-analyzer`):

```sh
exec /usr/sbin/lspmux client --server-path /home/YOU/.local/bin/ra-jail "$@"
```

and restart the server from the editor ("rust-analyzer: Restart Server"). To go back, name
`/usr/sbin/rust-analyzer` again.

The shim is the way in for every editor and every project on the machine, so the switch jails
rust-analyzer everywhere, not only where Codex has been. It cannot follow Codex alone: what it
guards against is in the files, and they are still there when Codex has gone. It covers as well
what any other agent writes, and a repository you have only cloned and opened.

What changes for you:

- **A crate that is not in cargo's home yet is not downloaded.** Cargo's home is read-only in the
  jail and there is no network, so after a new dependency rust-analyzer says which crate is
  missing until `cargo fetch` (or any build) has run once outside and the workspace is reloaded.
- **A workspace that is not a git repository gets no server**: the jail is drawn around a
  repository. `/usr/sbin/rust-analyzer` still runs unjailed when started by hand.
- kache is not used inside, so a check after `cargo clean` is not served from the cache. A cache
  that the jail could write and your own builds read would be a way out of it.

Nothing else should. The server, its checks and its proc-macro expansion work as before, and
its checks and your own builds outside still reuse each other's work in `target/`: cargo's home
is at its real path in the jail, and neither the wrapper nor the emptied environment is part of
what cargo compares.

## What is inside

Two layers, and each does what the other cannot.

**The jail (bubblewrap)** is what Codex itself, and everything it starts, can see:

| | |
|---|---|
| the repository | read-write, at its real path |
| every `.git`: the repository's, each submodule's, a nested clone's | read-only. `--git` opens the repository's and its submodules', hooks and config excepted |
| `.vscode`, `.idea`, `.zed`, `.claude`, `.codex`, `.mcp.json`, at the top of each working tree | read-only where there is one |
| `/usr`, `/etc` | read-only |
| `~/.codex` | read-write for Codex's login, sessions, databases and `config.toml` (the model choice is data); read-only for hooks, plugins, skills, rules, prompts |
| `~/.cargo` | read-only, at its real path, so cargo's records in `target/` match your own builds |
| `~/.cache` | a directory of the jail's own (`~/.cache/codex-jail/cache` outside), kept between runs |
| the rest of your home | not there |
| `/tmp`, `/run`, `/var` | empty and in memory; `/tmp` holds up to 4 GB |
| your session: Wayland, D-Bus, the compositor's socket, the SSH agent | not there |
| your environment | cleared, but for the terminal, the locale and an OpenAI key if one is set; from rio, `TERM_PROGRAM`/`KITTY_WINDOW_ID` say kitty, so the pet renders (rio speaks the kitty graphics protocol) |
| other processes | not visible |
| the network | **there**, because Codex needs it to reach its model |

**Codex's own sandbox**, inside the jail, is what each command the model runs gets on top:

- writes only in the repository (never its `.git`, `.codex` or `.agents`), `/tmp`, the jail's
  `~/.cache` and anything given with `--rw`;
- **no network**, unless `--net`;
- a command that needs more can ask to run outside this sandbox, which is still inside the
  jail. Codex's reviewer answers, not you (`--ask`: you do; `--no-escalation`: nobody does).

So the model's commands cannot commit, reach the network only when the reviewer lets them, and
cannot leave the repository, and Codex itself cannot see your home or your session.

Codex's hooks do not run in the jail (`features.hooks=false`). Hooks set up outside call
programs in your home, which is not there, and Codex stops at every start to ask whether it
may trust them.

## When Codex needs more

The jail is a second layer, not a ban. There are three ways through, from light to heavy.

1. **It asks, in the session.** A command that its sandbox stops (one that needs the network,
   mostly) can ask to run outside it. Codex's own reviewer answers: a second model that weighs
   the request against a policy on lost work and sent-out secrets, with no prompt for you. What
   it lets through still runs inside the jail: no home, no keys, no session, no `.git`. `--ask`
   puts the question to you, and `--no-escalation` to nobody.
2. **You open the jail wider, and go on.** What the jail itself does not hold, no asking gives.
   Codex is told which things those are, and to tell you what it needs. Quit, then start again
   with the option and `-- resume --last`, which reopens the same conversation:

   | it needs | start again with |
   |---|---|
   | to commit | `codex-jail --git -- resume --last` |
   | to commit PGP-signed | `codex-jail --git --sign -- resume --last` |
   | a file or a directory outside the repository | `--rw PATH`, or `--ro PATH` |
   | to change `.vscode`, `.claude` and the like | `--rw .vscode` |
   | the network for every command, without asking | `--net` |
   | `/sys`, the logs, the package database | `--inspect-host` |

   For a path you keep needing — another agent's session log to catch up on, say — you do
   not have to type `--ro` every time: put it in `~/.config/codex-jail/ro`, one per line
   (blank lines and `#` comments are skipped, globs expand), or point `CODEX_JAIL_RO_FILE` at
   another file. The same rules as `--ro` apply, never-mounted included, and a line that
   matches nothing is said on stderr. Name the one file rather than a whole history
   directory: everything mounted becomes context the model reads.

   `--sign` is the one way `~/.gnupg` ever enters the jail: it mounts only the public
   keybox (`public-keys.d`), the gpg config, `~/.gitconfig` read-only, and the host's
   gpg-agent socket dir. The private key files (`private-keys-v1.d`) are never mounted —
   signing happens through the agent socket, so the key material cannot be copied out,
   but anything in the jail *can* sign as you. That is why it is opt-in per launch.

   With `--git`, where every branch was is written beside the copy of uncommitted files first
   (a `.refs` file), so a branch that was deleted or moved can be put back.
3. **`codex-host`**, for work on the machine itself: packages, services, your session. No jail,
   and Codex asks you before each command that needs more than its sandbox.

Not possible in the jail yet: downloading a crate that is not in cargo's home. That is
read-only in there, so that the jail cannot change what your own builds compile; `cargo fetch`
outside does it.

## What the model can still wreck, and how it comes back

No prompt stands between the model and the working tree: what its commands can write, they can
delete or overwrite, whatever it was told. Three things make that survivable without asking it
to be careful.

- **What is committed comes back from git.** The model's commands cannot write the repository's
  `.git` or a submodule's (Codex's sandbox), nor that of a clone nested in the tree (the jail:
  Codex's sandbox does not cover those, and without this `rm -rf` would take their history).
- **What is not committed is copied first.** Before the jail opens, every file that is changed
  and not committed, or not tracked, in the repository, its submodules and its nested clones,
  is copied to `~/.cache/codex-jail/snapshots/`, which the jail cannot see. When the jail closes
  it lists the ones that are gone. `codex-jail --restore PATH` puts a file or a directory back
  from the newest copy, `--from NAME` from an older one, and `--snapshots` lists them. The
  newest twenty are kept. The copies are reflinks where the filesystem has them, so they take
  little room. `--no-snapshot` skips the copy; `--run` never makes one.
- **What an editor or another agent obeys cannot be rewritten.** `.vscode`, `.idea`, `.zed`,
  `.claude`, `.codex` and `.mcp.json` hold a server's path, a task run when the folder opens, a
  hook: written in the jail, they would run a program of its choosing as you. They are
  read-only where they exist (`--rw .vscode` opens one again), and one made in the jail is
  named when it closes, as a new `.git` is.

Not copied: files that git ignores (`target/` is one, and so is anything else `.gitignore`
names), and single files over 256 MB, which are named when the jail opens. On this checkout the
copy adds two to four seconds to the start: git looks at half a million files.

The whole jail runs in a systemd scope capped at 8 GB (slowed from 5 GB), at low priority, with
`CARGO_BUILD_JOBS=2`, so a build in it cannot starve the desktop. `CODEX_JAIL_MEM_HIGH`,
`CODEX_JAIL_MEM_MAX`, `CODEX_JAIL_MEM_SWAP` and `CODEX_JAIL_JOBS` change the figures, and
`--no-limit` drops the scope.

There is no kache in the jail unless `--kache` shares the host's cache: without it the jail's
kache would start a new cache. `target/` is the checkout's own either way.

## Where it differs from the spec it was built from

- **No `--unshare-net` on the jail.** That would cut Codex off from its own model, so the session
  would start and never answer. The network is taken from the model's commands by Codex's sandbox
  instead, and `--net` means "commands too". `test.sh` fails if the jail ever unshares the network.
- **Home is at its real path, not under `/tmp`.** Cargo records the absolute paths of its registry
  in `target/`. A different `$HOME` in the jail would make every jailed build rebuild the world,
  and every build of yours afterwards rebuild it back.
- **Codex's sandbox stays on inside, where the spec had full bypass.** It is what makes "no
  network" possible. A command leaves it only by asking, and Codex's reviewer answers.
- **More is kept out than the spec asked:** the environment, the daemon another Codex window may
  have running (a jailed Codex that reached it would hand its commands to a process outside the
  jail), git hooks and config, and a small list of paths no option will mount (`~/.ssh`,
  `~/.gnupg`, `~/.password-store`, the keyrings, the real ledger book).
- **A memory cap**, which the spec did not have.

## What it does not protect against

- **What the model writes is still built and run by you.** Unless rust-analyzer is started
  through `ra-jail`, it runs build scripts and proc macros from the checkout as soon as a file
  is saved, before you have read a diff. And with it or without, `cargo build`, a test run or
  the built program, once you start them, run what was written as you. A binary in `target/`
  that the jail built is a binary the jail could have changed. The jails cover what runs before
  you have looked, not what you run after.
- **The jail shares the machine's network, so what listens on 127.0.0.1 can be reached from
  it.** Codex needs the network, and bubblewrap alone cannot give the internet without the
  machine's own loopback. The model's commands have no network by default, so they reach none
  of it. With `--net`, or when the reviewer lets one out, they do. One of the listeners was
  lspmux, which starts whatever program a client names: **that is a way out of the jail unless
  lspmux listens on a socket file** (`listen` and `connect` in `~/.config/lspmux/config.toml`,
  a path under `$XDG_RUNTIME_DIR`, which the jail does not have; done on this machine on
  12/12/2026). Other local services stay reachable. Closing them all takes a network namespace
  of the jail's own, which needs `pasta` (the `passt` package): not built yet.
- **The reviewer is a judgement, not a wall.** Told to, it let a command send a file of (fake)
  keys to a web server, since the user had asked for exactly that. So what a command can send
  out is bounded by what the jail holds, not by the reviewer: the repository, and `~/.codex`
  with Codex's own login.
- **Ignored files can be deleted for good.** They are not in git and not in the copy. `target/`
  is rebuilt; a database or a `.env` that `.gitignore` names would be lost.
- **Notes for agents can be rewritten.** `AGENTS.md`, `CLAUDE.md` and the `HANDOFF` files are
  ordinary files in the tree, and the next agent to read them may be one that is not in a jail.
  A change to a tracked one is in `git diff`; read it as you would read code.
- **`git diff` does not show everything.** Ignored and untracked files, and `target/`, are not in
  it. The launcher warns on exit if a new `.git` appeared anywhere in the tree, because a later
  `git status` in that directory would obey its config and hooks.
- **With `--net`, the model's commands can also send out anything the jail can read**: the
  repository, and `~/.codex`, which holds Codex's own login.
- **With `--kache`, the jail can write the build cache your own builds read.** What it puts
  there is linked into them later, and no diff shows it.
- **`--rw` is as wide as you make it.** `--rw ~/.local/bin` would let the jail replace the
  launcher.
- The kernel is shared. This is a jail for an assistant that makes mistakes or is misled by
  something it read, not for hostile code that has a kernel exploit.

## Tests

```sh
tools/codex-jail/test.sh
JAIL=~/.local/bin/codex-jail RA=~/.local/bin/ra-jail HOST=~/.local/bin/codex-host tools/codex-jail/test.sh   # the installed copies
```

No model is asked anything: the jail is entered with `--shell`, and Codex's sandbox is driven by
`codex sandbox`. It makes one throwaway repository under `~/.cache/codex-jail` and removes it.
For `ra-jail` it builds a two-crate workspace whose build script and proc macro look for ways
out (your home, a file outside the project, a loopback listener, the internet, the session),
loads it with rust-analyzer in the jail and reads what they reached, then speaks LSP to a live
jailed server.
