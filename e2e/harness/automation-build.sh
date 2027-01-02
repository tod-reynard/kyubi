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
# with `--workspace` shares every dependency with `cargo build --workspace`:
# a dedicated profile used to build them all a second time, and `-p` gives
# them a feature set, and so a build, of their own.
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

cargo build --workspace --bin kyubi --bin kyubi-decoder --bin kyubi-player --features kyubi/automation --profile "$profile" --locked
exe=""
if [ -f "$TARGET/$dir/kyubi.exe" ]; then
    exe=.exe
fi
mkdir -p "$TARGET/kyubi-ctl/bin/$profile"
# A local build replaces one `just ctl-fetch` installed; its marker goes.
rm -f "$TARGET/kyubi-ctl/bin/$profile/fetched"
cp "$TARGET/$dir/kyubi$exe" "$TARGET/kyubi-ctl/bin/$profile/kyubi$exe"
# kyubi starts them from its own directory: the one for every received picture
# (D850), the other for every file that plays (D851), which plays nothing
# unless KYUBI_FFMPEG names what `scripts/ffmpeg.py` built.
for program in kyubi-decoder kyubi-player; do
    cp "$TARGET/$dir/$program$exe" "$TARGET/kyubi-ctl/bin/$profile/$program$exe"
done
# The names of its functions, for the report of a freeze (D1160).
if [ -f "$TARGET/$dir/kyubi.pdb" ]; then
    cp "$TARGET/$dir/kyubi.pdb" "$TARGET/kyubi-ctl/bin/$profile/kyubi.pdb"
fi
# The build-ID sidecar: the copy's SHA-256. `launch` notes it in the instance
# root, and every later kyubi-ctl call adds "stale_build": true while the
# sidecar names another build than the one running.
if command -v sha256sum >/dev/null 2>&1; then
    sum=$(sha256sum <"$TARGET/kyubi-ctl/bin/$profile/kyubi$exe")
else
    sum=$(shasum -a 256 <"$TARGET/kyubi-ctl/bin/$profile/kyubi$exe")
fi
printf '%s\n' "${sum%% *}" >"$TARGET/kyubi-ctl/bin/$profile/kyubi.build-id"
cargo build --workspace --bin kyubi-ctl --locked
