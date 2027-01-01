#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Build the automation binaries and the seeder, and stage in automation/ the
# files `just ctl-fetch` installs, for ci.yml's gui-windows job and on-ci.yml.
set -euo pipefail
exe=
[ "$RUNNER_OS" != Windows ] || exe=.exe
sh e2e/harness/automation-build.sh dev
cargo build --workspace --bin kyubi-e2e-seed --locked
mkdir -p automation
cp "target/kyubi-ctl/bin/dev/kyubi$exe" "target/kyubi-ctl/bin/dev/kyubi-decoder$exe" \
  "target/kyubi-ctl/bin/dev/kyubi-player$exe" \
  target/kyubi-ctl/bin/dev/kyubi.build-id \
  "target/debug/kyubi-ctl$exe" "target/debug/kyubi-e2e-seed$exe" automation/
printf '%s\n' "$GITHUB_SHA" > automation/commit
