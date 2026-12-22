#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds crates/kyubi-ui/assets/fonts/Twemoji.ttf, the bundled Twemoji face
# (D133), as a COLRv0 font: the one colour format every GPUI backend draws.
# No current font build of Twemoji exists (Mozilla's twemoji-colr stopped at
# 0.7.0 in 2022), so kyubi builds one from the project's SVGs.
#
# Origin: Twemoji v17.0.3 (https://github.com/jdecked/twemoji, tag v17.0.3,
# assets/svg/), graphics under CC-BY-4.0 (LICENSES/CC-BY-4.0.txt). The SVGs
# are fetched one by one from raw.githubusercontent.com, named by the list of
# emoji in the `emoji` Python package, and renamed to the emoji_u<cp>_<cp>.svg
# names nanoemoji reads, without U+FE0F. The font is built by nanoemoji
# 0.16.0 (Apache-2.0), which is a build tool only and adds nothing of its own
# to the font.
#
# Run it on a machine with Python 3, ninja and network access, then check the
# result (the build prints the checks below) before committing it.
set -euo pipefail

TAG="v17.0.3"
NANOEMOJI="0.16.0"
EMOJI_LIST="2.16.0"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/crates/kyubi-ui/assets/fonts/Twemoji.ttf"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

python3 -m venv "$work/venv"
"$work/venv/bin/pip" install --quiet "nanoemoji==$NANOEMOJI" "emoji==$EMOJI_LIST" uharfbuzz
export PATH="$work/venv/bin:$PATH"

# The names Twemoji gives its files: code points in lowercase hexadecimal
# joined by `-`, with U+FE0F dropped unless the sequence holds a joiner.
mkdir -p "$work/svg" "$work/named"
python3 -I - > "$work/names.txt" <<'PY'
import emoji
names = set()
for e in emoji.EMOJI_DATA:
    for raw in (e if "\u200d" in e else e.replace("\ufe0f", ""), e.replace("\ufe0f", "")):
        names.add("-".join(f"{ord(c):x}" for c in raw))
print("\n".join(sorted(names)))
PY
xargs -P 16 -I{} sh -c \
    "curl -sf -o '$work/svg/{}.svg' 'https://raw.githubusercontent.com/jdecked/twemoji/$TAG/assets/svg/{}.svg' || true" \
    < "$work/names.txt"

# nanoemoji's names: emoji_u, then the code points joined by `_`, no U+FE0F.
python3 -I - "$work/svg" "$work/named" <<'PY'
import os, shutil, sys
src, dst = sys.argv[1], sys.argv[2]
seen = set()
for f in sorted(os.listdir(src)):
    name = "emoji_u" + "_".join(c for c in f[:-4].split("-") if c != "fe0f") + ".svg"
    if name not in seen:
        seen.add(name)
        shutil.copy(os.path.join(src, f), os.path.join(dst, name))
print(f"{len(seen)} SVGs", file=sys.stderr)
PY

(cd "$work" && nanoemoji --color_format glyf_colr_0 --family Twemoji \
    --output_file Twemoji.ttf --build_dir build named/*.svg)

# nanoemoji leaves U+FE0F out of the character map, so a text system would
# look for it in another face, inside an emoji's cluster. Map it to the
# empty, zero-width glyph of the zero-width joiner, as OpenMoji's font does
# with a glyph of its own.
python3 -I - "$work/build/Twemoji.ttf" <<'PY'
import sys
from fontTools.ttLib import TTFont
path = sys.argv[1]
font = TTFont(path)
for table in font["cmap"].tables:
    if table.isUnicode():
        table.cmap[0xFE0F] = "uni200D"
font.save(path)
PY

# Space the glyphs as an emoji face does, and reach the flags DirectWrite
# cannot shape (D211, B166, B167).
python3 -I "$root/scripts/fit-emoji-font.py" "$work/build/Twemoji.ttf" \
    "$work/build/Twemoji.ttf" --em 1120 --advance 1540

# Each of these must shape to one visible glyph, the selector drawing as
# nothing: the heart with its selector, a family, a country flag, a
# subdivision flag and the rainbow flag.
python3 -I - "$work/build/Twemoji.ttf" <<'PY'
import sys
import uharfbuzz as hb
from fontTools.ttLib import TTFont
path = sys.argv[1]
font = TTFont(path)
assert font["COLR"].version == 0, "COLRv0"
assert font["name"].getDebugName(1) == "Twemoji", "family name"
face = hb.Font(hb.Face(open(path, "rb").read()))
for text in ["\u2764\ufe0f", "\U0001F468\u200d\U0001F469\u200d\U0001F467",
             "\U0001F1EF\U0001F1F5",
             "\U0001F3F4\U000E0067\U000E0062\U000E0065\U000E006E\U000E0067\U000E007F",
             "\U0001F3F3\ufe0f\u200d\U0001F308"]:
    buf = hb.Buffer()
    buf.add_str(text)
    buf.guess_segment_properties()
    hb.shape(face, buf, {})
    drawn = [(g.codepoint, p.x_advance)
             for g, p in zip(buf.glyph_infos, buf.glyph_positions) if p.x_advance]
    assert len(drawn) == 1 and drawn[0][0] != 0, (text, drawn)
assert 0xFE0F in font.getBestCmap(), "U+FE0F is mapped"
print("checks pass", file=sys.stderr)
PY

cp "$work/build/Twemoji.ttf" "$out"
echo "wrote $out"
