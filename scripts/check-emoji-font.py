#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check a built emoji font before it is bundled (D212).

It is a COLRv0 font of the family asked for, and every emoji Unicode
recommends for interchange, of the `emoji` package's list, shapes to one
visible glyph with colour layers.

Usage: check-emoji-font.py <font.ttf> <family>
Needs fontTools, uharfbuzz and emoji.
"""

import sys

import emoji
import uharfbuzz as hb
from fontTools.ttLib import TTFont


def main() -> None:
    path, family = sys.argv[1:]
    font = TTFont(path)
    colr = font["COLR"]
    assert colr.version == 0, "not COLRv0"
    assert font["name"].getDebugName(1) == family, "another family name"
    assert 0xFE0F in font.getBestCmap(), "U+FE0F is not mapped"
    with open(path, "rb") as file:
        shaper = hb.Font(hb.Face(file.read()))
    recommended = [
        text
        for text, data in emoji.EMOJI_DATA.items()
        if data["status"] == emoji.STATUS["fully_qualified"]
    ]
    wrong = []
    for text in recommended:
        buffer = hb.Buffer()
        buffer.add_str(text)
        buffer.guess_segment_properties()
        hb.shape(shaper, buffer, {})
        drawn = [
            glyph.codepoint
            for glyph, place in zip(buffer.glyph_infos, buffer.glyph_positions)
            if place.x_advance
        ]
        if len(drawn) != 1 or font.getGlyphName(drawn[0]) not in colr.ColorLayers:
            wrong.append(text)
    layers = sum(map(len, colr.ColorLayers.values()))
    print(
        f"{family}: {len(recommended)} emoji, {len(wrong)} wrong {wrong[:20]}, "
        f"{layers} layers, {font['maxp'].numGlyphs} glyphs",
        file=sys.stderr,
    )
    if wrong:
        sys.exit(1)


if __name__ == "__main__":
    main()
