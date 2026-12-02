#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds the automation binary and kyubi-ctl (D25;
# docs/testing-and-automation.md, Gating: dev builds only).
#
#   automation-build.sh [dev|automation-opt]
#
# `kyubi --features automation` is built under the given Cargo profile, `dev`
# by default, and copied at once to <target>/kyubi-ctl/bin/<profile>/, where
# `kyubi-ctl launch --profile <profile>` takes it. The copy is what keeps a
# later plain `cargo build`, which writes <target>/debug/kyubi without the
# feature, from replacing the binary launch starts. Building under `dev`
# shares every dependency with the other dev builds; a dedicated profile
# used to build them all a second time.
set -eu

profile=${1:-dev}
case "$profile" in
dev) dir=debug ;;
automation-opt) dir=automation-opt ;;
*)
    echo "automation-build: unknown profile $profile (dev or automation-opt)" >&2
    exit 2
    ;;
esac

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
cd "$ROOT"

cargo build -p kyubi --features automation --profile "$profile" --locked
exe=""
if [ -f "$TARGET/$dir/kyubi.exe" ]; then
    exe=.exe
fi
mkdir -p "$TARGET/kyubi-ctl/bin/$profile"
cp "$TARGET/$dir/kyubi$exe" "$TARGET/kyubi-ctl/bin/$profile/kyubi$exe"
cargo build -p kyubi-ctl --locked
