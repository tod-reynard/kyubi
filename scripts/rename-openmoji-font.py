#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Rename OpenMoji's COLRv0 font to family "OpenMoji", style "Regular".

OpenMoji 17.0.0's `OpenMoji-color-glyf_colr_0.ttf` names its style
"Color" and its weight-width-slope family (name 21) "OpenMoji Color".
DirectWrite finds a face by that family, so on Windows a request for
"OpenMoji" finds nothing (bug B93). This drops names 21 and 22 and calls
the style "Regular", so that no reading derives "OpenMoji Color" again.
Only the name table changes; the glyphs, colours and tables stay as
released.

Usage: rename-openmoji-font.py <released.ttf> <out.ttf>
Needs fontTools.
"""

import sys

from fontTools.ttLib import TTFont

NAMES = {
    1: "OpenMoji",
    2: "Regular",
    4: "OpenMoji Regular",
    6: "OpenMoji-Regular",
    16: "OpenMoji",
    17: "Regular",
}


def main() -> None:
    source, target = sys.argv[1:3]
    font = TTFont(source, recalcTimestamp=False)
    table = font["name"]
    table.names = [record for record in table.names if record.nameID not in (21, 22)]
    for record in list(table.names):
        if record.nameID in NAMES:
            table.setName(NAMES[record.nameID], record.nameID, record.platformID, record.platEncID, record.langID)
    font.save(target)


if __name__ == "__main__":
    main()
