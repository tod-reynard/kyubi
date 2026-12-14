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
#   e2e.sh setup [--no-tor]      install the pinned tuwunel, tor and chutney into
#                                the runtime; tuwunel alone with --no-tor
#   e2e.sh run [--tier T] [--server S] [--scenario N] [--keep]
#                                mock (T0), real (T1a), gui (T1b), a11y, leak (T3) and
#                                tor (the private Tor network) by default;
#                                tor-live (the public Tor network) and gui-order
#                                (two T1b tests in the other order) only when named
#   e2e.sh up [--scenario N] [--fetched]
#                                start and seed this worktree's live stack
#   e2e.sh down [--fetched]      stop it
#
# `run` prints one line per tier, `RAN tier=... tests=N`, `SKIPPED tier=...
# reason=...` or `FAILED tier=... reason=...`, and writes the same to
# <target>/e2e/summary.json. A skipped tier is never reported as run. Each
# tier that runs nextest leaves its JUnit report in <target>/e2e/junit/<tier>.xml.
#
# --scenario names e2e/scenarios/<N>.toml (default: `default`), which the
# seeder makes on each tier's homeserver or on the live stack.
#
# With --fetched, `up` and `down` build nothing: they run the seeder that
# `just ctl-fetch` put in <target>/kyubi-ctl/bin/dev/ from a CI build.
#
# KYUBI_HARNESS_DISTRO names another WSL distribution than `kyubi-harness`;
# the Windows gui job in CI uses the one setup-wsl installs.
set -eu

DISTRO=${KYUBI_HARNESS_DISTRO:-kyubi-harness}
TUWUNEL=/opt/tuwunel/current/tuwunel
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
SEED="$TARGET/debug/kyubi-e2e-seed"
TOR_TARGET=${CARGO_TARGET_DIR:-$ROOT/tor/target}
CHUTNEY=/opt/chutney/venv/bin/chutney
# nextest writes the `e2e` profile's JUnit report under the workspace's own
# target/nextest/, whatever CARGO_TARGET_DIR says (its store directory is
# relative to the workspace root; seen with nextest 0.9.152 on 2026-12-13).
JUNIT="$ROOT/target/nextest/e2e/junit.xml"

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

# Whether the private Tor network's pieces are installed: tor and chutney.
have_tor_runtime() {
    if [ "$RUNTIME_KIND" = wsl ]; then
        MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -u root -- sh -c "test -x $CHUTNEY && command -v tor" > /dev/null 2>&1
    else
        [ -x "$CHUTNEY" ] && command -v tor > /dev/null 2>&1
    fi
}

# Whether the WSL distribution's clock runs further behind Windows' than
# NT-16 allows. The homeserver stamps each event with the distribution's
# time and the app starts its session on Windows' time, and the core holds
# back an event more than START_ALLOWANCE_MS older than the session's
# start (kyubi-core's notify/report.rs, read from the source so the two
# never differ), so a peer's fresh message would never notify and the T1b
# notification steps would fail without saying why. Natively both sides
# read one clock. The distribution is read second, so the time `wsl.exe`
# takes to start only shrinks the measured lag. Prints the lag when it is
# too large.
clock_behind() {
    [ "$RUNTIME_KIND" = wsl ] || return 1
    allowance_ms=$(sed -n 's/^pub const START_ALLOWANCE_MS: u64 = \([0-9_]*\);$/\1/p' \
        "$ROOT/crates/kyubi-core/src/notify/report.rs" | tr -d _)
    case "$allowance_ms" in
    '' | *[!0-9]*) die "START_ALLOWANCE_MS was not found in kyubi-core's notify/report.rs" ;;
    esac
    host=$(date +%s)
    rt=$(MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -u root -- date +%s | tr -d '\r')
    case "$rt" in
    '' | *[!0-9]*)
        echo "e2e: could not read the clock of $DISTRO; the clock check is skipped" >&2
        return 1
        ;;
    esac
    behind=$((host - rt))
    if [ "$behind" -gt $((allowance_ms / 1000)) ]; then
        echo "e2e: $DISTRO's clock is ${behind}s behind Windows', more than the $((allowance_ms / 1000))s NT-16 allows; sync it (wsl.exe -d $DISTRO -u root -- hwclock -s)" >&2
        return 0
    fi
    return 1
}

# Prints a file inside the runtime.
rt_cat() {
    if [ "$RUNTIME_KIND" = wsl ]; then
        MSYS_NO_PATHCONV=1 wsl.exe -d "$DISTRO" -u root -- cat "$1"
    else
        cat "$1"
    fi
}

# A path as the test process sees it: C:/... on Windows.
host_path() {
    if [ "$RUNTIME_KIND" = wsl ]; then cygpath -m "$1"; else printf '%s\n' "$1"; fi
}

random_hex() {
    od -An -N"$1" -tx1 /dev/urandom | tr -d ' \n'
}

build_seed() {
    if [ "$FETCHED" = 1 ]; then
        [ -x "$SEED" ] || die "no fetched seeder at $SEED; run \`just ctl-fetch\`"
        return 0
    fi
    cargo build --workspace --bin kyubi-e2e-seed --locked
}

# --fetched: the seeder `just ctl-fetch` put beside the fetched app.
FETCHED=0
use_fetched() {
    FETCHED=1
    exe=""
    case "$RUNTIME_KIND" in wsl) exe=.exe ;; esac
    SEED="$TARGET/kyubi-ctl/bin/dev/kyubi-e2e-seed$exe"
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
    tor=1
    while [ $# -gt 0 ]; do
        case "$1" in
        --no-tor) tor=0; shift ;;
        *) die "unknown argument to setup: $1" ;;
        esac
    done
    if [ "$RUNTIME_KIND" = wsl ]; then
        command -v wsl.exe > /dev/null 2>&1 || die "wsl.exe is not available"
        wsl.exe -l -q | tr -d '\000\r' | grep -qx "$DISTRO" ||
            die "the WSL2 distribution $DISTRO does not exist; create it first (Q81)"
        in_rt "$HERE/install-tuwunel.sh"
        [ "$tor" = 0 ] || in_rt "$HERE/install-tor.sh"
    elif [ "$(id -u)" -eq 0 ]; then
        sh "$HERE/install-tuwunel.sh"
        [ "$tor" = 0 ] || sh "$HERE/install-tor.sh"
    else
        sudo sh "$HERE/install-tuwunel.sh"
        [ "$tor" = 0 ] || sudo sh "$HERE/install-tor.sh"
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
        --fetched) use_fetched; shift ;;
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
    while [ $# -gt 0 ]; do
        case "$1" in
        --fetched) use_fetched; shift ;;
        *) die "unknown argument to down: $1" ;;
        esac
    done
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

# Copies the JUnit report of the last nextest run under the `e2e` profile
# (.config/nextest.toml), $JUNIT, to <target>/e2e/junit/<tier>.xml, so
# each tier keeps its own; a run that wrote none (a build that failed)
# leaves none.
keep_junit() {
    mkdir -p "$TARGET/e2e/junit"
    rm -f "$TARGET/e2e/junit/$1.xml"
    if [ -f "$JUNIT" ]; then
        cp "$JUNIT" "$TARGET/e2e/junit/$1.xml"
    fi
}

# Runs nextest under the `e2e` profile, which writes a JUnit report, and
# records the tier from its exit code and its count of tests run. A tier
# that ran no test is a failure, never a pass.
run_nextest() {
    tier=$1
    shift
    log="$TARGET/e2e/$tier.log"
    rm -f "$JUNIT"
    # No pipe into tee: plain sh has no pipefail, and the status must be
    # nextest's own. No colour either: CI sets CARGO_TERM_COLOR=always, and
    # escape codes between a count and its words defeat the greps below.
    if cargo nextest run --locked --color never --profile e2e "$@" > "$log" 2>&1; then
        status=0
    else
        status=1
    fi
    cat "$log"
    keep_junit "$tier"
    # nextest's last summary line: "Summary [ ... ] N tests run: ..."
    count=$(grep -o '[0-9][0-9]* tests\{0,1\} run' "$log" | tail -n 1 | cut -d' ' -f1)
    count=${count:-0}
    if [ "$status" -ne 0 ]; then
        record "$tier" failed reason tests-failed
    elif [ "$count" -eq 0 ]; then
        record "$tier" failed reason no-tests
    else
        # The names of the tests that passed, from nextest's PASS lines
        # ("PASS [ 0.1s] (1/5) <crate>::it <file>::<test>"), so the
        # output says which tests ran, not only how many; the file's module
        # is dropped.
        names=$(grep -E '^ *PASS \[' "$log" | awk '{ print $NF }' | sed 's/.*:://' | sort | paste -sd, -)
        record "$tier" ran tests "$count" "$names"
    fi
}

# What with_server runs against its server: run_nextest, or for the
# gui-order tier run_gui_order. Set and reset around one call, never as a
# prefix to it: Git for Windows' sh keeps such a prefix after a function.
E2E_RUNNER=run_nextest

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
        KYUBI_E2E_FIXTURE=$fixture "$E2E_RUNNER" "$tier" "$@"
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
# the OS keyring; it runs only on purpose. The scenarios tests drive the
# kyubi-ctl binary that nextest builds for kyubi-ctl's own tests.
tier_real() {
    if ! have_runtime; then
        record real skipped reason no-homeserver-runtime
        return 0
    fi
    exe=""
    case "$RUNTIME_KIND" in wsl) exe=.exe ;; esac
    # Not leak::, whose ignored tests are the OS-level tier's canaries
    # (leak.sh --canaries), which run only inside its namespace.
    KYUBI_E2E_CTL="$TARGET/debug/kyubi-ctl$exe" with_server real --workspace --run-ignored only \
        -E 'package(kyubi-e2e) & not test(/^gui::/) & not test(/^a11y::/) & not test(/^tor::/) & not test(/^leak::/) & not test(real_keyring_q37)'
}

# The accessibility tier: the automation build in a live window on the
# `empty` fixture, read through GPUI's own tree and the OS tree with
# `kyubi-ctl a11y` (docs/testing-and-automation.md, The OS accessibility
# channel). It needs a desktop and no homeserver.
tier_a11y() {
    if [ "$RUNTIME_KIND" = native ] && [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
        record a11y skipped reason no-display
        return 0
    fi
    if ! sh "$ROOT/e2e/harness/automation-build.sh" dev; then
        record a11y failed reason automation-build-failed
        return 0
    fi
    exe=""
    case "$RUNTIME_KIND" in wsl) exe=.exe ;; esac
    KYUBI_E2E_CTL="$TARGET/debug/kyubi-ctl$exe" \
        run_nextest a11y --workspace --run-ignored only -E 'package(kyubi-e2e) & test(/^a11y::/)'
    # Each test's instance is new, so `kyubi-ctl launch` left a shadow copy
    # of the binary (about 150 MB) named after it; the apps have exited.
    rm -f "$TARGET"/kyubi-ctl/run/kyubi-empty-a11y-* || true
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
    if clock_behind; then
        record gui failed reason wsl-clock-behind
        return 0
    fi
    # What `just automation-build` builds: kyubi with the endpoint under
    # the dev profile, copied to where kyubi-ctl starts it, and kyubi-ctl.
    if ! sh "$ROOT/e2e/harness/automation-build.sh" dev; then
        record gui failed reason automation-build-failed
        return 0
    fi
    exe=""
    case "$RUNTIME_KIND" in wsl) exe=.exe ;; esac
    mkdir -p "$TARGET/e2e/artifacts"
    # One test at a time: each opens its own window and logs fixture users
    # in, and two at once would share the seeded accounts' rooms.
    KYUBI_E2E_CTL="$TARGET/debug/kyubi-ctl$exe" KYUBI_E2E_ARTIFACTS="$TARGET/e2e/artifacts" \
        with_server gui --workspace --run-ignored only --test-threads 1 --no-fail-fast \
        -E 'package(kyubi-e2e) & test(/^gui::/)'
    # Each test's instance is new, so `kyubi-ctl launch` left a shadow copy
    # of the binary (about 130 MB) named after it; the apps have exited.
    rm -f "$TARGET"/kyubi-ctl/run/kyubi-*-gui-*"$run_id$exe" || true
}

# The gui-order tier's runs against its one server: the kyubi-ctl test,
# then the key-pool test alone, each a nextest run of its own, recorded as
# gui-order-ctl and gui-order-pool. The second runs once the first passed.
run_gui_order() {
    shift
    run_nextest gui-order-ctl "$@" \
        -E 'package(kyubi-e2e) & test(/^gui::with_kyubi_ctl_alone_a_room_is_opened_and_a_message_read_back$/)'
    case ",$FAILED," in
    *,gui-order-ctl,*)
        record gui-order-pool skipped reason first-run-failed
        ;;
    *)
        run_nextest gui-order-pool "$@" \
            -E 'package(kyubi-e2e) & test(/^gui::two_accounts_send_read_and_pool_keys_in_their_own_panels$/)'
        ;;
    esac
}

# T1b in the other order (TODO.md, "A T1b instance of a seeded user after
# the first cannot send encrypted"): one nextest run takes its tests in
# name order, the key-pool test before the kyubi-ctl test, so this tier
# starts one server and runs the kyubi-ctl test, then the key-pool test
# alone. Each logs `kyubi-b` in and sends encrypted. Only when named.
tier_gui_order() {
    if ! have_runtime; then
        record gui-order skipped reason no-homeserver-runtime
        return 0
    fi
    if [ "$RUNTIME_KIND" = native ] && [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
        record gui-order skipped reason no-display
        return 0
    fi
    if clock_behind; then
        record gui-order failed reason wsl-clock-behind
        return 0
    fi
    if ! sh "$ROOT/e2e/harness/automation-build.sh" dev; then
        record gui-order failed reason automation-build-failed
        return 0
    fi
    exe=""
    case "$RUNTIME_KIND" in wsl) exe=.exe ;; esac
    mkdir -p "$TARGET/e2e/artifacts"
    E2E_RUNNER=run_gui_order
    KYUBI_E2E_CTL="$TARGET/debug/kyubi-ctl$exe" KYUBI_E2E_ARTIFACTS="$TARGET/e2e/artifacts" \
        with_server gui-order --workspace --run-ignored only --test-threads 1 --no-fail-fast
    E2E_RUNNER=run_nextest
    rm -f "$TARGET"/kyubi-ctl/run/kyubi-*-gui-*"$run_id$exe" || true
}

# T3: the network-leak harness, in-process (leak.sh). It records the tier
# from leak.sh's own RAN or FAILED line, which requires every clean run to
# pass and the injected direct request to be caught.
tier_leak() {
    log="$TARGET/e2e/leak.log"
    rm -f "$JUNIT"
    NEXTEST_PROFILE=e2e sh "$HERE/leak.sh" > "$log" 2>&1
    cat "$log"
    keep_junit leak
    count=$(grep -o '^RAN tier=leak tests=[0-9]*' "$log" | cut -d= -f3)
    if [ -n "$count" ]; then
        record leak ran tests "$count"
    else
        record leak failed reason leak-test-failed
    fi
}

# Builds the helper with the given cargo arguments and copies it to
# <target>/e2e/tor/<name>, so the test-network build and the plain build,
# which cargo writes to the same path, never stand in for each other.
build_helper() {
    name=$1
    shift
    exe=""
    case "$RUNTIME_KIND" in wsl) exe=.exe ;; esac
    cargo build --manifest-path "$ROOT/tor/Cargo.toml" -p kyubi-tor --locked "$@" || return 1
    mkdir -p "$TARGET/e2e/tor"
    cp "$TOR_TARGET/debug/kyubi-tor$exe" "$TARGET/e2e/tor/$name$exe" || return 1
    HELPER="$TARGET/e2e/tor/$name$exe"
}

# Starts a fresh homeserver, seeds it, starts the Tor side (`private` or
# `live`, tor-net.sh), runs <tier>'s tests with the helper, the network
# file and the onion address in the environment, and stops everything.
with_tor() {
    tier=$1
    mode=$2
    shift 2
    run_id=$(random_hex 4)
    run_dir="/tmp/kyubi-e2e-$run_id"
    tor_dir="/tmp/kyubi-tor-$run_id"
    fixture="$TARGET/e2e/runs/$run_id/fixture.json"
    mkdir -p "$TARGET/e2e/artifacts" "$TARGET/e2e/tor"
    build_seed
    port=$("$SEED" free-port)
    if start_and_seed "$run_dir" "$port" "$run_id" "$SCENARIO" "$fixture"; then
        out=$(in_rt "$HERE/tor-net.sh" "$mode" "$tor_dir" "$port" 2> "$TARGET/e2e/$tier-net.err") || out=""
        onion=$(printf '%s\n' "$out" | sed -n 's/^onion //p')
        if [ -n "$onion" ]; then
            if [ "$mode" = private ]; then
                network="$TARGET/e2e/tor/network-$run_id.json"
                rt_cat "$tor_dir/arti.json" > "$network"
                KYUBI_E2E_TOR_NETWORK=$(host_path "$network")
                export KYUBI_E2E_TOR_NETWORK
            else
                unset KYUBI_E2E_TOR_NETWORK
            fi
            KYUBI_E2E_FIXTURE=$fixture KYUBI_E2E_TOR_HELPER=$(host_path "$HELPER") \
                KYUBI_E2E_ONION="http://$onion" KYUBI_E2E_ARTIFACTS=$(host_path "$TARGET/e2e/artifacts") \
                run_nextest "$tier" --workspace --run-ignored only "$@"
            unset KYUBI_E2E_TOR_NETWORK
        else
            cat "$TARGET/e2e/$tier-net.err" >&2
            record "$tier" failed reason tor-network-did-not-start
        fi
    else
        record "$tier" failed reason harness-did-not-start
    fi
    in_rt "$HERE/hs.sh" log "$run_dir" > "$TARGET/e2e/artifacts/tuwunel-$run_id.log" 2>&1 || true
    in_rt "$HERE/tor-net.sh" log "$tor_dir" > "$TARGET/e2e/artifacts/tor-net-$run_id.log" 2>&1 || true
    if [ "$KEEP" = 1 ]; then
        echo "e2e: kept the server on http://127.0.0.1:$port and the Tor side in $tor_dir"
    else
        in_rt "$HERE/tor-net.sh" stop "$tor_dir" || true
        in_rt "$HERE/hs.sh" stop "$run_dir" || true
    fi
}

# The private Tor network (D44): the helper built with `test-network`, on
# chutney's network inside the runtime, reaches the homeserver through the
# network's exit and as its onion service. Nothing touches the public Tor
# network.
tier_tor() {
    if ! have_runtime; then
        record tor skipped reason no-homeserver-runtime
        return 0
    fi
    if ! have_tor_runtime; then
        record tor skipped reason no-tor-runtime
        return 0
    fi
    if ! build_helper kyubi-tor-test-network --features test-network; then
        record tor failed reason helper-build-failed
        return 0
    fi
    with_tor tor private -E 'package(kyubi-e2e) & test(/^tor::/)'
}

# The live tier (D44): the plain helper bootstraps on the public Tor network
# and reaches the homeserver as an onion service that a tor in the runtime
# publishes there. It runs only when named.
tier_tor_live() {
    if ! have_runtime; then
        record tor-live skipped reason no-homeserver-runtime
        return 0
    fi
    if ! have_tor_runtime; then
        record tor-live skipped reason no-tor-runtime
        return 0
    fi
    if ! build_helper kyubi-tor; then
        record tor-live failed reason helper-build-failed
        return 0
    fi
    with_tor tor-live live -E 'package(kyubi-e2e) & test(/^tor::/) & test(tor_account_logs_in_to_an_onion_homeserver)'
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
        TIERS=" mock real gui a11y leak tor"
        UNBUILT="oauth"
    fi
    # `all` is every tier that stays off the public Tor network.
    case " $TIERS " in *" all "*) TIERS=" mock real gui a11y oauth leak tor" ;; esac
    mkdir -p "$TARGET/e2e"
    rm -f "$TARGET/e2e/summary.json"

    for tier in $TIERS; do
        case "$tier" in
        mock)
            # T0: kyubi-e2e's in-process tests (not the ignored T1a ones).
            # The leak harness has its own tier.
            run_nextest mock --workspace -E '(package(kyubi-e2e) | package(kyubi-e2e-peer)) & not test(/^leak::/)'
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
        gui-order)
            if [ "$SERVER" != tuwunel ]; then
                record gui-order failed reason "server-$SERVER-not-implemented"
            else
                tier_gui_order
            fi
            ;;
        a11y)
            tier_a11y
            ;;
        leak)
            tier_leak
            ;;
        tor)
            tier_tor
            ;;
        tor-live)
            tier_tor_live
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
*) die "usage: e2e.sh setup [--no-tor] | run [--tier T] [--server S] [--scenario N] [--keep] | up [--scenario N] [--fetched] | down [--fetched]" ;;
esac
