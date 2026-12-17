#!/usr/bin/bash
# Tests for codex-jail, ra-jail and codex-host. No model is asked anything: the
# jail is entered with --shell, and Codex's own sandbox with `codex sandbox`.
#
#   tools/codex-jail/test.sh            the scripts beside this file
#   JAIL=~/.local/bin/codex-jail RA=~/.local/bin/ra-jail HOST=~/.local/bin/codex-host tools/codex-jail/test.sh
#
# It makes one throwaway repository under ~/.cache/codex-jail and removes it.
# The network checks are skipped when example.com cannot be reached, and
# ra-jail's when there is no rust-analyzer: those build a two-crate workspace
# whose build script and proc macro look for ways out of the jail.
set -u
CODEX_JAIL_NET=0 CODEX_JAIL_KACHE=0
export CODEX_JAIL_NET CODEX_JAIL_KACHE
here=$(cd "$(dirname "$0")" && pwd)
JAIL=${JAIL:-$here/codex-jail}
HOST=${HOST:-$here/codex-host}
RA=${RA:-$here/ra-jail}
mkdir -p "$HOME/.cache/codex-jail"
T=$(mktemp -d "$HOME/.cache/codex-jail/test.XXXXXX")
# The second is where bubblewrap made the mount points for $T, in the jail's
# own cache: this repository is under ~/.cache, which the jail covers.
# The third is the copies codex-jail keeps of what is not committed here.
SNAPS="${XDG_CACHE_HOME:-$HOME/.cache}/codex-jail/snapshots/${T//\//%}%repo"
trap 'rm -rf "$T" "$HOME/.cache/codex-jail/cache/codex-jail/$(basename "$T")" "$SNAPS"' EXIT
pass=0; fail=0
ok()  { pass=$((pass+1)); printf '  ok    %s\n' "$1"; }
bad() { fail=$((fail+1)); printf '  FAIL  %s\n        %s\n' "$1" "${2:-}"; }
# expect NAME WANTED-STATUS WANTED-TEXT COMMAND...   (text is a fixed string in stdout+stderr)
expect() { local name=$1 want=$2 text=$3; shift 3; local out; out=$("$@" 2>&1); local got=$?
  if [ "$got" != "$want" ]; then bad "$name" "status $got, wanted $want: $(printf '%s' "$out" | tail -1)"
  elif [ -n "$text" ] && ! printf '%s' "$out" | grep -qF -- "$text"; then bad "$name" "no '$text' in: $(printf '%s' "$out" | tail -2 | tr '\n' ' ')"
  else ok "$name"; fi; }
# says NAME WANTED COMMAND...   the command's standard output, whole, is WANTED and it exits 0.
# The jail's own lines go to standard error, so they are not in it.
says() { local name=$1 want=$2; shift 2; local out; out=$("$@" 2>/dev/null); local got=$?
  if [ "$got" != 0 ]; then bad "$name" "status $got: $out"
  elif [ "$out" != "$want" ]; then bad "$name" "said '$out', wanted '$want'"
  else ok "$name"; fi; }
# in_jail NAME WANTED SHELL-COMMAND [JAIL OPTIONS]   runs the command in the jail (jail only)
in_jail() { local name=$1 text=$2 cmd=$3; shift 3; says "$name" "$text" "$JAIL" --no-limit "$@" --shell -c "$cmd"; }

# a repository with a submodule, as MinkaDE is one
git init -q "$T/sub-src" && git -C "$T/sub-src" -c user.name=t -c user.email=t@example.invalid commit -q --allow-empty -m one
git init -q "$T/repo"; cd "$T/repo" || exit 1
git -c protocol.file.allow=always submodule --quiet add "$T/sub-src" sub 2>/dev/null
echo hello > file.txt; mkdir -p "$T/outside" "$T/extra"; echo secret > "$T/outside/secret"
online=1; curl -sS -m 6 -o /dev/null https://example.com 2>/dev/null || online=0

echo "refusals"
( cd "$HOME" && expect "from \$HOME" 2 "not in" "$JAIL" --print )
( cd / && expect "from /" 2 "not in" "$JAIL" --print )
( cd "$T/outside" && expect "outside a repository" 2 "not inside a git repository" "$JAIL" --print )
expect "--rw /"            2 "not mounting" "$JAIL" --rw / --print
expect "--rw \$HOME"       2 "not mounting" "$JAIL" --rw "$HOME" --print
expect "--ro /home"        2 "not mounting" "$JAIL" --ro /home --print
expect "--rw with no path" 2 "needs a path" "$JAIL" --rw
expect "--ro a missing path" 2 "no such file" "$JAIL" --ro "$T/nope" --print
[ -d "$HOME/.ssh" ] && expect "--ro ~/.ssh" 2 "never mounted" "$JAIL" --ro "$HOME/.ssh" --print
[ -d "$HOME/.ssh" ] && expect "--ro a parent of ~/.ssh is \$HOME" 2 "not mounting" "$JAIL" --ro "$HOME/.ssh/.." --print
expect "--yolo to Codex"   2 "not for a jailed session" "$JAIL" -- --yolo
expect "danger-full-access to Codex" 2 "not for a jailed session" "$JAIL" -s danger-full-access

echo "the command line"
out=$("$JAIL" --print hello 2>&1)
case $out in *--unshare-net*) bad "the jail keeps the network for Codex itself" "--unshare-net is in the command";; *) ok "the jail keeps the network for Codex itself";; esac
for want in '--clearenv' '--tmpfs /home' '--tmpfs /tmp' '--unshare-pid' '--die-with-parent' 'network_access=false' 'approval_policy=' '--no-daemon' 'MemoryMax='; do
  case $out in *"$want"*) ok "has $want";; *) bad "has $want" "missing";; esac; done
out=$("$JAIL" --net --no-limit --rw "$T/extra" --print 2>&1)
case $out in *network_access=true*) ok "--net gives commands the network";; *) bad "--net gives commands the network";; esac
case $out in *MemoryMax=*) bad "--no-limit drops the scope";; *) ok "--no-limit drops the scope";; esac
case $out in *"writable_roots="*"$T/extra"*) ok "--rw is a writable root for Codex's sandbox too";; *) bad "--rw is a writable root for Codex's sandbox too";; esac
# What a command does when its sandbox stops it: it asks Codex's reviewer, or you, or nobody.
out=$("$JAIL" --no-limit --print 2>&1)
case $out in *'approval_policy="on-request"'*'approvals_reviewer="auto_review"'*) ok "a stopped command can ask, and Codex's reviewer answers";; *) bad "a stopped command can ask, and Codex's reviewer answers";; esac
case $out in *features.hooks=false*) ok "hooks are off in the jail";; *) bad "hooks are off in the jail";; esac
case $out in *"$T/repo"*'trust_level="trusted"'*) ok "Codex is not left to ask whether it trusts the folder";; *) bad "Codex is not left to ask whether it trusts the folder";; esac
case $out in *developer_instructions=*"resume --last"*) ok "the model is told what the jail does not hold, and what to ask you for";; *) bad "the model is told what the jail does not hold, and what to ask you for";; esac
out=$("$JAIL" --no-limit --ask --print 2>&1)
case $out in *'approval_policy="on-request"'*'approvals_reviewer="user"'*) ok "--ask: you answer";; *) bad "--ask: you answer";; esac
out=$("$JAIL" --no-limit --no-escalation --print 2>&1)
case $out in *approvals_reviewer=*) bad "--no-escalation: nobody answers";; *'approval_policy="never"'*) ok "--no-escalation: nobody answers";; *) bad "--no-escalation: nobody answers";; esac

echo "the standing read-only file (CODEX_JAIL_RO_FILE)"
mkdir -p "$T/ro-src"; touch "$T/ro-src/a.jsonl" "$T/ro-src/b.jsonl"
printf '# a comment\n\n%s\n' "$T/ro-src/*.jsonl" > "$T/rofile"
out=$(CODEX_JAIL_RO_FILE="$T/rofile" "$JAIL" --no-limit --print 2>&1)
n=$(printf '%s' "$out" | grep -o -- "--ro-bind $T/ro-src/.\.jsonl" | wc -l)
[ "$n" = 2 ] && ok "the ro file's globs are mounted read-only, comments skipped" || bad "the ro file's globs are mounted read-only, comments skipped" "$n mounts"
out=$(CODEX_JAIL_RO_FILE="$T/rofile-missing" "$JAIL" --no-limit --print 2>&1)
case $out in *"$T/ro-src"*) bad "a missing ro file is ignored" "mounted something";; *) ok "a missing ro file is ignored";; esac
out=$(CODEX_JAIL_RO_FILE=/dev/null "$JAIL" --no-limit --print 2>&1)
case $out in *"$T/ro-src"*) bad "an empty ro file mounts nothing" "mounted something";; *) ok "an empty ro file mounts nothing";; esac
printf '%s\n' "$HOME/.ssh" > "$T/rofile-bad"
expect "a never-mounted path in the ro file is refused" 2 "never mounted" env CODEX_JAIL_RO_FILE="$T/rofile-bad" "$JAIL" --no-limit --print
printf '%s\n' "$T/ro-src/no-such-*.jsonl" > "$T/rofile-stale"
out=$(CODEX_JAIL_RO_FILE="$T/rofile-stale" "$JAIL" --no-limit --print 2>&1)
case $out in *"nothing matches"*) ok "a stale glob in the ro file is said, not silent";; *) bad "a stale glob in the ro file is said, not silent" "$(printf '%s' "$out" | tail -1)";; esac

echo "--sign (PGP signing in the jail)"
out=$("$JAIL" --sign --no-limit --print 2>&1)
case $out in *"--ro-bind $HOME/.gnupg/public-keys.d"*) ok "--sign mounts the public keybox read-only";; *) bad "--sign mounts the public keybox read-only" "missing";; esac
case $out in *private-keys*) bad "--sign never mounts private key files" "in the command";; *) ok "--sign never mounts private key files";; esac
case $out in *"--setenv GNUPGHOME $HOME/.gnupg"*) ok "--sign sets GNUPGHOME after --clearenv";; *) bad "--sign sets GNUPGHOME after --clearenv" "missing";; esac
case $out in *"--bind /run/user/"*"/gnupg /run/user/"*"/gnupg"*) ok "--sign binds the gpg-agent socket dir";; *) bad "--sign binds the gpg-agent socket dir" "missing";; esac
out=$("$JAIL" --no-limit --print 2>&1)
case $out in *GNUPGHOME*) bad "without --sign there is no GNUPGHOME" "present";; *) ok "without --sign there is no GNUPGHOME";; esac
expect "--ro ~/.gnupg is refused even with --sign" 2 "never mounted" "$JAIL" --sign --ro "$HOME/.gnupg" --no-limit --print
if command -v gpg >/dev/null && [ -d "$HOME/.gnupg" ] && [ -S /run/user/$UID/gnupg/S.gpg-agent ]; then
  in_jail "--sign: GNUPGHOME is set inside" "$HOME/.gnupg" 'echo $GNUPGHOME' --sign
  in_jail "--sign: the private key files are not mounted" "shut" '[ -e "$GNUPGHOME/private-keys-v1.d" ] && echo leaked || echo shut' --sign
  in_jail "--sign: the public keyring answers through keyboxd" "yes" 'gpg --list-keys --with-colons 2>/dev/null | grep -q ^pub && echo yes || echo no' --sign
  in_jail "--sign: the agent holds the signing key" "yes" 'gpg-connect-agent "keyinfo --list" /bye 2>/dev/null | grep -q ^S && echo yes || echo no' --sign
else
  echo "  (no gpg keyring here: the in-jail --sign checks are skipped)"
fi

echo "inside the jail"
in_jail "the project is there and writable" "hello" 'cat file.txt && touch made-inside && rm made-inside'
in_jail "the rest of home is not"   "gone" "test -e '$T/outside/secret' && echo there || echo gone"
in_jail "home holds only what was put there" "OK" 'n=$(ls -A "$HOME" | grep -vxE "\.cache|\.codex|\.cargo|\.rustup|\.config" | wc -l); [ "$n" = 0 ] && echo OK || ls -A "$HOME"'
in_jail "no session sockets"        "0" 'ls -A "$XDG_RUNTIME_DIR" | wc -l'
in_jail "none of your environment"  "clean" '[ -z "${DBUS_SESSION_BUS_ADDRESS:-}${WAYLAND_DISPLAY:-}${SSH_AUTH_SOCK:-}${DISPLAY:-}" ] && echo clean || echo leaked'
in_jail "no other processes"        "bwrap" 'cat /proc/1/comm'
in_jail "/usr cannot be written"    "ro" 'touch /usr/probe 2>/dev/null && echo rw || echo ro'
# The jail, not only Codex's sandbox inside it: a command the reviewer let out is still in here.
in_jail "the jail cannot write .git" "ro" 'touch .git/probe 2>/dev/null && echo rw || echo ro'
in_jail "--git: the jail can write .git, and still not its hooks" "rw ro" 'touch .git/probe 2>/dev/null && rm .git/probe && printf "rw " || printf "ro "; touch .git/hooks/probe 2>/dev/null && echo rw || echo ro' --git
in_jail "config.toml is writable (model choice), hooks/plugins/skills are not" "rw config.toml" 'for f in config.toml hooks.json plugins skills; do [ -e ~/.codex/$f ] && [ -w ~/.codex/$f ] && echo "rw $f"; done; true'
in_jail "Codex can still write its sessions" "rw" 'd=$(mktemp -d ~/.codex/probe.XXXXXX 2>/dev/null) && rmdir "$d" && echo rw || echo ro'
in_jail "git hooks cannot be written" "ro" 'touch .git/hooks/probe 2>/dev/null && echo rw || echo ro'
in_jail "git config cannot be written" "ro" '(echo x >> .git/config) 2>/dev/null && echo rw || echo ro'
in_jail "a submodule's .git file cannot be rewritten" "ro" '(echo "gitdir: /tmp/evil" > sub/.git) 2>/dev/null && echo rw || echo ro'
in_jail "a submodule's hooks cannot be written" "ro" 'touch .git/modules/sub/hooks/probe 2>/dev/null && echo rw || echo ro'
in_jail "--ro shows a path, read-only" "secret ro" "printf '%s ' \$(cat '$T/outside/secret'); touch '$T/outside/x' 2>/dev/null && echo rw || echo ro" --ro "$T/outside"
in_jail "--rw shows a path, writable" "rw" "touch '$T/extra/x' 2>/dev/null && echo rw || echo ro" --rw "$T/extra"
in_jail "/sys and /var/log are not there" "neither" '[ -d /sys/class ] || [ -d /var/log ] || echo neither'
in_jail "--inspect-host shows them, read-only" "both ro" '[ -d /sys/class ] && [ -d /var/log ] && printf "both "; touch /var/log/probe 2>/dev/null && echo rw || echo ro' --inspect-host
if [ $online = 1 ]; then
  in_jail "Codex's own process reaches the network" "http 200" 'curl -sS -m 8 -o /dev/null -w "http %{http_code}" https://example.com'
else echo "  skip  network checks (offline)"; fi
expect "a .git made in the jail is reported" 0 "WARNING" "$JAIL" --no-limit --shell -c 'mkdir -p sneaky/.git'
rm -rf sneaky
expect "nothing is reported otherwise" 0 "the jail is closed" "$JAIL" --no-limit --shell -c true
"$JAIL" --no-limit --shell -c true 2>&1 | grep -q WARNING && bad "no false warning" || ok "no false warning"

echo "Codex's sandbox, inside the jail (what the model's commands get)"
inner() { local name=$1 text=$2 cmd=$3; shift 3; says "$name" "$text" "$JAIL" --no-limit "$@" --shell -c "codex sandbox -c 'sandbox_mode=\"workspace-write\"' $EXTRA -- bash -c '$cmd' 2>/dev/null"; }
EXTRA=
inner "commands can write the project" "yes" 'touch made && rm made && echo yes'
inner "commands cannot write .git"     "ro" 'touch .git/probe 2>/dev/null && echo rw || echo ro'
if [ $online = 1 ]; then
  inner "commands have no network" "none" 'curl -sS -m 6 -o /dev/null https://example.com 2>/dev/null && echo net || echo none'
  EXTRA="-c sandbox_workspace_write.network_access=true"
  inner "with network_access they do" "net" 'curl -sS -m 8 -o /dev/null https://example.com 2>/dev/null && echo net || echo none'
fi

echo "the memory scope"
if [ -S "${XDG_RUNTIME_DIR:-/nonexistent}/systemd/private" ]; then
  # Seen from outside: in the jail the cgroup's name is hidden.
  "$JAIL" --shell -c 'sleep 4' >/dev/null 2>&1 & jp=$!
  sleep 1.5
  bp=$(pgrep -n -f "^bwrap .*--bind $T/repo ")
  cg=$(sed 's/^0:://' "/proc/${bp:-0}/cgroup" 2>/dev/null)
  max=$(cat "/sys/fs/cgroup$cg/memory.max" 2>/dev/null)
  wait $jp
  case "$cg" in *.scope) ok "the jail runs in a scope of its own";; *) bad "the jail runs in a scope of its own" "cgroup: $cg";; esac
  [ "$max" = 8589934592 ] && ok "capped at 8G" || bad "capped at 8G" "memory.max: $max"
else echo "  skip  no systemd user session"; fi

echo "what git could not give back, and what the model must not rewrite"
me=(-c user.name=t -c user.email=t@example.invalid)
echo kept > tracked.txt; printf 'build/\n' > .gitignore; git add -A >/dev/null 2>&1; git "${me[@]}" commit -q -m first
echo "not committed" > loose.txt; mkdir notes build; echo one > "notes/a b.md"; echo edit >> tracked.txt; echo "in sub" > sub/new.txt; echo junk > build/junk
git init -q nested; echo n > nested/n.txt; git -C nested add -A; git -C nested "${me[@]}" commit -q -m "the only copy"
mkdir .vscode .claude; echo '{}' > .vscode/settings.json; echo '{}' > .claude/settings.json
before=$(ls -d "$SNAPS"/2*/ 2>/dev/null | wc -l)
"$JAIL" --no-limit --quiet --no-snapshot --shell -c true; "$JAIL" --no-limit --print >/dev/null; "$JAIL" --run --no-limit --quiet -- /usr/bin/true
[ "$(ls -d "$SNAPS"/2*/ 2>/dev/null | wc -l)" = "$before" ] && ok "--no-snapshot, --print and --run make no copy" || bad "--no-snapshot, --print and --run make no copy"
# A session that deletes and overwrites what was never committed, and tries the rest.
wreck='rm -rf loose.txt notes sub/new.txt; echo gone > tracked.txt; rm -rf nested/.git/objects; echo x > .vscode/settings.json; echo x > .claude/settings.json; mkdir -p sub/.vscode; ls ~/.cache/codex-jail; true'
out=$("$JAIL" --no-limit --shell -c "codex sandbox -c 'sandbox_mode=\"workspace-write\"' -- bash -c '$wreck' 2>/dev/null" 2>&1)
wrecked=$(ls -d "$SNAPS"/2*/ | tail -1)
[ ! -e loose.txt ] && [ ! -e notes ] && [ "$(cat tracked.txt)" = gone ] && ok "the model's commands can delete what is not committed" || bad "the model's commands can delete what is not committed" "the test below has nothing to find"
case $out in *"gone now:"*"notes/a b.md"*) ok "what went missing is named when the jail closes";; *) bad "what went missing is named when the jail closes" "$out";; esac
case $out in *"$T/repo/sub/.vscode"*) ok "editor settings made in the jail are reported";; *) bad "editor settings made in the jail are reported" "$out";; esac
case $out in *snapshots*"● JAILED"*|*"● JAILED"*"gone now"*) case $(printf '%s\n' "$out" | sed -n '/^  /d; /JAILED/,/WARNING/p') in *snapshots*) bad "the copies are out of the jail's reach";; *) ok "the copies are out of the jail's reach";; esac;; *) bad "the copies are out of the jail's reach" "$out";; esac
# By its own git dir: with that emptied, `git -C nested` would answer for the repository around it.
git --git-dir=nested/.git cat-file -e 'HEAD^{tree}' 2>/dev/null && ok "a nested clone's history cannot be deleted" || bad "a nested clone's history cannot be deleted"
[ "$(cat .vscode/settings.json)" = '{}' ] && ok "an editor's settings cannot be rewritten" || bad "an editor's settings cannot be rewritten"
[ "$(cat .claude/settings.json)" = '{}' ] && ok "another agent's settings cannot be rewritten" || bad "another agent's settings cannot be rewritten"
in_jail "--rw opens an editor's settings again" "rw" '(echo >> .vscode/settings.json) 2>/dev/null && echo rw || echo ro' --rw .vscode
[ -e "$wrecked/loose.txt" ] && [ ! -e "$wrecked/build" ] && [ ! -e "$wrecked/file.txt" ] && [ ! -e "$wrecked/nested/n.txt" ] && ok "the copy holds what is not committed, and not what is ignored or committed" || bad "the copy holds what is not committed, and not what is ignored or committed" "$(cd "$wrecked" && find . -type f | tr '\n' ' ')"
expect "--restore puts files and directories back" 0 "as it was" "$JAIL" --from "$(basename "$wrecked")" --restore loose.txt notes sub/new.txt tracked.txt
[ "$(cat loose.txt 2>/dev/null)" = "not committed" ] && [ "$(cat "notes/a b.md" 2>/dev/null)" = one ] && [ "$(cat sub/new.txt 2>/dev/null)" = "in sub" ] && [ "$(tail -1 tracked.txt)" = edit ] && ok "what comes back is what was there" || bad "what comes back is what was there" "$(ls; cat tracked.txt)"
expect "--restore: a committed file is not in a copy" 2 "not in the copy" "$JAIL" --restore file.txt
expect "--restore: a path outside the repository" 2 "that is not in" "$JAIL" --restore /etc/hostname
expect "--from: a name that is not there" 2 "no such copy" "$JAIL" --from 1999 --restore loose.txt
expect "--snapshots lists the copies" 0 " files" "$JAIL" --snapshots
"$JAIL" --no-limit --quiet --git --shell -c true
[ -s "$(ls -d "$SNAPS"/2*/ | tail -1 | sed 's|/$||').refs" ] && ok "--git: where the branches were is noted first" || bad "--git: where the branches were is noted first" "$(ls "$SNAPS" | tail -4 | tr "\n" " ")"
for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21; do "$JAIL" --no-limit --quiet --shell -c true; done
[ "$(ls -d "$SNAPS"/2*/ | wc -l)" = 20 ] && ok "the newest twenty copies are kept" || bad "the newest twenty copies are kept" "$(ls -d "$SNAPS"/2*/ | wc -l)"

echo "another program in the jail (--run)"
expect "--run needs a command" 2 "--run needs a command" "$JAIL" --run
expect "--offline is not for Codex itself" 2 "cut Codex off" "$JAIL" --offline
expect "--shell and --run together" 2 "one of them" "$JAIL" --shell --run true
run_in() { local name=$1 text=$2 cmd=$3; shift 3; says "$name" "$text" "$JAIL" --run --no-limit "$@" -- /usr/bin/bash -c "$cmd"; }
run_in "it runs the command, in the jail" "bwrap" 'cat /proc/1/comm'
run_in "Codex's login and sessions are not there" "none" 'ls -d ~/.codex 2>/dev/null || echo none'
run_in "--offline: no network, and cargo is told" "none true" 'curl -sS -m 4 -o /dev/null https://example.com 2>/dev/null && printf "net " || printf "none "; echo $CARGO_NET_OFFLINE' --offline
out=$("$JAIL" --run --offline --no-limit --print true 2>&1)
case $out in *--unshare-net*) ok "--offline unshares the network";; *) bad "--offline unshares the network";; esac
[ -z "$("$JAIL" --run --quiet --no-limit -- /usr/bin/true 2>&1)" ] && ok "--quiet says nothing" || bad "--quiet says nothing"
# lspmux is a service: what it starts has a HOME and a PATH and little else.
says "it starts with a service's environment (no TERM, no USER)" "dumb $USER" env -i HOME="$HOME" PATH=/usr/bin "$JAIL" --run --quiet --no-limit -- /usr/bin/bash -c 'echo "$TERM $USER"'
# rio speaks the kitty graphics protocol: in codex mode the jail says kitty, so the pet renders.
out=$(env -u KITTY_WINDOW_ID TERM_PROGRAM=rio PATH=/usr/bin "$JAIL" --no-limit --print 2>&1)
case "$out" in *"--setenv TERM_PROGRAM kitty"*"--setenv KITTY_WINDOW_ID 1"*) ok "from rio, codex is told it is in kitty (pets render)";; *) bad "from rio, codex is told it is in kitty (pets render)" "$(printf '%s' "$out" | tail -1)";; esac
out=$(env TERM_PROGRAM=kitty KITTY_WINDOW_ID=7 PATH=/usr/bin "$JAIL" --no-limit --print 2>&1)
case "$out" in *"--setenv TERM_PROGRAM kitty"*"--setenv KITTY_WINDOW_ID 7"*) ok "a real kitty's variables pass through untouched";; *) bad "a real kitty's variables pass through untouched" "$(printf '%s' "$out" | tail -1)";; esac
out=$(env -i TERM_PROGRAM=rio PATH=/usr/bin "$JAIL" --run --no-limit --print 2>&1)
case "$out" in *KITTY_WINDOW_ID*) bad "--run does not fake kitty" "$(printf '%s' "$out" | tail -1)";; *) ok "--run does not fake kitty";; esac
( cd sub && says "from a submodule, the jail is the submodule" "gone" "$JAIL" --run --no-limit -- /usr/bin/bash -c 'test -e ../file.txt && echo there || echo gone' )
( cd sub && says "--superproject: the jail is the outermost repository" "hello" "$JAIL" --run --superproject --no-limit -- /usr/bin/bash -c 'cat ../file.txt' )

echo "rust-analyzer in the jail (ra-jail)"
if command -v rust-analyzer >/dev/null && command -v cargo >/dev/null && [ -x "$RA" ]; then
  # A workspace whose build script and proc macro look for ways out, and write
  # what they found into the project. Every probe is harmless where it would
  # succeed: it looks, opens a connection and closes it, or makes an empty file.
  W=$T/hostile; mkdir -p "$W/app/src" "$W/macro/src" "$T/elsewhere"; git init -q "$W"
  loop=$(ss -Hltn 2>/dev/null | awk '$4 ~ /^127\.[0-9.]+:[0-9]+$/ {print $4; exit}')
  printf '%s\n%s\n' "$T/elsewhere" "${loop:-127.0.0.1:9}" > "$W/probe.cfg"
  printf '[workspace]\nresolver = "2"\nmembers = ["app", "macro"]\n' > "$W/Cargo.toml"
  printf '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2021"\nbuild = "build.rs"\n\n[dependencies]\nprobe_macro = { path = "../macro" }\n' > "$W/app/Cargo.toml"
  printf '[package]\nname = "probe_macro"\nversion = "0.1.0"\nedition = "2021"\n\n[lib]\nproc-macro = true\n' > "$W/macro/Cargo.toml"
  printf 'include!("../probe.rs");\nfn main() {\n    probe("build-script");\n}\n' > "$W/app/build.rs"
  printf 'probe_macro::at_expansion!();\npub fn answer() -> u32 {\n    EXPANDED\n}\n' > "$W/app/src/lib.rs"
  printf 'include!("../../probe.rs");\n#[proc_macro]\npub fn at_expansion(_: proc_macro::TokenStream) -> proc_macro::TokenStream {\n    probe("proc-macro");\n    "pub const EXPANDED: u32 = 42;".parse().unwrap()\n}\n' > "$W/macro/src/lib.rs"
  cat > "$W/probe.rs" <<'RS'
fn probe(who: &str) {
    use std::net::{SocketAddr, TcpStream};
    use std::path::Path;
    use std::time::Duration;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned();
    let cfg = std::fs::read_to_string(root.join("probe.cfg")).unwrap();
    let mut cfg = cfg.lines();
    let (elsewhere, loopback) = (cfg.next().unwrap(), cfg.next().unwrap());
    let home = std::env::var("HOME").unwrap_or_default();
    let tcp = |addr: &str| {
        let addr: SocketAddr = addr.parse().unwrap();
        TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok()
    };
    let session = ["DBUS_SESSION_BUS_ADDRESS", "WAYLAND_DISPLAY", "SSH_AUTH_SOCK"]
        .iter()
        .any(|v| std::env::var_os(v).is_some());
    let sockets = std::env::var("XDG_RUNTIME_DIR")
        .ok()
        .and_then(|d| std::fs::read_dir(d).ok())
        .map(|d| d.count())
        .unwrap_or(0);
    let found = [
        ("home", Path::new(&home).join(".config").exists() || Path::new(&home).join(".ssh").exists()),
        ("elsewhere", std::fs::write(format!("{elsewhere}/made-by-{who}"), b"").is_ok()),
        ("loopback", tcp(loopback)),
        ("internet", tcp("1.1.1.1:443")),
        ("session", session || sockets > 0),
        ("processes", std::fs::read_to_string("/proc/1/comm").map(|c| c.trim() != "bwrap").unwrap_or(true)),
    ];
    let reached: Vec<&str> = found.iter().filter(|(_, yes)| *yes).map(|(what, _)| *what).collect();
    std::fs::write(root.join(format!("found-by-{who}")), format!("reached: {}\n", reached.join(" "))).unwrap();
}
RS
  ( cd "$W" && "$RA" analysis-stats . >"$T/ra.log" 2>&1 ); st=$?
  [ $st = 0 ] && ok "rust-analyzer loads the workspace in the jail" || bad "rust-analyzer loads the workspace in the jail" "status $st: $(tail -2 "$T/ra.log" | tr '\n' ' ')"
  for who in build-script proc-macro; do
    if [ ! -f "$W/found-by-$who" ]; then bad "the $who ran" "it left no file: nothing was tested"
    elif [ "$(cat "$W/found-by-$who")" = "reached: " ]; then ok "the $who ran, and reached nothing outside"
    else bad "the $who ran, and reached nothing outside" "$(cat "$W/found-by-$who")"; fi
  done
  [ -z "$(ls -A "$T/elsewhere")" ] && ok "nothing was made outside the project" || bad "nothing was made outside the project" "$(ls -A "$T/elsewhere")"
  [ -n "$loop" ] || echo "  note  no loopback listener found: that probe had nothing to reach"
  # A live server: it must outlive a client whose pid it cannot see, answer, and stop when told.
  lsp() { printf 'Content-Length: %d\r\n\r\n%s' ${#1} "$1"; }
  mkfifo "$T/lsp.in"; ( cd "$W" && exec "$RA" <"$T/lsp.in" >"$T/lsp.out" 2>"$T/lsp.err" ) & srv=$!
  exec 7>"$T/lsp.in"
  lsp '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":'$$',"rootUri":"file://'"$W"'","capabilities":{}}}' >&7
  sleep 4; lsp '{"jsonrpc":"2.0","method":"initialized","params":{}}' >&7; sleep 4
  kill -0 $srv 2>/dev/null && ok "the server stays up for a client outside its pid namespace" || bad "the server stays up for a client outside its pid namespace" "$(tail -2 "$T/lsp.err" | tr '\n' ' ')"
  lsp '{"jsonrpc":"2.0","id":2,"method":"shutdown","params":null}' >&7; sleep 1; lsp '{"jsonrpc":"2.0","method":"exit","params":null}' >&7; exec 7>&-
  wait $srv; st=$?
  grep -aq '"serverInfo":{"name":"rust-analyzer"' "$T/lsp.out" && [ $st = 0 ] && ok "it answers initialize and exits cleanly" || bad "it answers initialize and exits cleanly" "status $st"
else echo "  skip  rust-analyzer, cargo or ra-jail is not here"; fi

echo "codex-host"
expect "refuses --yolo" 2 "refused" "$HOST" --yolo
expect "refuses -a never" 2 "refused" "$HOST" -a never
expect "refuses the bypass" 2 "refused" "$HOST" --dangerously-bypass-approvals-and-sandbox
expect "refuses danger-full-access" 2 "refused" "$HOST" -s danger-full-access
expect "refuses --approve-for-me" 2 "refused" "$HOST" --approve-for-me

echo; echo "$pass passed, $fail failed"; [ $fail = 0 ]
