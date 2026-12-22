#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Flatten Noto's emoji drawings to what a COLRv0 font can hold (D212).

COLRv0 draws a glyph as a stack of shapes, each in one colour, and a font
holds at most 65,535 of them. Noto's drawings are shaded with gradients and
have more shapes than that, so for each drawing this

- gives a shape with a gradient one colour, the mean of the gradient over
  the shape itself, and not the colour of the gradient's middle, which the
  shape may never show, or, where the gradient joins colours too far apart to
  share a mean, cuts the shape into bands that each have one;
- gives shapes whose colours differ by less than can be seen one colour;
- joins shapes of one colour where no shape between them in the stack
  touches the one that moves, which leaves the drawing as it was.

Usage: flatten-noto-emoji.py <out dir> <in.svg or dir>...
Needs picosvg and nanoemoji (build-noto-font.sh installs them).
"""

import re
import sys
from dataclasses import dataclass
from multiprocessing import Pool
from pathlib import Path

import numpy as np
from lxml import etree
from nanoemoji.colors import Color
from PIL import Image, ImageChops, ImageDraw
from picosvg.svg import SVG
from pathops import PathOpsError
from picosvg.svg_pathops import difference, intersection, path_area, union
from picosvg.svg_transform import Affine2D
from picosvg.svg_types import SVGPath

# How far apart, of 255, the channels of two colours may be to become one.
TOLERANCE = 8
# The grid a shape is sampled on to find its gradient's mean.
GRID = 96
# An overlap smaller than this, in units of the 128-unit drawing, is none.
TOUCH = 0.01
# How far a gradient's colours may be from their mean, as a root mean square
# in red, green and blue of 255, before the shape is cut into bands, how many
# bands it may get, and the least part of the drawing it must cover. Cutting
# small shapes too (0) comes to more layers than a font holds.
SPREAD = 60
BANDS = 4
BANDED = 0.1
XLINK = "{http://www.w3.org/1999/xlink}href"


def tag(element) -> str:
    return element.tag.rsplit("}", 1)[-1] if isinstance(element.tag, str) else ""


def number(text: str) -> float:
    return float(text[:-1]) / 100 if text.endswith("%") else float(text)


def stops(gradient, by_id) -> np.ndarray:
    """The gradient's stops, one row each: offset, red, green, blue, alpha."""
    rows = []
    for stop in gradient:
        if tag(stop) != "stop":
            continue
        style = dict(
            part.split(":", 1)
            for part in stop.get("style", "").replace(" ", "").split(";")
            if ":" in part
        )
        colour = style.get("stop-color", stop.get("stop-color", "black"))
        opacity = style.get("stop-opacity", stop.get("stop-opacity", "1"))
        c = Color.fromstring(colour, number(opacity))
        rows.append((number(stop.get("offset", "0")), c.red, c.green, c.blue, c.alpha))
    if not rows:
        link = gradient.get("href", gradient.get(XLINK, ""))
        return stops(by_id[link[1:]], by_id)
    return np.array(rows, dtype=float)


def outlines(shape: SVGPath) -> list:
    """The shape's contours as polygons, its curves cut into short lines."""
    contours, at = [], (0.0, 0.0)
    for command, args in shape.as_cmd_seq():
        if command == "Z":
            at = contours[-1][0]
            continue
        points = [args[i : i + 2] for i in range(0, len(args), 2)]
        if command == "M":
            contours.append([points[0]])
        elif command == "L":
            contours[-1].append(points[0])
        elif command in "QC":
            for t in np.linspace(0, 1, 9)[1:]:
                rest = [np.array(p, dtype=float) for p in (at, *points)]
                while len(rest) > 1:
                    rest = [a * (1 - t) + b * t for a, b in zip(rest, rest[1:])]
                contours[-1].append(tuple(rest[0]))
        else:
            raise ValueError(f"unexpected path command {command}")
        at = points[-1]
    return [c for c in contours if len(c) > 2]


@dataclass
class Shading:
    """A gradient as it shows on a shape, at points inside the shape."""

    space: np.ndarray  # from the gradient's coordinates to the drawing's
    along: np.ndarray  # where each point lies on the gradient, 0 to 1 and beyond
    colours: np.ndarray  # red, green, blue and alpha at each point

    def mean(self, points=slice(None)) -> tuple:
        """The mean colour of the points: red, green, blue, alpha."""
        rgb, alpha = self.colours[points, :3], self.colours[points, 3]
        if alpha.mean() == 0:
            return (0, 0, 0, 0.0)
        # Weighed by alpha, so that a transparent part does not tint the mean.
        return (*np.average(rgb, axis=0, weights=alpha), alpha.mean())

    def spread(self, points=slice(None)) -> float:
        """How far the points' colours are from their mean, as a root mean
        square, on black or on white, whichever shows it more."""
        rgb, alpha = self.colours[points, :3], self.colours[points, 3:]
        on_black = rgb * alpha
        on_white = on_black + 255 * (1 - alpha)
        return max(
            float(np.sqrt(((c - c.mean(axis=0)) ** 2).sum(axis=1).mean()))
            for c in (on_black, on_white)
        )

    def cuts(self) -> list:
        """Where to cut the gradient into bands, none if one colour will do."""
        if self.spread() <= SPREAD:
            return []
        cuts = []
        while len(cuts) < BANDS - 1:
            edges = [-np.inf, *cuts, np.inf]
            bands = [(self.along >= a) & (self.along < b) for a, b in zip(edges, edges[1:])]
            worst = max(bands, key=lambda band: self.spread(band) * band.sum())
            if self.spread(worst) <= SPREAD / 2:
                break
            low, high = np.clip(np.percentile(self.along[worst], [2, 98]), 0, 1)

            def left(cut: float) -> float:
                sides = (worst & (self.along < cut), worst & (self.along >= cut))
                return sum(self.spread(s) ** 2 * s.sum() for s in sides if s.any())

            cuts = sorted([*cuts, min(np.linspace(low, high, 34)[1:-1], key=left)])
        return [float(c) for c in cuts]


def shading(shape: SVGPath, gradient, by_id, opacity: float) -> Shading:
    """Samples the gradient on a grid laid over the shape."""
    box = shape.bounding_box()
    dx, dy = max(box.w, 1e-6) / GRID, max(box.h, 1e-6) / GRID
    inside = Image.new("1", (GRID, GRID))
    for contour in outlines(shape):
        part = Image.new("1", (GRID, GRID))
        points = [((x - box.x) / dx, (y - box.y) / dy) for x, y in contour]
        ImageDraw.Draw(part).polygon(points, fill=1)
        inside = ImageChops.logical_xor(inside, part)
    ys, xs = np.nonzero(np.array(inside))
    if len(xs) == 0:
        ys, xs = np.mgrid[0:GRID, 0:GRID].reshape(2, -1)
    points = np.stack([box.x + (xs + 0.5) * dx, box.y + (ys + 0.5) * dy, np.ones(len(xs))])

    space = np.eye(3)
    if gradient.get("gradientUnits") != "userSpaceOnUse":
        space = np.array([[box.w, 0, box.x], [0, box.h, box.y], [0, 0, 1.0]])
    if gradient.get("gradientTransform"):
        m = Affine2D.fromstring(gradient.get("gradientTransform"))
        space = space @ np.array([[m.a, m.c, m.e], [m.b, m.d, m.f], [0, 0, 1.0]])
    # A last step puts the gradient itself on the unit: 0 to 1 along x for a
    # linear one, a circle of radius 1 for a radial one.
    if tag(gradient) == "linearGradient":
        x1, y1 = attribute(gradient, "x1", "0"), attribute(gradient, "y1", "0")
        vx = attribute(gradient, "x2", "1") - x1
        vy = attribute(gradient, "y2", "0") - y1
        if vx == vy == 0:
            vx = 1.0
        space = space @ np.array([[vx, -vy, x1], [vy, vx, y1], [0, 0, 1.0]])
        along = (np.linalg.inv(space) @ points)[0]
    else:
        r = attribute(gradient, "r", "0.5") or 1
        cx, cy = attribute(gradient, "cx", "0.5"), attribute(gradient, "cy", "0.5")
        space = space @ np.array([[r, 0, cx], [0, r, cy], [0, 0, 1.0]])
        x, y, _ = np.linalg.inv(space) @ points
        along = np.hypot(x, y)
    table = stops(gradient, by_id)
    colours = np.stack([np.interp(along, table[:, 0], table[:, i]) for i in (1, 2, 3, 4)], axis=1)
    colours[:, 3] *= opacity
    return Shading(space, along, colours)


def attribute(gradient, name: str, default: str) -> float:
    return number(gradient.get(name, default))


def beyond(gradient, space: np.ndarray, cut: float) -> SVGPath:
    """The region on one side of a cut: past it if linear, within it if radial."""

    def at(x: float, y: float) -> str:
        px, py, _ = space @ (x, y, 1)
        return f"{px:.4f},{py:.4f}"

    if tag(gradient) == "linearGradient":
        far = 1000
        return SVGPath(
            d=f"M{at(cut, -far)} L{at(far, -far)} L{at(far, far)} L{at(cut, far)} Z"
        )
    r, k = cut, cut * 0.5522847
    return SVGPath(
        d=f"M{at(r, 0)} C{at(r, k)} {at(k, r)} {at(0, r)} C{at(-k, r)} {at(-r, k)} {at(-r, 0)}"
        f" C{at(-r, -k)} {at(-k, -r)} {at(0, -r)} C{at(k, -r)} {at(r, -k)} {at(r, 0)} Z"
    )


def flat(path: SVGPath, gradient, by_id, opacity: float, least: float) -> list:
    """The shape in flat colours: whole in the mean of its gradient, or, where
    the gradient joins colours too far apart to share a mean and the shape
    covers at least the area given, in bands."""
    shade = shading(path, gradient, by_id, opacity)
    cuts = shade.cuts() if area(path) >= least else []
    if not cuts:
        return [(path, shade.mean())]
    along = shade.along
    if tag(gradient) == "radialGradient":
        along, cuts = -along, cuts[::-1]  # from the rim to the middle
    limits = [-np.inf, *(-c if along is not shade.along else c for c in cuts), np.inf]
    bands = [(along >= a) & (along < b) for a, b in zip(limits, limits[1:])]
    regions = [tuple(beyond(gradient, shade.space, c).as_cmd_seq()) for c in cuts]
    # Opaque bands are laid over each other, so that no gap shows between
    # them. See-through ones would show through, so they lie side by side.
    opaque = shade.colours[:, 3].min() > 0.999
    parts = []
    for i, band in enumerate(bands):
        if not band.any():
            continue
        try:
            commands = tuple(path.as_cmd_seq())
            if i > 0:
                commands = tuple(intersection([commands, regions[i - 1]], ["nonzero"] * 2))
            if i < len(regions) and not opaque:
                commands = tuple(difference([commands, regions[i]], ["nonzero"] * 2))
        except PathOpsError as error:
            print(f"not cut into bands: {error!r}", file=sys.stderr)
            return [(path, shade.mean())]
        if commands:
            parts.append((SVGPath.from_commands(commands), shade.mean(band)))
    return parts


def area(path: SVGPath) -> float:
    try:
        return abs(path_area(tuple(path.as_cmd_seq()), "nonzero"))
    except PathOpsError:
        box = path.bounding_box()
        return box.w * box.h


@dataclass
class Shape:
    path: SVGPath
    colour: tuple  # red, green and blue to 255, alpha to 1

    def __post_init__(self):
        b = self.path.bounding_box()
        self.box = (b.x, b.y, b.x + b.w, b.y + b.h)
        self.area = area(self.path)

    def touches(self, other: "Shape") -> bool:
        a, b = self.box, other.box
        if a[2] <= b[0] or b[2] <= a[0] or a[3] <= b[1] or b[3] <= a[1]:
            return False
        both = [tuple(self.path.as_cmd_seq()), tuple(other.path.as_cmd_seq())]
        try:
            shared = list(intersection(both, ["nonzero", "nonzero"]))
            return abs(path_area(shared, "nonzero")) > TOUCH
        except PathOpsError:
            return True


def share_colours(shapes: list) -> None:
    """Gives shapes of nearly one colour the colour of the largest of them."""
    kept = []
    for shape in sorted(shapes, key=lambda s: -s.area):
        *rgb, alpha = shape.colour
        for other in kept:
            *rgb2, alpha2 = other
            near = max(abs(p - q) for p, q in zip(rgb, rgb2)) <= TOLERANCE
            if near and (alpha == 1) == (alpha2 == 1) and abs(alpha - alpha2) * 255 <= TOLERANCE:
                shape.colour = other
                break
        else:
            kept.append(shape.colour)


def stack(shapes: list) -> list:
    """The layers, each a list of shapes of one colour that draw as one."""
    layers = []
    for shape in shapes:
        for layer in reversed(layers):
            touches = None
            if layer[0].colour == shape.colour:
                # Two see-through shapes that overlap are darker there.
                if shape.colour[3] == 1 or not any(shape.touches(s) for s in layer):
                    layer.append(shape)
                    break
                touches = True
            if touches or any(shape.touches(s) for s in layer):
                layers.append([shape])
                break
        else:
            layers.append([shape])
    return layers


def joined(layer: list) -> list:
    """The layer's shapes as one path, or as they are if joining them fails."""
    if len(layer) == 1:
        return [layer[0].path]
    try:
        parts = [tuple(s.path.as_cmd_seq()) for s in layer]
        commands = list(union(parts, ["nonzero"] * len(parts)))
        whole = abs(path_area(commands, "nonzero"))
        areas = [s.area for s in layer]
        if max(areas) * 0.99 - TOUCH <= whole <= sum(areas) * 1.01 + TOUCH:
            return [SVGPath.from_commands(commands)]
    except PathOpsError as error:
        print(f"not joined: {error!r}", file=sys.stderr)
    return [s.path for s in layer]


def clipped(path: SVGPath, view: tuple) -> SVGPath | None:
    """The part of the shape inside the drawing, or none if it has none."""
    x, y, w, h = view
    b = path.bounding_box()
    if b.x >= x and b.y >= y and b.x + b.w <= x + w and b.y + b.h <= y + h:
        return path
    frame = SVGPath(d=f"M{x},{y} L{x + w},{y} L{x + w},{y + h} L{x},{y + h} Z")
    try:
        both = [tuple(path.as_cmd_seq()), tuple(frame.as_cmd_seq())]
        commands = list(intersection(both, ["nonzero", "nonzero"]))
    except PathOpsError:
        return path
    return SVGPath.from_commands(commands) if commands else None


def flatten(source: Path) -> tuple:
    """The drawing as a flat SVG, and how many shapes it had and has."""
    root = etree.parse(str(source), etree.XMLParser(remove_comments=True)).getroot()
    for element in [e for e in root.iter() if tag(e) in ("image", "metadata", "namedview")]:
        element.getparent().remove(element)
    svg = SVG.fromstring(etree.tostring(root).decode()).topicosvg()
    by_id = {e.get("id"): e for e in svg.svg_root.iter() if e.get("id")}
    view = tuple(map(float, root.get("viewBox", "0 0 128 128").replace(",", " ").split()))
    shapes = []
    for path in svg.shapes():
        opacity = path.opacity * path.fill_opacity
        link = re.match(r"url\(#([^)]+)\)", path.fill)
        if link:
            parts = flat(path, by_id[link[1]], by_id, opacity, view[2] * view[3] * BANDED)
        else:
            c = Color.fromstring(path.fill)
            parts = [(path, (c.red, c.green, c.blue, c.alpha * opacity))]
        for part, (*rgb, alpha) in parts:
            colour = (*(round(v) for v in rgb), round(alpha, 3))
            inside = clipped(part, view) if colour[3] > 0 else None
            if inside is not None and (shape := Shape(inside, colour)).area > 0:
                shapes.append(shape)
    share_colours(shapes)

    frame = " ".join(f"{v:g}" for v in view)
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{frame}">']
    for layer in stack(shapes):
        r, g, b, alpha = layer[0].colour
        opacity = f' opacity="{alpha}"' if alpha != 1 else ""
        for path in joined(layer):
            out.append(f'<path fill="#{r:02x}{g:02x}{b:02x}"{opacity} d="{path.d}"/>')
    out.append("</svg>\n")
    return "\n".join(out), len(shapes), len(out) - 2


def write(job: tuple) -> tuple:
    source, target = job
    try:
        text, had, has = flatten(source)
        target.write_text(text)
        return source.name, had, has, None
    except Exception as error:
        return source.name, 0, 0, repr(error)


def main() -> None:
    target = Path(sys.argv[1])
    target.mkdir(parents=True, exist_ok=True)
    sources = [
        f
        for arg in map(Path, sys.argv[2:])
        for f in (sorted(arg.glob("*.svg")) if arg.is_dir() else [arg])
    ]
    # The largest first, so that none is left running alone at the end.
    sources.sort(key=lambda f: (-f.stat().st_size, f.name))
    with Pool() as pool:
        jobs = [(f, target / f.name) for f in sources]
        done = list(pool.imap_unordered(write, jobs, chunksize=4))
    failed = [(name, error) for name, _, _, error in done if error]
    for name, error in failed:
        print(f"{name}: {error}", file=sys.stderr)
    had, has = sum(d[1] for d in done), sum(d[2] for d in done)
    print(f"{len(done)} drawings, {had} shapes, now {has}", file=sys.stderr)
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
