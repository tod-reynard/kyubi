#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The Orca spike (Q131): does Orca announce the selected timeline row as `k`
# and `j` move it, as NVDA does (Q11, 2026-12-03), and what does Orca's flat
# review reach of a feed whose rows outside the overdraw are not in the tree?
#
# Xvfb with openbox, so the window is activated as on a desktop (Orca takes
# focus events only from a window with the `active` state), a session bus,
# at-spi-bus-launcher, and Orca 50 with its debug log. Orca logs every
# utterance as "SPEECH OUTPUT: '...'" whether or not a synthesizer runs
# (orca 50.3, src/orca/speech.py, `_speak`), so no speech-dispatcher is
# needed. Flat review is driven through Orca's D-Bus remote controller
# (org.gnome.Orca.Service, module FlatReviewPresenter), so no key has to
# reach Orca through the X server.
#
# The app runs the `rooms` scenario's `history` room, 500 synthetic messages
# "history message 1" to "history message 500", as `kyubi-a`. The live
# stack must be up (`just e2e-up --scenario rooms`) and the automation build
# made. Lines that begin "Q131:" report each step; the last line is
# "Q131-RESULT <outcome>", one of
#
#   orca-did-not-start  Orca's D-Bus service never appeared
#   control-silent      Orca did not log its own PresentMessage control
#   window-not-ready    the app, the login or the room did not come up
#   window-not-active   Orca never took the app's window as active
#   rows-silent         the window was active and the steps logged no row
#   rows-announced      Orca spoke the newly selected row after the steps
#
# Only the last two answer Q131. A run that reaches any result exits 0: the
# spike is not a gate, and its log is the evidence. Orca's debug log and the
# extracted speech go to target/orca/ for the workflow's artifact.
set -uo pipefail

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
CTL="$ROOT/target/debug/kyubi-ctl"
OUT="$ROOT/target/orca"
mkdir -p "$OUT"
ORCA_LOG="$OUT/orca-debug.log"
SPEECH="$OUT/speech.txt"
STEPS=12

ctl() { "$CTL" --fixture rooms --instance orca "$@"; }

orca_pid=""
result() {
    echo "Q131-RESULT $1"
    ctl shutdown >/dev/null 2>&1 || true
    [ -n "$orca_pid" ] && kill "$orca_pid" 2>/dev/null
    grep -o "SPEECH OUTPUT: '.*'" "$ORCA_LOG" > "$SPEECH" 2>/dev/null || true
    exit 0
}

# The utterances Orca has logged so far, one per line.
speech_lines() {
    local n
    n=$(grep -o "SPEECH OUTPUT: '[^']*'" "$ORCA_LOG" 2>/dev/null | wc -l)
    echo "${n:-0}"
}
# The utterances after line `$1` of the speech, without their voice suffix.
# Not to be piped into `grep -q`: it leaves at the first match, and with
# pipefail a match can then count as none (B1554).
speech_since() {
    grep -o "SPEECH OUTPUT: '[^']*'" "$ORCA_LOG" | tail -n +"$(($1 + 1))" \
        | sed "s/^SPEECH OUTPUT: //"
}

module() {
    gdbus call --session --dest org.gnome.Orca.Service \
        --object-path "/org/gnome/Orca/Service/$1" \
        --method org.gnome.Orca.Module.ExecuteCommand "$2" true >/dev/null 2>&1
}

export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d)
chmod 700 "$XDG_RUNTIME_DIR"
export XDG_SESSION_TYPE=x11
export GSETTINGS_BACKEND=memory

Xvfb :96 -screen 0 1280x800x24 -nolisten tcp &
export DISPLAY=:96
sleep 2
eval "$(dbus-launch --sh-syntax)"
openbox >/dev/null 2>&1 &
/usr/libexec/at-spi-bus-launcher --launch-immediately &
sleep 2
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
    --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled '<true>' >/dev/null
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus \
    --method org.freedesktop.DBus.Properties.Set org.a11y.Status ScreenReaderEnabled '<true>' >/dev/null

echo "Q131: $(orca --version 2>&1 | head -n 1)"
# Orca writes its debug file without flushing it (orca 50.3,
# src/orca/debug.py, `_print_text`), so a step's speech would sit in the
# buffer when it is read. A sitecustomize opens that one file line-buffered.
mkdir -p "$OUT/pyhook"
cat > "$OUT/pyhook/sitecustomize.py" <<'EOF'
import builtins
import os

_open = builtins.open
_log = os.environ.get("ORCA_SPIKE_LOG")


def _line_buffered(file, mode="r", *args, **kwargs):
    if _log and file == _log and "w" in mode and not args and "buffering" not in kwargs:
        kwargs["buffering"] = 1
    return _open(file, mode, *args, **kwargs)


builtins.open = _line_buffered
EOF
ORCA_SPIKE_LOG="$ORCA_LOG" PYTHONPATH="$OUT/pyhook" orca --replace --debug-file "$ORCA_LOG" >"$OUT/orca-stdout.log" 2>&1 &
orca_pid=$!
up=no
for _ in $(seq 1 60); do
    if gdbus call --session --dest org.gnome.Orca.Service --object-path /org/gnome/Orca/Service \
        --method org.gnome.Orca.Service.GetVersion >/dev/null 2>&1; then
        up=yes
        break
    fi
    sleep 0.5
done
if [ "$up" != yes ]; then
    tail -n 20 "$OUT/orca-stdout.log" | sed 's/^/Q131: orca stdout: /'
    result orca-did-not-start
fi
echo "Q131: Orca's D-Bus service is up"

# The control: Orca's own message must reach its speech log.
before=$(speech_lines)
gdbus call --session --dest org.gnome.Orca.Service --object-path /org/gnome/Orca/Service \
    --method org.gnome.Orca.Service.PresentMessage "orca control message" >/dev/null
heard=no
for _ in $(seq 1 10); do
    sleep 0.5
    if grep -q "orca control message" <<<"$(speech_since "$before")"; then
        heard=yes
        break
    fi
done
[ "$heard" = yes ] || result control-silent
echo "Q131: the control message was logged as speech"
gdbus call --session --dest org.gnome.Orca.Service \
    --object-path /org/gnome/Orca/Service/FlatReviewPresenter \
    --method org.gnome.Orca.Module.ListCommands 2>&1 | tr ',' '\n' | grep -o "'[A-Za-z]*'" \
    | tr '\n' ' ' | sed 's/^/Q131: flat review commands: /'
echo

# The app, logged in, with the `history` room open and its timeline focused.
if ! launched=$(ctl launch --window shown --timeout 120); then
    echo "Q131: launch said $launched"
    result window-not-ready
fi
if ! login=$(ctl fixture login kyubi-a --timeout 120s); then
    echo "Q131: login said $login"
    result window-not-ready
fi
ctl wait account acct:1 syncing --timeout 90s >/dev/null || result window-not-ready
ctl do workspace::OpenNavigator >/dev/null
ctl do navigator::BrowseAccount '{"account":1}' >/dev/null
selected=""
for _ in $(seq 1 60); do
    selected=$(ctl snapshot --unredacted | jq -r '[.. | objects | select(.kind? == "navigator")
        | .entries[]? | select(.selected == true) | .name] | first // ""')
    [ "$selected" = history ] && break
    names=$(ctl snapshot --unredacted | jq -r '[.. | objects | select(.kind? == "navigator")
        | .entries[]?.name] | join(",")')
    case ",$names," in
        *,history,*) ctl do navigator::SelectNext >/dev/null ;;
        *) sleep 1 ;;
    esac
done
if [ "$selected" != history ]; then
    echo "Q131: the navigator lists [$names]"
    result window-not-ready
fi
ctl do navigator::OpenTab >/dev/null

# The focused panel's timeline model, once it is `history`'s and has rows.
timeline() {
    ctl snapshot --unredacted | jq -c '.focus_panel as $f
        | [.. | objects | select(has("model") and .id? == $f) | .model
           | select(.kind == "timeline")] | first // {}'
}
model="{}"
for _ in $(seq 1 60); do
    model=$(timeline)
    if [ "$(printf '%s' "$model" | jq -r '.room_name // ""')" = history ] \
        && [ "$(printf '%s' "$model" | jq '.rows | length')" -ge 20 ]; then
        break
    fi
    ctl do tab_group::FocusNext >/dev/null 2>&1 || true
    sleep 1
done
if [ "$(printf '%s' "$model" | jq -r '.room_name // ""')" != history ]; then
    result window-not-ready
fi
echo "Q131: the history timeline is focused with $(printf '%s' "$model" | jq '.rows | length') rows loaded"
echo "Q131: a row's fields: $(printf '%s' "$model" | jq -c '.rows[0] | keys'), selected $(printf '%s' "$model" | jq -c '.selected')"

# Did Orca ever take the app's window as active?
requests() { grep "FOCUS MANAGER: Request to set active window to" "$ORCA_LOG" | grep -v "window to None"; }
active=$(requests | wc -l)
echo "Q131: Orca was asked to set an active window $active times; the last: $(requests | tail -n 1 | cut -c1-200)"

# Stepping: each `k` then each `j` through the real keymap, judged by
# whether the speech Orca logged after the step names the selected row.
announced=0
steps=0
step() {
    local key=$1 before text said
    before=$(speech_lines)
    ctl keys "$key" >/dev/null
    sleep 1
    model=$(timeline)
    text=$(printf '%s' "$model" | jq -r '.selected as $s | [.rows[] | select(.ref == $s) | .text]
        | first // ""')
    said=$(speech_since "$before" | tr '\n' '|' | cut -c1-240)
    steps=$((steps + 1))
    if [ -n "$text" ] && grep -qF "$text" <<<"$(speech_since "$before")"; then
        announced=$((announced + 1))
        echo "Q131: $key -> [$text] announced: $said"
    else
        echo "Q131: $key -> [$text] not announced: $said"
    fi
}
for _ in $(seq 1 "$STEPS"); do step k; done
for _ in $(seq 1 3); do step j; done
echo "Q131: $announced of $steps steps announced the selected row"

# The OS tree's rows against the loaded set.
loaded=$(printf '%s' "$model" | jq '.rows | length')
articles=$(ctl a11y dump --timeout 30s | jq '[.tree.nodes[]? | select(.aria.role == "Article")] | length')
echo "Q131: $loaded rows loaded, $articles Article nodes in the tree"

# Flat review from the top of the window, line by line.
before=$(speech_lines)
module FlatReviewPresenter ToggleFlatReviewMode
module FlatReviewPresenter GoHome
for _ in $(seq 1 200); do module FlatReviewPresenter GoNextLine; done
sleep 1
reviewed=$(speech_since "$before" | grep -o "history message [0-9]*" | sort -u | wc -l)
echo "Q131: flat review spoke $(speech_since "$before" | wc -l) utterances naming $reviewed distinct rows"
speech_since "$before" | head -n 40 | sed 's/^/Q131: flat review: /'
module FlatReviewPresenter ToggleFlatReviewMode

active=$(requests | wc -l)
if [ "$active" -eq 0 ] && [ "$announced" -eq 0 ]; then
    result window-not-active
fi
if [ "$announced" -eq 0 ]; then
    result rows-silent
fi
result rows-announced
