#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Download the pinned Verus release zip, check its SHA-256 against the digest
# in docs/verification.md (Release archives), unpack it and put it on PATH.
# Usage: install-verus.sh <platform> <sha256>, platform as in the asset name.
set -euo pipefail
platform=$1
digest=$2
zip="verus-$VERUS_VERSION-$platform.zip"
curl -fsSLO "https://github.com/verus-lang/verus/releases/download/release/$VERUS_VERSION/$zip"
echo "$digest  $zip" | sha256sum -c -
dest="${RUNNER_TEMP:-/tmp}/verus"
# GitHub's windows-2025-vs2026 image (2026-12-07) has no unzip; 7-Zip is
# there (actions/runner-images#15504).
if command -v unzip >/dev/null; then
  unzip -q "$zip" -d "$dest"
else
  7z x -y -bd -o"$dest" "$zip" >/dev/null
fi
dir=$(dirname "$(find "$dest" -name 'cargo-verus*' -type f | head -n 1)")
echo "$dir" >> "$GITHUB_PATH"
rustup toolchain install 1.100.0 --profile minimal --component rustfmt,clippy
