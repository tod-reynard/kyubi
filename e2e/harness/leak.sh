#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The network-leak harness (docs/testing-and-automation.md, 11).
#
#   leak.sh [--os]
#   leak.sh --canaries
#
# Runs the in-process tier: crates/kyubi-e2e/tests/leak.rs, whose runs each
# write one verdict line. Clean runs must PASS, and every run with an
# injected defect must FAIL, which shows the harness catches a leak. The
# script prints every verdict line, then one tier line:
# `RAN tier=leak tests=N`, or `FAILED tier=leak reason=...`. It exits 0 only
# when every clean run passed and every injected run was caught.
#
# --os adds the OS-level tier, which needs root (through `sudo -n`) on
# Linux or an elevated shell on Windows, and changes system state while it
# runs (Q90): leak-os.sh on Linux (a network namespace, tcpdump and
# strace), leak-os-windows.ps1 on Windows (Filtering Platform auditing and
# a block rule). Without the rights it prints
# `SKIPPED tier=leak-os reason=not-elevated`.
#
# --canaries is the OS-level tier's own step: it runs only the canaries
# (ignored tests, which refuse to run outside the tier), each of which must
# FAIL, and prints `RAN tier=leak-canaries tests=N`.

set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}

OS_TIER=0
CANARIES=0
for arg in "$@"; do
    case "$arg" in
    --os) OS_TIER=1 ;;
    --canaries) CANARIES=1 ;;
    *) echo "usage: leak.sh [--os] | leak.sh --canaries" >&2; exit 2 ;;
    esac
done

mkdir -p "$TARGET/leak"
cd "$ROOT" || exit 1

if [ "$CANARIES" -eq 1 ]; then
    report="$TARGET/leak/canaries.txt"
    log="$TARGET/leak/canaries.log"
    rm -f "$report"
    # Each canary fails its verdict and passes its test.
    if KYUBI_LEAK_REPORT="$report" cargo nextest run --locked --no-fail-fast \
        --workspace --run-ignored only \
        -E 'package(kyubi-e2e) & binary(it) & test(/^leak::canary_/)' > "$log" 2>&1; then
        status=0
    else
        status=1
    fi
    touch "$report"
    echo "leak-test: canaries (each expects FAIL)"
    cat "$report"
    total=$(grep -c '^LEAK ' "$report")
    caught=$(grep '^LEAK ' "$report" | grep ' expected=FAIL ' | grep -c ' verdict=FAIL ')
    if [ "$status" -eq 0 ] && [ "$total" -ge 1 ] && [ "$caught" -eq "$total" ]; then
        echo "RAN tier=leak-canaries tests=$total"
        exit 0
    fi
    echo "leak-test: $caught of $total canaries caught; the log is $log"
    tail -n 40 "$log"
    echo "FAILED tier=leak-canaries reason=canary-not-caught"
    exit 1
fi

report="$TARGET/leak/report.txt"
log="$TARGET/leak/nextest.log"
rm -f "$report"

if KYUBI_LEAK_REPORT="$report" cargo nextest run --locked --no-fail-fast \
    --workspace -E 'package(kyubi-e2e) & binary(it) & test(/^leak::/)' > "$log" 2>&1; then
    status=0
else
    status=1
fi
touch "$report"

echo "leak-test: verdicts of each run (clean runs expect PASS; injected runs expect FAIL)"
cat "$report"

total=$(grep -c '^LEAK ' "$report")
clean_pass=$(grep '^LEAK ' "$report" | grep ' expected=PASS ' | grep -c ' verdict=PASS ')
clean_total=$(grep '^LEAK ' "$report" | grep -c ' expected=PASS ')
caught=$(grep '^LEAK run=injected-direct ' "$report" | grep -c ' verdict=FAIL ')

ok=1
if [ "$caught" -ge 1 ]; then
    echo "leak-test: injected direct request: CAUGHT (the harness reported FAIL)"
else
    echo "leak-test: injected direct request: NOT CAUGHT"
    ok=0
fi
if [ "$clean_total" -ge 1 ] && [ "$clean_pass" -eq "$clean_total" ]; then
    echo "leak-test: clean runs: $clean_pass of $clean_total PASSED"
else
    echo "leak-test: clean runs: $clean_pass of $clean_total PASSED"
    ok=0
fi
if [ "$status" -ne 0 ]; then
    echo "leak-test: nextest failed; its log is $log"
    tail -n 40 "$log"
    ok=0
fi

if [ "$ok" -eq 1 ]; then
    echo "RAN tier=leak tests=$total"
else
    echo "FAILED tier=leak reason=leak-test-failed"
fi

if [ "$OS_TIER" -eq 1 ]; then
    case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*)
        if net session > /dev/null 2>&1; then
            pwsh -NoProfile -ExecutionPolicy Bypass -File "$HERE/leak-os-windows.ps1" || ok=0
        else
            echo "SKIPPED tier=leak-os reason=not-elevated"
        fi
        ;;
    Linux)
        if [ "$(id -u)" -eq 0 ] || sudo -n true > /dev/null 2>&1; then
            sh "$HERE/leak-os.sh" || ok=0
        else
            echo "SKIPPED tier=leak-os reason=not-elevated"
        fi
        ;;
    *) echo "SKIPPED tier=leak-os reason=unsupported-os" ;;
    esac
fi

[ "$ok" -eq 1 ]
