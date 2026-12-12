#!/usr/bin/env bash
# Lay out everything MinkaDE installs, under DEST/usr, from this checkout.
#
# Usage: packaging/stage-usr.sh DEST [MINKA]
#
# MINKA is MinkaDE's one binary (default: target/release/minka, as the
# minkade package builds it). This is the one description of the installed
# layout: MinkaPKG/minkade's package() runs it into $pkgdir.
#
#   /usr/bin/minka                  the binary: compositor, portal, satellite, apps
#   /usr/bin/<name>                 a link to it for every name it answers to
#                                   (`minka --names`), except these two:
#   /usr/bin/minkamon               MinkaMon's launcher, which execs
#                                   minka-keep --once to log its output
#   /usr/lib/minka/xwayland-satellite
#                                   out of PATH, so it never shadows a distro
#                                   xwayland-satellite (minka-session and
#                                   shojiwm-env.fish point ShojiWM at it)
#   /usr/bin/minka-session, /usr/share/wayland-sessions/minka.desktop
#   /usr/lib/minka/minka-keep       the launcher that logs a session app's
#                                   output and restarts it if it dies (the
#                                   session config starts MinkaShot's daemon
#                                   through it, the shell's and MinkaMon's
#                                   launchers installed here exec it, and
#                                   MinkaConf's and MinkaLedger's desktop
#                                   entries run it with --once, which only
#                                   logs)
#   /usr/share/minka/shojiwm        the compositor's shaders and icons, read
#                                   once the checkout it was built from is gone
#   /usr/share/minka/<App>          the shell's and MinkaMon's assets (and the
#                                   shell's scripts and launcher). No QML is
#                                   installed: the last tree, MinkaLedger's
#                                   window with its own copies of Proustite
#                                   and MinkaLink, left on 12/12/2026, when
#                                   the start menu's entry went over to the
#                                   Rust window
#   the portal backend's D-Bus, portal and systemd files, MinkaSyu's units,
#   MinkaThermal's unit, and the apps' desktop entries.
set -euo pipefail

DEST="${1:?usage: packaging/stage-usr.sh DEST [MINKA]}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MINKA="${2:-$REPO_ROOT/target/release/minka}"
DEST="$(mkdir -p "$DEST" && cd "$DEST" && pwd)"
cd "$REPO_ROOT"

[[ -x "$MINKA" ]] || { echo "stage-usr.sh: no minka binary at $MINKA" >&2; exit 1; }
mapfile -t NAMES < <("$MINKA" --names)
[[ ${#NAMES[@]} -gt 0 ]] || { echo "stage-usr.sh: $MINKA --names listed nothing" >&2; exit 1; }

USR="$DEST/usr"
SHARE="$USR/share/minka"
# Tree copies never carry VCS state, IDE state or cargo's builds.
EXCLUDES=(--exclude .git --exclude .idea --exclude target)

echo ">> the binary and its names"
install -Dm755 "$MINKA" "$USR/bin/minka"
install -d "$USR/lib/minka"
for name in "${NAMES[@]}"; do
    case "$name" in
        minkamon) ;;
        xwayland-satellite) ln -sfn ../../bin/minka "$USR/lib/minka/xwayland-satellite" ;;
        *) ln -sfn minka "$USR/bin/$name" ;;
    esac
done
install -Dm755 MinkaMon/dist/minkamon "$USR/bin/minkamon"

echo ">> session"
install -Dm755 packaging/minka-session "$USR/bin/minka-session"
install -Dm755 packaging/minka-keep "$USR/lib/minka/minka-keep"
install -Dm644 packaging/minka.desktop "$USR/share/wayland-sessions/minka.desktop"

echo ">> compositor assets"
ASSET_ROOT=ShojiWM/src/shojiwm_rs/examples/default_config/assets
install -d "$SHARE/shojiwm"
(cd "$ASSET_ROOT" && cp --parents shaders/*.frag icons/*.svg "$SHARE/shojiwm/")

echo ">> app trees"
# The shell's and MinkaMon's trees now hold only what the Rust apps read at
# run time (assets/, the shell's scripts/). MinkaShot, MinkaConf and
# MinkaLedger have no tree: their Rust reads nothing from here. MinkaConf's
# QML tree was deleted on 5/12/2026, and MinkaLedger's (ui/) has not been
# installed since 12/12/2026. dist/ is left out (what is needed from it is
# installed below, the two's desktop entries too), and so is the Rust of the
# apps that are in minka. Anchored patterns: each tree's own top level only.
RUST=(--exclude '/*/src' --exclude '/*/sampler-rs' --exclude '/*/Cargo.toml' --exclude '/*/build.rs')
# Nor the notes for coding agents at the top of each tree, which are for the
# checkout.
NOTES=(--exclude '/*/AGENTS.md' --exclude '/*/CLAUDE.md')
rsync -a "${EXCLUDES[@]}" "${RUST[@]}" "${NOTES[@]}" --exclude '/*/dist' \
    MinkaShell MinkaMon "$SHARE/"
install -Dm755 MinkaShell/dist/minkashell "$SHARE/MinkaShell/dist/minkashell"

echo ">> desktop entries, units, portal"
APPS="$USR/share/applications"
install -Dm644 MinkaConf/dist/MinkaConf.desktop "$APPS/MinkaConf.desktop"
install -Dm644 MinkaMon/dist/MinkaMon.desktop "$APPS/MinkaMon.desktop"
install -Dm644 MinkaLedger/dist/MinkaLedger.desktop "$APPS/MinkaLedger.desktop"
install -Dm644 MinkaSyu/dist/minka-syu.desktop "$APPS/minka-syu.desktop"
install -Dm644 MinkaThermal/dist/minka-thermal.desktop "$APPS/minka-thermal.desktop"
UNITS="$USR/lib/systemd/user"
install -Dm644 MinkaSyu/dist/minka-syu-check.service "$UNITS/minka-syu-check.service"
install -Dm644 MinkaSyu/dist/minka-syu-check.timer "$UNITS/minka-syu-check.timer"
install -Dm644 MinkaThermal/dist/minka-thermal.service "$UNITS/minka-thermal.service"
install -Dm644 ShojiWM/dist/xdg-desktop-portal-shojiwm.service "$UNITS/xdg-desktop-portal-shojiwm.service"
install -Dm644 ShojiWM/dist/shojiwm.portal "$USR/share/xdg-desktop-portal/portals/shojiwm.portal"
install -Dm644 ShojiWM/dist/org.freedesktop.impl.portal.desktop.shojiwm.service \
    "$USR/share/dbus-1/services/org.freedesktop.impl.portal.desktop.shojiwm.service"
install -Dm644 MinkaSyu/README.md "$USR/share/doc/minkade/MinkaSyu.md"
