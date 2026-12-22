#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Fit a bundled COLRv0 emoji font to how DirectWrite shapes text (D133).

DirectWrite drops two kinds of invisible character from an emoji sequence
before it looks for the sequence's glyph (seen on Windows on 2026-12-22,
B166), so a glyph only their full spelling reaches is not drawn:

- U+FE0F. Every ligature with it gets a twin without it, where the font
  has a glyph of its own for it.
- Tag characters. The flags of England, Scotland and Wales, which are a
  black flag and tags, also get a code point each in a private use area,
  U+F0001 to U+F0003, which kyubi draws in the place of the sequence
  (`kyubi_ui::emoji`).

With --em and --advance it also spaces the glyphs: the em grows, which
draws them smaller, and each is centred in the new advance, both in font
units. The outlines keep their shape and precision.

Usage: fit-emoji-font.py <in.ttf> <out.ttf> [--em N --advance N]
Needs fontTools.
"""

import argparse

from fontTools.ttLib import TTFont
from fontTools.ttLib.tables import otTables

SELECTOR = 0xFE0F
JOINER = 0x200D
BLACK_FLAG = 0x1F3F4
# The regions of the flags, in the order of their private code points.
PRIVATE = {"gbeng": 0xF0001, "gbsct": 0xF0002, "gbwls": 0xF0003}


def ligature_sets(font: TTFont):
    """Each first glyph's list of ligatures, in the font's substitutions."""
    for lookup in font["GSUB"].table.LookupList.Lookup:
        for sub in lookup.SubTable:
            sub = getattr(sub, "ExtSubTable", sub)
            if hasattr(sub, "ligatures"):
                yield from sub.ligatures.items()


def add_bare_ligatures(font: TTFont) -> int:
    """Gives each ligature with U+FE0F a twin without it."""
    cmap = font.getBestCmap()
    selector = cmap[SELECTOR]
    if selector == cmap[JOINER]:
        return 0
    added = 0
    for _, ligatures in ligature_sets(font):
        known = {tuple(lig.Component) for lig in ligatures}
        for lig in list(ligatures):
            bare = tuple(name for name in lig.Component if name != selector)
            if not bare or bare in known:
                continue
            twin = otTables.Ligature()
            twin.Component = list(bare)
            twin.CompCount = len(bare) + 1
            twin.LigGlyph = lig.LigGlyph
            ligatures.append(twin)
            known.add(bare)
            added += 1
        # The first ligature that matches is taken, so the longest go first.
        ligatures.sort(key=lambda lig: -len(lig.Component))
    return added


def map_tag_flags(font: TTFont) -> None:
    """Maps the private code points to the flags that are spelled in tags."""
    cmap = font.getBestCmap()
    first = cmap[BLACK_FLAG]
    glyphs = {
        tuple(lig.Component): lig.LigGlyph
        for name, ligatures in ligature_sets(font)
        if name == first
        for lig in ligatures
    }
    for region, private in PRIVATE.items():
        tags = [cmap[0xE0000 + ord(c)] for c in region] + [cmap[0xE007F]]
        glyph = glyphs[tuple(tags)]
        for table in font["cmap"].tables:
            if table.isUnicode() and table.format == 12:
                table.cmap[private] = glyph


def space(font: TTFont, em: int, advance: int) -> None:
    """Makes `em` the font's em and centres each glyph in `advance`."""
    glyf, metrics = font["glyf"], font["hmtx"]
    widths = [width for width, _ in metrics.metrics.values()]
    usual = max(set(widths), key=widths.count)
    dx = (advance - usual) // 2
    for name in glyf.keys():
        glyph = glyf[name]
        if glyph.isComposite():
            for part in glyph.components:
                # The part is moved by `dx` already, through its transform.
                (xx, xy), _ = getattr(part, "transform", ((1, 0), (0, 1)))
                part.x += round(dx - xx * dx)
                part.y -= round(xy * dx)
        elif glyph.numberOfContours > 0:
            glyph.coordinates.translate((dx, 0))
    for name in glyf.keys():
        glyf[name].recalcBounds(glyf)
        width, _ = metrics[name]
        glyph = glyf[name]
        left = getattr(glyph, "xMin", 0) if glyph.numberOfContours else 0
        metrics[name] = (width + 2 * dx if width else 0, left)
    font["head"].unitsPerEm = em


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("source")
    parser.add_argument("target")
    parser.add_argument("--em", type=int)
    parser.add_argument("--advance", type=int)
    args = parser.parse_args()
    font = TTFont(args.source, recalcTimestamp=False)
    print(f"{add_bare_ligatures(font)} ligatures without U+FE0F")
    map_tag_flags(font)
    if args.em and args.advance:
        space(font, args.em, args.advance)
    font.save(args.target)


if __name__ == "__main__":
    main()
