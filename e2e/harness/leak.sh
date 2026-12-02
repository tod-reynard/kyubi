#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# The network-leak harness (docs/testing-and-automation.md, 11).
#
#   leak.sh [--os]
#
# Runs the in-process tier: crates/kyubi-e2e/tests/leak.rs, whose runs each
# write one verdict line. Clean runs must PASS, and the run with an injected
# direct request must FAIL, which shows the harness catches a leak. The
# script prints every verdict line, then one tier line:
# `RAN tier=leak tests=N`, or `FAILED tier=leak reason=...`. It exits 0 only
# when every clean run passed and the injected run was caught.
#
# --os adds the OS-level tier, which needs administrator or root rights and
# changes machine-wide policy (Q90). Without them it prints
# `SKIPPED tier=leak-os reason=not-elevated`; it is not built yet, so with
# them it prints `SKIPPED tier=leak-os reason=not-built-yet`.

set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}

OS_TIER=0
for arg in "$@"; do
    case "$arg" in
    --os) OS_TIER=1 ;;
    *) echo "usage: leak.sh [--os]" >&2; exit 2 ;;
    esac
done

mkdir -p "$TARGET/leak"
report="$TARGET/leak/report.txt"
log="$TARGET/leak/nextest.log"
rm -f "$report"

cd "$ROOT" || exit 1
if KYUBI_LEAK_REPORT="$report" cargo nextest run --locked --no-fail-fast \
    --workspace -E 'package(kyubi-e2e) & binary(it) & test(/^leak::/)' > "$log" 2>&1; then
    status=0
else
    status=1
fi
touch "$report"

echo "leak-test: verdicts of each run (clean runs expect PASS; the injected run expects FAIL)"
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
    elevated=0
    case "$(uname -s)" in
    MINGW* | MSYS* | CYGWIN*) net session > /dev/null 2>&1 && elevated=1 ;;
    *) [ "$(id -u)" -eq 0 ] && elevated=1 ;;
    esac
    if [ "$elevated" -eq 1 ]; then
        echo "SKIPPED tier=leak-os reason=not-built-yet"
    else
        echo "SKIPPED tier=leak-os reason=not-elevated"
    fi
fi

[ "$ok" -eq 1 ]
