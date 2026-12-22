#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Name an emoji font for kyubi, and map the variation selector (D212).

Noto's and Blobmoji2's fonts are both called "Noto Color Emoji", which is
also the system's face on Linux, so a bundled copy takes a name of its own.
Its style is "Regular", which DirectWrite does not read into the family
(B93). The copyright, trademark and licence entries stay, or are set to
those of Noto's own fonts where a build has none.

U+FE0F is mapped to the empty glyph of the zero-width joiner where the font
does not map it, or a text system would look for it in another face, inside
an emoji's cluster.

Usage: name-emoji-font.py <in.ttf> <out.ttf> <family>
Needs fontTools.
"""

import sys

from fontTools.ttLib import TTFont

LEGAL = {
    0: "Copyright 2022 Google Inc.",
    7: "Noto is a trademark of Google Inc.",
    13: "This Font Software is licensed under the SIL Open Font License, Version 1.1.",
    14: "http://scripts.sil.org/OFL",
}


def main() -> None:
    source, target, family = sys.argv[1:]
    font = TTFont(source, recalcTimestamp=False)
    names = font["name"]
    for name in (16, 17, 21, 22):
        names.removeNames(nameID=name)
    given = {
        1: family,
        2: "Regular",
        3: family,
        4: family,
        6: family.replace(" ", ""),
    }
    for name, text in LEGAL.items():
        if names.getDebugName(name) is None:
            given[name] = text
    for name, text in given.items():
        names.removeNames(nameID=name)
        names.setName(text, name, 3, 1, 0x409)
    for table in font["cmap"].tables:
        if table.isUnicode() and table.format != 14:
            table.cmap.setdefault(0xFE0F, font.getBestCmap()[0x200D])
    font.save(target)


if __name__ == "__main__":
    main()
