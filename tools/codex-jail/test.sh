#!/usr/bin/bash
# Tests for codex-jail and codex-host. No model is asked anything: the jail is
# entered with --shell, and Codex's own sandbox with `codex sandbox`.
#
#   tools/codex-jail/test.sh            the scripts beside this file
#   JAIL=~/.local/bin/codex-jail HOST=~/.local/bin/codex-host tools/codex-jail/test.sh
#
# It makes one throwaway repository under ~/.cache/codex-jail and removes it.
# The network checks are skipped when example.com cannot be reached.
set -u
here=$(cd "$(dirname "$0")" && pwd)
JAIL=${JAIL:-$here/codex-jail}
HOST=${HOST:-$here/codex-host}
mkdir -p "$HOME/.cache/codex-jail"
T=$(mktemp -d "$HOME/.cache/codex-jail/test.XXXXXX")
# The second is where bubblewrap made the mount points for $T, in the jail's
# own cache: this repository is under ~/.cache, which the jail covers.
trap 'rm -rf "$T" "$HOME/.cache/codex-jail/cache/codex-jail/$(basename "$T")"' EXIT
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

echo "inside the jail"
in_jail "the project is there and writable" "hello" 'cat file.txt && touch made-inside && rm made-inside'
in_jail "the rest of home is not"   "gone" "test -e '$T/outside/secret' && echo there || echo gone"
in_jail "home holds only what was put there" "OK" 'n=$(ls -A "$HOME" | grep -vxE "\.cache|\.codex|\.cargo|\.rustup|\.config" | wc -l); [ "$n" = 0 ] && echo OK || ls -A "$HOME"'
in_jail "no session sockets"        "0" 'ls -A "$XDG_RUNTIME_DIR" | wc -l'
in_jail "none of your environment"  "clean" '[ -z "${DBUS_SESSION_BUS_ADDRESS:-}${WAYLAND_DISPLAY:-}${SSH_AUTH_SOCK:-}${DISPLAY:-}" ] && echo clean || echo leaked'
in_jail "no other processes"        "bwrap" 'cat /proc/1/comm'
in_jail "/usr cannot be written"    "ro" 'touch /usr/probe 2>/dev/null && echo rw || echo ro'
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
# What a service starts has a HOME and a PATH and little else.
says "it starts with a service's environment (no TERM, no USER)" "dumb $USER" env -i HOME="$HOME" PATH=/usr/bin "$JAIL" --run --quiet --no-limit -- /usr/bin/bash -c 'echo "$TERM $USER"'
( cd sub && says "from a submodule, the jail is the submodule" "gone" "$JAIL" --run --no-limit -- /usr/bin/bash -c 'test -e ../file.txt && echo there || echo gone' )
( cd sub && says "--superproject: the jail is the outermost repository" "hello" "$JAIL" --run --superproject --no-limit -- /usr/bin/bash -c 'cat ../file.txt' )

echo "codex-host"
expect "refuses --yolo" 2 "refused" "$HOST" --yolo
expect "refuses -a never" 2 "refused" "$HOST" -a never
expect "refuses the bypass" 2 "refused" "$HOST" --dangerously-bypass-approvals-and-sandbox
expect "refuses danger-full-access" 2 "refused" "$HOST" -s danger-full-access
expect "refuses --approve-for-me" 2 "refused" "$HOST" --approve-for-me

echo; echo "$pass passed, $fail failed"; [ $fail = 0 ]
