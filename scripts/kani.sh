#!/usr/bin/env sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs Kani's proof harnesses (docs/testing-and-automation.md, 9. Bounded
# model checking with Kani): `kani.sh [<crate>|all] [<harness>]`, every crate
# that holds harnesses or the one named, and in it every harness or the one
# named by its full path (`parts::model_check::<name>`), as a new harness is
# tried alone first. `cargo kani` builds with Kani's own pinned nightly,
# whatever rust-toolchain.toml says, into target/kani. Prints RAN or FAILED
# per crate. Kani runs on Linux CI (kani.yml, D105) and is not
# installed on the development machine, where this prints SKIPPED.
set -eu

target=${1:-all}
harness=${2:-}
cd "$(dirname "$0")/.."

# The crates with `#[kani::proof]` harnesses under `#[cfg(kani)]`.
crates="kyubi-media kyubi-net kyubi-settings"

if ! command -v cargo-kani >/dev/null 2>&1; then
    echo "SKIPPED tier=kani reason=Kani is not installed (it runs on Linux CI, D105)"
    exit 0
fi

if [ -n "$harness" ] && [ "$target" = all ]; then
    echo "FAILED tier=kani reason=a harness needs its crate named" >&2
    exit 1
fi

if [ -n "$harness" ]; then
    set -- --harness "$harness" --exact
else
    set --
fi

if [ "$target" != all ]; then
    case " $crates " in
    *" $target "*) crates=$target ;;
    *)
        echo "FAILED tier=kani reason=$target holds no harnesses (the list is in scripts/kani.sh)" >&2
        exit 1
        ;;
    esac
fi

failed=0
for crate in $crates; do
    if cargo kani -p "$crate" --output-format terse "$@"; then
        echo "RAN tier=kani crate=$crate"
    else
        echo "FAILED tier=kani crate=$crate"
        failed=1
    fi
done
exit "$failed"
