#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the face that keeps a custom emoji's place in a line (D510).

GPUI lays out a text as glyphs alone, with no place for a picture. Its one
character, U+F0004 of a private use area, has a glyph that draws nothing
and is as wide as an emoji of the bundled faces, and kyubi paints the
picture over it (`kyubi_ui::workspace::custom_emoji`). The lines are as
high as Source Sans 3's, so that the face moves no line. GPUI on Linux
leaves out a face without the letter m, so that is there too, and empty.

Usage: build-blank-font.py <SourceSans3-Regular.ttf> <out.ttf>
Needs fontTools; `uv run --with fonttools==4.60.1 scripts/...` has it.
"""

import argparse

from fontTools.fontBuilder import FontBuilder
from fontTools.ttLib import TTFont
from fontTools.ttLib.tables._g_l_y_f import Glyph

FAMILY = "Kyubi Blank"
PLACE = 0xF0004
# The advance of Twemoji as scripts/fit-emoji-font.py fits it, in its em.
ADVANCE = 1540 / 1120


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("text_face")
    parser.add_argument("out")
    args = parser.parse_args()

    like = TTFont(args.text_face)
    em = like["head"].unitsPerEm
    ascent, descent = like["hhea"].ascent, like["hhea"].descent
    names = [".notdef", "m", "place"]
    font = FontBuilder(em, isTTF=True)
    font.setupGlyphOrder(names)
    font.setupCharacterMap({ord("m"): "m", PLACE: "place"})
    font.setupGlyf({name: Glyph() for name in names})
    wide = {".notdef": em // 2, "m": em, "place": round(em * ADVANCE)}
    font.setupHorizontalMetrics({name: (wide[name], 0) for name in names})
    font.setupHorizontalHeader(ascent=ascent, descent=descent)
    font.setupNameTable(
        {
            "copyright": "2026 The Kyubi contributors",
            "familyName": FAMILY,
            "styleName": "Regular",
            "uniqueFontIdentifier": f"{FAMILY} Regular 1",
            "fullName": FAMILY,
            "psName": "KyubiBlank-Regular",
            "version": "Version 1.000",
        }
    )
    font.setupOS2(
        sTypoAscender=ascent,
        sTypoDescender=descent,
        usWinAscent=ascent,
        usWinDescent=-descent,
        fsSelection=0x40,
        usWeightClass=400,
    )
    font.setupPost()
    # The same bytes from every run.
    font.font["head"].created = font.font["head"].modified = 0
    font.font.recalcTimestamp = False
    font.save(args.out)


if __name__ == "__main__":
    main()
