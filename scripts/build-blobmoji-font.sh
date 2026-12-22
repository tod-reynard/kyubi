#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Makes crates/kyubi-ui/assets/fonts/Blobmoji2.ttf, the bundled Blobmoji2
# face (D212), from the COLRv0 font the project publishes. Its drawings are
# unchanged; its name, spacing and character map are not.
#
# Origin: fonts/Noto-COLRv0.ttf of Blobmoji2
# (https://github.com/DavidBerdik/blobmoji2) at the commit below, "Blobmoji
# 18, release 2", under OFL-1.1 (LICENSES/OFL-1.1.txt).
#
# Run it on a machine with Python 3 and network access.
set -euo pipefail

COMMIT="9b35516ab1abc240887b1879b7e4facef16de0cd"
SHA256="4436d2b4996777e62da490d5e3617f89bf08905b500db8e7cc799afbb661dbf7"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/crates/kyubi-ui/assets/fonts/Blobmoji2.ttf"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

python3 -m venv "$work/venv"
"$work/venv/bin/pip" install --quiet "fonttools==4.69.1" "emoji==2.16.0" "uharfbuzz==0.57.0"
python="$work/venv/bin/python3"

curl -fsSL -o "$work/published.ttf" \
    "https://raw.githubusercontent.com/DavidBerdik/blobmoji2/$COMMIT/fonts/Noto-COLRv0.ttf"
echo "$SHA256  $work/published.ttf" | sha256sum -c -

"$python" -I "$root/scripts/name-emoji-font.py" "$work/published.ttf" "$work/named.ttf" Blobmoji2
"$python" -I "$root/scripts/fit-emoji-font.py" "$work/named.ttf" "$work/fitted.ttf" \
    --em 1120 --advance 1540
"$python" -I "$root/scripts/check-emoji-font.py" "$work/fitted.ttf" Blobmoji2
cp "$work/fitted.ttf" "$out"
echo "wrote $out"
