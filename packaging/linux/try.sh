#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Try the AppImage on a clean machine (D800): install the version before,
# start it, use it, update it, remove it, and look at what each step left.
#
#   try.sh OLD.AppImage NEW.AppImage
#
# packages.yml runs it as root in a new container of each distribution; it
# installs what any desktop there has (a display server, a Vulkan driver, a
# font) and nothing kyubi asks for by name, then goes on as a new user.
set -eu

fail() { echo "try: FAILED: $1" >&2; exit 1; }
ok() { echo "try: ok: $1"; }

as_root() {
    if command -v apt-get >/dev/null; then
        export DEBIAN_FRONTEND=noninteractive
        apt-get -qq update >/dev/null
        apt-get -qq install -y --no-install-recommends xvfb xdotool x11-utils xkb-data \
            mesa-vulkan-drivers libvulkan1 fontconfig fonts-dejavu-core desktop-file-utils \
            dbus dbus-daemon gnome-keyring >/dev/null
    elif command -v dnf >/dev/null; then
        dnf -q -y install xorg-x11-server-Xvfb xdotool xprop mesa-vulkan-drivers vulkan-loader \
            fontconfig dejavu-sans-fonts desktop-file-utils findutils diffutils procps-ng \
            util-linux dbus-daemon gnome-keyring >/dev/null
    elif command -v zypper >/dev/null; then
        zypper -q -n install xorg-x11-server-Xvfb xdotool xprop Mesa-vulkan-device-select \
            libvulkan_lvp libvulkan1 fontconfig dejavu-fonts desktop-file-utils findutils diffutils \
            dbus-1-daemon gnome-keyring >/dev/null
    elif command -v pacman >/dev/null; then
        pacman -Syu --noconfirm --quiet xorg-server-xvfb xdotool xorg-xprop vulkan-swrast \
            vulkan-icd-loader fontconfig ttf-dejavu desktop-file-utils diffutils \
            dbus gnome-keyring >/dev/null
    else
        fail "no package manager known here"
    fi
    useradd -m tester
    cp "$1" /home/tester/old.AppImage
    cp "$2" /home/tester/new.AppImage
    cp "$0" /home/tester/try.sh
    chown tester /home/tester/*
    # A new login: none of root's variables.
    exec su - tester -c "dbus-run-session -- sh ./try.sh"
}

home_files() { (cd "$HOME" && find . -mindepth 1 | sort); }

# Start the program given, wait for its window, and close it.
starts() {
    what=$1
    shift
    "$@" >"$HOME/out.log" 2>&1 &
    pid=$!
    seen=
    for _ in $(seq 60); do
        if seen=$(xdotool search --onlyvisible --name '^Kyubi' 2>/dev/null) && [ -n "$seen" ]; then break; fi
        kill -0 "$pid" 2>/dev/null || { cat "$HOME/out.log"; fail "$what ended before it had a window"; }
        sleep 1
    done
    [ -n "$seen" ] || { cat "$HOME/out.log"; fail "$what showed no window in a minute"; }
    ok "$what shows its window ($(xprop -id "${seen%%
*}" WM_CLASS))"
    sleep 2
    kill -0 "$pid" 2>/dev/null || { cat "$HOME/out.log"; fail "$what ended by itself"; }
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    rm -f "$HOME/out.log"
}

as_user() {
    cd "$HOME"
    # A container has no FUSE; a desktop's AppImage mounts itself instead.
    [ -e /dev/fuse ] || export APPIMAGE_EXTRACT_AND_RUN=1
    export XDG_RUNTIME_DIR="$HOME/run"
    mkdir -m 700 run
    # The keyring of a desktop, opened as a login opens it.
    printf 'pass' | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1
    Xvfb -displayfd 3 -screen 0 1280x800x24 -nolisten tcp 3>display >/dev/null 2>&1 &
    display=$!
    sleep 3
    DISPLAY=:$(cat display)
    export DISPLAY
    app=$HOME/.local/share/kyubi-app
    entry=$HOME/.local/share/applications/kyubi.desktop

    home_files >before
    ./old.AppImage --install
    for library in "$app/kyubi" "$app/kyubi-decoder" "$app/kyubi-player" "$app/kyubi-tor" "$app"/lib/*; do
        ! ldd "$library" | grep 'not found' || fail "$library lacks a library"
    done
    ok "installed, and every library is found"
    desktop-file-validate "$entry" || fail "the menu entry is not valid"
    [ "$(grep -c "^Exec=.*$app/kyubi" "$entry")" = "$(grep -c '^Exec=' "$entry")" ] ||
        fail "the icon's menu starts another program"
    grep -q "^Exec=.*$app/kyubi\"\{0,1\} --choose-profile$" "$entry" || fail "the icon's menu cannot choose a profile"
    [ "$(sed -n 's/^TryExec=//p' "$entry")" = "$app/kyubi" ] || fail "the menu entry names another program"
    [ -f "$HOME/.local/share/icons/hicolor/256x256/apps/kyubi.png" ] || fail "there is no icon"
    [ "$("$HOME/.local/bin/kyubi" config path 2>&1 | grep -c kyubi)" -gt 0 ] || fail "kyubi does not run from its link"
    ok "the menu entry, the icon and the command are there"

    # The Tor helper says where it listens before it needs a network.
    (sleep 3) | "$app/kyubi-tor" --state-dir "$HOME/t/s" --cache-dir "$HOME/t/c" --port-hint 0 \
        2>/dev/null >tor.log || true
    grep -q '"type":"listening"' tor.log || fail "the Tor helper does not start"
    rm -rf t tor.log
    ok "the Tor helper starts"

    # The decoder says its version, and that it can reach nothing (D850).
    hello=$("$app/kyubi-decoder" </dev/null | od -An -tx1 | tr -d ' \n')
    case $hello in
    ????????00) ;;
    *) fail "the decoder of received pictures says '$hello'" ;;
    esac
    ok "the decoder of received pictures starts and can reach nothing"

    # As the menu starts it.
    starts "the version before" sh -c "exec $(sed -n 's/^Exec=//p' "$entry" | head -n 1)"
    data=$HOME/.local/share/kyubi
    mkdir -p "$data"
    mkdir -p "$HOME/.config/kyubi"
    echo '{ "appearance.colours.mode": "dark" }' >"$HOME/.config/kyubi/settings.jsonc"
    echo mine >"$data/of-the-user"
    (cd "$HOME" && find .config/kyubi .local/share/kyubi -type f -exec sha256sum {} + | sort) >kept
    echo "try: the user's files: $(cut -c67- kept | tr '\n' ' ')"
    first=$(cat "$app/commit")

    # Update it while it runs: the running one keeps its files.
    "$app/kyubi" >running.log 2>&1 &
    running=$!
    sleep 5
    kill -0 "$running" || { cat running.log; fail "kyubi ended by itself"; }
    ./new.AppImage --install
    sleep 1
    kill -0 "$running" || { cat running.log; fail "the running kyubi ended when its files were replaced"; }
    rm -f running.log
    kill "$running"
    wait "$running" 2>/dev/null || true
    [ "$(cat "$app/commit")" != "$first" ] || fail "the update left the version before"
    [ ! -e "$app.old" ] && [ ! -e "$app.new" ] || fail "the update left a copy behind"
    sha256sum -c kept >/dev/null || fail "the update changed the user's data"
    ok "updated over the version before, and the user's data is as it was"
    starts "the new version" "$app/kyubi"

    "$app/setup" --remove
    [ -f "$data/of-the-user" ] && [ -f "$HOME/.config/kyubi/settings.jsonc" ] || fail "removing took the user's data"
    # The socket that a second start hands links to is of the session, not of the
    # installation: `starts` ended kyubi by a signal, which leaves it, and only
    # here is the session's folder in the home folder.
    left=$(home_files | grep -E 'kyubi' | grep -vE '^\./\.(config|cache|local/share)/kyubi(/|$)' |
        grep -vE '^\./run/kyubi-[0-9a-f]+\.sock$' || true)
    [ -z "$left" ] || { echo "$left"; fail "removing left files"; }
    ok "removed; the user's data stays"

    starts "the AppImage without installing it" ./new.AppImage
    kill "$display"
    echo "try: passed on $(. /etc/os-release && echo "$PRETTY_NAME")"
}

if [ "$(id -u)" = 0 ]; then as_root "$@"; else as_user; fi
