#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds crates/kyubi-ui/assets/fonts/KyubiNotoEmoji.ttf, the bundled Noto
# face (D212), as a COLRv0 font. Google publishes Noto Color Emoji as bitmaps
# and as COLRv1, neither of which GPUI draws on Windows, so kyubi builds one
# from the drawings: scripts/flatten-noto-emoji.py takes out the gradients
# and joins shapes until they fit the format, nanoemoji (Apache-2.0, a build
# tool only) makes the font.
#
# Origin: 2D/svg and third_party/region-flags/waved-svg of Noto Emoji
# (https://github.com/googlefonts/noto-emoji) at the commit below. The
# project puts its fonts under OFL-1.1 (LICENSES/OFL-1.1.txt) and its images
# under Apache-2.0; its flags are in the public domain or otherwise exempt.
#
# Run it on a machine with Python 3, git and network access; it takes some
# minutes on four cores.
set -euo pipefail

COMMIT="3f09871afd5de7289104b2feb6192f5c196af32a"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/crates/kyubi-ui/assets/fonts/KyubiNotoEmoji.ttf"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

python3 -m venv "$work/venv"
"$work/venv/bin/pip" install --quiet "nanoemoji==0.16.0" "emoji==2.16.0" \
    "uharfbuzz==0.57.0" "ninja==1.13.2" "numpy==2.5.5" "pillow==13.0.0" "picosvg==0.23.0"
export PATH="$work/venv/bin:$PATH"

git init --quiet "$work/noto"
git -C "$work/noto" fetch --quiet --depth 1 --filter=blob:none \
    https://github.com/googlefonts/noto-emoji "$COMMIT"
git -C "$work/noto" sparse-checkout set 2D/svg third_party/region-flags/waved-svg
git -C "$work/noto" checkout --quiet FETCH_HEAD

python3 -I "$root/scripts/flatten-noto-emoji.py" "$work/flat" \
    "$work/noto/2D/svg" "$work/noto/third_party/region-flags/waved-svg"

(cd "$work" && nanoemoji --color_format glyf_colr_0 --reuse_tolerance 0.1 \
    --family "Kyubi Noto Emoji" --output_file noto.ttf --build_dir build flat/*.svg)

python3 -I "$root/scripts/name-emoji-font.py" "$work/build/noto.ttf" "$work/named.ttf" \
    "Kyubi Noto Emoji"
python3 -I "$root/scripts/fit-emoji-font.py" "$work/named.ttf" "$work/fitted.ttf" \
    --em 1120 --advance 1540
python3 -I "$root/scripts/check-emoji-font.py" "$work/fitted.ttf" "Kyubi Noto Emoji"
cp "$work/fitted.ttf" "$out"
echo "wrote $out"
