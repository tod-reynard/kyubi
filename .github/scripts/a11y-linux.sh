#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The AT-SPI smoke test on a stock GitHub runner (Q89; also evidence for
# Q100): Xvfb with Mesa lavapipe, a session bus, at-spi-bus-launcher with
# org.a11y.Status IsEnabled set to true, and no Orca. It starts the
# automation build on the `empty` fixture and reports, in lines that begin
# "Q89:", which of these held:
#
#   window-did-not-start  kyubi-ctl launch failed (a Q100 answer, not Q89's)
#   tree-not-activated    the window runs, but accesskit_unix built no tree
#   tree-root-only        GPUI built a tree, the AT-SPI tree has no workspace
#   populated             the OS tree holds kyubi's workspace and its regions
#
# The last line is "Q89-RESULT <one of those>". The script exits 0 only for
# "populated"; then `just e2e --tier a11y` runs the smoke test proper.
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
CTL="$ROOT/target/debug/kyubi-ctl"
INSTANCE="ci-$$"

result() {
    echo "Q89-RESULT $1"
    "$CTL" --fixture empty --instance "$INSTANCE" shutdown >/dev/null 2>&1 || true
    if [ "$1" = populated ]; then exit 0; else exit 1; fi
}

export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d)
chmod 700 "$XDG_RUNTIME_DIR"

Xvfb :99 -screen 0 1280x800x24 -nolisten tcp &
export DISPLAY=:99
sleep 2

# A session bus for this shell and everything it starts.
eval "$(dbus-launch --sh-syntax)"
echo "Q89: session bus at ${DBUS_SESSION_BUS_ADDRESS%%,*}"

launcher=""
for candidate in /usr/libexec/at-spi-bus-launcher /usr/lib/at-spi2-core/at-spi-bus-launcher; do
    if [ -x "$candidate" ]; then launcher=$candidate; fi
done
if [ -z "$launcher" ]; then
    echo "Q89: at-spi-bus-launcher is not installed"
    result tree-not-activated
fi
"$launcher" --launch-immediately &
sleep 2

gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
    --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled '<true>' \
    || echo "Q89: setting IsEnabled failed"
echo "Q89: IsEnabled reads back $(gdbus call --session --dest org.a11y.Bus \
    --object-path /org/a11y/bus --method org.freedesktop.DBus.Properties.Get \
    org.a11y.Status IsEnabled 2>&1)"
echo "Q89: a11y bus address $(gdbus call --session --dest org.a11y.Bus \
    --object-path /org/a11y/bus --method org.a11y.Bus.GetAddress 2>&1 | cut -c1-60)"
echo "Q89: orca running: $(pgrep -x orca >/dev/null && echo yes || echo no)"

if ! launched=$("$CTL" --fixture empty --instance "$INSTANCE" launch --window shown --timeout 120); then
    echo "Q89: launch said $launched"
    root=$(find "${XDG_DATA_HOME:-$HOME/.local/share}/kyubi-ctl" -path "*empty-$INSTANCE*" -name launch-stderr.log 2>/dev/null | head -n 1)
    [ -n "$root" ] && sed 's/^/Q89: app stderr: /' "$root" | tail -n 40
    result window-did-not-start
fi
echo "Q89: launch said $launched"

dump=$("$CTL" --fixture empty --instance "$INSTANCE" a11y dump --timeout 30s)
status=$?
echo "Q89: a11y dump exit $status, $(printf '%s' "$dump" | cut -c1-200)"
if [ $status -ne 0 ]; then
    result tree-not-activated
fi

find_out=$("$CTL" --fixture empty --instance "$INSTANCE" a11y find '[name="Centre"]' --timeout 30s)
status=$?
echo "Q89: a11y find [name=\"Centre\"] exit $status, $(printf '%s' "$find_out" | cut -c1-300)"
if [ $status -ne 0 ] || ! printf '%s' "$find_out" | grep -q '"count":1'; then
    result tree-root-only
fi
result populated
