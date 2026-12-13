#!/usr/bin/python3 -I
"""Direction D: luminous tabletop world (as A) with C's 3D cores, nodes and drones, in C's camera. A tiny flat-shaded renderer that emits SVG.
Usage: sketch_d.py OUTFILE [--svg-only PNGSVG]"""
import math, sys, random

OUT = sys.argv[1]
W, H = 1280, 800
BW, BD = 14, 10
rnd = random.Random(7)

# ---------------- camera (world: X right, Y up, Z away from camera) ----------------
target = (7.1, 0.0, 4.4)
yaw, pitch, dist, f = math.radians(-22), math.radians(55), 17.4, 1150.0
F = (math.sin(yaw) * math.cos(pitch), -math.sin(pitch), math.cos(yaw) * math.cos(pitch))
CAM = tuple(target[i] - F[i] * dist for i in range(3))
R = (math.cos(yaw), 0.0, -math.sin(yaw))
U = (F[1] * R[2] - F[2] * R[1], F[2] * R[0] - F[0] * R[2], F[0] * R[1] - F[1] * R[0])
CX, CY = W / 2, H * 0.52


def sub(a, b): return (a[0] - b[0], a[1] - b[1], a[2] - b[2])
def add(a, b): return (a[0] + b[0], a[1] + b[1], a[2] + b[2])
def mul(a, k): return (a[0] * k, a[1] * k, a[2] * k)
def dot(a, b): return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
def cross(a, b): return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])
def norm(a):
    l = math.sqrt(dot(a, a)) or 1
    return (a[0] / l, a[1] / l, a[2] / l)


def G(x, y, z):  # game coords -> world (game z grows away from you; your side is near)
    return (x, y, BD - z)


def proj(p):
    d = sub(p, CAM)
    xc, yc, zc = dot(d, R), dot(d, U), dot(d, F)
    return (CX + f * xc / zc, CY - f * yc / zc, zc)


def S(p):
    x, y, _ = proj(p)
    return f"{x:.1f},{y:.1f}"


def depth(p): return proj(p)[2]


LIGHT = norm((-0.8, 0.75, 0.1))   # towards the sun: low from the left, so shadows fall to the right
HALF = norm(add(LIGHT, mul(F, -1)))
FILL = norm((0.75, 0.35, 0.3))   # cool rim/fill from the right


def hexrgb(h): return tuple(int(h[i:i + 2], 16) for i in (1, 3, 5))
def rgbhex(c): return "#" + "".join(f"{max(0, min(255, int(v))):02x}" for v in c)


def shade(col, n, metal=0.0, amb=0.34):
    c = hexrgb(col)
    c = (c[0] * .74, c[1] * .8, c[2] * .95 + 8)  # cooler, darker gunmetal for the night board
    lam = max(0.0, dot(n, LIGHT))
    fl = max(0.0, dot(n, FILL))
    k = amb + (1 - amb) * .85 * lam
    up = max(0.0, n[1])
    spec = metal * (max(0.0, dot(n, HALF)) ** 18) * 150
    return rgbhex((c[0] * k + spec + 12 * fl + 6 * up, c[1] * k + spec + 24 * fl + 9 * up, c[2] * k + spec + 40 * fl + 16 * up))


def paint(col, n, metal):
    c = hexrgb(col)
    lam = max(0.0, dot(n, LIGHT))
    k = .45 + .55 * lam
    spec = metal * (max(0.0, dot(n, HALF)) ** 18) * 120
    return rgbhex((c[0] * k + spec, c[1] * k + spec, c[2] * k + spec))


def glowcol(col, n):
    """Emissive parts: bright and nearly flat, with just enough shading to keep the form."""
    c = hexrgb(col)
    k = .86 + .22 * max(0.0, dot(n, LIGHT))
    return rgbhex((c[0] * k + 18, c[1] * k + 18, c[2] * k + 18))


# ---------------- meshes ----------------
class Mesh:
    def __init__(self):
        self.faces = []  # (pts_world, color, metal, emissive)

    def centre(self):
        pts = [p for f_ in self.faces for p in f_[0]]
        return mul((sum(p[0] for p in pts), sum(p[1] for p in pts), sum(p[2] for p in pts)), 1 / len(pts))


def xform(pts, yaw_=0.0, tilt_x=0.0, at=(0, 0, 0)):
    out = []
    for (x, y, z) in pts:
        if tilt_x:
            c, s = math.cos(tilt_x), math.sin(tilt_x)
            y, z = y * c - z * s, y * s + z * c
        if yaw_:
            c, s = math.cos(yaw_), math.sin(yaw_)
            x, z = x * c + z * s, -x * s + z * c
        out.append(G(at[0] + x, at[1] + y, at[2] + z))
    return out


def prism(m, n, r0, r1, y0, y1, color, at, yaw_=0.0, metal=0.3, top=None, rot=0.0, tilt_x=0.0, emissive=False, sx=1.0):
    """n-sided (frustum) prism along local y; local frame moved to game position `at`."""
    bot = [(sx * r0 * math.cos(rot + 2 * math.pi * i / n), y0, r0 * math.sin(rot + 2 * math.pi * i / n)) for i in range(n)]
    tp = [(sx * r1 * math.cos(rot + 2 * math.pi * i / n), y1, r1 * math.sin(rot + 2 * math.pi * i / n)) for i in range(n)]
    B = xform(bot, yaw_, tilt_x, at)
    T = xform(tp, yaw_, tilt_x, at)
    sub_m = Mesh()
    for i in range(n):
        j = (i + 1) % n
        sub_m.faces.append(([B[i], B[j], T[j], T[i]], color, metal, emissive))
    if r1 > 0.001:
        sub_m.faces.append((T, top or color, metal, emissive))
    sub_m.faces.append((B, color, metal, emissive))
    m.append(sub_m)


def box(m, w, d, y0, y1, color, at, yaw_=0.0, metal=0.3, top=None, tilt_x=0.0, emissive=False):
    pts = [(-w / 2, y0, -d / 2), (w / 2, y0, -d / 2), (w / 2, y0, d / 2), (-w / 2, y0, d / 2)]
    tps = [(x, y1, z) for (x, _, z) in pts]
    B = xform(pts, yaw_, tilt_x, at)
    T = xform(tps, yaw_, tilt_x, at)
    sm = Mesh()
    for i in range(4):
        j = (i + 1) % 4
        sm.faces.append(([B[i], B[j], T[j], T[i]], color, metal, emissive))
    sm.faces.append((T, top or color, metal, emissive))
    sm.faces.append((B, color, metal, emissive))
    m.append(sm)


# ---------------- game state ----------------
A = {(x, z) for x in range(1, 6) for z in range(5, 9)}
A_NEW = {(x, z) for x in (6, 7) for z in range(6, 9)}
B = {(x, z) for x in range(9, 13) for z in range(1, 5)} | {(x, z) for x in range(10, 13) for z in (5, 6)}
C = {(x, z) for x in range(0, 3) for z in range(0, 2)}
OWN = {}
for s_, o in ((A, "a"), (A_NEW, "a"), (B, "b"), (C, "c")):
    for c in s_:
        OWN[c] = o
A_ALL = A | A_NEW


def boundary_points(cells):
    pts = set()
    for x in range(BW + 1):
        for z in range(BD + 1):
            ins = [c in cells for c in ((x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z))]
            if any(ins) and not all(ins):
                pts.add((x, z))
    return pts


def boundary_edges(cells):
    e = []
    for (x, z) in cells:
        for (dx, dz, a, b) in ((0, -1, (x, z), (x + 1, z)), (0, 1, (x, z + 1), (x + 1, z + 1)),
                               (-1, 0, (x, z), (x, z + 1)), (1, 0, (x + 1, z), (x + 1, z + 1))):
            if (x + dx, z + dz) not in cells:
                e.append((a, b))
    return e


nodes = {}
for p in boundary_points(A) | boundary_points(A_ALL):
    nodes[p] = ("a", "on")
for p in boundary_points(B):
    nodes[p] = ("b", "on")
for p in boundary_points(C):
    nodes[p] = ("c", "on")
nodes[(3, 4)] = ("a", "off")
nodes[(3, 3)] = ("a", "off")
SAPPED, CLOSER = (9, 5), (8, 7)
GHOSTS = [(4, 3), (5, 3), (6, 3), (6, 4)]
PREVIEW = {(x, z) for x in range(3, 6) for z in (3, 4)}
CORES = {"a": (2, 7), "b": (11, 3), "c": (1, 1)}
DRONES = [("a", "rigger", 3.45, 4.42, 2.4), ("a", "sapper", 8.62, 4.7, 0.6), ("a", "lancer", 6.15, 3.15, 0.5),
          ("b", "rigger", 7.25, 2.55, -2.4), ("b", "lancer", 10.5, 7.5, 2.6), ("c", "rigger", 3.7, 1.5, 1.2)]
SHARDS = [(5.5, 1.5), (12.5, 8.5)]

TEAM = {"a": "#F2A93B", "b": "#3CC8E8", "c": "#E05AA8"}
PAINT = {"a": "#E89A30", "b": "#2FB4D6", "c": "#D04C98"}  # team paint on hulls: lit, not emissive
TEAMDK = {"a": "#9A5512", "b": "#1D6F8C", "c": "#83285A"}
STEEL, STEEL2, DARKM, PLATE = "#8A96A6", "#64707F", "#2C333D", "#4C5664"

out = []
w = out.append


def poly(pts2d, **a):
    attrs = " ".join(f'{k.replace("_", "-")}="{v}"' for k, v in a.items())
    w(f'<polygon points="{" ".join(pts2d)}" {attrs}></polygon>')


def line2(p, q, **a):
    attrs = " ".join(f'{k.replace("_", "-")}="{v}"' for k, v in a.items())
    w(f'<line x1="{p[0]:.1f}" y1="{p[1]:.1f}" x2="{q[0]:.1f}" y2="{q[1]:.1f}" {attrs}></line>')


def P2(x, y, z):
    sx, sy, _ = proj(G(x, y, z))
    return (sx, sy)


def scl(x, z): return 17.4 / depth(G(x, 0, z))


# ---------------- defs ----------------
w('<defs>')
w(f'<filter id="glowU" filterUnits="userSpaceOnUse" x="0" y="0" width="{W}" height="{H}"><feGaussianBlur stdDeviation="3.5" result="b"></feGaussianBlur>'
  '<feMerge><feMergeNode in="b"></feMergeNode><feMergeNode in="SourceGraphic"></feMergeNode></feMerge></filter>')
w(f'<filter id="bloom" filterUnits="userSpaceOnUse" x="0" y="0" width="{W}" height="{H}"><feGaussianBlur stdDeviation="9"></feGaussianBlur></filter>')
for o, c in TEAM.items():
    w(f'<radialGradient id="pool-{o}"><stop offset="0" stop-color="{c}" stop-opacity="0.5"></stop><stop offset="0.5" stop-color="{c}" stop-opacity="0.16"></stop><stop offset="1" stop-color="{c}" stop-opacity="0"></stop></radialGradient>')
w('<filter id="terrain" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.012 0.03" numOctaves="4" seed="4" result="n"></feTurbulence>'
  '<feColorMatrix in="n" type="matrix" values="0 0 0 0 0.24  0 0 0 0 0.21  0 0 0 0 0.19  0 0 0 1.25 -0.38" result="tint"></feColorMatrix>'
  '<feComposite in="tint" in2="SourceGraphic" operator="in" result="t"></feComposite>'
  '<feBlend in="t" in2="SourceGraphic" mode="multiply"></feBlend></filter>')
w('<filter id="grime" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="0.06" numOctaves="3" seed="9" result="n"></feTurbulence>'
  '<feColorMatrix in="n" type="matrix" values="0 0 0 0 0.35  0 0 0 0 0.37  0 0 0 0 0.42  0 0 0 0.9 -0.32" result="tint"></feColorMatrix>'
  '<feComposite in="tint" in2="SourceGraphic" operator="in" result="t"></feComposite>'
  '<feBlend in="t" in2="SourceGraphic" mode="multiply"></feBlend></filter>')
w('<filter id="shadowblur" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="2.4"></feGaussianBlur></filter>')
w('<filter id="glow" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="3" result="b"></feGaussianBlur>'
  '<feMerge><feMergeNode in="b"></feMergeNode><feMergeNode in="SourceGraphic"></feMergeNode></feMerge></filter>')
for o, c in TEAM.items():
    w(f'<radialGradient id="halo-{o}"><stop offset="0" stop-color="#FFFFFF" stop-opacity="0.95"></stop><stop offset="0.25" stop-color="{c}" stop-opacity="0.85"></stop><stop offset="1" stop-color="{c}" stop-opacity="0"></stop></radialGradient>')
w('<radialGradient id="halo-red"><stop offset="0" stop-color="#FFFFFF"></stop><stop offset="0.3" stop-color="#FF5B3A" stop-opacity="0.9"></stop><stop offset="1" stop-color="#FF5B3A" stop-opacity="0"></stop></radialGradient>')
w('<radialGradient id="halo-shard"><stop offset="0" stop-color="#FFFFFF" stop-opacity="0.9"></stop><stop offset="0.3" stop-color="#BFEFFF" stop-opacity="0.7"></stop><stop offset="1" stop-color="#BFEFFF" stop-opacity="0"></stop></radialGradient>')
w('<radialGradient id="halo-crystal"><stop offset="0" stop-color="#C9B8FF" stop-opacity="0.6"></stop><stop offset="1" stop-color="#7A5CFF" stop-opacity="0"></stop></radialGradient>')
w('<radialGradient id="vignette" cx="0.5" cy="0.48" r="0.75"><stop offset="0.6" stop-color="#000000" stop-opacity="0"></stop><stop offset="1" stop-color="#000000" stop-opacity="0.55"></stop></radialGradient>')
w('</defs>')

# ---------------- environment and board (as in A) ----------------
BG, BOARD, GRID = "#0A0F1E", "#111A30", "#25314F"
w(f'<rect x="0" y="0" width="{W}" height="{H}" fill="{BG}"></rect>')
corners = [(0, 0), (BW, 0), (BW, BD), (0, BD)]
poly([S(G(x, 0, z)) for x, z in corners], fill=BOARD)


def gcirc(cx, cz, r, n=32):
    return [S(G(cx + r * math.cos(2 * math.pi * i / n), 0, cz + r * math.sin(2 * math.pi * i / n))) for i in range(n)]


for (x, z), o in sorted(OWN.items(), key=lambda kv: -depth(G(kv[0][0] + .5, 0, kv[0][1] + .5))):
    q = [S(G(x, 0, z)), S(G(x + 1, 0, z)), S(G(x + 1, 0, z + 1)), S(G(x, 0, z + 1))]
    new = (x, z) in A_NEW
    poly(q, fill=TEAM[o], fill_opacity="0.30" if new else "0.17", **({"class": "freshfill"} if new else {}))
    cx, cz = x + .5, z + .5
    if o == "a":
        poly([S(G(cx, 0, cz - .28)), S(G(cx + .28, 0, cz)), S(G(cx, 0, cz + .28)), S(G(cx - .28, 0, cz))],
             fill="none", stroke=TEAM[o], stroke_opacity="0.55", stroke_width="1.2")
    elif o == "b":
        for kk in (.3, .7):
            line2(P2(x + kk - .2, 0, z + .15), P2(x + kk + .2, 0, z + .85), stroke=TEAM[o], stroke_opacity="0.5", stroke_width="1.2")
    else:
        for dx, dz in ((.3, .3), (.7, .3), (.3, .7), (.7, .7)):
            sx, sy = P2(x + dx, 0, z + dz)
            w(f'<circle cx="{sx:.1f}" cy="{sy:.1f}" r="{1.6 * scl(x, z):.1f}" fill="{TEAM[o]}" fill-opacity="0.6"></circle>')
for x in range(BW + 1):
    line2(P2(x, 0, 0), P2(x, 0, BD), stroke=GRID, stroke_width="1.1")
for z in range(BD + 1):
    line2(P2(0, 0, z), P2(BW, 0, z), stroke=GRID, stroke_width="1.1")

# capture preview (hover)
for a, b in boundary_edges(PREVIEW):
    line2(P2(a[0], .01, a[1]), P2(b[0], .01, b[1]), stroke="#E9F4FF", stroke_opacity="0.85", stroke_width="1.8", stroke_dasharray="6 5", **{"class": "march"})
for (x, z) in PREVIEW:
    poly([S(G(x, 0, z)), S(G(x + 1, 0, z)), S(G(x + 1, 0, z + 1)), S(G(x, 0, z + 1))], fill="#BFE3FF", fill_opacity="0.09")

# walls (claim boundaries), as in A
for cells, o in ((A_ALL, "a"), (B, "b"), (C, "c")):
    edges = boundary_edges(cells)
    w('<g filter="url(#glowU)">')
    for a, b in edges:
        line2(P2(a[0], 0, a[1]), P2(b[0], 0, b[1]), stroke=TEAM[o], stroke_width="2.4", stroke_linecap="round")
    w('</g>')
    for a, b in edges:
        line2(P2(a[0], 0, a[1]), P2(b[0], 0, b[1]), stroke="#FFFFFF", stroke_opacity="0.7", stroke_width="1.1", stroke_dasharray="3 13", **{"class": "flow"})

# capture shockwave
rip = [S(G(CLOSER[0] + 1.6 * math.cos(t), .02, CLOSER[1] + 1.6 * math.sin(t))) for t in [i * math.pi / 18 for i in range(36)]]
poly(rip, fill="none", stroke=TEAM["a"], stroke_width="3", **{"class": "ripple"})
poly(rip, fill="none", stroke="#FFE2B0", stroke_width="1.5", **{"class": "ripple r2"})

# ---------------- models ----------------
models = []  # (depth, kind, payload)


def node_model(x, z, o, st):
    m = []
    up = st == "on"
    prism(m, 6, .17, .15, 0, .06, STEEL2, (x, 0, z), metal=.4)
    prism(m, 6, .07, .05, .06, .40 if up else .26, STEEL, (x, 0, z), metal=.6, rot=.3)
    prism(m, 6, .075, .075, .18, .22, TEAM[o], (x, 0, z), metal=.2, rot=.3)
    hy = .40 if up else .26
    prism(m, 8, .11, .09, hy, hy + .05, DARKM, (x, 0, z), metal=.7)
    return m, hy


def core_model(x, z, o):
    m = []
    prism(m, 8, 1.0, .95, 0, .12, "#4A5260", (x, 0, z), metal=.4, rot=math.pi / 8)
    prism(m, 8, .8, .72, .12, .40, "#6E7A8A", (x, 0, z), metal=.5, rot=math.pi / 8)
    prism(m, 8, .73, .73, .31, .35, TEAM[o], (x, 0, z), metal=.2, rot=math.pi / 8)
    prism(m, 6, .36, .24, .40, 1.05, "#8994A3", (x, 0, z), metal=.6)
    prism(m, 6, .26, .26, .74, .80, TEAM[o], (x, 0, z), metal=.2)
    prism(m, 6, .2, .12, 1.05, 1.18, DARKM, (x, 0, z), metal=.7)
    for i in range(4):
        a = math.pi / 4 + i * math.pi / 2
        px, pz = x + .62 * math.cos(a), z + .62 * math.sin(a)
        box(m, .28, .22, .40, .58, "#5B6674", (px, 0, pz), yaw_=-a, metal=.5, top="#748093")
        box(m, .06, .06, .58, .76, STEEL, (px, 0, pz), yaw_=-a, metal=.5)
    return m


def drone_model(o, role, x, z, face):
    m = []
    if role == "rigger":
        box(m, .34, .24, .20, .32, "#7E8A9A", (x, 0, z), yaw_=face, metal=.6, top=PAINT[o])
        box(m, .22, .16, .32, .38, DARKM, (x, 0, z), yaw_=face, metal=.6)
        for side in (-1, 1):
            ax, az = x + math.cos(face) * .2 + side * -math.sin(face) * .09, z - math.sin(face) * .2 + side * -math.cos(face) * .09
            box(m, .2, .035, .14, .19, STEEL, (ax, 0, az), yaw_=face, metal=.5)
        prism(m, 6, .07, .09, .14, .20, DARKM, (x, 0, z), metal=.5)
    elif role == "lancer":
        for side in (-1, 1):
            tx, tz = x + side * -math.sin(face) * .14, z + side * -math.cos(face) * .14
            box(m, .40, .09, 0, .09, "#2E343D", (tx, 0, tz), yaw_=face, metal=.3)
        box(m, .38, .24, .09, .20, "#6F7B8B", (x, 0, z), yaw_=face, metal=.6)
        box(m, .18, .16, .20, .27, PAINT[o], (x, 0, z), yaw_=face, metal=.3)
        for side in (-1, 1):
            bx, bz = x + math.cos(face) * .2 + side * -math.sin(face) * .04, z - math.sin(face) * .2 + side * -math.cos(face) * .04
            box(m, .26, .03, .22, .25, DARKM, (bx, 0, bz), yaw_=face, metal=.7)
    else:  # sapper
        box(m, .30, .26, .04, .18, "#6A7484", (x, 0, z), yaw_=face, metal=.5, top=PAINT[o])
        for side in (-1, 1):
            for k in (-1, 1):
                lx, lz = x + k * math.cos(face) * .1 + side * -math.sin(face) * .15, z - k * math.sin(face) * .1 + side * -math.cos(face) * .15
                box(m, .05, .05, 0, .1, "#2E343D", (lx, 0, lz), yaw_=face, metal=.3)
        dx, dz = x + math.cos(face) * .18, z - math.sin(face) * .18
        # drill: cone along the facing direction
        cone = Mesh()
        n = 6
        ring = []
        for i in range(n):
            t = 2 * math.pi * i / n
            ring.append((0.0, .11 + .07 * math.cos(t), .07 * math.sin(t)))
        tip = (.24, .11, 0.0)

        def place(p):
            lx, ly, lz = p
            c, s = math.cos(face), math.sin(face)
            return G(dx + lx * c + lz * s, ly, dz - lx * s + lz * c)
        Rg = [place(p) for p in ring]
        Tp = place(tip)
        for i in range(n):
            cone.faces.append(([Rg[i], Rg[(i + 1) % n], Tp], "#C3CBD6", .9, False))
        cone.faces.append((Rg, "#5E6877", .5, False))
        m.append(cone)
    return m


def shard_model(x, z):
    m = []
    for (dx, dz, r, h, t) in ((0, 0, .07, .42, 0), (.08, .05, .05, .28, .35), (-.07, .04, .05, .30, -.4), (.02, -.08, .04, .22, .2)):
        prism(m, 5, r, 0.0, 0, h, "#CFF4FF", (x + dx, 0, z + dz), metal=.8, tilt_x=t, rot=dx * 9)
    return m


for (x, z), (o, st) in nodes.items():
    mdl, hy = node_model(x, z, o, st)
    models.append((depth(G(x, .2, z)), "node", (mdl, x, z, o, st, hy)))
for (x, z) in GHOSTS:
    models.append((depth(G(x, .2, z)), "ghost", (x, z)))
for o, (x, z) in CORES.items():
    models.append((depth(G(x, .5, z)), "core", (core_model(x, z, o), x, z, o)))
def scale_mesh(m, c, k):
    for sm in m:
        sm.faces = [([add(c, mul(sub(p, c), k)) for p in pts], col, met, em) for (pts, col, met, em) in sm.faces]
    return m


for d in DRONES:
    models.append((depth(G(d[2], .2, d[3])), "drone", (scale_mesh(drone_model(*d), G(d[2], 0, d[3]), 1.55), d)))
for (x, z) in SHARDS:
    models.append((depth(G(x, .2, z)), "shard", (shard_model(x, z), x, z)))

def convex_hull(pts):
    pts = sorted(set(pts))
    if len(pts) <= 2:
        return pts
    def half(seq):
        h = []
        for p in seq:
            while len(h) >= 2 and (h[-1][0] - h[-2][0]) * (p[1] - h[-2][1]) - (h[-1][1] - h[-2][1]) * (p[0] - h[-2][0]) <= 0:
                h.pop()
            h.append(p)
        return h
    lo, hi = half(pts), half(reversed(pts))
    return lo[:-1] + hi[:-1]


def ground_shadow(m):
    """Cast each sub-mesh onto the ground along the light."""
    for sm in m:
        pts = []
        for f_ in sm.faces:
            for p in f_[0]:
                t = p[1] / LIGHT[1]
                g = (p[0] - LIGHT[0] * t, 0.0, p[2] - LIGHT[2] * t)
                sx, sy, _ = proj(g)
                pts.append((round(sx, 1), round(sy, 1)))
        hull = convex_hull(pts)
        if len(hull) >= 3:
            w(f'<polygon points="{" ".join(f"{a:.1f},{b:.1f}" for a, b in hull)}" fill="#03050B" fill-opacity="0.55"></polygon>')


# all shadows first (on the deck), blurred together
w('<g filter="url(#shadowblur)">')
for _, kind, d in models:
    if kind in ("node", "core", "drone", "shard", "rock", "crystal"):
        ground_shadow(d[0])
w('</g>')
# light pools: each glowing thing lights the board under it (A's ground ellipses, softened)
for (x, z), (o, st) in nodes.items():
    if st == "on":
        poly(gcirc(x, z, .2), fill=TEAM[o], fill_opacity="0.22")
for o, (x, z) in CORES.items():
    poly(gcirc(x, z, 1.9), fill=f"url(#pool-{o})")
    poly(gcirc(x, z, 1.32), fill="none", stroke=TEAM[o], stroke_opacity="0.5", stroke_width="1.2")
for (o, role, x, z, face) in DRONES:
    poly(gcirc(x, z, .55), fill=f"url(#pool-{o})")
for (x, z) in SHARDS:
    poly(gcirc(x, z, .32), fill="#BFEFFF", fill_opacity="0.10")


GLOW = set(TEAM.values()) | {"#CFF4FF"}
PAINTS = set(PAINT.values())


def draw_mesh(m):
    faces = []
    for sm in m:
        c = sm.centre()
        for (pts, col, metal, emissive) in sm.faces:
            n = norm(cross(sub(pts[1], pts[0]), sub(pts[2], pts[0])))
            fc = mul((sum(p[0] for p in pts), sum(p[1] for p in pts), sum(p[2] for p in pts)), 1 / len(pts))
            if dot(n, sub(fc, c)) < 0:
                n = mul(n, -1)
            if dot(n, sub(CAM, fc)) <= 0:
                continue
            faces.append((depth(fc), pts, col if emissive else (glowcol(col, n) if col in GLOW else paint(col, n, metal) if col in PAINTS else shade(col, n, metal)), n))
    faces.sort(key=lambda t: -t[0])
    for _, pts, col, n in faces:
        w(f'<polygon points="{" ".join(S(p) for p in pts)}" fill="{col}" stroke="{col}"></polygon>')


def halo(x, y, z, r, gid, cls=""):
    sx, sy, _ = proj(G(x, y, z))
    k = scl(x, z)
    c = f' class="{cls}"' if cls else ""
    w(f'<circle{c} cx="{sx:.1f}" cy="{sy:.1f}" r="{r * k:.1f}" fill="url(#{gid})"></circle>')


models.sort(key=lambda t: -t[0])
w('<g stroke-width="0.6" stroke-linejoin="round">')
for _, kind, d in models:
    if kind == "node":
        m, x, z, o, st, hy = d
        cls = "sapped" if (x, z) == SAPPED else ""
        if cls:
            w('<g class="sapped">')
        draw_mesh(m)
        if st == "on":
            halo(x, hy + .09, z, 13, f"halo-{o}" if (x, z) != SAPPED else "halo-red")
            hx2, hy2 = P2(x, hy + .07, z)
            w(f'<circle cx="{hx2:.1f}" cy="{hy2:.1f}" r="{2.4 * scl(x, z):.1f}" fill="#FFF6E6"></circle>')
        else:
            sx, sy = P2(x, hy + .06, z)
            w(f'<circle cx="{sx:.1f}" cy="{sy:.1f}" r="{3 * scl(x, z):.1f}" fill="#0A0F1E" stroke="{TEAM[o]}" stroke-width="1.2"></circle>')
        if cls:
            w('</g>')
    elif kind == "ghost":
        x, z = d
        k = scl(x, z)
        a2, b2 = P2(x, 0, z), P2(x, .40, z)
        line2(a2, b2, stroke="#E9F4FF", stroke_opacity="0.6", stroke_width=f"{2.4 * k:.1f}", stroke_dasharray="3 3")
        w(f'<circle cx="{b2[0]:.1f}" cy="{b2[1]:.1f}" r="{4.5 * k:.1f}" fill="none" stroke="#E9F4FF" stroke-opacity="0.8" stroke-width="1.3"></circle>')
    elif kind == "core":
        m, x, z, o = d
        draw_mesh(m)
        halo(x, .77, z, 34, f"halo-{o}", "pulse")
        k = scl(x, z)
        a2, b2 = P2(x, 1.12, z), P2(x, 2.3, z)
        w('<g filter="url(#bloom)" opacity="0.8">')
        line2(a2, b2, stroke=TEAM[o], stroke_width=f"{15 * k:.1f}", stroke_linecap="round")
        w('</g>')
        line2(a2, b2, stroke=TEAM[o], stroke_width=f"{6 * k:.1f}", stroke_linecap="round")
        line2(a2, b2, stroke="#FFFFFF", stroke_width=f"{2 * k:.1f}", stroke_linecap="round")
        for hh in (1.42, 1.78, 2.14):
            c2 = P2(x, hh, z)
            w(f'<ellipse class="spin" cx="{c2[0]:.1f}" cy="{c2[1]:.1f}" rx="{12 * k:.1f}" ry="{4.2 * k:.1f}" fill="none" stroke="{TEAM[o]}" stroke-width="1.5"></ellipse>')
    elif kind == "drone":
        m, (o, role, x, z, face) = d
        draw_mesh(m)
        fx, fz = x + math.cos(face) * .3, z - math.sin(face) * .3
        sx, sy = P2(fx, .3 if role != "lancer" else .24, fz)
        w(f'<circle cx="{sx:.1f}" cy="{sy:.1f}" r="{2.2 * scl(x, z):.1f}" fill="#F4FBFF"></circle>')
    elif kind == "rock":
        draw_mesh(d[0])
    elif kind == "crystal":
        m, gx, gz = d
        halo(gx, .4, gz, 40, "halo-crystal")
        draw_mesh(m)
    elif kind == "shard":
        m, x, z = d
        halo(x, .2, z, 16, "halo-shard")
        w('<g class="bob">')
        draw_mesh(m)
        w('</g>')
    elif kind == "fence":
        a, b, o = d
        p, q = P2(a[0], FENCE_Y, a[1]), P2(b[0], FENCE_Y, b[1])
        k = scl((a[0] + b[0]) / 2, (a[1] + b[1]) / 2)
        line2(p, q, stroke=TEAM[o], stroke_opacity="0.28", stroke_width=f"{9 * k:.1f}", stroke_linecap="round")
        line2(p, q, stroke=TEAM[o], stroke_opacity="0.9", stroke_width=f"{2.4 * k:.1f}", stroke_linecap="round")
        line2(p, q, stroke="#FFFFFF", stroke_opacity="0.85", stroke_width=f"{1 * k:.1f}", stroke_dasharray="4 12", **{"class": "flow"})

w('</g>')
# ---------------- combat effects ----------------
# sapper arc: jagged red beam from drill tip to the node head
tip = (8.62 + math.cos(.6) * .42, .11, 4.7 - math.sin(.6) * .42)
head = (SAPPED[0], .49, SAPPED[1])
pts = []
for i in range(9):
    t = i / 8
    x = tip[0] + (head[0] - tip[0]) * t
    y = tip[1] + (head[1] - tip[1]) * t + .12 * math.sin(math.pi * t)
    z = tip[2] + (head[2] - tip[2]) * t
    sx, sy = P2(x, y, z)
    j = 0 if i in (0, 8) else rnd.uniform(-4, 4)
    pts.append(f"{sx + j:.1f},{sy + j:.1f}")
w(f'<polyline class="zap" points="{" ".join(pts)}" fill="none" stroke="#FF6A3D" stroke-width="5" stroke-opacity="0.35" stroke-linejoin="round"></polyline>')
w(f'<polyline class="zap" points="{" ".join(pts)}" fill="none" stroke="#FFD7C2" stroke-width="1.6" stroke-linejoin="round"></polyline>')
hx, hy_ = P2(*head)
for i in range(10):
    a = rnd.uniform(0, 2 * math.pi)
    rr = rnd.uniform(6, 16)
    w(f'<circle class="spark" cx="{hx + rr * math.cos(a):.1f}" cy="{hy_ + rr * math.sin(a) * .7:.1f}" r="{rnd.uniform(.8, 1.8):.1f}" fill="#FFC27A"></circle>')
# lancer volley at the rival rigger
muz = P2(6.15 + math.cos(.5) * .34, .235, 3.15 - math.sin(.5) * .34)
hit = P2(7.25, .27, 2.55)
line2(muz, hit, stroke="#FFE0A0", stroke_width="2.2", stroke_linecap="round", **{"class": "zap"})
line2(muz, hit, stroke="#F2A93B", stroke_width="6", stroke_opacity="0.3", stroke_linecap="round", **{"class": "zap"})
for ang in range(0, 360, 45):
    a = math.radians(ang)
    line2((hit[0] + 3 * math.cos(a), hit[1] + 3 * math.sin(a)), (hit[0] + 11 * math.cos(a), hit[1] + 11 * math.sin(a)), stroke="#FFF3D6", stroke_width="1.5", stroke_linecap="round", **{"class": "zap"})
w(f'<circle cx="{muz[0]:.1f}" cy="{muz[1]:.1f}" r="6" fill="#FFE9B8" fill-opacity="0.9" class="zap"></circle>')

# cursor reticle at the hovered lattice point
cx_, cy_ = P2(6, .40, 4)
w(f'<circle cx="{cx_:.1f}" cy="{cy_:.1f}" r="10" fill="none" stroke="#E9F4FF" stroke-width="1.8"></circle>')
line2((cx_ - 16, cy_), (cx_ - 7, cy_), stroke="#E9F4FF", stroke_width="1.8")
line2((cx_ + 7, cy_), (cx_ + 16, cy_), stroke="#E9F4FF", stroke_width="1.8")

svg = "\n".join(out)
toast = P2(CLOSER[0], .9, CLOSER[1])
prev = (cx_, cy_)

if len(sys.argv) > 3 and sys.argv[2] == "--svg-only":
    open(sys.argv[3], "w").write(f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">{svg}</svg>')

# ---------------- minimap ----------------
MM_W, MM_H, CELL = 28, 20, 7
OX, OZ = 7, 5
others = {"#2BB39A": [(18, 2, 5, 4)], "#8B7CF6": [(2, 13, 4, 5)], "#F26D5B": [(21, 13, 5, 5)], "#B5D93B": [(1, 1, 4, 3)], "#6C8EF5": [(23, 7, 4, 4)]}
mm = []
for (x, z), o in OWN.items():
    mm.append(f'<rect x="{(OX + x) * CELL}" y="{(OZ + z) * CELL}" width="{CELL}" height="{CELL}" fill="{TEAM[o]}"></rect>')
for colr, rects in others.items():
    for (x, z, ww, hh) in rects:
        mm.append(f'<rect x="{x * CELL}" y="{z * CELL}" width="{ww * CELL}" height="{hh * CELL}" fill="{colr}"></rect>')
for (sx_, sz_) in [(OX + 5.5, OZ + 1.5), (OX + 12.5, OZ + 8.5), (3, 9), (14, 17)]:
    mm.append(f'<rect x="{sx_ * CELL - 2:.0f}" y="{sz_ * CELL - 2:.0f}" width="4" height="4" fill="#BFEFFF" transform="rotate(45 {sx_ * CELL:.0f} {sz_ * CELL:.0f})"></rect>')
# view cone: the visible footprint, roughly the window around the target
mm.append(f'<polygon points="{(OX + 1) * CELL},{(OZ + 0) * CELL} {(OX + 13) * CELL},{(OZ + 0) * CELL} {(OX + 11.5) * CELL},{(OZ + 9) * CELL} {(OX + 2.5) * CELL},{(OZ + 9) * CELL}" fill="none" stroke="#FFFFFF" stroke-width="1.5"></polygon>')
minimap = "\n".join(mm)

# ---------------- HUD ----------------
TXT, MUTED = "#EEF2FA", "#A3AFCB"
panel = "background: rgba(12,18,36,0.82); border: 1px solid rgba(255,255,255,0.10); border-radius: 14px; box-shadow: 0 8px 24px rgba(0,0,0,0.35)"
icons = {
    "select": '<path d="M5 3l6 16 2-7 7-2z"></path>',
    "node": '<path d="M12 6v12"></path><circle cx="12" cy="5" r="2"></circle><path d="M8 21l4-3 4 3"></path>',
    "rigger": '<rect x="4" y="9" width="16" height="8" rx="2"></rect><path d="M8 9V6h8v3M7 17l-2 3M17 17l2 3"></path>',
    "lancer": '<rect x="4" y="11" width="13" height="7" rx="1"></rect><path d="M9 11V8h5v3M14 9.5h7"></path>',
    "sapper": '<rect x="3" y="9" width="11" height="8" rx="2"></rect><path d="M14 10l7 3-7 3"></path>',
}


def tool(key, name, cost, hot, active=False):
    bd = "#F2A93B" if active else "rgba(255,255,255,0.08)"
    bg = "rgba(242,169,59,0.18)" if active else "rgba(10,13,18,0.35)"
    return (f'<button type="button" aria-label="{name}, key {hot}{", " + cost if cost else ""}" style="display: flex; flex-direction: column; align-items: center; gap: 3px; '
            f'min-width: 78px; padding: 8px 10px; border-radius: 8px; border: 1.5px solid {bd}; background: {bg}; color: {TXT}; font: inherit; cursor: pointer">'
            f'<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{icons[key]}</svg>'
            f'<span style="font-size: 13px; font-weight: 600">{name}</span>'
            f'<span style="font-size: 11px; color: {MUTED}">{hot}{" · " + cost if cost else ""}</span></button>')


def swatch(color, pattern):
    pat = {"diamond": '<path d="M7 2.5l4.5 4.5-4.5 4.5L2.5 7z" fill="none" stroke="#14181E" stroke-width="1.5"></path>',
           "stripes": '<path d="M3 11L11 3M0 8L8 0M6 14l8-8" stroke="#14181E" stroke-width="1.5"></path>',
           "dots": '<circle cx="4.5" cy="4.5" r="1.6" fill="#14181E"></circle><circle cx="9.5" cy="9.5" r="1.6" fill="#14181E"></circle>',
           "plain": ""}[pattern]
    return f'<svg width="14" height="14" viewBox="0 0 14 14" aria-hidden="true"><rect width="14" height="14" rx="3" fill="{color}"></rect>{pat}</svg>'


def standing(color, pattern, name, pct, me=False):
    return (f'<div style="display: flex; align-items: center; gap: 8px; font-size: 13px">{swatch(color, pattern)}'
            f'<span style="flex: 1; font-weight: {700 if me else 500}">{name}</span>'
            f'<span style="width: 56px; height: 5px; border-radius: 3px; background: rgba(0,0,0,0.45); overflow: hidden; display: block">'
            f'<span style="display: block; height: 100%; width: {pct * 4}%; background: {color}"></span></span>'
            f'<span style="width: 34px; text-align: right; font-variant-numeric: tabular-nums">{pct}%</span></div>')


rows = "".join([standing(TEAM["a"], "diamond", "You", 18, True), standing(TEAM["b"], "stripes", "Halden", 15),
                standing("#2BB39A", "plain", "Corvi", 11), standing(TEAM["c"], "dots", "Mirela", 4)])
stat = lambda label, val, sub: (f'<div style="display: flex; flex-direction: column; gap: 2px"><span style="font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: {MUTED}">{label}</span>'
                                f'<span style="font-family: \'Space Grotesk\', Inter, sans-serif; font-size: 26px; font-weight: 700; font-variant-numeric: tabular-nums">{val}</span>'
                                f'<span style="font-size: 12px; color: {MUTED}">{sub}</span></div>')

html = f'''<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Nodewright: luminous frontier</title>
<script src="./support.js"></script>
</head>
<body>
<x-dc>
<helmet>
<link rel="preconnect" href="https://fonts.googleapis.com">
<link href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600;700&amp;family=Space+Grotesk:wght@500;600;700&amp;display=swap" rel="stylesheet">
<style>
body{{margin:0}}
.flow{{animation:flow 1s linear infinite}} @keyframes flow{{to{{stroke-dashoffset:-16}}}}
.march{{animation:flow 1.6s linear infinite}}
.ripple{{transform-box:fill-box;transform-origin:center;animation:ripple 2.4s ease-out infinite}} .r2{{animation-delay:1.2s}}
@keyframes ripple{{from{{transform:scale(.15);opacity:1}}to{{transform:scale(1.2);opacity:0}}}}
.sapped{{animation:flicker .8s steps(2) infinite}} @keyframes flicker{{50%{{opacity:.45}}}}
.zap{{animation:flicker .22s steps(2) infinite}}
.spark{{animation:flicker .3s steps(2) infinite}}
.bob{{animation:bob 2.2s ease-in-out infinite alternate}} @keyframes bob{{to{{transform:translateY(-5px)}}}}
.pulse{{animation:pulse 1.8s ease-in-out infinite alternate}} @keyframes pulse{{from{{opacity:.55}}to{{opacity:1}}}}
.blink{{animation:flicker 1.4s steps(2) infinite}}
.fresh{{animation:pulse 1.2s ease-in-out infinite alternate}}
.freshfill{{animation:fresh 2.4s ease-out infinite}} @keyframes fresh{{0%{{fill-opacity:.55}}100%{{fill-opacity:.3}}}}
.spin{{transform-box:fill-box;transform-origin:center;animation:spin 3s ease-in-out infinite alternate}} @keyframes spin{{to{{transform:scaleX(.6)}}}}
.still *{{animation:none !important}}
</style>
</helmet>
<div class="{{{{rootClass}}}}" style="position: relative; width: 1280px; height: 800px; overflow: hidden; background: #0A0F1E; font-family: Inter, system-ui, sans-serif; color: {TXT}">
<svg width="1280" height="800" viewBox="0 0 1280 800" style="position: absolute; inset: 0" role="img" aria-label="Concept sketch: a Nodewright match on a dark luminous board with detailed 3D units, seen at the mid-zoom RTS angle">
{svg}
</svg>
<sc-if value="{{{{showHud}}}}" hint-placeholder-val="{{{{ true }}}}">
<div style="position: absolute; left: 24px; top: 24px; display: flex; gap: 22px; padding: 14px 20px; {panel}">
{stat("Energy", "412", "+9.4 / s")}{stat("Territory", "18%", "81 cells")}{stat("Shards", "3", "2 to unlock")}
</div>
<div style="position: absolute; right: 24px; top: 24px; width: 236px; display: flex; flex-direction: column; gap: 9px; padding: 14px 16px; {panel}">
<div style="display: flex; justify-content: space-between; font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: {MUTED}"><span>Standings</span><span>16 players</span></div>
{rows}
<span style="font-size: 12px; color: {MUTED}">+12 more</span>
</div>
<div style="position: absolute; left: {toast[0] + 22:.0f}px; top: {toast[1] - 40:.0f}px; padding: 7px 12px; border-radius: 999px; background: rgba(242,169,59,0.2); border: 1px solid rgba(242,169,59,0.7); font-size: 13px; font-weight: 600; white-space: nowrap; color: {TXT}">Loop closed · +6 cells</div>
<div style="position: absolute; left: {prev[0] - 340:.0f}px; top: {prev[1] - 84:.0f}px; padding: 6px 10px; font-size: 12px; white-space: nowrap; {panel}">Close loop: <b>+6 cells</b> · 4 nodes · 4 energy</div>
<div style="position: absolute; left: 50%; bottom: 22px; transform: translateX(-50%); display: flex; gap: 5px; padding: 7px; {panel}">
{tool("select", "Select", "", "Esc")}{tool("node", "Node", "1 energy", "1", True)}{tool("rigger", "Rigger", "25", "2")}{tool("lancer", "Lancer", "45", "3")}{tool("sapper", "Sapper", "60", "4")}
</div>
<div style="position: absolute; right: 24px; bottom: 22px; padding: 10px; {panel}">
<svg width="196" height="140" viewBox="0 0 196 140" role="img" aria-label="Minimap of the whole map, with the camera view outlined" style="display: block; border-radius: 6px; background: #111A30">
{minimap}
</svg>
</div>
</sc-if>
</div>
</x-dc>
<script type="text/x-dc" data-dc-script data-props='{{"animate":{{"editor":"boolean","default":true}},"showHud":{{"editor":"boolean","default":true}},"$preview":{{"width":1280,"height":800}}}}'>
class Component extends DCLogic {{
  renderVals() {{
    return {{
      rootClass: (this.props.animate ?? true) ? '' : 'still',
      showHud: this.props.showHud ?? true,
    }};
  }}
}}
</script>
</body>
</html>
'''
open(OUT, "w").write(html)
print("chars", len(html), "toast", [round(v) for v in toast], "preview", [round(v) for v in prev],
      "corners", [tuple(round(v) for v in proj(G(x, 0, z))[:2]) for x, z in corners])
