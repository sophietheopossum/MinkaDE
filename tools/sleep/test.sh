#!/bin/bash
# The lid guard's decisions over scripted events (minka-lid-guard --dry-run), against test.expected.
# Prints the difference and exits 1 when they differ. Changes nothing on the machine.
set -u
here=$(dirname "$(readlink -f "$0")")
t() { echo "== $1"; "$here/minka-lid-guard" --dry-run; }
{
t "dongle in, lid closed, not docked: beep, then light sleep after the grace" <<'E'
usb 1
lid 1
timer 2 closed
timer 2 grace
timer 2 nudge
E
t "lid opened before the beep: nothing" <<'E'
usb 1
lid 1
lid 0
timer 2 closed
E
t "dongle pulled while the lid is closed: let go, nudge" <<'E'
usb 1
lid 1
timer 2 closed
usb 0
timer 2 grace
timer 3 nudge
E
t "logind sleeps by itself after the dongle is pulled: the nudge is stale" <<'E'
usb 1
lid 1
timer 2 closed
usb 0
sleep 1
timer 3 nudge
E
t "docked (TV, clamshell): no beep" <<'E'
docked 1
usb 1
lid 1
timer 2 closed
E
t "hook not updated: no light sleep, stays awake" <<'E'
hook 0
usb 1
lid 1
timer 2 closed
timer 2 grace
E
t "fallback let go, then the lid opens: hold again" <<'E'
usb 1
lid 1
timer 2 closed
timer 2 grace
lid 0
timer 2 nudge
E
t "light sleep: the hook takes the dongle off the bus, then it comes back after waking" <<'E'
usb 1
lid 1
timer 2 closed
timer 2 grace
sleep 1
usb 0
usb 1
sleep 0
lid 0
E
t "dongle pulled during sleep: let go on waking" <<'E'
usb 1
sleep 1
usb 0
sleep 0
E
t "no dongle: lid closes, nothing" <<'E'
lid 1
timer 1 closed
E
} 2>&1 | diff -u "$here/test.expected" - && echo "lid guard: every scenario as expected"
