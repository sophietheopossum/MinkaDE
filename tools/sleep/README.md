# Sleep on the Zenbook

What keeps a suspend on this machine from hanging, and what records it. None of it is packaged: the
hooks are installed by hand, and the lid guard runs as a user unit from this directory.

- `98-minka-r8152-detach`, a sleep hook: it takes the Realtek 2.5G USB ethernet dongle (0bda:8156)
  off the bus across a sleep (resume hung with it attached), and while the dongle is attached it
  makes the sleep light (s2idle): deep sleep with it attached twice never woke, on 22/11/2026 and
  8/12/2026.
- `99-minka-resume-probe`, a sleep hook: it writes the displays' and the session's state to
  `/var/log/minka-resume-probe.log` before and after each sleep.
- `minka-lid-guard` and its user unit: while the dongle is attached a closed lid does not sleep. The
  laptop's speakers beep (`beep.wav`) so the dongle gets unplugged first, and unplugging it with the
  lid closed puts the machine to sleep at once. Its header says the rest. `test.sh` runs its decisions
  over scripted events and changes nothing.

Installing, the hooks as root (systemd reads sleep hooks only from `/usr/lib/systemd/system-sleep/`):

    sudo install -m 755 98-minka-r8152-detach 99-minka-resume-probe /usr/lib/systemd/system-sleep/
    cp minka-lid-guard.service ~/.config/systemd/user/
    systemctl --user daemon-reload
    systemctl --user enable --now minka-lid-guard

The beep was made with:

    ffmpeg -f lavfi -i "aevalsrc='0.95*sin(2*PI*t*if(between(mod(t,0.6),0.15,0.27),1568,2093))*(lt(mod(t,0.6),0.12)+between(mod(t,0.6),0.15,0.27)+between(mod(t,0.6),0.30,0.42))':d=1.8:s=48000" -c:a pcm_s16le beep.wav
