# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Kyubi mascot generator: a seated red fox with a fan of nine tails.

Writes one self-contained SVG. From the repository root:

    uv run --no-project python docs/design/proposals/foxfire/brand/kyubi-mascot.py docs/design/proposals/foxfire/brand/kyubi-mascot.svg

--flat draws only the base shapes; --debug numbers the tail tips. The output
is deterministic (seeded), so a rerun reproduces the committed SVG.

Method: smooth gradient-shaded base forms carry the volume; on top of them go
fine hair strokes (thin curved paths following a flow field) and tapered tufts
along every silhouette and colour boundary.
"""
import math
import random
import sys

OUT = sys.argv[1]
FLAT = "--flat" in sys.argv
DEBUG = "--debug" in sys.argv
R = random.Random(23)

# ---------------------------------------------------------------- numbers


def f1(v):
    s = f"{v:.1f}"
    if s.endswith(".0"):
        s = s[:-2]
    if s.startswith("0."):
        s = s[1:]
    elif s.startswith("-0."):
        s = "-" + s[2:]
    if s in ("-0", "-", ""):
        s = "0"
    return s


def nums(*vals):
    out = ""
    for v in vals:
        s = f1(v)
        if out and not s.startswith("-"):
            out += " "
        out += s
    return out


def ints(*vals):
    out = ""
    for v in vals:
        s = str(int(v))
        if out and not s.startswith("-"):
            out += " "
        out += s
    return out


def sstep(a, b, x):
    if a == b:
        return 0.0 if x < a else 1.0
    t = (x - a) / (b - a)
    t = max(0.0, min(1.0, t))
    return t * t * (3 - 2 * t)


def clamp(x, a=0.0, b=1.0):
    return max(a, min(b, x))


_nz = {}


def vnoise(x, y, sc, seed=0):
    """Smooth value noise in [-1, 1]."""
    x /= sc
    y /= sc
    xi, yi = math.floor(x), math.floor(y)
    fx, fy = x - xi, y - yi

    def h(a, b):
        k = (a, b, seed)
        if k not in _nz:
            _nz[k] = R.random() * 2 - 1
        return _nz[k]
    fx = fx * fx * (3 - 2 * fx)
    fy = fy * fy * (3 - 2 * fy)
    a = h(xi, yi) + (h(xi + 1, yi) - h(xi, yi)) * fx
    b = h(xi, yi + 1) + (h(xi + 1, yi + 1) - h(xi, yi + 1)) * fx
    return a + (b - a) * fy


# ---------------------------------------------------------------- colour


def hx(s):
    s = s.lstrip("#")
    return tuple(int(s[i:i + 2], 16) for i in (0, 2, 4))


def mixc(a, b, t):
    t = clamp(t)
    return tuple(a[i] + (b[i] - a[i]) * t for i in range(3))


def hex6(c):
    return "#%02x%02x%02x" % tuple(int(round(clamp(v, 0, 255))) for v in c)


def hexq(c):
    """Colour quantised to 5 bits a channel (keeps path groups large)."""
    q = [min(255, int(round(clamp(v, 0, 255) / 8)) * 8) for v in c]
    s = "%02x%02x%02x" % tuple(q)
    if s[0] == s[1] and s[2] == s[3] and s[4] == s[5]:
        s = s[0] + s[2] + s[4]
    return "#" + s


def ramp(stops, v):
    v = clamp(v)
    for i in range(len(stops) - 1):
        a, ca = stops[i]
        b, cb = stops[i + 1]
        if v <= b:
            return mixc(ca, cb, (v - a) / (b - a) if b > a else 0)
    return stops[-1][1]


def R_(stops):
    return [(a, hx(c)) for a, c in stops]


ORANGE = R_([(0, "#4E1A08"), (0.18, "#7A2C10"), (0.34, "#9A3A16"), (0.52, "#D9601A"),
             (0.72, "#F5822F"), (0.88, "#FF9F4C"), (1, "#FFC283")])
WHITE = R_([(0, "#9C7C5E"), (0.28, "#C9AB88"), (0.52, "#E6D3B8"), (0.78, "#FFF8EE"), (1, "#FFFFFF")])
SOOT = R_([(0, "#120B08"), (0.4, "#2B1D18"), (0.7, "#4D382D"), (1, "#806352")])

LD = (-0.45, -0.89)  # toward the light

# ---------------------------------------------------------------- geometry


def cr_segs(pts, closed=True):
    n = len(pts)
    segs = []
    rng = range(n) if closed else range(n - 1)
    for i in rng:
        if closed:
            p0, p1, p2, p3 = pts[i - 1], pts[i], pts[(i + 1) % n], pts[(i + 2) % n]
        else:
            p0 = pts[max(i - 1, 0)]
            p1, p2 = pts[i], pts[i + 1]
            p3 = pts[min(i + 2, n - 1)]
        c1 = (p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6)
        c2 = (p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6)
        segs.append((p1, c1, c2, p2))
    return segs


def segs_d(segs, closed=True):
    d = "M" + nums(*segs[0][0])
    for p1, c1, c2, p2 in segs:
        d += "C" + nums(c1[0], c1[1], c2[0], c2[1], p2[0], p2[1])
    return d + ("Z" if closed else "")


def bez(p0, p1, p2, p3, t):
    u = 1 - t
    return (u * u * u * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t * t * t * p3[0],
            u * u * u * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t * t * t * p3[1])


def bez_d(p0, p1, p2, p3, t):
    u = 1 - t
    return (3 * u * u * (p1[0] - p0[0]) + 6 * u * t * (p2[0] - p1[0]) + 3 * t * t * (p3[0] - p2[0]),
            3 * u * u * (p1[1] - p0[1]) + 6 * u * t * (p2[1] - p1[1]) + 3 * t * t * (p3[1] - p2[1]))


def segs_poly(segs, n=6):
    pts = []
    for p1, c1, c2, p2 in segs:
        for k in range(n):
            pts.append(bez(p1, c1, c2, p2, k / n))
    return pts


class Poly:
    def __init__(self, pts):
        self.pts = pts
        xs = [p[0] for p in pts]
        ys = [p[1] for p in pts]
        self.bb = (min(xs), min(ys), max(xs), max(ys))

    def has(self, x, y):
        bb = self.bb
        if x < bb[0] or x > bb[2] or y < bb[1] or y > bb[3]:
            return False
        inside = False
        pts = self.pts
        j = len(pts) - 1
        for i in range(len(pts)):
            xi, yi = pts[i]
            xj, yj = pts[j]
            if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
                inside = not inside
            j = i
        return inside

    def d(self):
        return "M" + "L".join(nums(x, y) for x, y in self.pts) + "Z"

    def walk(self, step):
        """Points along the boundary every `step` px, with outward normals."""
        pts = self.pts
        # orientation
        area = sum(pts[i - 1][0] * pts[i][1] - pts[i][0] * pts[i - 1][1] for i in range(len(pts)))
        sgn = 1 if area > 0 else -1
        out = []
        carry = 0.0
        for i in range(len(pts)):
            a, b = pts[i - 1], pts[i]
            L = math.dist(a, b)
            if L == 0:
                continue
            ux, uy = (b[0] - a[0]) / L, (b[1] - a[1]) / L
            d = carry
            while d < L:
                out.append((a[0] + ux * d, a[1] + uy * d, uy * sgn, -ux * sgn))
                d += step
            carry = d - L
        return out


def sym(right, cx=0.0):
    """Right-half points from top centre to bottom centre -> closed list."""
    left = [(2 * cx - x, y) for x, y in reversed(right) if abs(x - cx) > 1e-6]
    return right + left


def shape(pts, off=(0, 0), closed=True):
    pts = [(x + off[0], y + off[1]) for x, y in pts]
    segs = cr_segs(pts, closed)
    return segs_d(segs, closed), Poly(segs_poly(segs))


def grid_points(poly, g, margin=0):
    x0, y0, x1, y1 = poly.bb
    y = y0 - margin
    out = []
    while y < y1 + margin:
        x = x0 - margin
        while x < x1 + margin:
            px, py = x + R.random() * g, y + R.random() * g
            if poly.has(px, py):
                out.append((px, py))
            x += g
        y += g
    return out


# ---------------------------------------------------------------- fur


class Fur:
    """Collects tufts (filled, tapered) and hairs (thin strokes)."""

    def __init__(self):
        self.sl = []
        self.hairs = []

    def tuft(self, order, col, x, y, ang, L, w, bend=0.0):
        dx, dy = math.cos(ang), math.sin(ang)
        px, py = -dy, dx
        tx, ty = dx * L + px * bend * L, dy * L + py * bend * L
        c1 = (dx * L * 0.36 + px * w, dy * L * 0.36 + py * w)
        c2 = (dx * L * 0.36 - px * w, dy * L * 0.36 - py * w)
        self.sl.append((order, hexq(col), (x, y, c1, (tx, ty), c2)))

    def hair(self, col, x, y, ang, L, bend=0.0, w=0):
        dx, dy = math.cos(ang), math.sin(ang)
        px, py = -dy, dx
        self.hairs.append((w, hexq(col), (x, y, dx * L * 0.5 + px * bend * L, dy * L * 0.5 + py * bend * L,
                                          dx * L, dy * L)))

    @staticmethod
    def _tufts_d(items):
        items = sorted(items, key=lambda it: (round(it[1] / 24), it[0]))
        d = []
        cx = cy = None
        for x, y, c1, t, c2 in items:
            # half-pixel precision, kept as scaled integers
            X, Y = round(x * 2) / 2, round(y * 2) / 2
            tx, ty = round(t[0] * 2) / 2, round(t[1] * 2) / 2
            if cx is None:
                s = "M" + nums(X, Y)
            else:
                s = "m" + nums(X - cx, Y - cy)
            s += "q" + nums(c1[0], c1[1], tx, ty) + "q" + nums(c2[0] - tx, c2[1] - ty, -tx, -ty) + "z"
            cx, cy = X, Y
            d.append(s)
        return "".join(d)

    @staticmethod
    def _hairs_d(items):
        items = sorted(items, key=lambda it: (round(it[1] / 20), it[0]))
        d = []
        cx = cy = None
        for x, y, qx, qy, ex, ey in items:
            X, Y = round(x), round(y)
            EX, EY = round(ex), round(ey)
            if cx is None:
                s = "M" + ints(X, Y)
            else:
                s = "m" + ints(X - cx, Y - cy)
            s += "q" + ints(round(qx), round(qy), EX, EY)
            cx, cy = X + EX, Y + EY
            d.append(s)
        return "".join(d)

    def emit(self, chunk=160, widths=(1.3, 0.9), hair_op=0.85, hairs_first=True):
        if FLAT:
            return ""
        tufts = []
        self.sl.sort(key=lambda s: s[0])
        for i in range(0, len(self.sl), chunk):
            groups = {}
            for _, c, it in self.sl[i:i + chunk]:
                groups.setdefault(c, []).append(it)
            for c, its in groups.items():
                tufts.append(f'<path fill="{c}" d="{self._tufts_d(its)}"/>')
        hairs = []
        if self.hairs:
            for wi, wv in enumerate(widths):
                groups = {}
                for w, c, it in self.hairs:
                    if w == wi:
                        groups.setdefault(c, []).append(it)
                if not groups:
                    continue
                hairs.append(f'<g fill="none" stroke-linecap="round" stroke-width="{f1(wv)}" opacity="{hair_op}">')
                for c, its in groups.items():
                    hairs.append(f'<path stroke="{c}" d="{self._hairs_d(its)}"/>')
                hairs.append("</g>")
        parts = hairs + tufts if hairs_first else tufts + hairs
        return "\n".join(parts)

    def count(self):
        return len(self.sl) + len(self.hairs)


def tone3(v, amt=0.15):
    """Pick a dark, mid or light variant of a value."""
    r = R.random()
    if r < 0.3:
        return v - amt * R.uniform(0.7, 1.3)
    if r < 0.72:
        return v + R.gauss(0, 0.03)
    return v + amt * R.uniform(0.6, 1.1)


# ---------------------------------------------------------------- layout

CX = 400
ROOT = (400, 604)
HX, HY = 400, 280          # head origin: midpoint between the eyes
TILT = -3.5                # degrees, about the neck
HS = 1.07                  # head scale
PIV = (400, 352)


def rot(p, deg=TILT, c=PIV):
    a = math.radians(deg)
    x, y = (p[0] - c[0]) * HS, (p[1] - c[1]) * HS
    return (c[0] + x * math.cos(a) - y * math.sin(a), c[1] + x * math.sin(a) + y * math.cos(a))


def H(pts):
    return [(x + HX, y + HY) for x, y in pts]


HEAD_TF = f'transform="translate({PIV[0]} {PIV[1]}) rotate({TILT}) scale({HS}) translate({-PIV[0]} {-PIV[1]})"'

# ---- body silhouettes (canvas coordinates) ----
BODY_R = [(0, 344), (44, 348), (60, 380), (70, 428), (78, 484), (91, 534),
          (115, 580), (124, 616), (115, 645), (72, 653), (0, 653)]
BODY_D, BODY = shape(sym([(x + CX, y) for x, y in BODY_R], CX))

HEAD_R = [(0, -67), (30, -67), (58, -55), (76, -35), (86, -10), (94, 14), (105, 39),
          (84, 56), (60, 67), (36, 78), (0, 87)]
HEAD_D, HEAD = shape(sym(HEAD_R), (HX, HY))
HEAD_ROT = Poly([rot(p) for p in HEAD.pts])

WHITE_R = [(0, 70), (9, 60), (12, 50), (15, 36), (21, 22), (34, 21), (50, 17), (68, 11),
           (88, 14), (103, 38), (84, 56), (60, 67), (36, 78), (0, 87)]
_wl = [(-x, y) for x, y in reversed(WHITE_R) if x != 0]
WHITE_D, WHITEP = shape(WHITE_R + _wl, (HX, HY))

BIB_R = [(0, 350), (36, 356), (46, 386), (48, 418), (42, 448), (28, 470), (12, 484), (0, 478)]
BIB_D, BIB = shape(sym([(x + CX, y) for x, y in BIB_R], CX))

THIGH = (80, 598, 47, 57)  # dx, cy, rx, ry

# ---- tails ----


def prof(t):
    """Half-width profile of a fox brush: thick for most of its length."""
    if t < 0.42:
        u = t / 0.42
        u = u * u * (3 - 2 * u)
        return 0.42 + 0.58 * u
    if t < 0.70:
        return 1.0
    u = (t - 0.70) / 0.30
    return max(0.0, 1 - u ** 2.1) ** 0.72


class Tail:
    def __init__(self, a_deg, L, b0_deg, b1_deg, hw, dv=0.0):
        self.dv = dv
        a = math.radians(a_deg)
        b0, b1 = math.radians(b0_deg), math.radians(b1_deg)
        self.L, self.hw = L, hw
        p0 = ROOT
        d0 = (math.sin(a + b0), -math.cos(a + b0))
        d1 = (math.sin(a + b1), -math.cos(a + b1))
        p3 = (p0[0] + L * math.sin(a), p0[1] - L * math.cos(a))
        p1 = (p0[0] + d0[0] * L / 3, p0[1] + d0[1] * L / 3)
        p2 = (p3[0] - d1[0] * L / 3, p3[1] - d1[1] * L / 3)
        self.P = (p0, p1, p2, p3)
        pts_r, pts_l = [], []
        n = 40
        for i in range(n + 1):
            t = i / n
            x, y = self.pt(t)
            nx, ny = self.nrm(t)
            w = hw * prof(t)
            pts_r.append((x + nx * w, y + ny * w))
            pts_l.append((x - nx * w, y - ny * w))
        self.poly = Poly(pts_r + pts_l[::-1])
        self.tw = 0.855

    def pt(self, t):
        return bez(*self.P, t)

    def tan(self, t):
        dx, dy = bez_d(*self.P, t)
        m = math.hypot(dx, dy)
        return dx / m, dy / m

    def nrm(self, t):
        tx, ty = self.tan(t)
        return -ty, tx

    def tip(self):
        x, y = self.pt(1)
        tx, ty = self.tan(1)
        return x + tx * 14, y + ty * 14

    def line_d(self, t0, t1, off, n=10):
        pts = []
        for i in range(n + 1):
            t = t0 + (t1 - t0) * i / n
            x, y = self.pt(t)
            nx, ny = self.nrm(t)
            w = self.hw * prof(t) * off
            pts.append((x + nx * w, y + ny * w))
        return segs_d(cr_segs(pts, False), False)


# angle from vertical (deg, + = right), length, start bend, end bend, max half-width
TAILS = [
    Tail(2, 552, -5, 6, 40, -0.06),
    Tail(-19.5, 480, 7, -10, 40), Tail(23, 500, -5, 9, 40),
    Tail(-42, 436, 6, -11, 39), Tail(43, 422, -9, 8, 39),
    Tail(-63, 368, 9, -6, 38), Tail(65, 380, -8, 5, 38),
    Tail(-86, 340, -4, 17, 36), Tail(83, 330, 5, -14, 36),
]


def tail_v(t):
    return 0.25 + 0.45 * sstep(0.24, 0.72, t)


def tail_fur(T, later, fur):
    def hidden(x, y, ex, ey):
        for P in later:
            if P.has(x, y) and P.has(ex, ey):
                return True
        return False

    def lit_of(t, s):
        nx, ny = T.nrm(t)
        return s * (nx * LD[0] + ny * LD[1])

    def place(t, s):
        hw = T.hw * prof(t)
        x, y = T.pt(t)
        tx, ty = T.tan(t)
        return x - ty * s * hw, y + tx * s * hw, math.atan2(ty, tx)

    def brown():
        return mixc(ramp(SOOT, R.uniform(0.3, 0.65)), hx("#7A2C10"), R.uniform(0.25, 0.6))

    def band(t, w=0.055):
        return math.exp(-((t - 0.81) / w) ** 2)

    L = T.L
    # --- fine hairs over the whole brush
    g = TAIL_G
    nt = int(L / g)
    for it in range(nt):
        t0 = 0.05 + 0.95 * it / nt
        ns = max(2, int(round(2 * T.hw * prof(t0) / g)))
        for k in range(ns):
            t = min(0.995, t0 + R.random() * 0.95 / nt)
            s = -1 + 2 * (k + R.random()) / ns
            x, y, ta = place(t, s * 0.97)
            ang = ta + s * math.radians(16) * (1 - 0.6 * sstep(0.82, 1, t)) + R.gauss(0, 0.08)
            ang += 0.22 * vnoise(x, y, 34, 1)
            Ln = R.uniform(14, 26)
            ex, ey = x + math.cos(ang) * Ln, y + math.sin(ang) * Ln
            if hidden(x, y, ex, ey):
                continue
            lit = lit_of(t, s)
            lowf = vnoise(x, y, 26, 2)
            tw = T.tw + 0.02 * vnoise(x, y, 18, 3)
            wi = 0 if R.random() < 0.7 else 1
            if t > tw:
                if R.random() < 0.5:
                    continue
                v = 0.76 + 0.22 * lit - 0.30 * s * s + 0.05 * lowf
                col = ramp(WHITE, clamp(tone3(v, 0.08), 0.2, 1))
            elif R.random() < 0.04 + 0.30 * band(t):
                col = brown()
                wi = 1
            else:
                v = tail_v(t) + T.dv + 0.16 * lit - 0.24 * s * s + 0.07 * lowf
                col = ramp(ORANGE, tone3(v, 0.14))
            fur.hair(col, x, y, ang, Ln, R.uniform(-0.14, 0.14), wi)
    # --- edge tufts: short, laid back along the brush, tips curling inward
    step = 4.4 / L
    t = 0.06
    while t < 1.0:
        for sg in (-1, 1):
            tt = min(0.999, t + R.uniform(0, step))
            s = sg * R.uniform(0.78, 1.0)
            x, y, ta = place(tt, s)
            conv = 1 - 0.75 * sstep(0.84, 1, tt)
            ang = ta + sg * math.radians(R.uniform(5, 22)) * conv + R.gauss(0, 0.05)
            Ln = R.uniform(13, 24) * (1.0 + 0.25 * sstep(0.85, 1, tt))
            ex, ey = x + math.cos(ang) * Ln, y + math.sin(ang) * Ln
            if hidden(x, y, ex, ey):
                continue
            lit = lit_of(tt, s)
            tw = T.tw + R.gauss(0, 0.018)
            if tt > tw:
                v = 0.60 + 0.16 * lit + R.gauss(0, 0.035)
                col = ramp(WHITE, clamp(v, 0.25, 0.76))
            elif R.random() < 0.03 + 0.28 * band(tt, 0.05):
                col = brown()
            else:
                v = tail_v(tt) + T.dv - 0.10 + 0.16 * lit + R.gauss(0, 0.05)
                col = ramp(ORANGE, v)
            fur.tuft(-tt, col, x, y, ang, Ln, Ln * 0.16, -sg * R.uniform(0.0, 0.22))
            if R.random() < 0.5:
                # a loose wisp
                a2 = ta + sg * math.radians(R.uniform(8, 30)) * conv
                fur.hair(mixc(col, (255, 236, 214), 0.25), x, y, a2, R.uniform(14, 24), -sg * R.uniform(0, 0.2), 1)
        t += step
    # --- interior locks, the ragged white-tip transition and the tip itself
    n_lock = int(L * 0.34)
    for _ in range(n_lock):
        t = R.uniform(0.12, 0.99)
        s = R.uniform(-0.85, 0.85)
        x, y, ta = place(t, s)
        ang = ta + s * math.radians(15) * (1 - 0.7 * sstep(0.84, 1, t)) + R.gauss(0, 0.07)
        Ln = R.uniform(18, 30)
        ex, ey = x + math.cos(ang) * Ln, y + math.sin(ang) * Ln
        if hidden(x, y, ex, ey):
            continue
        lit = lit_of(t, s)
        tw = T.tw + R.gauss(0, 0.03)
        if t > tw - 0.035:
            v = 0.80 + 0.22 * lit - 0.28 * s * s + R.gauss(0, 0.03) - 0.12 * sstep(0.9, 0.97, t)
            col = ramp(WHITE, clamp(v, 0.3, 1))
            Ln *= 1.2
        elif R.random() < 0.35 * band(t, 0.06):
            col = brown()
            Ln *= 0.8
        else:
            v = tail_v(t) + T.dv + 0.16 * lit - 0.24 * s * s + R.choice((-0.08, 0.07, 0.10))
            col = ramp(ORANGE, v)
        fur.tuft(-t, col, x, y, ang, Ln, Ln * 0.15, R.uniform(-0.12, 0.12))
    # extra white tufts crossing the guard band so it is ragged
    for _ in range(24):
        t = T.tw + R.uniform(-0.05, 0.03)
        s = R.uniform(-0.9, 0.9)
        x, y, ta = place(t, s)
        ang = ta + s * math.radians(12) + R.gauss(0, 0.1)
        Ln = R.uniform(18, 30)
        v = 0.82 + 0.22 * lit_of(t, s) - 0.25 * s * s + R.gauss(0, 0.03)
        fur.tuft(-t - 0.02, ramp(WHITE, clamp(v, 0.3, 1)), x, y, ang, Ln, Ln * 0.15, R.uniform(-0.1, 0.1))


TAIL_G = 6.6


# ---------------------------------------------------------------- build

defs = []
body = []
SIZES = {}


def add(name, s, to=None):
    SIZES[name] = SIZES.get(name, 0) + len(s)
    (body if to is None else to).append(s)


defs.append('<filter id="b1" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="1"/></filter>')
defs.append('<filter id="b3" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="3"/></filter>')
defs.append('<filter id="b7" filterUnits="userSpaceOnUse" x="0" y="0" width="800" height="700"><feGaussianBlur stdDeviation="7"/></filter>')
defs.append('<filter id="b12" filterUnits="userSpaceOnUse" x="0" y="0" width="800" height="700"><feGaussianBlur stdDeviation="12"/></filter>')
defs.append('<filter id="ro" x="-10%" y="-10%" width="120%" height="120%"><feTurbulence type="fractalNoise" baseFrequency=".11" numOctaves="2" seed="5" result="n"/><feDisplacementMap in="SourceGraphic" in2="n" scale="2.5" xChannelSelector="R" yChannelSelector="G"/></filter>')
defs.append('<radialGradient id="gs" cx="50%" cy="50%" r="50%"><stop offset="0" stop-color="#2B1D18" stop-opacity=".30"/><stop offset=".6" stop-color="#2B1D18" stop-opacity=".12"/><stop offset="1" stop-color="#2B1D18" stop-opacity="0"/></radialGradient>')

body.append('<ellipse cx="400" cy="655" rx="255" ry="15" fill="url(#gs)"/>')

# ---- tails
total = 0
for i, T in enumerate(TAILS):
    defs.append(f'<path id="t{i}" d="{T.poly.d()}"/>')
    defs.append(f'<clipPath id="k{i}"><use xlink:href="#t{i}"/></clipPath>')
    p0 = T.P[0]
    p3 = T.pt(1)
    xy = f'gradientUnits="userSpaceOnUse" x1="{f1(p0[0])}" y1="{f1(p0[1])}" x2="{f1(p3[0])}" y2="{f1(p3[1])}"'
    stops = "".join(f'<stop offset="{f1(o)}" stop-color="{hex6(ramp(ORANGE, tail_v(o) + T.dv))}"/>' for o in (0, 0.24, 0.36, 0.48, 0.6, 0.72))
    stops += '<stop offset=".78" stop-color="#E8782A"/><stop offset=".825" stop-color="#B8683A"/><stop offset=".875" stop-color="#EFDFC8"/><stop offset="1" stop-color="#FFF8EE"/>'
    defs.append(f'<linearGradient id="g{i}" {xy}>{stops}</linearGradient>')
    # edge shade: rust on the orange, warm tan on the white tip
    defs.append(f'<linearGradient id="s{i}" {xy}><stop offset="0" stop-color="#4E1A08"/><stop offset=".8" stop-color="#6A2A0E"/><stop offset=".88" stop-color="#A88660"/><stop offset="1" stop-color="#B39270"/></linearGradient>')
    defs.append(f'<linearGradient id="u{i}" {xy}><stop offset=".8" stop-color="#B08E6C" stop-opacity="0"/><stop offset=".88" stop-color="#B08E6C"/><stop offset="1" stop-color="#B08E6C"/></linearGradient>')
    halo = f'<use xlink:href="#t{i}" fill="none" stroke="url(#u{i})" stroke-width="6" stroke-linejoin="round" opacity=".5" filter="url(#b1)"/>'
    if i > 0:
        uses = "".join(f'<use xlink:href="#t{j}"/>' for j in range(i))
        defs.append(f'<clipPath id="c{i}">{uses}</clipPath>')
        body.append(f'<g clip-path="url(#c{i})"><use xlink:href="#t{i}" fill="#2A0E05" stroke="#2A0E05" stroke-width="18" opacity=".6" filter="url(#b7)"/></g>')
    body.append(halo)
    body.append(f'<use xlink:href="#t{i}" fill="url(#g{i})"/>')
    hl = T.line_d(0.2, 0.8, -0.28 if (T.nrm(0.5)[0] * LD[0] + T.nrm(0.5)[1] * LD[1]) < 0 else 0.28)
    body.append(f'<g clip-path="url(#k{i})"><use xlink:href="#t{i}" fill="none" stroke="url(#s{i})" stroke-width="34" opacity=".7" filter="url(#b7)"/>'
                f'<path d="{hl}" fill="none" stroke="#FFA554" stroke-width="20" stroke-linecap="round" opacity=".6" filter="url(#b7)"/></g>')
    fur = Fur()
    later = [BODY, HEAD_ROT] + [t.poly for t in TAILS[i + 1:]]
    tail_fur(T, later, fur)
    total += fur.count()
    add("tails", fur.emit())

# shadow of the fox on the tails
alltails = "".join(f'<use xlink:href="#t{j}"/>' for j in range(len(TAILS)))
defs.append(f'<clipPath id="ca">{alltails}</clipPath>')
defs.append(f'<path id="bd" d="{BODY_D}"/>')
defs.append(f'<path id="hd" d="{HEAD_D}"/>')
EAR_OUT = [(90, -20), (99, -56), (98, -96), (90, -128), (78, -152), (61, -136), (40, -108), (21, -84), (6, -62), (40, -34)]
EAR_D = {}
EAR_P = {}
for sg in (-1, 1):
    EAR_D[sg], EAR_P[sg] = shape(H([(sg * x, y) for x, y in EAR_OUT]))
    defs.append(f'<path id="ea{0 if sg < 0 else 1}" d="{EAR_D[sg]}"/>')
body.append('<g clip-path="url(#ca)"><g filter="url(#b12)" fill="#2A0E05" stroke="#2A0E05" stroke-width="16" opacity=".62">'
            f'<use xlink:href="#bd"/><g {HEAD_TF}><use xlink:href="#hd"/><use xlink:href="#ea0"/><use xlink:href="#ea1"/></g></g></g>')

# ---- body base
defs.append('<linearGradient id="gb" gradientUnits="userSpaceOnUse" x1="270" y1="0" x2="530" y2="0"><stop offset="0" stop-color="#B64E17"/><stop offset=".3" stop-color="#E06A1F"/><stop offset=".6" stop-color="#D9601A"/><stop offset="1" stop-color="#9A3A16"/></linearGradient>')
defs.append('<clipPath id="cb"><use xlink:href="#bd"/></clipPath>')
defs.append('<radialGradient id="gt" cx=".4" cy=".3" r=".75"><stop offset="0" stop-color="#F0802C"/><stop offset=".55" stop-color="#DC651C"/><stop offset="1" stop-color="#B04A15"/></radialGradient>')
body.append('<use xlink:href="#bd" fill="url(#gb)"/>')
tdx, tcy, trx, tryy = THIGH
bb_ = ['<g clip-path="url(#cb)">']
bb_.append('<ellipse cx="400" cy="590" rx="58" ry="92" fill="#3A1206" opacity=".85" filter="url(#b7)"/>')
for sg in (-1, 1):
    bb_.append(f'<ellipse cx="{CX + sg * tdx}" cy="{tcy}" rx="{trx + 5}" ry="{tryy + 5}" fill="#5A1E08" opacity=".5" filter="url(#b3)"/>')
    bb_.append(f'<ellipse cx="{CX + sg * tdx}" cy="{tcy}" rx="{trx}" ry="{tryy}" fill="url(#gt)" filter="url(#b1)"/>')
bb_.append("</g>")
body.append("".join(bb_))


def lerpf(a, b, t):
    return a + (b - a) * t


def body_v(x, y):
    dx = x - CX
    ax = abs(dx)
    sg = 1 if dx >= 0 else -1
    nxl = (ax - tdx) / trx
    nyl = (y - tcy) / tryy
    e = nxl * nxl + nyl * nyl
    if e < 1.0:
        ang = math.radians(90) - sg * math.radians(6 + 34 * clamp((nxl + 1) / 2))
        dot = (sg * nxl) * LD[0] + nyl * LD[1]
        v = 0.62 + 0.18 * dot - 0.20 * e * e
    else:
        ang = math.radians(90) - sg * math.radians(26) * clamp(ax / 90)
        v = 0.62 - dx / 120 * 0.09 - 0.14 * sstep(45, 110, ax)
        v -= 0.22 * sstep(425, 356, y)
        if y > 480 and ax < tdx:
            v = lerpf(v, 0.08, sstep(480, 520, y) * sstep(tdx, tdx - 22, ax))
        if ax < tdx + 10:
            v -= 0.20 * sstep(1.35, 1.0, e)
    return v, ang, e


def body_fur():
    fur = Fur()
    for x, y in grid_points(BODY, 5.6):
        if BIB.has(x, y) and BIB.has(x, y + 14):
            continue
        v, ang, e = body_v(x, y)
        v += 0.07 * vnoise(x, y, 24, 5)
        ang += R.gauss(0, 0.10) + 0.22 * vnoise(x, y, 30, 6)
        Ln = R.uniform(12, 22)
        if y + math.sin(ang) * Ln > 651:
            continue
        fur.hair(ramp(ORANGE, tone3(v, 0.14)), x, y, ang, Ln, R.uniform(-0.15, 0.15), 0 if R.random() < 0.7 else 1)
    # silhouette tufts
    for x, y, nx, ny in BODY.walk(4.2):
        if y < 372 or y > 630:
            continue
        v, ang, e = body_v(x - nx * 3, y - ny * 3)
        k = 0.5 * (1 - sstep(590, 630, y))
        fx, fy = math.cos(ang) + k * nx, math.sin(ang) + k * ny
        a2 = math.atan2(fy, fx) + R.gauss(0, 0.10)
        Ln = R.uniform(13, 22)
        sgx = 1 if nx > 0 else -1
        fur.tuft(-y, ramp(ORANGE, v - 0.04 + R.gauss(0, 0.05)), x - nx * 4, y - ny * 4, a2, Ln, Ln * 0.17,
                 sgx * R.uniform(0.0, 0.2))
    # locks
    for x, y in grid_points(BODY, 15):
        if BIB.has(x, y):
            continue
        v, ang, e = body_v(x, y)
        Ln = R.uniform(16, 26)
        if y + Ln > 651:
            continue
        fur.tuft(-y, ramp(ORANGE, v + R.choice((-0.09, 0.07, 0.10))), x, y, ang + R.gauss(0, 0.12), Ln, Ln * 0.17,
                 R.uniform(-0.12, 0.12))
    # inner edge of each thigh against the belly
    for sg in (-1, 1):
        for k in range(26):
            a = math.radians(R.uniform(95, 250))
            x = CX + sg * (tdx + math.cos(a) * trx * -1)
            y = tcy + math.sin(a) * tryy * -1
            if not BODY.has(x, y):
                continue
            ang = math.radians(90) + sg * R.uniform(0.0, 0.5)
            Ln = R.uniform(10, 18)
            if y + Ln > 651:
                continue
            fur.tuft(-y, ramp(ORANGE, 0.5 + R.gauss(0, 0.05)), x, y, ang, Ln, Ln * 0.22, R.uniform(-0.1, 0.1))
    return fur


bf = body_fur()
total += bf.count()
add("body", bf.emit())

# ---- hind feet
for sg in (-1, 1):
    cx = CX + sg * 80
    pts = [(-30, -4), (-14, -11), (10, -11), (27, -5), (32, 4), (24, 10), (-22, 10), (-33, 5)]
    d, _ = shape([(cx + sg * x, 644 + y) for x, y in pts])
    gid = "gf%d" % (0 if sg < 0 else 1)
    x1, x2 = (cx + sg * 30, cx - sg * 30)
    defs.append(f'<linearGradient id="{gid}" gradientUnits="userSpaceOnUse" x1="{x1}" y1="634" x2="{x2}" y2="650"><stop offset="0" stop-color="#B04A15"/><stop offset=".4" stop-color="#5A2C18"/><stop offset="1" stop-color="#2B1D18"/></linearGradient>')
    body.append(f'<path d="{d}" fill="url(#{gid})"/>')
    f = Fur()
    for _ in range(60):
        x = R.uniform(-31, 29)
        y = R.uniform(-12, 5)
        u = (x + 31) / 60          # 0 at the toes (inner), 1 at the heel (outer)
        v = 0.36 + 0.26 * sstep(2, -12, y) + R.gauss(0, 0.06)
        col = mixc(ramp(SOOT, v), ramp(ORANGE, 0.45), sstep(0.35, 0.95, u) * R.uniform(0.6, 1))
        f.hair(col, cx + sg * x, 644 + y, math.radians(90) + sg * R.uniform(0.5, 1.2), R.uniform(7, 12),
               R.uniform(-0.1, 0.1), 0)
    for k in range(9):
        x = -2 + k * 4 + R.uniform(-1, 1)
        f.tuft(0, ramp(ORANGE, 0.5 + R.gauss(0, 0.05)), cx + sg * x, 630 + R.uniform(-3, 1),
               math.radians(90) + sg * R.uniform(0.2, 0.7), R.uniform(7, 11), 2.4, 0)
    total += f.count()
    add("feet", f.emit())
    for k in range(3):
        tx_ = cx - sg * (9 + k * 9)
        body.append(f'<path d="M{nums(tx_, 645)}q{nums(-sg * 1.5, 5, -sg * 0.5, 9)}" stroke="#120B08" stroke-width="1.3" fill="none" stroke-linecap="round" opacity=".8"/>')
    body.append(f'<path d="M{nums(cx - sg * 30, 640)}q{nums(sg * 12, -7, sg * 28, -5)}" stroke="#7A5E4E" stroke-width="1.6" fill="none" stroke-linecap="round" opacity=".55" filter="url(#b1)"/>')

# ---- front legs


def stock_y(lx):
    return 566 - 20 * (1 - lx * lx)


for sg in (-1, 1):
    cx = CX + sg * 25
    li = 0 if sg < 0 else 1
    pts = [(-17, 462), (17, 462), (16, 520), (13.5, 575), (11.5, 610), (14, 630), (-14, 630), (-11.5, 610), (-13.5, 575), (-16, 520)]
    d, P = shape([(cx + x, y) for x, y in pts])
    body.append(f'<g clip-path="url(#cb)"><path d="{d}" transform="translate(5 2)" fill="#2A0E05" opacity=".5" filter="url(#b3)"/></g>')
    defs.append(f'<linearGradient id="gl{li}" gradientUnits="userSpaceOnUse" x1="0" y1="470" x2="0" y2="640"><stop offset="0" stop-color="#B04A15"/><stop offset=".3" stop-color="#C05417"/><stop offset=".46" stop-color="#8A3413"/><stop offset=".58" stop-color="#3A2218"/><stop offset=".7" stop-color="#2B1D18"/><stop offset="1" stop-color="#1E1410"/></linearGradient>')
    defs.append(f'<linearGradient id="gm{li}" gradientUnits="userSpaceOnUse" x1="{cx - 16}" y1="0" x2="{cx + 16}" y2="0"><stop offset="0" stop-color="#000" stop-opacity=".0"/><stop offset=".3" stop-color="#FFC283" stop-opacity=".18"/><stop offset=".55" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity=".4"/></linearGradient>')
    body.append(f'<path d="{d}" fill="url(#gl{li})"/><path d="{d}" fill="url(#gm{li})"/>')
    f = Fur()
    for x, y in grid_points(P, 3.9):
        lx = (x - cx) / 15
        ys = stock_y(lx) + 9 * vnoise(x, y, 9, 8)
        ang = math.radians(90) + lx * 0.16 + R.gauss(0, 0.09)
        if y > ys:
            rim = sstep(0.45, 1.0, abs(lx)) * (1.0 if lx < 0 else 0.75)
            v = 0.34 + 0.42 * rim + 0.14 * (R.random() < 0.3) + R.gauss(0, 0.04)
            col = ramp(SOOT, v)
        else:
            v = 0.66 - 0.22 * lx * lx - 0.07 * lx - 0.24 * sstep(505, 468, y)
            v -= 0.14 * sstep(ys - 36, ys, y)
            col = ramp(ORANGE, tone3(v, 0.12))
        f.hair(col, x, y, ang, R.uniform(7, 12), R.uniform(-0.1, 0.1), 0)
    # ragged top of the stocking: orange tufts hanging over the black
    for k in range(34):
        lx = R.uniform(-0.95, 0.95)
        x = cx + lx * 14.5
        y = stock_y(lx) + R.uniform(-22, -4)
        v = 0.50 - 0.16 * lx * lx - 0.04 * lx + R.gauss(0, 0.05)
        f.tuft(-y, ramp(ORANGE, v), x, y, math.radians(90) + lx * 0.15 + R.gauss(0, 0.1), R.uniform(11, 19), 2.4, 0)
    # side fluff so the leg edge is not a ruled line
    for x, y, nx, ny in P.walk(4.2):
        if y < 478 or y > 620 or abs(ny) > 0.5:
            continue
        lx = (x - cx) / 15
        inner_side = (nx > 0) == (sg < 0)
        if inner_side and R.random() < 0.6:
            continue
        ov = 0.15 if inner_side else 0.42
        col = ramp(SOOT, 0.58 + R.gauss(0, 0.08)) if y > stock_y(lx) else ramp(ORANGE, ov + R.gauss(0, 0.05))
        a2 = math.atan2(1, 0.4 * nx) + R.gauss(0, 0.08)
        f.tuft(-y, col, x - nx * 2, y, a2, R.uniform(8, 13), 2.0, 0)
    total += f.count()
    add("legs", f.emit(widths=(1.2, 0.9)))
    # paw: four toes, a little wider than the leg
    pw = [(-15, 622), (0, 619), (15, 622), (20, 634), (21, 645), (15, 652), (-15, 652), (-21, 645), (-20, 634)]
    d, _ = shape([(cx + x, y) for x, y in pw])
    defs.append(f'<linearGradient id="gp{li}" gradientUnits="userSpaceOnUse" x1="{cx - 21}" y1="620" x2="{cx + 21}" y2="652"><stop offset="0" stop-color="#4D382D"/><stop offset=".4" stop-color="#2B1D18"/><stop offset="1" stop-color="#150D0A"/></linearGradient>')
    body.append(f'<path d="{d}" fill="url(#gp{li})"/>')
    # toe tops catch a little light; dark clefts between them
    for k in (-1.5, -0.5, 0.5, 1.5):
        tx_ = cx + k * 9.6
        body.append(f'<path d="M{nums(tx_ - 4.2, 641)}q{nums(4.2, -6.5, 8.4, 0)}" stroke="#8A6E5C" stroke-width="1.3" fill="none" stroke-linecap="round" opacity=".7"/>')
    for k in (-1, 0, 1):
        body.append(f'<path d="M{nums(cx + k * 9.6, 639.5)}q{nums(-0.8, 6, 0.3, 11.5)}" stroke="#0B0605" stroke-width="1.5" fill="none" stroke-linecap="round"/>')
    # rim light on the lit side, for dark pages
    body.append(f'<path d="M{nums(cx - 14.5, 580)}C{nums(cx - 13.5, 600, cx - 14, 618, cx - 20, 634)}Q{nums(cx - 22, 643, cx - 17, 650)}" stroke="#806352" stroke-width="1.4" fill="none" stroke-linecap="round" opacity=".6" filter="url(#b1)"/>')
    body.append(f'<path d="M{nums(cx + 20.5, 636)}Q{nums(cx + 22, 644, cx + 16, 651)}" stroke="#6B5143" stroke-width="1.2" fill="none" stroke-linecap="round" opacity=".5" filter="url(#b1)"/>')


# ---- bib
defs.append('<linearGradient id="gw" gradientUnits="userSpaceOnUse" x1="0" y1="350" x2="0" y2="520"><stop offset="0" stop-color="#B89878"/><stop offset=".35" stop-color="#EEDFCA"/><stop offset=".7" stop-color="#FFF8EE"/><stop offset="1" stop-color="#EBDAC2"/></linearGradient>')
defs.append('<linearGradient id="gx" gradientUnits="userSpaceOnUse" x1="336" y1="0" x2="464" y2="0"><stop offset="0" stop-color="#A88660" stop-opacity=".35"/><stop offset=".3" stop-color="#A88660" stop-opacity="0"/><stop offset=".65" stop-color="#A88660" stop-opacity="0"/><stop offset="1" stop-color="#8A6A4A" stop-opacity=".5"/></linearGradient>')
body.append(f'<path d="{BIB_D}" fill="url(#gw)"/><path d="{BIB_D}" fill="url(#gx)"/>')


def bib_v(x, y):
    dx = x - CX
    ax = abs(dx)
    v = 0.86 - 0.40 * sstep(430, 360, y) - 0.14 * sstep(30, 62, ax) - 0.05 * dx / 55
    v -= 0.08 * sstep(450, 490, y)
    sg = 1 if dx >= 0 else -1
    ang = math.radians(90) - sg * math.radians(20) * clamp(ax / 55)
    return v, ang


def bib_fur():
    fur = Fur()
    for x, y in grid_points(BIB, 6.5):
        v, ang = bib_v(x, y)
        ang += R.gauss(0, 0.1) + 0.2 * vnoise(x, y, 26, 9)
        v += 0.06 * vnoise(x, y, 20, 10)
        fur.hair(ramp(WHITE, clamp(tone3(v - 0.06, 0.16), 0.1, 1)), x, y, ang, R.uniform(16, 28),
                 R.uniform(-0.15, 0.15), 0 if R.random() < 0.6 else 1)
    for x, y in grid_points(BIB, 12):
        v, ang = bib_v(x, y)
        Ln = R.uniform(24, 38)
        fur.tuft(-y, ramp(WHITE, clamp(v + R.choice((-0.12, 0.04, 0.1)), 0.15, 1)), x, y, ang + R.gauss(0, 0.12), Ln,
                 Ln * 0.16, R.uniform(-0.14, 0.14))
    for x, y, nx, ny in BIB.walk(4.2):
        if y < 372:
            continue
        v, ang = bib_v(x - nx * 4, y - ny * 4)
        fx, fy = math.cos(ang) + 0.55 * nx, math.sin(ang) + 0.55 * ny
        a2 = math.atan2(fy, fx) + R.gauss(0, 0.13)
        Ln = R.uniform(16, 30) * (1 - 0.35 * sstep(440, 480, y))
        fur.tuft(-y, ramp(WHITE, clamp(v + R.gauss(0, 0.06), 0.15, 1)), x - nx * 5, y - ny * 5, a2, Ln, Ln * 0.16,
                 R.uniform(-0.12, 0.12))
    return fur


bb = bib_fur()
total += bb.count()
add("bib", bb.emit())

# chin shadow on the chest
body.append(f'<g clip-path="url(#cb)"><g transform="translate(0 13)"><use xlink:href="#hd" {HEAD_TF} fill="#3A1A0A" opacity=".45" filter="url(#b7)"/></g></g>')

# ================================================================ head group
head = []

# ---- ears
defs.append('<linearGradient id="ge" gradientUnits="userSpaceOnUse" x1="0" y1="%d" x2="0" y2="%d"><stop offset="0" stop-color="#1B110D"/><stop offset=".3" stop-color="#2B1D18"/><stop offset=".52" stop-color="#6A2E14"/><stop offset=".72" stop-color="#B04A15"/><stop offset="1" stop-color="#D9601A"/></linearGradient>' % (HY - 156, HY - 36))
defs.append('<radialGradient id="gi" cx=".5" cy=".66" r=".6"><stop offset="0" stop-color="#5E3A2C"/><stop offset=".45" stop-color="#9E7660"/><stop offset=".82" stop-color="#DCC5AA"/><stop offset="1" stop-color="#F1E2CC"/></radialGradient>')
EARS = []
for sg in (-1, 1):
    inner = [(85, -30), (95, -60), (94, -95), (87, -122), (77, -139), (64, -127), (43, -102), (25, -80), (13, -60), (48, -38)]
    do, PO = EAR_D[sg], EAR_P[sg]
    di, PI = shape(H([(sg * x, y) for x, y in inner]))
    EARS.append(Poly([rot(p) for p in PO.pts]))
    head.append(f'<path d="{do}" fill="url(#ge)" filter="url(#ro)"/>')
    head.append(f'<path d="{do}" fill="none" stroke="#9A7E6A" stroke-width="1.5" opacity=".75" filter="url(#b1)"/>')
    head.append(f'<path d="{di}" fill="url(#gi)" filter="url(#b1)"/>')
    f = Fur()
    for k in range(30):
        u = R.random() ** 1.4
        x = sg * (24 + (66 - 24) * u + R.uniform(-3, 3))
        y = -58 - (122 - 58) * u + R.uniform(-4, 4)
        ang = math.radians(-90) + sg * math.radians(R.uniform(12, 46))
        Ln = R.uniform(22, 40) * (1 - 0.55 * u)
        v = 0.80 + R.gauss(0, 0.08) - (0.08 if sg > 0 else 0)
        f.tuft(u, ramp(WHITE, v), HX + x, HY + y, ang, Ln, Ln * 0.12, sg * R.uniform(0.05, 0.25))
    for k in range(12):
        u = R.random()
        x = sg * (84 + (92 - 84) * u + R.uniform(-2, 2))
        y = -34 - 50 * u
        ang = math.radians(-90) - sg * math.radians(R.uniform(8, 36))
        Ln = R.uniform(10, 20)
        f.tuft(u, ramp(WHITE, 0.60 + R.gauss(0, 0.07)), HX + x, HY + y, ang, Ln, Ln * 0.13, -sg * R.uniform(0.05, 0.2))
    # short fuzz along the rim
    for x, y, nx, ny in PO.walk(4.5):
        if y > HY - 50:
            continue
        up = sstep(HY - 60, HY - 120, y)
        col = mixc(hx("#B04A15"), hx("#2B1D18"), up)
        col = mixc(col, hx("#806352"), 0.25 * R.random())
        a2 = math.atan2(-1 + 0.6 * ny, 0.6 * nx) + R.gauss(0, 0.15)
        if R.random() < 0.0:
            f.hair(col, x - nx * 2, y - ny * 2, a2, R.uniform(3, 6), 0, 0)
    total += f.count()
    add("ears", f.emit(widths=(1.1, 0.8)), head)

# ---- head base
defs.append('<radialGradient id="gh" gradientUnits="userSpaceOnUse" cx="%d" cy="%d" r="125"><stop offset="0" stop-color="#F0802C"/><stop offset=".55" stop-color="#DC651C"/><stop offset="1" stop-color="#A84615"/></radialGradient>' % (HX - 12, HY - 22))
head.append('<use xlink:href="#hd" fill="url(#gh)"/>')
defs.append('<clipPath id="ch"><use xlink:href="#hd"/></clipPath>')
defs.append('<linearGradient id="gc" gradientUnits="userSpaceOnUse" x1="0" y1="%d" x2="0" y2="%d"><stop offset="0" stop-color="#FFF8EE"/><stop offset=".6" stop-color="#F3E6D2"/><stop offset="1" stop-color="#C9AB88"/></linearGradient>' % (HY + 10, HY + 90))
head.append(f'<g clip-path="url(#ch)"><path d="{WHITE_D}" fill="url(#gc)" filter="url(#b1)"/>'
            # muzzle volume: soft shade under the cheeks' outer ends and under the chin
            f'<ellipse cx="{HX - 86}" cy="{HY + 48}" rx="26" ry="16" fill="#A88660" opacity=".4" filter="url(#b3)"/>'
            f'<ellipse cx="{HX + 86}" cy="{HY + 48}" rx="28" ry="18" fill="#9C7C5E" opacity=".5" filter="url(#b3)"/>'
            '</g>')

EYE = (38, -1)


def head_v(x, y, jx=0.0, jy=0.0):
    """Material ('w' or 'o'), value and flow angle at a head-local point."""
    ax = abs(x)
    sg = 1 if x >= 0 else -1
    ox, oy = ax, y - 46
    dist = math.hypot(ox, oy)
    # radial flow from the nose over the forehead ...
    if y < -8:
        rx, ry = ox * 1.25, oy - 30
    else:
        rx, ry = ox, oy
    m = math.hypot(rx, ry) or 1
    rx, ry = rx / m, ry / m
    # ... and a cheek flow that sweeps out and then down into the ruff
    th = math.radians(-6 + 46 * sstep(20, 105, ax) + 28 * sstep(36, 80, y))
    wc = sstep(-4, 16, y) * sstep(8, 24, ax)
    fx, fy = rx * (1 - wc) + math.cos(th) * wc, ry * (1 - wc) + math.sin(th) * wc
    ang = math.atan2(fy, fx * sg)
    if WHITEP.has(x + HX + jx, y + HY + jy):
        v = 0.90 - 0.24 * sstep(55, 104, ax) - 0.30 * sstep(66, 88, y) - 0.05 * x / 100
        return "w", v, ang, dist
    v = 0.64 - 0.05 * x / 90
    v += 0.05 * sstep(-40, -66, y)                       # crown catches the light
    v -= 0.14 * sstep(60, 100, ax)
    de = math.hypot(ax - EYE[0], (y - EYE[1]) * 1.3)
    v -= 0.16 * sstep(30, 16, de)
    if ax < 20 and y > 0:
        v += 0.10 * (1 - ax / 20) - 0.12 * sstep(9, 19, ax)
    if y < -5 and ax < 30:
        v += 0.05
    return "o", v, ang, dist


def head_fur():
    fur = Fur()
    for px, py in grid_points(HEAD, HEAD_G):
        x, y = px - HX, py - HY
        ax = abs(x)
        if ((ax - EYE[0]) / 18) ** 2 + ((y - EYE[1]) / 12) ** 2 < 1:
            continue
        if (x / 16) ** 2 + ((y - 58) / 12) ** 2 < 1:
            continue
        m, v, ang, dist = head_v(x, y, R.uniform(-3, 3), R.uniform(-3, 3))
        ang += R.gauss(0, 0.11) + 0.15 * vnoise(px, py, 22, 12)
        Ln = (4.5 + 15 * sstep(14, 112, dist)) * R.uniform(0.85, 1.25)
        brow = sstep(8, -12, y)
        Ln *= 1 - 0.35 * brow
        v += 0.05 * vnoise(px, py, 16, 13)
        if m == "w":
            col = ramp(WHITE, clamp(tone3(v - 0.04, 0.10), 0.2, 1))
        else:
            col = ramp(ORANGE, tone3(v, 0.12 - 0.04 * brow))
        fur.hair(col, px, py, ang, Ln, R.uniform(-0.12, 0.12), 0 if dist > 40 and R.random() < 0.6 else 1)
    # silhouette: long ruff tufts on the cheeks, short ones over the crown
    for px, py, nx, ny in HEAD.walk(2.9):
        x, y = px - HX, py - HY
        m, v, ang, dist = head_v(x - nx * 5, y - ny * 5)
        ruff = sstep(-20, 30, y)
        fx, fy = math.cos(ang) + 0.45 * nx, math.sin(ang) + 0.45 * ny + 0.3 * ruff
        a2 = math.atan2(fy, fx) + R.gauss(0, 0.12)
        Ln = (6 + 20 * ruff) * R.uniform(0.75, 1.3)
        if y > 70:
            Ln *= 0.6
        col = ramp(WHITE, clamp(v + R.gauss(0, 0.05), 0.2, 1)) if m == "w" else ramp(ORANGE, v + R.gauss(0, 0.05))
        sgx = 1 if x > 0 else -1
        fur.tuft(-dist, col, px - nx * 5, py - ny * 5, a2, Ln, Ln * 0.15, sgx * R.uniform(0.0, 0.2))
    # cheek locks inside the ruff
    for px, py in grid_points(HEAD, 8):
        x, y = px - HX, py - HY
        if abs(x) < 46 or y < 8:
            continue
        m, v, ang, dist = head_v(x, y)
        Ln = R.uniform(14, 24)
        col = ramp(WHITE, clamp(v + R.choice((-0.09, 0.03, 0.07)), 0.2, 1)) if m == "w" else ramp(ORANGE, v + R.choice((-0.08, 0.08)))
        fur.tuft(-dist, col, px, py, ang + R.gauss(0, 0.1), Ln, Ln * 0.13, R.uniform(-0.12, 0.12))
    # orange fur lying over the upper edge of the white cheek
    for px, py, nx, ny in WHITEP.walk(2.4):
        x, y = px - HX, py - HY
        if abs(x) < 22 or y > 30 or ny > -0.2:
            continue
        m, v, ang, dist = head_v(x + nx * 4, y + ny * 4)
        if m != "o":
            continue
        Ln = (7 + 9 * sstep(20, 100, abs(x))) * R.uniform(0.8, 1.3)
        fur.tuft(-dist + 4, ramp(ORANGE, v + R.gauss(0, 0.05)), px + nx * R.uniform(1, 5), py + ny * R.uniform(1, 5),
                 ang + R.gauss(0, 0.12), Ln, max(1.6, Ln * 0.17), 0)
    return fur


HEAD_G = 4.0


hf = head_fur()
total += hf.count()
add("head", hf.emit(widths=(1.25, 1.0), hair_op=0.9), head)

# ---- face features
face = []
defs.append('<radialGradient id="gy" cx=".5" cy=".62" r=".6"><stop offset="0" stop-color="#F7C04E"/><stop offset=".55" stop-color="#E39A2A"/><stop offset=".85" stop-color="#B8701A"/><stop offset="1" stop-color="#8A4D10"/></radialGradient>')
for sg in (-1, 1):
    def P(x, y):
        return nums(HX + sg * x, HY + y)
    face.append(f'<path d="M{P(22, 5)}C{P(17, 16)} {P(13, 30)} {P(13, 45)}C{P(16, 32)} {P(22, 18)} {P(27, 9)}Z" fill="#3E1E10" opacity=".8" filter="url(#b1)"/>')
    face.append(f'<ellipse cx="{f1(HX + sg * 38)}" cy="{f1(HY - 1)}" rx="21" ry="13.5" fill="#6A2A0E" opacity=".45" filter="url(#b3)" transform="rotate({f1(-sg * 10)} {f1(HX + sg * 38)} {f1(HY - 1)})"/>')
    eye_d = f'M{P(22, 6)}C{P(26, -4)} {P(37, -11.3)} {P(47, -8.6)}C{P(50, -7.8)} {P(53, -6)} {P(55, -5)}C{P(51, 4)} {P(41, 10)} {P(33, 9.5)}C{P(29, 9.3)} {P(25, 8.5)} {P(22, 6)}Z'
    cid = "e%d" % (0 if sg < 0 else 1)
    defs.append(f'<clipPath id="{cid}"><path d="{eye_d}"/></clipPath>')
    face.append(f'<path d="{eye_d}" fill="#20130E" stroke="#20130E" stroke-width="3" stroke-linejoin="round"/>')
    face.append(f'<path d="M{P(24, 3)}L{P(18.5, 10.5)}L{P(27, 8.5)}Z" fill="#20130E"/>')
    face.append(f'<path d="M{P(52, -8)}L{P(59, -8)}L{P(53, -2.5)}Z" fill="#20130E"/>')
    ex, ey = HX + sg * 38.5, HY - 1.2
    face.append(f'<g clip-path="url(#{cid})"><rect x="{f1(ex - 20)}" y="{f1(ey - 14)}" width="40" height="28" fill="#3A2014"/>'
                f'<circle cx="{f1(ex)}" cy="{f1(ey)}" r="11.4" fill="url(#gy)"/>'
                f'<circle cx="{f1(ex)}" cy="{f1(ey)}" r="11.4" fill="none" stroke="#5E3208" stroke-width="1.6" opacity=".8"/>'
                f'<circle cx="{f1(ex)}" cy="{f1(ey)}" r="5.1" fill="#140C09"/>'
                f'<ellipse cx="{f1(ex)}" cy="{f1(ey - 10.5)}" rx="16" ry="6" fill="#20130E" opacity=".5" filter="url(#b1)"/>'
                f'<circle cx="{f1(ex - 3.6)}" cy="{f1(ey - 4.2)}" r="2.5" fill="#FFFDF8"/>'
                f'<circle cx="{f1(ex + 3.4)}" cy="{f1(ey + 3.6)}" r="1" fill="#FFE9C4" opacity=".6"/></g>')
    face.append(f'<path d="M{P(30, 11)}Q{P(40, 13)} {P(50, 5)}" stroke="#FFB870" stroke-width="1.2" fill="none" opacity=".45" stroke-linecap="round"/>')

nx0, ny0 = HX, HY + 58
defs.append('<linearGradient id="gn" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#4A382F"/><stop offset=".45" stop-color="#241712"/><stop offset="1" stop-color="#120B08"/></linearGradient>')
face.append(f'<ellipse cx="{nx0}" cy="{ny0 + 13}" rx="20" ry="9" fill="#8A6A50" opacity=".35" filter="url(#b3)"/>')
face.append(f'<path d="M{nums(nx0 - 15, ny0 - 8)}C{nums(nx0 - 9, ny0 - 13, nx0 + 9, ny0 - 13, nx0 + 15, ny0 - 8)}C{nums(nx0 + 17, ny0 - 1, nx0 + 8, ny0 + 9, nx0, ny0 + 10.5)}C{nums(nx0 - 8, ny0 + 9, nx0 - 17, ny0 - 1, nx0 - 15, ny0 - 8)}Z" fill="url(#gn)"/>')
face.append(f'<ellipse cx="{nx0 - 2}" cy="{ny0 - 7}" rx="8" ry="2.6" fill="#A08878" opacity=".55" filter="url(#b1)"/>')
for sg in (-1, 1):
    face.append(f'<path d="M{nums(nx0 + sg * 4, ny0 + 1)}q{nums(sg * 5, -3, sg * 8, 1)}q{nums(-sg * 4, 3, -sg * 8, -1)}z" fill="#080403"/>')
face.append(f'<path d="M{nums(nx0, ny0 + 10)}v6.5" stroke="#3A2014" stroke-width="1.6" stroke-linecap="round" fill="none"/>')
for sg in (-1, 1):
    face.append(f'<path d="M{nums(nx0, ny0 + 16.5)}c{nums(sg * 5, 5.5, sg * 14, 5, sg * 21, 0.5)}" stroke="#3A2014" stroke-width="1.7" stroke-linecap="round" fill="none" opacity=".9"/>')
    for k in range(3):
        wx, wy = nx0 + sg * (17 + k * 5), ny0 + 4 + k * 3.5
        face.append(f'<circle cx="{f1(wx)}" cy="{f1(wy)}" r=".9" fill="#3A2014" opacity=".7"/>')
        face.append(f'<path d="M{nums(wx, wy)}q{nums(sg * 28, 2 + k * 5, sg * (52 + k * 6), 12 + k * 13)}" stroke="#2B1D18" stroke-width=".7" fill="none" opacity=".45" stroke-linecap="round"/>')
head.extend(face)

body.append(f"<g {HEAD_TF}>\n" + "\n".join(h for h in head if h) + "\n</g>")

if DEBUG:
    for i, T in enumerate(TAILS):
        x, y = T.tip()
        body.append(f'<circle cx="{f1(x)}" cy="{f1(y)}" r="11" fill="#00C" /><text x="{f1(x)}" y="{f1(y + 5)}" font-size="14" fill="#fff" text-anchor="middle">{i + 1}</text>')

svg = f'''<?xml version="1.0" encoding="UTF-8"?>
<!--
SPDX-FileCopyrightText: 2026 The Kyubi contributors
SPDX-License-Identifier: GPL-3.0-or-later
-->
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 800 700" role="img" aria-labelledby="kt">
<title id="kt">Kyubi: a red fox seated facing the viewer, with nine white-tipped tails fanned out behind it</title>
<defs>
{chr(10).join(defs)}
</defs>
{chr(10).join(b for b in body if b)}
</svg>
'''
with open(OUT, "w", encoding="utf-8", newline="\n") as fh:
    fh.write(svg)

tips = [T.tip() for T in TAILS]
mind = min(math.dist(a, b) for i, a in enumerate(tips) for b in tips[i + 1:])
print("bytes", len(svg.encode("utf-8")), "items", total, "min tip distance %.0f" % mind, SIZES)
for i, (x, y) in enumerate(tips):
    inside = HEAD_ROT.has(x, y) or BODY.has(x, y) or any(E.has(x, y) for E in EARS)
    print(i + 1, "%.0f,%.0f" % (x, y), "HIDDEN" if inside else "ok")
