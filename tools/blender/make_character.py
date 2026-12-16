"""The hero, the player's character, made from scratch in Blender and added to the project
through the add-on: a chibi two and a half heads tall, its skeleton of 35 bones and its
fourteen clips. The model stands in for the game's final characters; the skeleton and the clips
are what lasts (a model skinned to the same bones plays every clip as it is).

    blender --background --factory-startup --python tools/blender/make_character.py -- PROJECT [ID]

Writes content/assets/models/<ID>.glb and content/data/props/<ID>.json (ID: hero), the same
bytes run after run. The design is the vault note "Player character design" (its part 3: the
sombre palette, the skeleton, the clips and what plays each). The test imports
`build_character` to make one in its scratch project.

How it's made: the bones first (BONES, the right side mirrored from the left), then the body,
the hair and the face, each a mesh of simple shapes skinned to them (a part following one bone
whole, or blended along a chain where it bends), then each clip posed frame by frame and keyed
(CLIPS, 100 frames a second, so every length is whole frames). A pose turns each bone about its
head in the world's axes as they are at rest (X the hero's left, Y behind it, Z up), under its
parent's turn; the feet and hands that must stay put (planted, on the ground) are reached by
two-bone IK; the hair, the ponytail, the scarf and the satchel swing after what carries them
(`follow`, a spring on each). Rotations only, but for the root's move (`spine.1`: the bob, the
crouch) and the face states' scale (0 hidden, 1 shown), so a clip carries over to a body of
other proportions.
"""
import math
import os
import sys
from pathlib import Path

import bpy
from mathutils import Matrix, Quaternion, Vector

sys.path.insert(0, str(Path(__file__).resolve().parent))
import battle_frontier as bf  # noqa: E402

# every clip's length is a whole number of hundredths of a second
FPS = 100

# the clips, as the game names them, and how long each lasts (seconds); the first five loop,
# with `crouch` and `idle` held poses that breathe; the others play once
CLIPS = (
    ("idle", 2.0), ("walk", 0.42), ("run", 0.24), ("swim", 1.0), ("swim_under", 1.2), ("crouch", 1.6),
    ("jump", 0.8), ("jump_forward", 0.43), ("land", 0.25), ("drop", 0.34), ("land_hard", 0.35),
    ("pickup", 0.9), ("kick", 0.7), ("throw", 0.9),
)
LOOPS = {"idle", "walk", "run", "swim", "swim_under", "crouch"}

# the sombre palette (the design's part 3), sRGB as the records write colours; nothing glows
PALETTE = {
    "skin": "#e6c19c",
    "hair": "#7a4a12",
    "hair_light": "#a06a1c",
    "iris": "#8a5a1a",
    "jacket": "#7a3420",
    # the jacket's and the hood's trim: its runes embroidered in a darker thread
    "trim": "#5c2617",
    "trousers": "#56261a",
    "parchment": "#c9b58f",
    "scarf": "#3a3a3c",
    "runes": "#2e2e30",
    "leather": "#3b2a20",
    "metal": "#5f6068",
    "brass": "#8a7544",
    "lens": "#c9952a",
    "crystal": "#2f5c60",
    # the face's own: the eyes' whites and glints, the lash lines and pupils, the mouth
    "white": "#efe8dc",
    "lash": "#22150d",
    "mouth": "#5a2a22",
}
# how rough each looks in Blender (the game draws the colour; nothing is shiny but the metal)
ROUGH = {"metal": 0.45, "brass": 0.45, "lens": 0.35, "crystal": 0.4}

# the head: a sphere round HEAD, RADIUS across, narrowing under the eyes to the chin
HEAD = Vector((0.0, 0.0, 1.2))
RADIUS = 0.29
# where things sit on the face (left of the middle; the right mirrored): the eye's middle, the
# brow's, the mouth's height
EYE = (0.098, 1.155)
EYE_SIZE = (0.043, 0.058)
BROW = (0.1, 1.238)
MOUTH_Z = 1.03


def _front(x, z, out=0.0):
    """The head's front at `x` across and `z` up, `out` cells off its skin."""
    y = -math.sqrt(max(RADIUS * RADIUS - x * x - (z - HEAD.z) ** 2, 0.0))
    return _shaped(HEAD + Vector((x, y, z - HEAD.z)).normalized() * (RADIUS + out))


def _shaped(p):
    """The head's sphere shaped: narrower under the eyes down to the chin, fuller at the back
    (the eyes and the brows sit where it's still round)."""
    q = Vector(p)
    s = min(1.0, max(0.0, (1.08 - q.z) / 0.17))
    q.x = HEAD.x + (q.x - HEAD.x) * (1.0 - 0.2 * s * s)
    q.y = HEAD.y + (q.y - HEAD.y) * ((1.0 - 0.06 * s * s) if q.y < HEAD.y else 1.04)
    return q


def _around(azimuth, elevation, radius):
    """A point `radius` from HEAD, `azimuth` degrees round from the front toward the left (+X),
    `elevation` up from the middle."""
    a, e = math.radians(azimuth), math.radians(elevation)
    return HEAD + Vector((math.sin(a) * math.cos(e), -math.cos(a) * math.cos(e), math.sin(e))) * radius


# the hair's cap: over the head, fuller at the back and on top (its radii along X, Y and Z)
CAP = (0.306, 0.324, 0.315)


def _on_cap(azimuth, elevation, out):
    """A point on the hair's cap (as `_around` finds the way), `out` off it."""
    d = _around(azimuth, elevation, 1.0) - HEAD
    r = 1.0 / math.sqrt((d.x / CAP[0]) ** 2 + (d.y / CAP[1]) ** 2 + (d.z / CAP[2]) ** 2)
    return HEAD + d * (r + out)


_EYE_AT = _front(*EYE)
_BROW_AT = _front(*BROW)
_MOUTH_AT = _front(0.0, MOUTH_Z)
_BETWEEN_EYES = _front(0.0, EYE[1])

# the skeleton (the design's part 3), the left and the middle; each ".L" bone has its ".R" twin
# mirrored across the middle. One Blender unit is a cell; the hero faces -Y, its left is +X,
# standing on the origin in a T-pose. Name, head, tail, parent.
BONES = (
    ("spine.1", (0, 0, 0.47), (0, 0, 0.64), None),
    ("spine.2", (0, 0, 0.64), (0, 0, 0.84), "spine.1"),
    ("neck", (0, 0, 0.84), (0, 0, 0.93), "spine.2"),
    ("head", (0, 0, 0.93), (0, 0, 1.49), "neck"),
    ("jaw", (0, 0, 1.1), (0, -0.2, 1.0), "head"),
    # the face's bones turn about the head's middle: what they move slides over its sphere
    ("eye.L", HEAD, HEAD + (_EYE_AT - HEAD).normalized() * 0.12, "head"),
    ("lid.L", HEAD, HEAD + (_EYE_AT - HEAD).normalized() * 0.15, "head"),
    ("brow.L", HEAD, HEAD + (_BROW_AT - HEAD).normalized() * 0.12, "head"),
    # the face states: what each shows is scaled from 0 to 1 about the head's middle, so it
    # stays under the skin until it's (nearly) whole
    ("face_smile", HEAD, HEAD + (_MOUTH_AT - HEAD).normalized() * 0.12, "head"),
    ("face_o", HEAD, HEAD + (_MOUTH_AT - HEAD).normalized() * 0.14, "head"),
    ("face_happy", HEAD, HEAD + (_BETWEEN_EYES - HEAD).normalized() * 0.12, "head"),
    # the hair's swoop over the left of the forehead, the ponytail
    ("hair.1", _around(8, 62, 0.315), _around(38, 30, 0.318), "head"),
    ("hair.2", _around(38, 30, 0.318), _around(66, -12, 0.305), "hair.1"),
    ("tail.1", (0, 0.27, 1.33), (0, 0.38, 1.23), "head"),
    ("tail.2", (0, 0.38, 1.23), (0, 0.435, 1.07), "tail.1"),
    ("shoulder.L", (0.05, 0, 0.8), (0.19, 0, 0.8), "spine.2"),
    ("arm.1.L", (0.19, 0, 0.8), (0.345, 0, 0.8), "shoulder.L"),
    ("arm.2.L", (0.345, 0, 0.8), (0.485, 0, 0.8), "arm.1.L"),
    ("arm.3.L", (0.485, 0, 0.8), (0.585, 0, 0.8), "arm.2.L"),
    ("leg.1.L", (0.09, 0, 0.455), (0.09, -0.012, 0.265), "spine.1"),
    ("leg.2.L", (0.09, -0.012, 0.265), (0.09, 0, 0.085), "leg.1.L"),
    ("leg.3.L", (0.09, 0, 0.085), (0.09, -0.125, 0.03), "leg.2.L"),
    # the scarf's end hanging down the back, the satchel (the Bag) on the right hip
    ("scarf.1", (0.075, 0.095, 0.862), (0.104, 0.152, 0.775), "spine.2"),
    ("scarf.2", (0.104, 0.152, 0.775), (0.121, 0.127, 0.61), "scarf.1"),
    ("satchel", (-0.205, -0.01, 0.56), (-0.215, -0.01, 0.42), "spine.1"),
)
FACES = ("face_smile", "face_o", "face_happy")
# the record's facts (the add-on measures the rest)
FACTS = {"name": "Hero", "category": "character", "blocks": True, "toon": True}


def _twin(name):
    """A left bone's right twin and back (".L" <-> ".R"); others are their own."""
    if name.endswith(".L"):
        return name[:-2] + ".R"
    if name.endswith(".R"):
        return name[:-2] + ".L"
    return name


def bones():
    """Every bone: (name, head, tail, parent), the left ones each followed by their twin."""
    out = []
    for name, head, tail, parent in BONES:
        out.append((name, Vector(head), Vector(tail), parent))
        if name.endswith(".L"):
            flip = lambda p: Vector((-p[0], p[1], p[2]))  # noqa: E731
            out.append((_twin(name), flip(head), flip(tail), _twin(parent) if parent else None))
    return out


# ---------------------------------------------------------------- shapes

def _ring(centre, u, v, ru, rv, n):
    """`n` points round an ellipse about `centre` in the plane of `u` and `v` (`ru` along u, `rv`
    along v), counter-clockwise about u x v."""
    return [centre + u * (ru * math.cos(math.tau * k / n)) + v * (rv * math.sin(math.tau * k / n)) for k in range(n)]


def _frame(axis):
    """Two unit vectors square to `axis` and to each other, (u, v), u x v along it."""
    w = Vector(axis).normalized()
    helper = Vector((0, 0, 1)) if abs(w.z) < 0.9 else Vector((1, 0, 0))
    u = helper.cross(w).normalized()
    return u, w.cross(u)


def tube(rings, start=None, end=None, closed=False, capped=True):
    """Rings of as many points joined into a tube, each counter-clockwise about the way it goes;
    its ends closed on `start` and `end` (points; None: the rings' middles), or joined round
    into a loop (`closed`), or left open (not `capped`)."""
    verts, faces = [], []
    n = len(rings[0])
    for r in rings:
        verts.extend(Vector(p) for p in r)
    count = len(rings) if closed else len(rings) - 1
    for i in range(count):
        j = (i + 1) % len(rings)
        for k in range(n):
            faces.append((i * n + k, i * n + (k + 1) % n, j * n + (k + 1) % n, j * n + k))
    if closed or not capped:
        return verts, faces
    verts.append(Vector(start) if start is not None else sum(rings[0], Vector()) / n)
    s = len(verts) - 1
    faces += [(s, (k + 1) % n, k) for k in range(n)]
    verts.append(Vector(end) if end is not None else sum(rings[-1], Vector()) / n)
    e, base = len(verts) - 1, (len(rings) - 1) * n
    faces += [(e, base + k, base + (k + 1) % n) for k in range(n)]
    return verts, faces


def cylinder(a, b, r, n=16):
    """A cylinder from `a` to `b`, `r` across, its ends flat."""
    a, b = Vector(a), Vector(b)
    u, v = _frame(b - a)
    return tube([_ring(a, u, v, r, r, n), _ring(b, u, v, r, r, n)], a, b)


def limb(a, b, ra, rb, n=12, rings=4):
    """A rounded limb from `a` to `b`, `ra` thick at a and `rb` at b, in `rings` lengths (to
    bend), its ends domed."""
    a, b = Vector(a), Vector(b)
    w = (b - a).normalized()
    u, v = _frame(w)
    rs = [_ring(a - w * ra * 0.6, u, v, ra * 0.72, ra * 0.72, n)]
    for i in range(rings + 1):
        t = i / rings
        r = ra + (rb - ra) * t
        rs.append(_ring(a.lerp(b, t), u, v, r, r, n))
    rs.append(_ring(b + w * rb * 0.6, u, v, rb * 0.72, rb * 0.72, n))
    return tube(rs, a - w * ra * 0.95, b + w * rb * 0.95)


def lathe(profile, centre=(0.0, 0.0), deep=1.0, n=24, capped=True):
    """Turned about the upright through `centre` (x, y): `profile` is (radius, height) from the
    bottom up, its rings `deep` times as deep (Y) as wide; a radius of 0 at an end closes it in a
    point (else its ends are flat, or open when not `capped`)."""
    cx, cy = centre
    pts, start, end = list(profile), None, None
    if pts[0][0] <= 1e-9:
        start = Vector((cx, cy, pts[0][1]))
        pts = pts[1:]
    if pts[-1][0] <= 1e-9:
        end = Vector((cx, cy, pts[-1][1]))
        pts = pts[:-1]
    rings = [_ring(Vector((cx, cy, z)), Vector((1, 0, 0)), Vector((0, 1, 0)), r, r * deep, n) for r, z in pts]
    return tube(rings, start, end, capped=capped)


def ellipsoid(centre, radii, n=16, rings=10):
    """An ellipsoid about `centre`, `radii` along X, Y and Z."""
    unit = lathe([(math.sin(math.pi * i / rings), -math.cos(math.pi * i / rings)) for i in range(rings + 1)], n=n)
    c = Vector(centre)
    return [c + Vector((p.x * radii[0], p.y * radii[1], p.z * radii[2])) for p in unit[0]], unit[1]


def box(centre, size, turn=None):
    """A box of `size` (X, Y, Z) about `centre`, turned by `turn` (a Quaternion) first."""
    sx, sy, sz = (s / 2 for s in size)
    corners = [Vector((x, y, z)) for z in (-sz, sz) for y in (-sy, sy) for x in (-sx, sx)]
    if turn is not None:
        corners = [turn @ p for p in corners]
    c = Vector(centre)
    return [c + p for p in corners], [(0, 2, 3, 1), (4, 5, 7, 6), (0, 1, 5, 4), (1, 3, 7, 5), (3, 2, 6, 7), (2, 0, 4, 6)]


def torus(centre, axis, radius, thick, n=20, m=8, deep=1.0):
    """A ring about `axis` through `centre`: `radius` to the middle of its tube (`deep` times
    that across the second way round), `thick` the tube's."""
    u, v = _frame(axis)
    w = Vector(axis).normalized()
    c = Vector(centre)
    rings = []
    for k in range(n):
        t = math.tau * k / n
        at = c + u * (radius * math.cos(t)) + v * (radius * deep * math.sin(t))
        out = (u * math.cos(t) + v * math.sin(t)).normalized()
        rings.append(_ring(at, w, out, thick, thick, m))
    return tube(rings, closed=True)


def sweep(points, widths, thicks, facing, n=8, closed=False):
    """A band along `points` (a lock of hair, a strap): `widths` across and `thicks` deep at each
    point, its flat face toward `facing(p)` (the way out of the band there); an end whose width
    is 0 is a tip."""
    points = [Vector(p) for p in points]
    count = len(points)
    rings, start, end = [], None, None
    for i, p in enumerate(points):
        if closed:
            t = points[(i + 1) % count] - points[i - 1]
        else:
            t = points[min(i + 1, count - 1)] - points[max(i - 1, 0)]
        t.normalize()
        out = Vector(facing(p))
        out = (out - t * out.dot(t)).normalized()
        across = out.cross(t)
        if widths[i] <= 1e-9 and not closed and i in (0, count - 1):
            if i == 0:
                start = p
            else:
                end = p
            continue
        rings.append(_ring(p, across, out, widths[i] / 2, thicks[i] / 2, n))
    if closed:
        return tube(rings, closed=True)
    return tube(rings, start, end)


def _surface(centre, u, v, out):
    """The point on the head `u` cells to the left and `v` up from where `centre` (a direction
    from HEAD) meets it, `out` above the skin."""
    d0 = Vector(centre).normalized()
    east = Vector((0, 0, 1)).cross(d0).normalized()
    north = d0.cross(east)
    return _shaped(HEAD + (d0 + (east * u + north * v) / RADIUS).normalized() * (RADIUS + out))


def patch(centre, outline, out):
    """A patch on the face (an eye's white, an iris): `outline` is (u, v) round it counter-
    clockwise, cells to the left and up from where `centre` (a direction from HEAD) meets the
    head, laid `out` above the skin; two rings deep from its middle, to follow the head."""
    mu = sum(u for u, _ in outline) / len(outline)
    mv = sum(v for _, v in outline) / len(outline)
    verts = [_surface(centre, mu, mv, out)]
    for f in (0.5, 1.0):
        verts += [_surface(centre, mu + (u - mu) * f, mv + (v - mv) * f, out) for u, v in outline]
    n = len(outline)
    faces = [(0, 1 + k, 1 + (k + 1) % n) for k in range(n)]
    faces += [(1 + k, 1 + n + k, 1 + n + (k + 1) % n, 1 + (k + 1) % n) for k in range(n)]
    return verts, faces


def stroke(centre, path, width, out):
    """A line drawn on the face (a lash line, a brow, a mouth): `path` is (u, v) from its start
    to its end (left to right), `width` thick (a number, or one for each point)."""
    widths = width if isinstance(width, (list, tuple)) else [width] * len(path)
    verts, faces = [], []
    for k, (u, v) in enumerate(path):
        a, b = path[max(k - 1, 0)], path[min(k + 1, len(path) - 1)]
        du, dv = b[0] - a[0], b[1] - a[1]
        size = math.hypot(du, dv) or 1.0
        nu, nv = -dv / size, du / size
        h = widths[k] / 2
        verts += [_surface(centre, u - nu * h, v - nv * h, out), _surface(centre, u + nu * h, v + nv * h, out)]
    for k in range(len(path) - 1):
        faces.append((2 * k, 2 * k + 2, 2 * k + 3, 2 * k + 1))
    return verts, faces


def ellipse(cu, cv, ru, rv, n=14):
    """An ellipse's outline as (u, v), counter-clockwise."""
    return [(cu + ru * math.cos(math.tau * k / n), cv + rv * math.sin(math.tau * k / n)) for k in range(n)]


def _eye_top(u):
    """The top of the eye `u` from its middle: a gentle arch, the corners lower (so a lid shut
    over it is a line, not a frown)."""
    w, h = EYE_SIZE
    return h * (1.0 - 0.35 * (u / w) ** 2)


def eye_outline(steps=8):
    """An eye's outline, counter-clockwise: flat-ish on top under its lash line, round below."""
    w, h = EYE_SIZE
    top = [(w - 2 * w * k / steps, _eye_top(w - 2 * w * k / steps)) for k in range(steps + 1)]
    below = [(-w + 2 * w * k / steps, -h * math.sqrt(max(0.0, 1.0 - ((-w + 2 * w * k / steps) / w) ** 2))) for k in range(1, steps)]
    return [(w, 0.0)] + top + [(-w, 0.0)] + below


def mirrored(shape):
    """A shape mirrored across the middle (x to -x), its faces turned to face out still."""
    verts, faces = shape
    return [Vector((-p.x, p.y, p.z)) for p in verts], [tuple(reversed(f)) for f in faces]


# ---------------------------------------------------------------- weights

def rigid(bone):
    """A part that follows one bone whole."""
    return lambda p: {bone: 1.0}


def _ramp(a, b, x):
    """0 below `a`, 1 above `b`, smooth between."""
    t = min(1.0, max(0.0, (x - a) / (b - a)))
    return t * t * (3 - 2 * t)


def torso(p):
    """The chest and the belly: the hips' bone below the waist, the chest's above, blended."""
    t = _ramp(0.6, 0.69, p.z)
    return {"spine.1": 1.0 - t, "spine.2": t}


def leg(side):
    """A trouser leg: the hips at its top, the thigh, the shin, blended at the hip and the knee."""
    def weigh(p):
        hip = _ramp(0.44, 0.49, p.z)
        knee = _ramp(0.225, 0.305, p.z)
        return {"spine.1": hip, "leg.1" + side: (1.0 - hip) * knee, "leg.2" + side: (1.0 - hip) * (1.0 - knee)}
    return weigh


def sleeve(side):
    """A sleeve: the shoulder at its top, the upper arm after, blended."""
    sign = 1.0 if side == ".L" else -1.0

    def weigh(p):
        t = _ramp(0.17, 0.23, p.x * sign)
        return {"shoulder" + side: 1.0 - t, "arm.1" + side: t}
    return weigh


def along(chain, root):
    """A lock, the ponytail, the scarf's end: its bones along `chain` (names), the part nearest
    `root` (a bone) held by it, blended at each joint."""
    def weigh(p):
        segs = [(b, _HEADS[b], _TAILS[b]) for b in chain]
        best, place = None, 0.0
        for i, (b, h, t) in enumerate(segs):
            ab = t - h
            s = max(0.0, min(1.0, (p - h).dot(ab) / ab.length_squared))
            d = (p - (h + ab * s)).length
            if best is None or d < best[0]:
                best, place = (d, i), i + s
        out = {}
        # the root holds the first fifth of the first bone, fading out
        lead = 1.0 - _ramp(0.0, 0.35, place)
        if lead > 0:
            out[root] = lead
        i = min(int(place), len(chain) - 1)
        s = place - i
        if i + 1 < len(chain) and s > 0.75:
            k = _ramp(0.75, 1.0, s) * 0.5
            out[chain[i]] = (1.0 - lead) * (1.0 - k)
            out[chain[i + 1]] = (1.0 - lead) * k
        elif i > 0 and s < 0.25:
            k = (1.0 - _ramp(0.0, 0.25, s)) * 0.5
            out[chain[i]] = (1.0 - lead) * (1.0 - k)
            out[chain[i - 1]] = (1.0 - lead) * k
        else:
            out[chain[i]] = 1.0 - lead
        return out
    return weigh


_HEADS = {name: head for name, head, _, _ in bones()}
_TAILS = {name: tail for name, _, tail, _ in bones()}


# ---------------------------------------------------------------- the model

class Part:
    """A mesh in the making: its vertices with their weights (bone: weight) and wind (sway,
    flutter, phase, or None), its faces with their colours and whether they're smooth."""

    def __init__(self, name):
        self.name = name
        self.verts, self.weights, self.wind = [], [], []
        self.faces, self.colours, self.smooth = [], [], []

    def add(self, shape, colour, weigh, smooth=True, wind=None):
        """`shape` (its vertices and faces) in `colour` (a PALETTE key, or a function of a face's
        middle and its way out giving one), each vertex weighed by `weigh` (from where it is at
        rest) and painted for the wind by `wind` (likewise; None: still)."""
        verts, faces = shape
        base = len(self.verts)
        for p in verts:
            self.verts.append(Vector(p))
            self.weights.append({b: w for b, w in weigh(Vector(p)).items() if w > 1e-4})
            self.wind.append(wind(Vector(p)) if wind else None)
        for f in faces:
            self.faces.append(tuple(base + i for i in f))
            if callable(colour):
                pts = [Vector(verts[i]) for i in f]
                normal = (pts[1] - pts[0]).cross(pts[-1] - pts[0])
                self.colours.append(colour(sum(pts, Vector()) / len(pts), normal.normalized() if normal.length > 1e-12 else normal))
            else:
                self.colours.append(colour)
            self.smooth.append(smooth)

    def make(self, collection, arm, materials):
        """The part as an object skinned to `arm`, its colours `materials` (PALETTE key: material)."""
        me = bpy.data.meshes.new(self.name)
        me.from_pydata([tuple(p) for p in self.verts], [], self.faces)
        used = list(dict.fromkeys(self.colours))
        for key in used:
            me.materials.append(materials[key])
        me.polygons.foreach_set("material_index", [used.index(c) for c in self.colours])
        me.polygons.foreach_set("use_smooth", self.smooth)
        me.update()
        o = bpy.data.objects.new(self.name, me)
        collection.objects.link(o)
        groups = {}
        for i, weights in enumerate(self.weights):
            total = sum(weights.values()) or 1.0
            for bone, w in weights.items():
                if bone not in groups:
                    groups[bone] = o.vertex_groups.new(name=bone)
                groups[bone].add([i], w / total, "REPLACE")
        o.parent = arm
        o.modifiers.new("rig", "ARMATURE").object = arm
        if any(w for w in self.wind):
            bf.paint_wind_each(o, lambda v: self.wind[v] or (0.0, 0.0, 0.0))
        return o


def materials():
    """A material for each colour of the palette: its base colour (linear, as glTF has it) and
    how rough it looks in Blender."""
    out = {}
    for key, colour in PALETTE.items():
        m = bpy.data.materials.new(f"hero {key}")
        rgb = bf.hex_to_linear(colour)
        if getattr(m, "node_tree", None) is None:
            m.use_nodes = True
        bsdf = m.node_tree.nodes.get("Principled BSDF")
        if bsdf is not None:
            bsdf.inputs["Base Color"].default_value = (*rgb, 1.0)
            bsdf.inputs["Roughness"].default_value = ROUGH.get(key, 0.85)
            bsdf.inputs["Metallic"].default_value = 0.6 if key in ("metal", "brass") else 0.0
        m.diffuse_color = (*rgb, 1.0)
        out[key] = m
    return out


def _jacket_profile():
    """The jacket's outline from its hem up to its collar: (radius, height)."""
    return [(0.188, 0.47), (0.182, 0.53), (0.178, 0.6), (0.182, 0.68), (0.19, 0.74), (0.198, 0.785), (0.185, 0.815), (0.14, 0.845), (0.09, 0.872)]


def _radius_at(profile, z):
    """The radius of a profile (radius, height) at height `z`."""
    for (r0, z0), (r1, z1) in zip(profile, profile[1:]):
        if z0 <= z <= z1:
            return r0 + (r1 - r0) * (z - z0) / (z1 - z0)
    return profile[0][0] if z < profile[0][1] else profile[-1][0]


JACKET_DEEP = 0.74


def _on_jacket(x, z, back=False, out=0.013):
    """A point on the jacket's front (or back) at `x` across and `z` up, `out` off it."""
    r = _radius_at(_jacket_profile(), z) + out
    y = JACKET_DEEP * math.sqrt(max(r * r - x * x, 0.0))
    return Vector((x, y if back else -y, z))


def body(part):
    """The body, its clothes and its gear (the design's part 2 (a)), all but the hair and the face."""
    # the head and the neck
    verts, faces = ellipsoid(HEAD, (RADIUS, RADIUS, RADIUS), n=28, rings=16)
    part.add(([_shaped(p) for p in verts], faces), "skin", rigid("head"))
    part.add(limb((0, 0, 0.8), (0, 0, 1.0), 0.052, 0.05, n=10, rings=3), "skin",
             lambda p: {"spine.2": 1.0 - _ramp(0.83, 0.87, p.z), "neck": _ramp(0.83, 0.87, p.z)})
    # the shirt under the open jacket, from the trousers' waist up to its collar
    part.add(lathe([(0.0, 0.47), (0.15, 0.48), (0.155, 0.56), (0.163, 0.66), (0.17, 0.75), (0.15, 0.83), (0.085, 0.875), (0.0, 0.885)], deep=0.72, n=20), "parchment", torso)
    # the jacket: short, open down the front, its lining showing at the opening, its hem trimmed
    verts, faces = lathe(_jacket_profile(), deep=JACKET_DEEP, n=24, capped=False)
    kept = []
    for f in faces:
        mid = sum((verts[i] for i in f), Vector()) / len(f)
        # the opening, wider at the collar
        half = math.radians(13 + 30 * _ramp(0.47, 0.86, mid.z) ** 1.6)
        if mid.y < 0 and abs(math.atan2(mid.x, -mid.y / JACKET_DEEP)) < half:
            continue
        kept.append(f)
    # its cloth a little thick: the lining a shell inside it, their edges closed
    inner = [p - Vector((p.x, p.y / JACKET_DEEP ** 2, 0)).normalized() * 0.012 for p in verts]
    n = len(verts)
    edges = {(a, b) for f in kept for a, b in zip(f, f[1:] + f[:1])}
    rims = [(b, a, n + a, n + b) for (a, b) in edges if (b, a) not in edges]
    shell = kept + [tuple(n + i for i in reversed(f)) for f in kept] + rims

    def cloth(mid, normal):
        out = Vector((mid.x, mid.y / JACKET_DEEP ** 2, 0.0))
        if normal.dot(out) > 0.3 * out.length:
            return "trim" if mid.z < 0.495 else "jacket"
        return "parchment"
    part.add((verts + inner, shell), cloth, torso)
    # the hood, down behind the neck, its edge trimmed
    part.add(ellipsoid((0, 0.115, 0.835), (0.15, 0.075, 0.07), n=14, rings=7),
             lambda mid, normal: "trim" if mid.z > 0.875 else "jacket", rigid("spine.2"))
    # the scarf round the neck (lower in front), its end down the back on the left over the
    # hood, two bands of runes across it, its tip in the wind
    part.add(torus((0, 0.0, 0.868), (0, -0.18, 1), 0.083, 0.032, n=18, m=6, deep=0.92), "scarf", rigid("spine.2"))
    end = [(0.06, 0.07, 0.878), (0.088, 0.122, 0.845), (0.104, 0.152, 0.775), (0.114, 0.138, 0.7), (0.12, 0.128, 0.635), (0.122, 0.125, 0.605)]
    part.add(sweep(end, [0.065, 0.066, 0.062, 0.058, 0.056, 0.05], [0.02, 0.018, 0.016, 0.015, 0.014, 0.012], lambda p: Vector((0.25, 1, 0.1))),
             lambda mid, normal: "runes" if 0.655 < mid.z < 0.672 or 0.69 < mid.z < 0.7 else "scarf", along(("scarf.1", "scarf.2"), "spine.2"),
             wind=lambda p: (0.05 * (1.0 - _ramp(0.6, 0.8, p.z)), 0.4 * (1.0 - _ramp(0.6, 0.8, p.z)), 0.37))
    # the belt, its buckle and two pouches on the left hip
    part.add(lathe([(0.158, 0.484), (0.171, 0.486), (0.171, 0.523), (0.158, 0.525)], deep=0.76, n=24, capped=False), "leather", rigid("spine.1"))
    part.add(box((0, -0.132, 0.505), (0.042, 0.012, 0.034)), "brass", rigid("spine.1"), smooth=False)
    part.add(box((0.148, -0.072, 0.47), (0.05, 0.034, 0.052), Quaternion((0, 0, 1), math.radians(-35))), "leather", rigid("spine.1"), smooth=False)
    part.add(box((0.17, 0.035, 0.468), (0.034, 0.05, 0.05), Quaternion((0, 0, 1), math.radians(15))), "leather", rigid("spine.1"), smooth=False)
    # the trousers: high on the waist, round at the seat, a leg each down into the boots
    part.add(lathe([(0.0, 0.345), (0.07, 0.35), (0.13, 0.375), (0.158, 0.42), (0.165, 0.48), (0.162, 0.535), (0.0, 0.54)], deep=0.8, n=20), "trousers", rigid("spine.1"))
    for side in (".L", ".R"):
        sign = 1.0 if side == ".L" else -1.0
        hip, knee, ankle = _HEADS["leg.1" + side], _HEADS["leg.2" + side], _HEADS["leg.3" + side]
        rings = []
        for i in range(13):
            t = i / 12
            # down the thigh (t to 0.5) then the shin, a little thinner at the knee
            if t <= 0.5:
                c = hip.lerp(knee, t / 0.5) + Vector((0, 0, 0.02 * (1 - t / 0.5)))
            else:
                c = knee.lerp(ankle, (t - 0.5) / 0.5 * 0.55)
            r = 0.079 - 0.02 * t + 0.004 * math.sin(math.pi * min(t / 0.5, 1.0))
            rings.append(_ring(c, Vector((1, 0, 0)), Vector((0, 1, 0)), r, r * 0.96, 12))
        # (from the ankle up: each ring counter-clockwise about the way the tube goes)
        part.add(tube(list(reversed(rings))), "trousers", leg(side))
        # the boot: its shaft up the shin, its foot flat under, a strap with a buckle, a piston
        x = hip.x
        part.add(lathe([(0.0, 0.07), (0.063, 0.072), (0.066, 0.12), (0.068, 0.175), (0.075, 0.2), (0.072, 0.215), (0.0, 0.212)], centre=(x, 0.0), deep=1.0, n=12),
                 "leather", rigid("leg.2" + side))
        verts, faces = ellipsoid((x, -0.05, 0.052), (0.056, 0.118, 0.058), n=12, rings=8)
        part.add(([Vector((p.x, p.y, max(p.z, 0.0))) for p in verts], faces), "leather", rigid("leg.3" + side))
        part.add(torus((x, 0, 0.15), (0, 0, 1), 0.07, 0.009, n=12, m=5), "leather", rigid("leg.2" + side))
        part.add(box((x + 0.072 * sign, -0.01, 0.15), (0.008, 0.024, 0.022)), "brass", rigid("leg.2" + side), smooth=False)
        part.add(limb((x + 0.068 * sign, 0.03, 0.075), (x + 0.068 * sign, 0.03, 0.18), 0.009, 0.009, n=8, rings=1), "metal", rigid("leg.2" + side))
    # the arms: jacket sleeves rolled at the elbow, bare forearms, fingerless gloves
    for side in (".L", ".R"):
        sign = 1.0 if side == ".L" else -1.0
        sh, el, wr, tip = (_HEADS["arm.1" + side], _HEADS["arm.2" + side], _HEADS["arm.3" + side], _TAILS["arm.3" + side])
        part.add(limb(sh - Vector((0.035 * sign, 0, 0)), el - Vector((0.01 * sign, 0, 0)), 0.063, 0.056, n=12, rings=4), "jacket", sleeve(side))
        part.add(torus(el - Vector((0.012 * sign, 0, 0)), (1, 0, 0), 0.056, 0.017, n=12, m=5), "parchment", rigid("arm.1" + side))
        part.add(limb(el, wr, 0.04, 0.034, n=10, rings=2), "skin", rigid("arm.2" + side))
        # the hand: a mitt in a glove, the fingers bare past it, a thumb in front
        verts, faces = ellipsoid((wr + tip) / 2 - Vector((0.005 * sign, 0, 0)), (0.056, 0.042, 0.024), n=12, rings=6)
        part.add((verts, faces), lambda mid, normal, sign=sign, wr=wr: "skin" if (mid.x - wr.x) * sign > 0.068 else "leather", rigid("arm.3" + side))
        part.add(limb(wr + Vector((0.012 * sign, -0.03, 0)), wr + Vector((0.05 * sign, -0.052, -0.004)), 0.014, 0.012, n=8, rings=1), "leather", rigid("arm.3" + side))
    # the bracer on the left forearm: gunmetal, brass rims, a small piston, the crystal set in it
    el, wr = _HEADS["arm.2.L"], _HEADS["arm.3.L"]
    part.add(limb(el + Vector((0.03, 0, 0)), wr - Vector((0.012, 0, 0)), 0.049, 0.045, n=12, rings=1), "metal", rigid("arm.2.L"))
    for x in (el.x + 0.028, wr.x - 0.012):
        part.add(torus((x, 0, 0.8), (1, 0, 0), 0.048, 0.007, n=12, m=5), "brass", rigid("arm.2.L"))
    part.add(limb((el.x + 0.04, 0.03, 0.835), (wr.x - 0.03, 0.03, 0.835), 0.008, 0.008, n=8, rings=1), "metal", rigid("arm.2.L"))
    mid = (el.x + wr.x) / 2
    part.add(([Vector((mid, 0, 0.872)), Vector((mid - 0.03, 0, 0.848)), Vector((mid, -0.017, 0.848)), Vector((mid + 0.03, 0, 0.848)), Vector((mid, 0.017, 0.848)), Vector((mid, 0, 0.838))],
              [(0, 1, 2), (0, 2, 3), (0, 3, 4), (0, 4, 1), (5, 2, 1), (5, 3, 2), (5, 4, 3), (5, 1, 4)]), "crystal", rigid("arm.2.L"), smooth=False)
    # the satchel (the Bag) on the right hip: its flap, a brass clasp, a tool hook at its back
    part.add(box((-0.228, -0.01, 0.45), (0.056, 0.13, 0.11)), "leather", rigid("satchel"), smooth=False)
    part.add(box((-0.232, -0.01, 0.478), (0.06, 0.136, 0.062)), "leather", rigid("satchel"), smooth=False)
    part.add(box((-0.263, -0.01, 0.462), (0.008, 0.026, 0.022)), "brass", rigid("satchel"), smooth=False)
    part.add(torus((-0.228, 0.066, 0.44), (0, 1, 0), 0.018, 0.005, n=10, m=5), "metal", rigid("satchel"))
    # its strap from the left shoulder across the chest to the satchel, and round the back
    front = [_on_jacket(x, z) for x, z in ((-0.2, 0.53), (-0.16, 0.58), (-0.1, 0.65), (-0.03, 0.71), (0.04, 0.76), (0.1, 0.795))]
    over = [Vector((0.13, -0.05, 0.835)), Vector((0.14, 0.0, 0.85)), Vector((0.13, 0.05, 0.835))]
    back = [_on_jacket(x, z, back=True) for x, z in ((0.1, 0.795), (0.03, 0.74), (-0.05, 0.67), (-0.13, 0.6), (-0.19, 0.545))]
    strap = front + over + back[1:]
    part.add(sweep(strap, [0.034] * len(strap), [0.01] * len(strap), n=4, facing=lambda p: Vector((p.x * 0.6, p.y, 0.25 if abs(p.y) < 0.08 else 0.0))),
             "parchment", torso)
    # three IDP tubes clipped to the strap on the chest
    for k, t in enumerate((0.42, 0.55, 0.68)):
        i = int(t * (len(front) - 1))
        at = front[i].lerp(front[i + 1], t * (len(front) - 1) - i) + Vector((0, -0.016, 0))
        part.add(limb(at - Vector((0, 0, 0.022)), at + Vector((0, 0, 0.022)), 0.013, 0.013, n=8, rings=1), "crystal", rigid("spine.2"))
        part.add(limb(at + Vector((0, 0, 0.02)), at + Vector((0, 0, 0.03)), 0.014, 0.014, n=8, rings=1), "metal", rigid("spine.2"))


def hair(part):
    """The hair: a cap whose hairline dips under the skin, the bangs, the swoop over the left of
    the forehead, a tuft over each ear (painted for the wind), the ponytail; the goggles pushed
    up on it."""
    # the cap: a sphere a little over the head, sinking under the skin below the hairline (low
    # at the nape, high over the forehead), the top strands lighter
    verts, faces = ellipsoid(HEAD, CAP, n=32, rings=22)
    shaped = []
    for p in verts:
        d = p - HEAD
        az = math.degrees(math.atan2(d.x, -d.y)) if (d.x or d.y) else 0.0
        el = math.degrees(math.asin(max(-1.0, min(1.0, d.z / d.length)))) if d.length else 90.0
        line = 22.0 - 67.0 * ((1.0 - math.cos(math.radians(az))) / 2) ** 0.7
        shaped.append(HEAD + d.normalized() * (RADIUS - 0.022 + (d.length - RADIUS + 0.022) * _ramp(line - 7.0, line + 2.0, el)))

    def shine(mid, normal):
        d = mid - HEAD
        el = math.degrees(math.asin(max(-1.0, min(1.0, d.z / d.length))))
        az = abs(math.degrees(math.atan2(d.x, -d.y)))
        return "hair_light" if 47 < el < 57 and az < 125 else "hair"
    part.add((shaped, faces), shine, rigid("head"))
    up = lambda p: p - HEAD  # noqa: E731
    # the bangs: locks over the forehead from under the cap to above the brows
    for az, bend in ((-50, -7), (-33, -5), (-16, -2), (1, 3), (16, 5)):
        path = [_around(az, 46, 0.312), _around(az + bend * 0.5, 30, 0.316), _around(az + bend, 18, 0.31), _around(az + bend * 1.3, 11, 0.302)]
        part.add(sweep(path, [0.074, 0.068, 0.044, 0.0], [0.034, 0.03, 0.02, 0.0], up, n=10), "hair", rigid("head"),
                 wind=lambda p: (0.02 * (1.0 - _ramp(1.26, 1.33, p.z)), 0.25 * (1.0 - _ramp(1.26, 1.33, p.z)), 0.11))
    # the swoop over the left of the forehead, on its own two bones
    path = [_around(0, 66, 0.31), _around(8, 62, 0.318), _around(22, 48, 0.322), _around(38, 30, 0.321), _around(52, 12, 0.316), _around(61, -2, 0.31), _around(67, -14, 0.303)]
    part.add(sweep(path, [0.06, 0.1, 0.105, 0.095, 0.075, 0.045, 0.0], [0.036, 0.044, 0.042, 0.036, 0.028, 0.018, 0.0], up, n=10),
             lambda mid, normal: "hair_light" if normal.dot((mid - HEAD).normalized()) > 0.6 and mid.z > 1.36 else "hair", along(("hair.1", "hair.2"), "head"))
    # a tuft over each ear, in the wind, and a smaller one behind it
    for sign in (1.0, -1.0):
        for az, width, low in ((74, 0.07, -24), (98, 0.06, -18)):
            path = [_around(az * sign, 26, 0.31), _around((az + 3) * sign, 6, 0.312), _around((az + 6) * sign, -10, 0.305), _around((az + 8) * sign, low, 0.298)]
            part.add(sweep(path, [width, width * 0.9, width * 0.6, 0.0], [0.032, 0.028, 0.02, 0.0], up), "hair", rigid("head"),
                     wind=lambda p: (0.06 * (1.0 - _ramp(1.05, 1.27, p.z)), 0.35 * (1.0 - _ramp(1.05, 1.27, p.z)), 0.6 if p.x > 0 else 0.2))
    # the ponytail: tied at the back of the head, full, tapering to its tip, in the wind there
    part.add(torus((0, 0.29, 1.31), (0, 0.7, -0.6), 0.038, 0.013, n=14, m=6), "leather", rigid("head"))
    path = [(0, 0.255, 1.335), (0, 0.31, 1.3), (0, 0.37, 1.245), (0, 0.415, 1.17), (0, 0.44, 1.1), (0, 0.445, 1.045)]
    part.add(sweep(path, [0.07, 0.11, 0.12, 0.1, 0.065, 0.0], [0.065, 0.095, 0.1, 0.085, 0.05, 0.0], lambda p: Vector((0, 1, 0.3)), n=10), "hair",
             along(("tail.1", "tail.2"), "head"), wind=lambda p: (0.04 * (1.0 - _ramp(1.05, 1.2, p.z)), 0.3 * (1.0 - _ramp(1.05, 1.2, p.z)), 0.83))
    # the goggles, pushed up on the hair: their strap round the head on the cap, two lenses on
    # top in their frames, amber (the one light thing about the hero, seen from above)
    loop = [_on_cap(a, 46 * (1 + math.cos(math.radians(a))) / 2 + 4, 0.007) for a in range(0, 360, 15)]
    part.add(sweep(loop, [0.03] * len(loop), [0.012] * len(loop), up, n=6, closed=True), "leather", rigid("head"))
    for az in (-21, 21):
        base = _on_cap(az, 52, 0.0)
        normal = (base - HEAD).normalized()
        part.add(cylinder(base - normal * 0.004, base + normal * 0.026, 0.047, n=16), "metal", rigid("head"))
        part.add(cylinder(base + normal * 0.026, base + normal * 0.03, 0.037, n=16), "lens", rigid("head"))
    bridge = (_on_cap(-7, 53, 0.02) + _on_cap(7, 53, 0.02)) / 2
    part.add(box(bridge, (0.05, 0.016, 0.014), Quaternion((1, 0, 0), math.radians(-53))), "metal", rigid("head"), smooth=False)


def face(part):
    """The face, each piece laid on the head a little off its skin (the eyes' whites lowest, the
    lids over them when they close): the eyes' whites on the head, the irises, pupils and glints
    on the eyes' bones, the lids with their lash lines (a lid sits above its eye, skin on skin,
    until its bone turns it down over it), the brows, the mouth on the jaw, and the face states
    (a smile, an open "o", closed happy eyes), each on its bone, shown by its scale."""
    w, h = EYE_SIZE
    for sign, side in ((1.0, ".L"), (-1.0, ".R")):
        eye = _front(EYE[0] * sign, EYE[1]) - HEAD
        part.add(patch(eye, eye_outline(), 0.002), "white", rigid("head"))
        part.add(patch(eye, ellipse(0, -0.002, 0.034, 0.05, 16), 0.004), "iris", rigid("eye" + side))
        part.add(patch(eye, ellipse(0, -0.006, 0.016, 0.025, 12), 0.006), "lash", rigid("eye" + side))
        # (the glints both on one side: the light comes from one way)
        part.add(patch(eye, ellipse(0.012, 0.02, 0.011, 0.011, 10), 0.008), "white", rigid("eye" + side))
        part.add(patch(eye, ellipse(-0.011, -0.024, 0.005, 0.005, 8), 0.008), "white", rigid("eye" + side))
        # the lid: its lash line along the top of the eye, thick in the middle, skin above it
        cols = [-(w + 0.006) + 2 * (w + 0.006) * k / 12 for k in range(13)]
        lash = [(u, _eye_top(u) + 0.002) for u in cols]
        part.add(stroke(eye, lash, [0.009 + 0.007 * (1 - abs(u) / (w + 0.006)) for u in cols], 0.011), "lash", rigid("lid" + side))
        verts, faces = [], []
        rows = (0.0065, 0.045, 0.09, 0.135)
        for u in cols:
            verts += [_surface(eye, u, _eye_top(u) + r, 0.010) for r in rows]
        for k in range(12):
            for r in range(3):
                a = k * 4 + r
                faces.append((a, a + 4, a + 5, a + 1))
        part.add((verts, faces), "skin", rigid("lid" + side))
        # the brow, thick at its inner end
        brow = _front(BROW[0] * sign, BROW[1]) - HEAD
        path = [(u * sign, 0.007 * (1 - (u / 0.04) ** 2)) for u in (-0.036, -0.018, 0.0, 0.02, 0.04)]
        widths = [0.022, 0.02, 0.018, 0.015, 0.01]
        if sign < 0:
            path, widths = list(reversed(path)), list(reversed(widths))
        part.add(stroke(brow, path, widths, 0.012), "hair", rigid("brow" + side))
    # the mouth: a short line, on the jaw
    mouth = _front(0.0, MOUTH_Z) - HEAD
    part.add(stroke(mouth, [(-0.012, 0.0), (0.0, -0.001), (0.012, 0.0)], 0.006, 0.003), "mouth", rigid("jaw"))
    # the smile over it (the line hidden under a dab of skin), the open "o", the happy eyes:
    # each eye under skin with an arch drawn on it
    part.add(patch(mouth, ellipse(0, 0, 0.016, 0.006, 10), 0.0045), "skin", rigid("face_smile"))
    part.add(stroke(mouth, [(u, 0.011 * (u / 0.023) ** 2 - 0.004) for u in (-0.023, -0.012, 0.0, 0.012, 0.023)], 0.007, 0.006), "mouth", rigid("face_smile"))
    part.add(patch(mouth, ellipse(0, -0.003, 0.014, 0.017, 12), 0.0055), "lash", rigid("face_o"))
    for sign in (1.0, -1.0):
        eye = _front(EYE[0] * sign, EYE[1]) - HEAD
        part.add(patch(eye, ellipse(0, 0.003, w + 0.01, h + 0.009, 16), 0.0125), "skin", rigid("face_happy"))
        part.add(stroke(eye, [(u, 0.02 * (1 - (u / 0.036) ** 2) - 0.012) for u in (-0.036, -0.018, 0.0, 0.018, 0.036)], 0.011, 0.0135), "lash", rigid("face_happy"))


def make_rig(collection):
    """The armature: every bone at rest, standing on the origin; each bone's Z axis toward the
    front (up for one lying along the front, as a foot does)."""
    data = bpy.data.armatures.new("hero_rig")
    arm = bpy.data.objects.new("hero_rig", data)
    collection.objects.link(arm)
    bpy.context.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    for name, head, tail, parent in bones():
        b = data.edit_bones.new(name)
        b.head, b.tail = head, tail
        along_y = abs((tail - head).normalized().y) > 0.7
        b.align_roll(Vector((0, 0, 1)) if along_y else Vector((0, -1, 0)))
        if parent:
            b.parent = data.edit_bones[parent]
            b.use_connect = (data.edit_bones[parent].tail - head).length < 1e-6
    bpy.ops.object.mode_set(mode="OBJECT")
    return arm


# ---------------------------------------------------------------- posing

class Rig:
    """The skeleton at rest, to pose: each bone's head, tail, parent and rest orientation (the
    armature stands on the origin, so its space is the world's)."""

    def __init__(self, arm):
        self.order = [b.name for b in arm.data.bones]
        self.head = {b.name: b.head_local.copy() for b in arm.data.bones}
        self.tail = {b.name: b.tail_local.copy() for b in arm.data.bones}
        self.parent = {b.name: b.parent.name if b.parent else None for b in arm.data.bones}
        self.rest = {b.name: b.matrix_local.to_quaternion() for b in arm.data.bones}


def _q(axis, degrees):
    return Quaternion(axis, math.radians(degrees))


def turn(x=0.0, y=0.0, z=0.0):
    """Degrees about X (a pitch: forward for what points up, back for what hangs), then Y (over
    to the left for what points up), then Z (round to the left), the world's axes."""
    return _q((0, 0, 1), z) @ _q((0, 1, 0), y) @ _q((1, 0, 0), x)


def mirror(q):
    """A turn of a left bone as its right twin's (mirrored across the middle)."""
    return Quaternion((q.w, q.x, -q.y, -q.z))


class Pose:
    """A pose: each bone's turn about its head in the world's axes at rest, under its parent's
    (a right bone's given as its left twin's, mirrored when set), the root's move, and the face
    states' scale."""

    def __init__(self):
        self.rot = {}
        self.loc = Vector((0.0, 0.0, 0.0))
        self.scale = {f: 0.0 for f in FACES}

    def set(self, bone, q):
        self.rot[bone] = mirror(q) if bone.endswith(".R") else q

    def turn(self, bone, x=0.0, y=0.0, z=0.0):
        self.set(bone, turn(x, y, z))

    def arm(self, side, lower=68.0, swing=4.0, elbow=12.0, across=0.0, wrist=0.0, shrug=0.0, reach=0.0):
        """An arm from the T-pose: lowered `lower` degrees toward the hip (negative: raised
        above the shoulder), then swung `swing` forward (negative: back) and `across` the
        front, the elbow bent `elbow` forward, the wrist `wrist` toward the palm; the
        shoulder shrugged up `shrug` and `reach` forward."""
        self.turn("shoulder" + side, y=-shrug, z=-reach)
        self.set("arm.1" + side, turn(z=-across) @ turn(x=-swing) @ turn(y=lower))
        self.set("arm.2" + side, _q((0, 0, -1), elbow))
        self.set("arm.3" + side, turn(y=wrist))

    def leg(self, side, lift=0.0, knee=0.0, ankle=0.0, spread=0.0):
        """A leg by its joints: the thigh lifted `lift` degrees forward (negative: back) and
        spread `spread` out, the knee bent `knee`, the foot pointed `ankle` (negative: toes up)."""
        self.set("leg.1" + side, turn(y=-spread) @ turn(x=-lift))
        self.turn("leg.2" + side, x=knee)
        self.turn("leg.3" + side, x=ankle)

    def posed(self, rig):
        """Each bone's posed transform: where a point that rests at p is once posed is P @ p."""
        out = {}
        for name in rig.order:
            h = rig.head[name]
            d = Matrix.Translation(h) @ self.rot.get(name, Quaternion()).to_matrix().to_4x4() @ Matrix.Translation(-h)
            parent = rig.parent[name]
            out[name] = (Matrix.Translation(self.loc) @ d) if parent is None else out[parent] @ d
        return out

    def _two_bones(self, rig, upper, lower, target, pole, hinge):
        """`upper` and `lower` bent so the lower's tail reaches `target`, the joint between them
        toward `pole`; `hinge` is the axis (at rest) a positive turn of the lower bone bends it
        about. Returns the lower bone's turn in the world (to set the next one's from)."""
        posed = self.posed(rig)
        parent = rig.parent[upper]
        above = posed[parent].to_quaternion() if parent else Quaternion()
        start = posed[parent] @ rig.head[upper] if parent else rig.head[upper] + self.loc
        d1 = rig.tail[upper] - rig.head[upper]
        d2 = rig.tail[lower] - rig.head[lower]
        l1, l2 = d1.length, d2.length
        to = Vector(target) - start
        dist = min(max(to.length, abs(l1 - l2) + 1e-4), l1 + l2 - 1e-4)
        way = to.normalized()
        side = Vector(pole) - way * Vector(pole).dot(way)
        side = side.normalized() if side.length > 1e-6 else Vector(hinge).cross(way).normalized()
        a = math.acos(max(-1.0, min(1.0, (l1 * l1 + dist * dist - l2 * l2) / (2 * l1 * dist))))
        joint = start + (way * math.cos(a) + side * math.sin(a)) * l1
        u1 = (joint - start).normalized()
        u2 = (start + way * dist - joint).normalized()
        n_rest = Vector(hinge).normalized()
        n_now = side.cross(way).normalized()
        rest = Matrix((d1.normalized(), n_rest, d1.normalized().cross(n_rest))).transposed()
        now = Matrix((u1, n_now, u1.cross(n_now))).transposed()
        upper_q = (now @ rest.transposed()).to_quaternion()
        bend = math.atan2(u1.cross(u2).dot(n_now), u1.dot(u2)) - math.atan2(d1.normalized().cross(d2.normalized()).dot(n_rest), d1.normalized().dot(d2.normalized()))
        self.rot[upper] = above.inverted() @ upper_q
        self.rot[lower] = Quaternion(n_rest, bend)
        return upper_q @ self.rot[lower]

    def foot(self, rig, side, ankle, pitch=0.0, pole=(0.0, -1.0, 0.0)):
        """A leg reaching for `ankle` (where its ankle is to be, in the world), the knee toward
        `pole`, the foot pitched `pitch` degrees in the world (toes down; 0: flat as at rest)."""
        shin = self._two_bones(rig, "leg.1" + side, "leg.2" + side, ankle, pole, (1.0, 0.0, 0.0))
        self.rot["leg.3" + side] = shin.inverted() @ turn(x=pitch)

    def hand(self, rig, side, wrist, pole, hand=None):
        """An arm reaching for `wrist` (where its wrist is to be, in the world), the elbow toward
        `pole`; the hand turned `hand` in the world (None: straight on from the forearm)."""
        sign = 1.0 if side == ".L" else -1.0
        fore = self._two_bones(rig, "arm.1" + side, "arm.2" + side, wrist, pole, (0.0, 0.0, -sign))
        self.rot["arm.3" + side] = Quaternion() if hand is None else fore.inverted() @ hand

    def ankle_at(self, rig, side):
        """Where the ankle rests (in the world), to plant a foot there."""
        return rig.head["leg.3" + side].copy()


# ---------------------------------------------------------------- timing

def ease(t):
    t = min(1.0, max(0.0, t))
    return t * t * (3 - 2 * t)


def _lerp(a, b, t):
    if isinstance(a, (int, float)):
        return a + (b - a) * t
    return type(a)(x + (y - x) * t for x, y in zip(a, b))


def spline(t, keys):
    """The value at `t` of `keys` [(time, value), ...] in order (values numbers or tuples): a
    smooth curve through each, its slope from its neighbours, flat at the ends, at a turn and
    through a hold, so it never overshoots."""
    if t <= keys[0][0]:
        return keys[0][1]
    if t >= keys[-1][0]:
        return keys[-1][1]
    i = max(k for k in range(len(keys) - 1) if keys[k][0] <= t)
    (t0, v0), (t1, v1) = keys[i], keys[i + 1]
    span = t1 - t0
    s = (t - t0) / span

    def one(j, p0, p1):
        def slope(k):
            if k <= 0 or k >= len(keys) - 1:
                return 0.0
            a = keys[k - 1][1] if isinstance(keys[k - 1][1], (int, float)) else keys[k - 1][1][j]
            b = keys[k][1] if isinstance(keys[k][1], (int, float)) else keys[k][1][j]
            c = keys[k + 1][1] if isinstance(keys[k + 1][1], (int, float)) else keys[k + 1][1][j]
            if (b - a) * (c - b) <= 0:
                return 0.0
            return (c - a) / (keys[k + 1][0] - keys[k - 1][0])
        m0, m1 = slope(i) * span, slope(i + 1) * span
        return (2 * s ** 3 - 3 * s * s + 1) * p0 + (s ** 3 - 2 * s * s + s) * m0 + (3 * s * s - 2 * s ** 3) * p1 + (s ** 3 - s * s) * m1

    if isinstance(v0, (int, float)):
        return one(0, v0, v1)
    return tuple(one(j, a, b) for j, (a, b) in enumerate(zip(v0, v1)))


def wave(phase, cycles=1.0, shift=0.0):
    """sin of a phase (0 to 1 a cycle) `cycles` times round, `shift` of a cycle later."""
    return math.sin(math.tau * (phase * cycles - shift))


def wave_c(phase, cycles=1.0, shift=0.0):
    """cos of a phase, as `wave`."""
    return math.cos(math.tau * (phase * cycles - shift))


SIDES = ((".L", 1.0), (".R", -1.0))


def _plant(rig, p, side, ahead=0.0, out=0.0, lift=0.0, pitch=0.0):
    """A foot on the ground where it rests (`ahead` of it, `out` to its side, `lift` up),
    pitched `pitch` degrees (toes down)."""
    sign = 1.0 if side == ".L" else -1.0
    p.foot(rig, side, rig.head["leg.3" + side] + Vector((out * sign, -ahead, lift)), pitch)


def _toes(pitch):
    """How far the ankle rises when the foot pitches `pitch` (degrees): about the ball of the
    foot with the heel up, about the heel with the toes up."""
    return 0.11 * math.sin(math.radians(pitch)) if pitch > 0 else 0.05 * math.sin(math.radians(-pitch))


def _blend(p, before, names, w):
    """The bones `names` of `p` turned only `w` of the way from `before` (their turns before)."""
    for b in names:
        p.rot[b] = before[b].slerp(p.rot[b], w)


def _arm_bones(side):
    return ["arm.1" + side, "arm.2" + side, "arm.3" + side]


def _leg_bones(side):
    return ["leg.1" + side, "leg.2" + side, "leg.3" + side]


def _blink(p, amount):
    """The lids down `amount` (0 open, 1 shut)."""
    for side, _ in SIDES:
        p.turn("lid" + side, x=25.0 * amount)


def _brows(p, down=0.0, cross=0.0):
    """The brows lowered `down` degrees (negative: raised), their inner ends down `cross` (a
    set, determined look)."""
    for side, _ in SIDES:
        p.turn("brow" + side, x=down, y=-cross)


def look(p, yaw=0.0, pitch=0.0):
    """Both eyes glancing `yaw` degrees to the left and `pitch` down (a degree or two: they
    slide over the head's sphere)."""
    for side, _ in SIDES:
        p.rot["eye" + side] = turn(x=pitch, z=yaw)


# ---------------------------------------------------------------- the clips

def pose_idle(rig, t):
    """Standing: breathing, the weight shifting from foot to foot, looking about (left, then
    right), a blink."""
    p = Pose()
    breath, sway = wave(t), wave(t, shift=0.1)
    p.loc = Vector((0.007 * sway, 0.0, -0.005 + 0.003 * breath))
    p.turn("spine.1", x=2.0 + 0.4 * breath, y=-0.9 * sway)
    p.turn("spine.2", x=-1.4 * breath, y=0.7 * sway)
    yaw = spline(t, [(0, 0), (0.14, 0), (0.27, 10), (0.42, 9), (0.54, 0), (0.66, -7), (0.8, -6), (0.9, 0), (1, 0)])
    nod = spline(t, [(0, -1), (0.27, -3), (0.42, -2), (0.54, 0), (0.66, 1.5), (0.8, 0.5), (0.9, -1), (1, -1)])
    p.turn("neck", x=0.4 * nod, z=0.35 * yaw)
    p.turn("head", x=-2.0 + 0.6 * nod, y=-0.8 * sway, z=0.65 * yaw)
    look(p, spline(t, [(0, 0), (0.1, 0), (0.15, 1.5), (0.42, 1.2), (0.47, 0), (0.6, -1.5), (0.82, -1.2), (0.88, 0), (1, 0)]))
    _blink(p, spline(t, [(0, 0), (0.6, 0), (0.625, 1), (0.64, 1), (0.675, 0), (1, 0)]))
    for side, sign in SIDES:
        p.arm(side, lower=68 - 1.5 * breath, swing=4 + 1.5 * wave(t, shift=0.2 + 0.1 * sign), elbow=12 + 2 * wave(t, shift=0.3), wrist=4, shrug=1.2 * breath)
    for side, _ in SIDES:
        _plant(rig, p, side, out=0.005)
    return p


def _walking_foot(u, reach):
    """A walking foot `u` of the way round from its heel's strike: (ahead, lift, pitch). On the
    ground for 56% of it (the heel down, flat, the heel up), then swung forward."""
    stance = 0.56
    if u < stance:
        s = u / stance
        pitch = spline(s, [(0, -14), (0.16, 0), (0.62, 0), (1, 28)])
        return reach * (1 - 2 * s), _toes(pitch), pitch
    s = (u - stance) / (1 - stance)
    pitch = spline(s, [(0, 28), (0.3, 22), (0.72, -4), (1, -14)])
    lift = spline(s, [(0, _toes(28)), (0.35, 0.085), (0.72, 0.045), (1, _toes(-14))])
    return reach * (2 * ease(s) - 1), lift, pitch


def pose_walk(rig, t):
    """Walking, two steps (the left foot's strike at 0, the right's half way): the hips bob
    (lowest at each strike) and turn with the leading leg, the chest the other way, the arms
    swinging against the legs, the head steady."""
    p = Pose()
    bob = wave_c(t, 2)
    p.loc = Vector((0.012 * wave(t), 0.0, -0.03 - 0.013 * bob))
    p.turn("spine.1", x=4.0, y=-3.0 * wave(t), z=-6.0 * wave_c(t))
    p.turn("spine.2", x=2.0 + 1.0 * bob, y=2.0 * wave(t), z=10.0 * wave_c(t))
    p.turn("neck", x=-1.0, z=-2.5 * wave_c(t))
    p.turn("head", x=-3.0 - 1.0 * bob, y=1.0 * wave(t), z=-1.5 * wave_c(t))
    for side, shift in ((".L", 0.0), (".R", 0.5)):
        swing = -wave_c(t, shift=shift + 0.03)
        p.arm(side, lower=70, swing=4 + 22 * swing, elbow=max(8.0, 18 + 12 * swing), across=4 * max(0.0, swing), wrist=6 * wave(t, shift=shift + 0.15))
    for side, shift in ((".L", 0.0), (".R", 0.5)):
        ahead, lift, pitch = _walking_foot((t - shift) % 1.0, 0.11)
        _plant(rig, p, side, ahead=ahead, lift=lift, pitch=pitch)
    return p


def _running_foot(u, reach):
    """A running foot `u` of the way round from its strike: (ahead, lift, pitch). On the
    ground for 36% of it, then the heel kicked up behind and the knee driven forward."""
    stance = 0.36
    if u < stance:
        s = u / stance
        pitch = spline(s, [(0, -6), (0.2, 0), (0.55, 0), (1, 38)])
        return reach * (1 - 2 * s), _toes(pitch), pitch
    s = (u - stance) / (1 - stance)
    pitch = spline(s, [(0, 38), (0.3, 55), (0.75, 6), (1, -6)])
    ahead = spline(s, [(0, -reach), (0.28, -reach - 0.05), (0.72, reach + 0.035), (1, reach)])
    lift = spline(s, [(0, _toes(38)), (0.3, 0.19), (0.55, 0.16), (0.85, 0.06), (1, _toes(-6))])
    return ahead, lift, pitch


def pose_run(rig, t):
    """Running, two strides with a flight between: leaning in, the hips lowest half way
    through each stride, the elbows bent and pumping, the heels kicked high."""
    p = Pose()
    p.loc = Vector((0.008 * wave(t), 0.02, -0.045 - 0.022 * wave_c(t, 2, 0.18)))
    p.turn("spine.1", x=11.0, y=-3.0 * wave(t, shift=0.05), z=-8.0 * wave_c(t))
    p.turn("spine.2", x=5.0 + 1.5 * wave_c(t, 2, 0.18), y=2.0 * wave(t), z=13.0 * wave_c(t))
    p.turn("neck", x=-6.0, z=-3.0 * wave_c(t))
    p.turn("head", x=-9.0 - 1.5 * wave_c(t, 2, 0.18), z=-2.0 * wave_c(t))
    for side, shift in ((".L", 0.0), (".R", 0.5)):
        swing = -wave_c(t, shift=shift + 0.04)
        p.arm(side, lower=72, swing=10 + 34 * swing, elbow=80 + 12 * swing, across=10 * max(0.0, swing), wrist=10, shrug=2)
    for side, shift in ((".L", 0.0), (".R", 0.5)):
        ahead, lift, pitch = _running_foot((t - shift) % 1.0, 0.12)
        _plant(rig, p, side, ahead=ahead, lift=lift, pitch=pitch)
    _brows(p, cross=4)
    return p


def pose_swim(rig, t):
    """Swimming at the surface, a breaststroke: lying in the water, the head and shoulders over
    the surface (the walker's origin); the arms sweep out and in under the chest and shoot
    forward, the legs draw up and kick out, then a glide."""
    p = Pose()
    rise = spline(t, [(0, 0), (0.3, 0.2), (0.48, 1), (0.6, 0.6), (0.8, 0), (1, 0)])
    p.loc = Vector((0.0, 0.2, -0.6 + 0.03 * rise))
    p.turn("spine.1", x=74 - 5 * rise)
    p.turn("spine.2", x=4 - 2 * rise)
    p.turn("neck", x=-30 + 4 * rise)
    p.turn("head", x=-44 + 3 * rise)
    lower = spline(t, [(0, -96), (0.15, -96), (0.32, -38), (0.48, 22), (0.6, 40), (0.8, -96), (1, -96)])
    swing = spline(t, [(0, 0), (0.15, 0), (0.32, 8), (0.48, 55), (0.6, 72), (0.8, 0), (1, 0)])
    elbow = spline(t, [(0, 5), (0.15, 5), (0.32, 20), (0.48, 95), (0.6, 125), (0.8, 5), (1, 5)])
    across = spline(t, [(0, 0), (0.48, 10), (0.6, 32), (0.8, 0), (1, 0)])
    for side, _ in SIDES:
        p.arm(side, lower=lower, swing=swing, elbow=elbow, across=across, wrist=spline(t, [(0, 0), (0.32, 20), (0.6, -10), (0.8, 0), (1, 0)]))
    lift = spline(t, [(0, 0), (0.45, 0), (0.62, 38), (0.74, 4), (1, 0)])
    knee = spline(t, [(0, 0), (0.45, 4), (0.62, 105), (0.74, 8), (1, 0)])
    spread = spline(t, [(0, 0), (0.45, 4), (0.62, 18), (0.7, 26), (0.82, 2), (1, 0)])
    ankle = spline(t, [(0, 40), (0.45, 40), (0.6, -12), (0.7, -5), (0.8, 40), (1, 40)])
    for side, _ in SIDES:
        p.leg(side, lift=lift, knee=knee, ankle=ankle, spread=spread)
    return p


def pose_swim_under(rig, t):
    """Swimming under water: level, streamlined, the arms along the body sculling a little,
    the legs in a flutter kick, the body rippling with it."""
    p = Pose()
    p.loc = Vector((0.0, 0.25, -0.05 + 0.012 * wave(t, 2, 0.25)))
    p.turn("spine.1", x=88 + 3 * wave(t, 2))
    p.turn("spine.2", x=-2.5 * wave(t, 2, 0.15))
    p.turn("neck", x=-26 + 2 * wave(t, 2, 0.3))
    p.turn("head", x=-55)
    for side, _ in SIDES:
        p.arm(side, lower=86, swing=-12 + 5 * wave(t), elbow=8 + 4 * wave(t, shift=0.1), across=-4 + 5 * wave(t, shift=0.2), wrist=12)
    for side, shift in ((".L", 0.0), (".R", 0.25)):
        kick = wave(t, 2, shift)
        p.leg(side, lift=16 * kick, knee=16 + 14 * max(0.0, wave(t, 2, shift + 0.12)), ankle=45, spread=3)
    return p


def pose_crouch(rig, t):
    """Crouched low and held, the forearms over the knees, breathing, glancing about."""
    p = Pose()
    breath = wave(t)
    p.loc = Vector((0.0, 0.035, -0.17 - 0.004 * breath))
    p.turn("spine.1", x=24 + 0.8 * breath)
    p.turn("spine.2", x=12 - 1.2 * breath)
    p.turn("neck", x=-10)
    p.turn("head", x=-22, z=4 * wave(t, shift=0.2))
    look(p, spline(t, [(0, 0), (0.2, 0), (0.25, 1.4), (0.45, 1.2), (0.5, 0), (1, 0)]))
    _blink(p, spline(t, [(0, 0), (0.7, 0), (0.725, 1), (0.74, 1), (0.77, 0), (1, 0)]))
    _brows(p, down=1, cross=3)
    for side, _ in SIDES:
        p.arm(side, lower=66, swing=38 + 1.5 * breath, elbow=58, across=8, wrist=10, shrug=1.0 * breath)
    _plant(rig, p, ".L", out=0.02, ahead=0.01)
    _plant(rig, p, ".R", out=0.02, ahead=-0.03)
    return p


def pose_jump(rig, t):
    """A jump in place: crouch, spring up with the arms thrown up, a tuck at the top (eyes
    shut happily), land on both feet and give at the knees."""
    p = Pose()
    up, down = 0.31, 0.625
    if up < t < down:
        # the flight: from the takeoff's height back to it, 0.3 cells over at the top
        u = (t - up) / (down - up)
        z = 0.04 + 1.2 * u * (1 - u)
    elif t <= up:
        z = spline(t, [(0, 0), (0.21, -0.11), (up, 0.04)])
    else:
        z = spline(t, [(down, 0.04), (0.73, -0.1), (0.86, -0.02), (1, 0)])
    p.loc = Vector((0.0, 0.0, z))
    p.turn("spine.1", x=spline(t, [(0, 2), (0.21, 20), (up, -4), (0.475, 2), (0.6, 6), (0.73, 16), (1, 2)]))
    p.turn("spine.2", x=spline(t, [(0, 0), (0.21, 6), (up, -4), (0.6, 2), (0.73, 6), (1, 0)]))
    p.turn("head", x=spline(t, [(0, -2), (0.21, 6), (up, -10), (0.475, -12), (down, 0), (0.73, 4), (1, -2)]))
    for side, _ in SIDES:
        p.arm(side, lower=spline(t, [(0, 68), (0.21, 66), (up, 40), (0.475, 25), (0.6, 45), (0.73, 60), (1, 68)]),
              swing=spline(t, [(0, 4), (0.21, -45), (up, 120), (0.475, 140), (0.6, 60), (0.73, 20), (1, 4)]),
              elbow=spline(t, [(0, 12), (0.21, 20), (up, 15), (0.475, 25), (0.6, 30), (0.73, 25), (1, 12)]))
    if up < t < down:
        for side, _ in SIDES:
            p.leg(side, lift=spline(t, [(up, 0), (0.475, 35), (0.6, 10), (down, 4)]), knee=spline(t, [(up, 5), (0.475, 70), (0.6, 20), (down, 8)]),
                  ankle=spline(t, [(up, 40), (0.475, 20), (0.6, 5), (down, 0)]))
    else:
        pitch = spline(t, [(0, 0), (0.21, 0), (up, 40)]) if t <= up else 0.0
        for side, _ in SIDES:
            _plant(rig, p, side, lift=_toes(pitch), pitch=pitch)
    p.scale["face_happy"] = spline(t, [(0, 0), (0.29, 0), (0.33, 1), (0.6, 1), (0.66, 0), (1, 0)])
    return p


def pose_jump_forward(rig, t):
    """The jump over a cell, its arc the game's: the left foot pushes off, the right knee
    drives, a leap with the arms out, the legs brought under for the landing (`land`)."""
    p = Pose()
    p.loc = Vector((0.0, 0.0, spline(t, [(0, 0), (0.08, -0.03), (0.15, 0), (1, -0.02)])))
    p.turn("spine.1", x=spline(t, [(0, 4), (0.12, 12), (0.4, 4), (0.7, 6), (1, 8)]), z=spline(t, [(0, 0), (0.12, 8), (0.4, 5), (1, 0)]))
    p.turn("spine.2", x=2, z=spline(t, [(0, 0), (0.12, -10), (0.4, -6), (1, 0)]))
    p.turn("head", x=spline(t, [(0, -2), (0.12, -6), (0.4, 4), (0.7, 10), (1, 8)]))
    p.leg(".L", lift=spline(t, [(0, 0), (0.12, -25), (0.4, -30), (0.7, 5), (1, 20)]), knee=spline(t, [(0, 10), (0.12, 10), (0.4, 50), (0.7, 40), (1, 30)]),
          ankle=spline(t, [(0, 10), (0.12, 45), (0.4, 30), (1, 0)]))
    p.leg(".R", lift=spline(t, [(0, 10), (0.12, 60), (0.4, 50), (0.7, 30), (1, 22)]), knee=spline(t, [(0, 20), (0.12, 85), (0.4, 30), (0.7, 35), (1, 30)]),
          ankle=spline(t, [(0, 0), (0.12, 10), (0.4, 0), (1, -5)]))
    for side, forward in ((".L", 1.0), (".R", -1.0)):
        p.arm(side, lower=spline(t, [(0, 68), (0.12, 50), (0.4, 25), (0.7, 30), (1, 40)]),
              swing=spline(t, [(0, 4), (0.12, 45 * forward), (0.4, 10 + 20 * forward), (0.7, 20), (1, 30)]),
              elbow=spline(t, [(0, 12), (0.12, 30), (0.4, 20), (1, 25)]))
    _brows(p, down=-2)
    p.scale["face_o"] = spline(t, [(0, 0), (0.1, 0), (0.18, 1), (0.75, 1), (0.85, 0), (1, 0)])
    return p


def pose_land(rig, t):
    """The landing after a jump: the knees give, the arms settle, standing again."""
    p = Pose()
    p.loc = Vector((0.0, spline(t, [(0, 0), (0.35, 0.02), (1, 0)]), spline(t, [(0, -0.01), (0.35, -0.085), (0.7, -0.03), (1, 0)])))
    p.turn("spine.1", x=spline(t, [(0, 8), (0.35, 18), (1, 2)]))
    p.turn("spine.2", x=spline(t, [(0, 2), (0.35, 6), (1, 0)]))
    p.turn("head", x=spline(t, [(0, 6), (0.3, 10), (0.6, -3), (1, -2)]))
    for side, _ in SIDES:
        p.arm(side, lower=spline(t, [(0, 40), (0.35, 50), (1, 68)]), swing=spline(t, [(0, 30), (0.35, 22), (1, 4)]), elbow=spline(t, [(0, 25), (0.35, 30), (1, 12)]))
    for side, _ in SIDES:
        _plant(rig, p, side)
    return p


def pose_drop(rig, t):
    """Stepping off a ledge, a level down (the game's arc): the right foot steps out, then a
    fall, the legs reaching down, the arms up and out, a surprised "o"."""
    p = Pose()
    p.turn("spine.1", x=spline(t, [(0, 3), (0.25, 10), (1, 6)]))
    p.turn("head", x=spline(t, [(0, -2), (0.3, 8), (1, 14)]))
    p.leg(".R", lift=spline(t, [(0, 0), (0.25, 35), (0.5, 20), (1, 18)]), knee=spline(t, [(0, 5), (0.25, 40), (0.5, 25), (1, 28)]), ankle=spline(t, [(0, 0), (0.25, 10), (1, 20)]))
    p.leg(".L", lift=spline(t, [(0, 0), (0.25, -15), (0.5, 5), (1, 15)]), knee=spline(t, [(0, 5), (0.25, 20), (0.5, 30), (1, 25)]), ankle=spline(t, [(0, 0), (0.25, 35), (1, 20)]))
    for side, _ in SIDES:
        p.arm(side, lower=spline(t, [(0, 68), (0.3, 35), (0.6, -2), (1, -12)]), swing=spline(t, [(0, 4), (0.3, 20), (1, 30)]),
              elbow=spline(t, [(0, 12), (0.3, 30), (1, 42)]), shrug=spline(t, [(0, 0), (0.6, 6), (1, 8)]))
    _brows(p, down=spline(t, [(0, 0), (0.4, -3), (1, -3)]))
    p.scale["face_o"] = spline(t, [(0, 0), (0.25, 0), (0.4, 1), (1, 1)])
    return p


def pose_land_hard(rig, t):
    """The landing after a drop: down hard into a squat, a hand to the ground, wincing, then
    up again."""
    p = Pose()
    p.loc = Vector((0.0, spline(t, [(0, 0), (0.3, 0.05), (0.6, 0.04), (1, 0)]), spline(t, [(0, -0.02), (0.3, -0.25), (0.55, -0.21), (0.8, -0.05), (1, 0)])))
    p.turn("spine.1", x=spline(t, [(0, 6), (0.3, 26), (0.55, 22), (0.8, 8), (1, 2)]))
    p.turn("spine.2", x=spline(t, [(0, 2), (0.3, 10), (0.55, 8), (1, 0)]))
    p.turn("head", x=spline(t, [(0, 12), (0.3, -24), (0.55, -18), (1, -2)]))
    p.arm(".L", lower=spline(t, [(0, -12), (0.3, 35), (0.6, 45), (1, 68)]), swing=spline(t, [(0, 30), (0.3, -25), (0.6, -15), (1, 4)]),
          elbow=spline(t, [(0, 42), (0.3, 35), (1, 12)]))
    p.arm(".R", lower=spline(t, [(0, -12), (0.3, 70), (1, 68)]), swing=spline(t, [(0, 30), (0.3, 30), (1, 4)]), elbow=spline(t, [(0, 42), (0.3, 20), (1, 12)]))
    for side, _ in SIDES:
        _plant(rig, p, side, out=spline(t, [(0, 0), (0.3, 0.02), (1, 0)]))
    before = {b: p.rot[b] for b in _arm_bones(".R")}
    p.hand(rig, ".R", Vector((-0.17, -0.12, 0.07)), pole=(-1.0, 0.6, 0.2))
    _blend(p, before, _arm_bones(".R"), spline(t, [(0, 0), (0.22, 1), (0.6, 1), (0.85, 0), (1, 0)]))
    wince = spline(t, [(0, 0), (0.15, 0), (0.3, 1), (0.55, 0.8), (0.8, 0), (1, 0)])
    _blink(p, 0.5 * wince)
    _brows(p, down=3 * wince, cross=6 * wince)
    p.scale["face_o"] = spline(t, [(0, 1), (0.15, 0), (1, 0)])
    return p


def pose_pickup(rig, t):
    """Picking something up from the ground in front: down low, the right hand reaching for it
    (grabbed half way), up again looking at it with a smile, then into the satchel."""
    p = Pose()
    p.loc = Vector((0.0, spline(t, [(0, 0), (0.45, 0.04), (0.7, 0.02), (1, 0)]),
                    spline(t, [(0, 0), (0.15, -0.05), (0.45, -0.29), (0.52, -0.29), (0.7, -0.11), (0.84, -0.01), (1, 0)])))
    p.turn("spine.1", x=spline(t, [(0, 2), (0.15, 6), (0.45, 16), (0.52, 16), (0.7, 8), (0.84, 3), (1, 2)]))
    p.turn("spine.2", x=spline(t, [(0, 0), (0.45, 9), (0.52, 9), (0.7, 3), (1, 0)]), z=spline(t, [(0, 0), (0.45, -10), (0.6, -6), (0.84, 0), (1, 0)]))
    p.turn("head", x=spline(t, [(0, -2), (0.15, 16), (0.45, 22), (0.52, 22), (0.7, 14), (0.8, 18), (0.9, 6), (1, -2)]))
    p.arm(".L", lower=spline(t, [(0, 68), (0.45, 62), (0.7, 66), (1, 68)]), swing=spline(t, [(0, 4), (0.45, 40), (0.7, 15), (1, 4)]),
          elbow=spline(t, [(0, 12), (0.45, 50), (0.7, 25), (1, 12)]))
    p.arm(".R")
    for side, _ in SIDES:
        _plant(rig, p, side, out=0.015)
    before = {b: p.rot[b] for b in _arm_bones(".R")}
    wrist = spline(t, [(0, (-0.24, -0.04, 0.42)), (0.2, (-0.2, -0.12, 0.35)), (0.42, (-0.09, -0.19, 0.14)), (0.52, (-0.09, -0.19, 0.14)),
                       (0.68, (-0.1, -0.22, 0.45)), (0.8, (-0.06, -0.2, 0.66)), (0.92, (-0.22, -0.06, 0.53)), (1, (-0.24, -0.04, 0.42))])
    p.hand(rig, ".R", Vector(wrist), pole=(-1.0, 0.5, -0.2))
    _blend(p, before, _arm_bones(".R"), spline(t, [(0, 0), (0.2, 1), (0.92, 1), (1, 0)]))
    p.scale["face_smile"] = spline(t, [(0, 0), (0.55, 0), (0.62, 1), (1, 1)])
    return p


def pose_kick(rig, t):
    """Kicking a chest open: a step in on the left foot, the right knee up, the kick (40% in),
    the foot drawn back and down, standing again; set brows, a "hup"."""
    p = Pose()
    p.loc = Vector((spline(t, [(0, 0), (0.18, 0.035), (0.6, 0.03), (0.85, 0), (1, 0)]),
                    spline(t, [(0, 0), (0.18, -0.025), (0.4, 0.01), (0.7, -0.02), (1, 0)]),
                    spline(t, [(0, 0), (0.18, -0.03), (0.3, -0.02), (0.4, -0.01), (0.6, -0.03), (1, 0)])))
    p.turn("spine.1", x=spline(t, [(0, 2), (0.18, 10), (0.3, 4), (0.4, -14), (0.5, -8), (0.7, 2), (1, 2)]), y=spline(t, [(0, 0), (0.18, -4), (0.4, -6), (0.7, -2), (1, 0)]))
    p.turn("spine.2", x=spline(t, [(0, 0), (0.4, -4), (0.7, 0), (1, 0)]))
    p.turn("head", x=spline(t, [(0, -2), (0.18, 8), (0.4, 10), (0.7, 2), (1, -2)]))
    p.arm(".L", lower=spline(t, [(0, 68), (0.18, 50), (0.4, 40), (0.6, 55), (1, 68)]), swing=spline(t, [(0, 4), (0.18, -15), (0.4, 35), (0.6, 15), (1, 4)]),
          elbow=spline(t, [(0, 12), (0.4, 40), (1, 12)]))
    p.arm(".R", lower=spline(t, [(0, 68), (0.18, 50), (0.4, 38), (0.6, 55), (1, 68)]), swing=spline(t, [(0, 4), (0.18, 35), (0.4, -30), (0.6, -10), (1, 4)]),
          elbow=spline(t, [(0, 12), (0.18, 45), (0.4, 25), (1, 12)]))
    _plant(rig, p, ".L", ahead=spline(t, [(0, 0), (0.15, 0.06), (0.8, 0.06), (0.95, 0), (1, 0)]),
           lift=spline(t, [(0, 0), (0.07, 0.04), (0.15, 0), (0.8, 0), (0.88, 0.03), (0.95, 0), (1, 0)]))
    _plant(rig, p, ".R")
    planted = {b: p.rot[b] for b in _leg_bones(".R")}
    p.leg(".R", lift=spline(t, [(0, 0), (0.18, -20), (0.3, 70), (0.4, 80), (0.5, 55), (0.65, 15), (0.8, 0), (1, 0)]),
          knee=spline(t, [(0, 5), (0.18, 70), (0.3, 95), (0.4, 10), (0.5, 75), (0.65, 35), (0.8, 10), (1, 5)]),
          ankle=spline(t, [(0, 0), (0.18, 30), (0.3, 10), (0.4, -15), (0.5, 0), (1, 0)]))
    _blend(p, planted, _leg_bones(".R"), spline(t, [(0, 0), (0.12, 1), (0.72, 1), (0.85, 0), (1, 0)]))
    set_ =spline(t, [(0, 0), (0.12, 1), (0.6, 1), (0.85, 0), (1, 0)])
    _brows(p, down=2 * set_, cross=10 * set_)
    p.scale["face_o"] = spline(t, [(0, 0), (0.34, 0), (0.38, 1), (0.5, 1), (0.56, 0), (1, 0)])
    return p


def pose_throw(rig, t):
    """Throwing an IDP overhand with the right hand: the weight back, the arm cocked behind the
    head while the left hand aims, a step in on the left foot, the release (40% in), the
    follow-through across the body, standing again; set brows, a shout at the release."""
    p = Pose()
    p.loc = Vector((spline(t, [(0, 0), (0.25, -0.025), (0.4, 0.02), (0.65, 0.03), (1, 0)]),
                    spline(t, [(0, 0), (0.25, 0.03), (0.4, -0.04), (0.65, -0.04), (1, 0)]),
                    spline(t, [(0, 0), (0.25, -0.025), (0.4, -0.04), (0.65, -0.03), (1, 0)])))
    yaw1 = spline(t, [(0, 0), (0.25, -18), (0.4, 14), (0.6, 18), (1, 0)])
    yaw2 = spline(t, [(0, 0), (0.25, -16), (0.4, 14), (0.6, 14), (1, 0)])
    p.turn("spine.1", x=spline(t, [(0, 2), (0.25, -4), (0.4, 12), (0.6, 16), (1, 2)]), z=yaw1)
    p.turn("spine.2", x=spline(t, [(0, 0), (0.25, -4), (0.4, 8), (0.6, 10), (1, 0)]), y=spline(t, [(0, 0), (0.25, -8), (0.4, 4), (1, 0)]), z=yaw2)
    p.turn("head", x=spline(t, [(0, -2), (0.25, -4), (0.4, -2), (0.6, 4), (1, -2)]), z=-0.85 * (yaw1 + yaw2))
    p.arm(".L", lower=spline(t, [(0, 68), (0.25, 20), (0.4, 50), (0.6, 60), (1, 68)]), swing=spline(t, [(0, 4), (0.25, 70), (0.4, 20), (0.6, -5), (1, 4)]),
          elbow=spline(t, [(0, 12), (0.25, 15), (0.4, 60), (0.6, 40), (1, 12)]), across=spline(t, [(0, 0), (0.25, 10), (0.4, 0), (1, 0)]))
    p.arm(".R")
    _plant(rig, p, ".L", ahead=spline(t, [(0, 0), (0.25, 0), (0.36, 0.08), (0.75, 0.08), (0.92, 0), (1, 0)]),
           lift=spline(t, [(0, 0), (0.25, 0), (0.3, 0.035), (0.36, 0), (0.75, 0), (0.84, 0.03), (0.92, 0), (1, 0)]))
    heel = spline(t, [(0, 0), (0.35, 0), (0.45, 22), (0.65, 18), (0.85, 0), (1, 0)])
    _plant(rig, p, ".R", lift=_toes(heel), pitch=heel)
    before = {b: p.rot[b] for b in _arm_bones(".R")}
    wrist = spline(t, [(0, (-0.24, -0.04, 0.42)), (0.1, (-0.22, 0.05, 0.6)), (0.25, (-0.24, 0.2, 1.0)), (0.33, (-0.18, 0.05, 1.08)), (0.4, (-0.12, -0.35, 0.98)),
                       (0.55, (0.02, -0.32, 0.55)), (0.7, (0.05, -0.2, 0.45)), (1, (-0.24, -0.04, 0.42))])
    p.hand(rig, ".R", Vector(wrist), pole=(-1.0, 0.3, -0.6))
    _blend(p, before, _arm_bones(".R"), spline(t, [(0, 0), (0.1, 1), (0.75, 1), (0.95, 0), (1, 0)]))
    set_ = spline(t, [(0, 0), (0.15, 1), (0.6, 1), (0.8, 0), (1, 0)])
    _brows(p, down=2 * set_, cross=10 * set_)
    p.scale["face_o"] = spline(t, [(0, 0), (0.34, 0), (0.38, 1), (0.52, 1), (0.6, 0), (1, 0)])
    return p


POSES = {
    "idle": pose_idle, "walk": pose_walk, "run": pose_run, "swim": pose_swim, "swim_under": pose_swim_under, "crouch": pose_crouch,
    "jump": pose_jump, "jump_forward": pose_jump_forward, "land": pose_land, "drop": pose_drop, "land_hard": pose_land_hard,
    "pickup": pose_pickup, "kick": pose_kick, "throw": pose_throw,
}

# what swings after what carries it (`follow`): its bones (from the one it hangs from), how
# fast it swings back (Hz), how damped (1: it doesn't swing back past), the most it bends
# (degrees) from where it would be
SWINGING = (
    (("hair.1", "hair.2"), 3.2, 0.42, 16.0),
    (("tail.1", "tail.2"), 2.4, 0.28, 42.0),
    (("scarf.1", "scarf.2"), 2.0, 0.25, 50.0),
    (("satchel",), 2.8, 0.32, 32.0),
)
# a clip's air (or water): the push on what swings (cells/s/s in the world: running into the
# air pushes it back, falling lifts it, the water floats it), how much more it's damped, and
# how fast it was going when the clip starts (a landing's fall)
AIR = {
    "walk": {"air": (0, 4, 0)},
    "run": {"air": (0, 14, 0)},
    "swim": {"air": (0, 5, 6), "drag": 2.5},
    "swim_under": {"air": (0, 6, 5), "drag": 3.0},
    "jump_forward": {"air": (0, 8, 0)},
    "land": {"kick": (0, 0, -1.6)},
    "drop": {"air": (0, 3, 12)},
    "land_hard": {"kick": (0, 0, -2.4)},
}


def follow(rig, poses, loop, air=(0.0, 0.0, 0.0), drag=1.0, kick=(0.0, 0.0, 0.0)):
    """The hair's swoop, the ponytail, the scarf's end and the satchel swinging after what
    carries them, through the clip's poses (changed in place): each joint of theirs on a spring
    to where the pose would put it, damped, pushed by the clip's `air`, starting at `kick`'s
    speed; a loop's swing goes round three times to settle, then closes on its start."""
    dt = 1.0 / FPS
    steps = 4
    h = dt / steps
    frames = len(poses)
    for chain, hz, damping, most in SWINGING:
        lengths = [(rig.tail[b] - rig.head[b]).length for b in chain]

        def joints(pose):
            posed = pose.posed(rig)
            return [posed[chain[0]] @ rig.head[chain[0]]] + [posed[b] @ rig.tail[b] for b in chain]
        rigid = [joints(pose) for pose in poses]
        k = (math.tau * hz) ** 2
        c = 2.0 * damping * math.tau * hz * drag
        push = Vector(air)
        x = [q.copy() for q in rigid[0]]
        v = [Vector(kick) for _ in x]
        got = []
        for _ in range(3 if loop else 1):
            got = []
            for f in range(frames - 1):
                got.append([q.copy() for q in x])
                t0, t1 = rigid[f], rigid[f + 1]
                speed = [(b - a) / dt for a, b in zip(t0, t1)]
                for s in range(steps):
                    target = [a.lerp(b, (s + 1) / steps) for a, b in zip(t0, t1)]
                    old = [q.copy() for q in x]
                    x[0] = target[0]
                    for i in range(1, len(x)):
                        v[i] = v[i] + ((target[i] - x[i]) * k - (v[i] - speed[i]) * c + push) * h
                        x[i] = x[i] + v[i] * h
                    for i in range(1, len(x)):
                        d = x[i] - x[i - 1]
                        want = target[i] - target[i - 1]
                        bent = d.angle(want, 0.0)
                        if bent > math.radians(most):
                            d = want.normalized().slerp(d.normalized(), math.radians(most) / bent)
                        x[i] = x[i - 1] + d.normalized() * lengths[i - 1]
                    for i in range(1, len(x)):
                        v[i] = (x[i] - old[i]) / h
            got.append([q.copy() for q in x])
        if loop:
            # the swing's last frame is its first: what it drifted by over the round, spread
            drift = [a - b for a, b in zip(got[-1], got[0])]
            got = [[q - d * (f / (frames - 1)) for q, d in zip(row, drift)] for f, row in enumerate(got)]
        else:
            # a clip played once comes to rest on its pose by its end, for the next to take on
            got = [[r.lerp(q, 1.0 - _ramp(0.7, 1.0, f / (frames - 1))) for q, r in zip(row, rigid[f])] for f, row in enumerate(got)]
        for f, pose in enumerate(poses):
            posed = pose.posed(rig)
            carrier = posed[rig.parent[chain[0]]]
            for i, bone in enumerate(chain):
                hd = rig.head[bone]
                mine = carrier @ Matrix.Translation(hd) @ pose.rot.get(bone, Quaternion()).to_matrix().to_4x4() @ Matrix.Translation(-hd)
                start = mine @ hd
                turn_by = (mine @ rig.tail[bone] - start).rotation_difference(got[f][i + 1] - start)
                pose.rot[bone] = carrier.to_quaternion().inverted() @ turn_by @ mine.to_quaternion()
                carrier = carrier @ Matrix.Translation(hd) @ pose.rot[bone].to_matrix().to_4x4() @ Matrix.Translation(-hd)


# ---------------------------------------------------------------- keys

def _fcurves(action):
    """An action's curves, in any Blender (5.0 keeps them in layers, under slots)."""
    if hasattr(action, "fcurves"):
        return list(action.fcurves)
    return [fc for layer in action.layers for strip in layer.strips for bag in strip.channelbags for fc in bag.fcurves]


def key(arm, rig, name, poses):
    """The poses as the action `name`, a key on every frame from 0 for every bone: its turn
    (in its own axes), the root's move too, the face states' scale."""
    action = bpy.data.actions.new(name)
    if action.name != name:
        # (another action has the name: the clip would go out as "idle.001", the game missing it)
        raise RuntimeError(f"an action called {name!r} is already in this file: rename or remove it first, the clip would go out as {action.name!r}")
    arm.animation_data.action = action
    channels = []
    for bone in rig.order:
        pb = arm.pose.bones[bone]
        pb.rotation_mode = "QUATERNION"
        rest = rig.rest[bone]
        turns, before = [], None
        for pose in poses:
            q = (rest.inverted() @ pose.rot.get(bone, Quaternion()) @ rest).normalized()
            if before is not None and before.dot(q) < 0:
                q = -q
            turns.append(tuple(q))
            before = q
        channels.append((pb, "rotation_quaternion", turns))
        if rig.parent[bone] is None:
            channels.append((pb, "location", [tuple(rest.inverted() @ pose.loc) for pose in poses]))
        if bone in FACES:
            channels.append((pb, "scale", [(pose.scale[bone],) * 3 for pose in poses]))
    for pb, path, _ in channels:
        pb.keyframe_insert(path, frame=0, group=pb.name)
    curves = {(fc.data_path, fc.array_index): fc for fc in _fcurves(action)}
    for pb, path, values in channels:
        for i in range(len(values[0])):
            fc = curves[(f'pose.bones["{pb.name}"].{path}', i)]
            points = fc.keyframe_points
            points.add(len(values) - len(points))
            points.foreach_set("co", [c for f, value in enumerate(values) for c in (float(f), value[i])])
            points.foreach_set("interpolation", [1] * len(values))
            fc.update()
    return action


def make_clips(arm):
    """Every clip of CLIPS posed frame by frame and keyed on `arm`, each action kept as an NLA
    track of its name (so the glTF file has every one), the idle the one that plays."""
    rig = Rig(arm)
    scene = bpy.context.scene
    scene.render.fps, scene.render.fps_base = FPS, 1.0
    data = arm.animation_data or arm.animation_data_create()
    made = []
    for name, seconds in CLIPS:
        frames = round(seconds * FPS)
        poses = [POSES[name](rig, f / frames) for f in range(frames + 1)]
        follow(rig, poses, name in LOOPS, **AIR.get(name, {}))
        made.append(key(arm, rig, name, poses))
    for action in made:
        track = data.nla_tracks.new()
        track.name = action.name
        track.strips.new(action.name, 0, action)
        track.mute = True
    data.action = made[0]
    scene.frame_start, scene.frame_end = 0, round(CLIPS[0][1] * FPS)
    return made


# ---------------------------------------------------------------- the hero

def build_character(collection):
    """The hero in `collection`: its armature, its body, hair and face skinned to it, and its
    clips (CLIPS), each an action kept as an NLA track. Returns the objects to add to the
    project: the meshes, then the armature."""
    arm = make_rig(collection)
    colours = materials()
    meshes = []
    for name, build in (("body", body), ("hair", hair), ("face", face)):
        part = Part(f"hero {name}")
        build(part)
        meshes.append(part.make(collection, arm, colours))
    make_clips(arm)
    return meshes + [arm]


def add(root, asset_id="hero", objects=None):
    """The hero (`objects`, else built here) added to the project at `root` through the
    add-on: its model and its record, as made (it stands on the origin already), on one cell
    (the T-pose's arms, at rest, would measure two)."""
    objects = objects or build_character(bpy.context.collection)
    glb, path, record, _ = bf.write_prop(bpy.context, Path(root), "content", asset_id, objects, FACTS, recentre=False)
    record["footprint"] = [1, 1]
    path.write_text(bf.to_text(bf.ordered_prop(record)), encoding="utf-8", newline="\n")
    return glb, path, record


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1:]
    project = Path(argv[0]).resolve()
    asset_id = argv[1] if len(argv) > 1 else "hero"
    os.environ["BATTLE_FRONTIER_ROOT"] = str(project)
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    glb, path, record = add(project, asset_id)
    print(f"{asset_id}: {glb.relative_to(project)} and {path.relative_to(project)}; {len(bones())} bones, {len(CLIPS)} clips, {record['height']} tall", flush=True)
