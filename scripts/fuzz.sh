#!/usr/bin/env sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs the fuzz targets in fuzz/ (docs/testing-and-automation.md, 8. Fuzzing):
# `fuzz.sh [<target>|all] [<seconds>]`, each target for that many seconds
# (default 60) through cargo-fuzz on a nightly toolchain, `nightly` unless
# KYUBI_FUZZ_TOOLCHAIN names another (CI pins a dated one). Each target
# starts from its committed seeds in fuzz/seeds/<target>/ and keeps what it
# finds in fuzz/corpus/<target>/, which git ignores. Prints RAN or FAILED per
# target; a crash leaves its input under fuzz/artifacts/<target>/. `drawing`
# goes on after a crash, a hang and a want of memory (see `run_drawing`).
#
# On Windows the address sanitizer's runtime DLL comes from the MSVC build
# tools (clang_rt.asan_dynamic-x86_64.dll), which must be on PATH when the
# target runs (the Rust Fuzz Book, Fuzzing on Windows). The script looks for
# it under the Visual Studio installation and puts its directory first.
set -eu

target=${1:-all}
seconds=${2:-60}
toolchain=${KYUBI_FUZZ_TOOLCHAIN:-nightly}
cd "$(dirname "$0")/.."

# rustup installs a toolchain named with `+` that is missing, on the first
# command that names it; the check below would then download a nightly
# instead of skipping. Installing one is the owner's call (AGENTS.md), and
# CI installs its pinned one in a step of its own.
RUSTUP_AUTO_INSTALL=0
export RUSTUP_AUTO_INSTALL

if ! cargo "+$toolchain" --version >/dev/null 2>&1; then
    echo "SKIPPED tier=fuzz reason=the $toolchain toolchain is not installed"
    exit 0
fi
if ! cargo "+$toolchain" fuzz --version >/dev/null 2>&1; then
    echo "SKIPPED tier=fuzz reason=cargo-fuzz is not installed"
    exit 0
fi

case "$(uname -s)" in
MINGW* | MSYS* | CYGWIN*)
    dll=$(find "/c/Program Files (x86)/Microsoft Visual Studio" "/c/Program Files/Microsoft Visual Studio" \
        -path '*/bin/Hostx64/x64/clang_rt.asan_dynamic-x86_64.dll' 2>/dev/null | sort | tail -n 1)
    if [ -z "$dll" ]; then
        echo "FAILED tier=fuzz reason=no clang_rt.asan_dynamic-x86_64.dll in the MSVC build tools (the C++ AddressSanitizer component)" >&2
        exit 1
    fi
    PATH="$(dirname "$dll"):$PATH"
    export PATH
    ;;
esac

# cargo-fuzz builds for the triple it was itself built for unless told
# otherwise. A prebuilt cargo-fuzz for Linux is a static musl binary, and
# the address sanitizer refuses a statically linked libc, so build for the
# toolchain's own host instead.
host=$(rustc "+$toolchain" -vV | sed -n 's/^host: //p')
if [ -z "$host" ]; then
    echo "FAILED tier=fuzz reason=rustc +$toolchain -vV named no host triple" >&2
    exit 1
fi

if [ "$target" = all ]; then
    targets=$(cargo "+$toolchain" fuzz list)
else
    targets=$target
fi

# `run <target> [<libFuzzer flag> ...]`
run() {
    t=$1
    shift
    CARGO_INCREMENTAL=0 cargo "+$toolchain" fuzz run --target "$host" "$t" "fuzz/corpus/$t" "fuzz/seeds/$t" \
        -- "-max_total_time=$seconds" "$@" </dev/null
}

# The library that draws SVG pictures is known to run without end, take all
# memory or panic twice on a crafted file, and the decoding process is there
# for that (D930), so those don't fail the target. Any other error does: one in
# memory, or an answer of the wrong size. libFuzzer's own exit status is that
# of its last child, whatever it was told to ignore, so its last line says
# whether it ran to the end.
run_drawing() {
    # A seed that ends its child is left out without a word, so they run alone
    # first, with nothing ignored.
    CARGO_INCREMENTAL=0 cargo "+$toolchain" fuzz run --target "$host" drawing fuzz/seeds/drawing \
        -- -runs=0 </dev/null || return 1
    log=$(mktemp)
    ran=0
    run drawing -fork=1 -max_len=4096 -timeout=5 -rss_limit_mb=1024 \
        -ignore_timeouts=1 -ignore_ooms=1 -ignore_crashes=1 >"$log" 2>&1 || true
    grep 'INFO: exiting: ' "$log" || ran=1
    if grep 'ERROR: ' "$log" | grep -v \
        -e 'ERROR: libFuzzer: \(timeout\|out-of-memory\|deadly signal\)' \
        -e 'ERROR: AddressSanitizer: \(stack-overflow\|requested allocation size\|out of memory\|allocator is out of memory\)'; then
        ran=1
    fi
    [ "$ran" = 0 ] || cat "$log"
    rm -f "$log"
    return "$ran"
}

failed=0
for t in $targets; do
    mkdir -p "fuzz/corpus/$t"
    case $t in
    drawing) runs=run_drawing ;;
    *) runs="run $t" ;;
    esac
    if $runs; then
        echo "RAN tier=fuzz target=$t seconds=$seconds"
    else
        echo "FAILED tier=fuzz target=$t"
        failed=1
    fi
done
exit "$failed"
