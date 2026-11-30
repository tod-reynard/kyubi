#!/bin/sh
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Installs the pinned tuwunel release binary for the end-to-end harness
# (docs/testing-and-automation.md, "A throwaway local homeserver"). Runs as
# root inside the harness's own WSL2 distribution on Windows (Q81) or on a
# Linux CI runner. Idempotent: an installed binary with the right digest is
# left alone.
set -eu

VERSION=v2.1.0
ASSET="$VERSION-release-default-x86_64-v1-linux-gnu-tuwunel.zst"
SHA256=05c686aeae2c8ef01d288de844347c0630cd982862b5f9cbb8972cd20dc424a4
URL="https://github.com/matrix-construct/tuwunel/releases/download/$VERSION/$ASSET"
DEST=/opt/tuwunel/$VERSION
BIN=$DEST/tuwunel

if [ -x "$BIN" ] && [ -f "$DEST/asset.sha256" ] && [ "$(cat "$DEST/asset.sha256")" = "$SHA256" ]; then
    echo "tuwunel $VERSION already installed at $BIN"
    exit 0
fi

mkdir -p "$DEST"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
curl -fsSL --proto '=https' --tlsv1.2 -o "$TMP/$ASSET" "$URL"
echo "$SHA256  $TMP/$ASSET" | sha256sum -c -
zstd -q -d -o "$TMP/tuwunel" "$TMP/$ASSET"
install -m 0755 "$TMP/tuwunel" "$BIN"
echo "$SHA256" > "$DEST/asset.sha256"
ln -sfn "$DEST" /opt/tuwunel/current
"$BIN" --version
