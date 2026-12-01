#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The end-to-end harness's driver, behind the `just e2e*` recipes
# (docs/testing-and-automation.md, "End-to-end Matrix tests"). Runs under sh:
# Git for Windows' sh on Windows, where the homeserver runs in the dedicated
# WSL2 distribution `kyubi-harness` (Q81), or a Linux shell, where it runs
# natively.
#
#   e2e.sh setup                 install the pinned tuwunel into the runtime
#   e2e.sh run [--tier T] [--server S] [--scenario N] [--keep]
#                                mock (T0), real (T1a) and gui (T1b) by default
#   e2e.sh up [--scenario N]     start and seed this worktree's live stack
#   e2e.sh down                  stop it
#
# `run` prints one line per tier, `RAN tier=... tests=N`, `SKIPPED tier=...
# reason=...` or `FAILED tier=... reason=...`, and writes the same to
# <target>/e2e/summary.json. A skipped tier is never reported as run.
set -eu

DISTRO=kyubi-harness
TUWUNEL=/opt/tuwunel/current/tuwunel
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
SEED="$TARGET/debug/kyubi-e2e-seed"

case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*) RUNTIME_KIND=wsl ;;
*) RUNTIME_KIND=native ;;
esac

die() {
    echo "e2e: $*" >&2
    exit 1
}

# A path under the repository as the runtime sees it: /mnt/<drive>/... in
# WSL, unchanged natively.
rt_path() {
    if [ "$RUNTIME_KIND" = wsl ]; then
        p=$(cygpath -m "$1")
        drive=$(printf '%s' "${p%%:*}" | tr 'A-Z' 'a-z')
        printf '/mnt/%s%s\n' "$drive" "${p#*:}"
    else
        printf '%s\n' "$1"
    fi
}

# Runs a harness script inside the runtime. In WSL it runs as root in the
# dedicated distribution, never the default one; MSYS_NO_PATHCONV stops Git
# Bash from rewriting the /mnt/... arguments.
in_rt() {
    script=$1
    shift
    if [ "$RUNTIME_KIND" = wsl ]; then
        MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -u root -- sh "$(rt_path "$script")" "$@"
    else
        sh "$script" "$@"
    fi
}

# Whether a homeserver runtime is present: the distribution with the pinned
# binary on Windows, the binary itself on Linux.
have_runtime() {
    if [ "$RUNTIME_KIND" = wsl ]; then
        command -v wsl.exe > /dev/null 2>&1 || return 1
        MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -u root -- test -x "$TUWUNEL" > /dev/null 2>&1
    else
        [ -x "$TUWUNEL" ]
    fi
}

random_hex() {
    od -An -N"$1" -tx1 /dev/urandom | tr -d ' \n'
}

build_seed() {
    cargo build -p kyubi-e2e --bin kyubi-e2e-seed --locked
}

# Waits until the homeserver answers from this side of the WSL boundary.
wait_reachable() {
    i=0
    until curl -fsS "$1/_matrix/client/versions" > /dev/null 2>&1; do
        i=$((i + 1))
        [ "$i" -lt 50 ] || return 1
        sleep 0.2
    done
}

cmd_setup() {
    if [ "$RUNTIME_KIND" = wsl ]; then
        command -v wsl.exe > /dev/null 2>&1 || die "wsl.exe is not available"
        wsl.exe -l -q | tr -d '\000\r' | grep -qx "$DISTRO" ||
            die "the WSL2 distribution $DISTRO does not exist; create it first (Q81)"
        in_rt "$HERE/install-tuwunel.sh"
    elif [ "$(id -u)" -eq 0 ]; then
        sh "$HERE/install-tuwunel.sh"
    else
        sudo sh "$HERE/install-tuwunel.sh"
    fi
}

# Starts tuwunel in <run-dir> on <port> and seeds it into <fixture>.
start_and_seed() {
    run_dir=$1
    port=$2
    run_id=$3
    scenario=$4
    fixture=$5
    token=$(random_hex 16)
    hs="http://127.0.0.1:$port"
    in_rt "$HERE/hs.sh" start "$run_dir" "$port" "$token" "$(rt_path "$ROOT/e2e/compose/tuwunel.toml")" ||
        return 1
    wait_reachable "$hs" || {
        echo "e2e: the homeserver is not reachable at $hs from this side" >&2
        return 1
    }
    "$SEED" seed --homeserver "$hs" --token "$token" --run-id "$run_id" \
        --scenario "$scenario" --out "$fixture"
}

cmd_up() {
    scenario=default
    while [ $# -gt 0 ]; do
        case "$1" in
        --scenario) scenario=$2; shift 2 ;;
        *) die "unknown argument to up: $1" ;;
        esac
    done
    have_runtime || die "no homeserver runtime; run \`just e2e-setup\`"
    build_seed
    port=$("$SEED" live-port)
    if curl -fsS "http://127.0.0.1:$port/_matrix/client/versions" > /dev/null 2>&1; then
        die "port $port is in use; if it is this worktree's stack, run \`just e2e-down\` first"
    fi
    fixture="$TARGET/e2e/fixture.json"
    start_and_seed "/tmp/kyubi-e2e-live-$port" "$port" "$(random_hex 4)" "$scenario" "$fixture" || {
        in_rt "$HERE/hs.sh" stop "/tmp/kyubi-e2e-live-$port" || true
        die "the live stack did not start"
    }
    echo "e2e: up on http://127.0.0.1:$port; fixture at $fixture"
}

cmd_down() {
    build_seed
    port=$("$SEED" live-port)
    if have_runtime; then
        in_rt "$HERE/hs.sh" stop "/tmp/kyubi-e2e-live-$port"
    fi
    rm -f "$TARGET/e2e/fixture.json"
    echo "e2e: down"
}

# --- run ---------------------------------------------------------------------

SUMMARY_ENTRIES=""
RAN=""
SKIPPED=""
FAILED=""

record() {
    # record <tier> <status> <detail-key> <detail-value> [<passed test names>]
    names=${5:-}
    entry="{\"tier\":\"$1\",\"status\":\"$2\",\"$3\":\"$4\"${names:+,\"passed\":\"$names\"}}"
    SUMMARY_ENTRIES="${SUMMARY_ENTRIES:+$SUMMARY_ENTRIES,}$entry"
    case "$2" in
    ran)
        RAN="${RAN:+$RAN,}$1"
        echo "RAN tier=$1 tests=$4${names:+ passed=$names}"
        ;;
    skipped)
        SKIPPED="${SKIPPED:+$SKIPPED,}$1"
        echo "SKIPPED tier=$1 reason=$4"
        ;;
    failed)
        FAILED="${FAILED:+$FAILED,}$1"
        echo "FAILED tier=$1 reason=$4"
        ;;
    esac
}

# Runs nextest and records the tier from its exit code and its count of tests
# run. A tier that ran no test is a failure, never a pass.
run_nextest() {
    tier=$1
    shift
    log="$TARGET/e2e/$tier.log"
    # No pipe into tee: plain sh has no pipefail, and the status must be
    # nextest's own.
    if cargo nextest run --locked "$@" > "$log" 2>&1; then
        status=0
    else
        status=1
    fi
    cat "$log"
    # nextest's last summary line: "Summary [ ... ] N tests run: ..."
    count=$(grep -o '[0-9][0-9]* tests\{0,1\} run' "$log" | tail -n 1 | cut -d' ' -f1)
    count=${count:-0}
    if [ "$status" -ne 0 ]; then
        record "$tier" failed reason tests-failed
    elif [ "$count" -eq 0 ]; then
        record "$tier" failed reason no-tests
    else
        # The names of the tests that passed, from nextest's PASS lines
        # ("PASS [ 0.1s] (1/5) <crate>::<binary> <test>"), so the output says
        # which tests ran, not only how many.
        names=$(grep -E '^ *PASS \[' "$log" | awk '{ print $NF }' | sort | paste -sd, -)
        record "$tier" ran tests "$count" "$names"
    fi
}

# Starts a fresh homeserver on a free port, seeds it, runs <tier>'s tests
# against it with the fixture in KYUBI_E2E_FIXTURE, and stops it. Every
# tier gets its own server and run ID, so no state crosses between tiers.
with_server() {
    tier=$1
    shift
    run_id=$(random_hex 4)
    run_dir="/tmp/kyubi-e2e-$run_id"
    fixture="$TARGET/e2e/runs/$run_id/fixture.json"
    build_seed
    port=$("$SEED" free-port)
    if start_and_seed "$run_dir" "$port" "$run_id" "$SCENARIO" "$fixture"; then
        KYUBI_E2E_FIXTURE=$fixture run_nextest "$tier" "$@"
    else
        record "$tier" failed reason harness-did-not-start
    fi
    mkdir -p "$TARGET/e2e/artifacts"
    in_rt "$HERE/hs.sh" log "$run_dir" > "$TARGET/e2e/artifacts/tuwunel-$run_id.log" 2>&1 || true
    if [ "$KEEP" = 1 ]; then
        echo "e2e: kept the server on http://127.0.0.1:$port (run dir $run_dir)"
    else
        in_rt "$HERE/hs.sh" stop "$run_dir" || true
    fi
}

# T1a: kyubi's actors and the peers, no window. real_keyring_q37 writes to
# the OS keyring; it runs only on purpose.
tier_real() {
    if ! have_runtime; then
        record real skipped reason no-homeserver-runtime
        return 0
    fi
    with_server real -p kyubi-e2e --run-ignored only \
        -E 'not binary(gui) & not test(real_keyring_q37)'
}

# T1b: the automation build in a live window, driven by kyubi-ctl. It
# needs a desktop: Windows has one; on Linux an X or Wayland display.
tier_gui() {
    if ! have_runtime; then
        record gui skipped reason no-homeserver-runtime
        return 0
    fi
    if [ "$RUNTIME_KIND" = native ] && [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
        record gui skipped reason no-display
        return 0
    fi
    # What `just automation-build` builds: kyubi with the endpoint under
    # the automation-dev profile, and kyubi-ctl, which starts it from there.
    if ! cargo build -p kyubi --features automation --profile automation-dev --locked ||
        ! cargo build -p kyubi-ctl --locked; then
        record gui failed reason automation-build-failed
        return 0
    fi
    exe=""
    case "$RUNTIME_KIND" in wsl) exe=.exe ;; esac
    mkdir -p "$TARGET/e2e/artifacts"
    KYUBI_E2E_CTL="$TARGET/debug/kyubi-ctl$exe" KYUBI_E2E_ARTIFACTS="$TARGET/e2e/artifacts" \
        with_server gui -p kyubi-e2e --run-ignored only -E 'binary(gui)'
    # Each run's instance is new, so `kyubi-ctl launch` left a shadow copy
    # of the binary (about 130 MB) named after it; the app has exited.
    rm -f "$TARGET/kyubi-ctl/run/kyubi-default-gui-$run_id$exe" || true
}

# T3: the network-leak harness, in-process (leak.sh). It records the tier
# from leak.sh's own RAN or FAILED line, which requires every clean run to
# pass and the injected direct request to be caught.
tier_leak() {
    log="$TARGET/e2e/leak.log"
    sh "$HERE/leak.sh" > "$log" 2>&1
    cat "$log"
    count=$(grep -o '^RAN tier=leak tests=[0-9]*' "$log" | cut -d= -f3)
    if [ -n "$count" ]; then
        record leak ran tests "$count"
    else
        record leak failed reason leak-test-failed
    fi
}

cmd_run() {
    TIERS=""
    SERVER=tuwunel
    SCENARIO=default
    KEEP=0
    while [ $# -gt 0 ]; do
        case "$1" in
        --tier) TIERS="$TIERS $2"; shift 2 ;;
        --server) SERVER=$2; shift 2 ;;
        --scenario) SCENARIO=$2; shift 2 ;;
        --keep) KEEP=1; shift ;;
        *) die "unknown argument to e2e: $1" ;;
        esac
    done
    # With no --tier, the run takes every tier that is built and reports
    # the others as skipped; a tier asked for by name that is not built fails.
    UNBUILT=""
    if [ -z "$TIERS" ]; then
        TIERS=" mock real gui leak"
        UNBUILT="oauth"
    fi
    case " $TIERS " in *" all "*) TIERS=" mock real gui oauth leak" ;; esac
    mkdir -p "$TARGET/e2e"
    rm -f "$TARGET/e2e/summary.json"

    for tier in $TIERS; do
        case "$tier" in
        mock)
            # T0: kyubi-e2e's in-process tests (not the ignored T1a ones).
            # The leak harness has its own tier.
            run_nextest mock -p kyubi-e2e -p kyubi-e2e-peer -E 'not binary(leak)'
            ;;
        real)
            if [ "$SERVER" != tuwunel ]; then
                record real failed reason "server-$SERVER-not-implemented"
            else
                tier_real
            fi
            ;;
        gui)
            if [ "$SERVER" != tuwunel ]; then
                record gui failed reason "server-$SERVER-not-implemented"
            else
                tier_gui
            fi
            ;;
        leak)
            tier_leak
            ;;
        oauth)
            record "$tier" failed reason not-implemented
            ;;
        *) die "unknown tier: $tier" ;;
        esac
    done
    for tier in $UNBUILT; do
        record "$tier" skipped reason not-built-yet
    done

    printf '{"server":"%s","scenario":"%s","ran":"%s","skipped":"%s","failed":"%s","tiers":[%s]}\n' \
        "$SERVER" "$SCENARIO" "$RAN" "$SKIPPED" "$FAILED" "$SUMMARY_ENTRIES" \
        > "$TARGET/e2e/summary.json"
    echo "e2e: ran=[$RAN] skipped=[$SKIPPED] failed=[$FAILED]; summary in $TARGET/e2e/summary.json"
    [ -z "$FAILED" ]
}

cmd=${1:-}
[ $# -gt 0 ] && shift
case "$cmd" in
setup) cmd_setup "$@" ;;
run) cmd_run "$@" ;;
up) cmd_up "$@" ;;
down) cmd_down "$@" ;;
*) die "usage: e2e.sh setup | run [--tier T] [--server S] [--scenario N] [--keep] | up [--scenario N] | down" ;;
esac
