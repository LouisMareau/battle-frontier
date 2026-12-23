"""The volume kit's meshes, made in Blender from the module records: every volume module of
content/data/modules with a `mesh` gets the .glb it names, built from its `occupancy` in its
node's cube (one cell wide, one level high, its middle the origin; x east, y up, z south, as
the game lays it). Deterministic: run it twice and the files are the same bytes.

    "C:/Program Files/Blender Foundation/Blender 5.2/blender.exe" --background --factory-startup
        --python tools/blender/make_block_kit.py -- [PROJECT] [--only ID ...]

A node's cube walls cut through its blocks' middles, so a block's real faces lie on the cube's
three middle planes: a piece is the faces between its filled and empty eighths there (none on
the cube's walls, where the neighbouring piece carries the block on), its convex edges
bevelled. Near a wall a piece's shape depends only on the four blocks on that wall, so it
meets whatever piece the neighbour lays. Pieces with a look of their own (by id, in `build`:
house walls, windows, roofs, stairs, the chimney) add to that: insets and bands cut into the faces,
never into a wall's outline, so every edge reaching a wall has the same bevel. Only the
chimney and the jetty's brackets stand in their empty eighths, away from the walls, and the
set-back's pent roof (`skirt_*`) and kerb (`ledge_*`), out over its terrace as far as its
record's `overhang` lets it, the same at every side wall so that it meets its own kind along a
run, round an outer corner and into an inner one. Colours by family: plain
stone (a lighter top), the sample walls' brick, the house's plaster and timber, the roof's
tiles.
"""
import json
import math
import sys
from pathlib import Path

import bmesh
import bpy
from mathutils import Vector

ROOT = Path(__file__).resolve().parent.parent.parent
EPS = 1e-5

# a family's materials: name -> base colour (as the game reads it: the glTF factor as is)
COLOURS = {
    "stone": (0.6, 0.58, 0.54, 1.0),
    "stone_top": (0.7, 0.68, 0.63, 1.0),
    "brick": (0.66, 0.38, 0.27, 1.0),
    "brick_top": (0.62, 0.58, 0.52, 1.0),
    "plaster": (0.86, 0.8, 0.68, 1.0),
    "timber": (0.42, 0.28, 0.17, 1.0),
    "glass": (0.22, 0.32, 0.42, 1.0),
    "roof": (0.62, 0.3, 0.22, 1.0),
    "roof_ridge": (0.45, 0.22, 0.17, 1.0),
}
# a piece's family: (side, top, bevel) materials
FAMILIES = {
    "plain": ("stone", "stone_top", "stone"),
    "brick": ("brick", "brick_top", "brick"),
    "house": ("plaster", "plaster", "timber"),
    "roof": ("plaster", "roof", "roof"),
    "stairs": ("stone", "stone_top", "stone"),
    "skirt": ("plaster", "stone_top", "timber"),
    "ledge": ("plaster", "stone_top", "stone"),
    "jetty": ("plaster", "plaster", "timber"),
}
BEVEL = 0.04


def level_height(root):
    world = json.loads((root / "content" / "data" / "settings" / "world.json").read_text(encoding="utf-8"))
    return (world.get("character_height", 1.5) + world.get("level_padding", 0.5)) / 2


def blender(p):
    """A point of the game's (x east, y up, z south) in Blender's (x east, y north, z up); the
    glTF exporter's +Y up turns it back."""
    return Vector((p[0], -p[2], p[1]))


def game(v):
    return (v.x, v.z, -v.y)


def filled_eighths(occupancy):
    """The filled eighths as (ix, iy, iz), each 0 (west, low, north) or 1."""
    out = set()
    for slab, bits in enumerate([occupancy["low"], occupancy["high"]]):
        for place, bit in enumerate(bits):
            if bit == "1":
                out.add((place % 2, slab, place // 2))
    return out


def shell(bm, eighths, half):
    """The faces between filled and empty eighths, on the cube's middle planes, merged."""
    size = (0.5, half, 0.5)
    verts = {}

    def vert(p):
        key = tuple(round(c, 5) for c in p)
        if key not in verts:
            verts[key] = bm.verts.new(blender(p))
        return verts[key]

    for e in sorted(eighths):
        for axis in range(3):
            other = list(e)
            other[axis] = 1 - e[axis]
            if tuple(other) in eighths:
                continue
            # outward: toward the empty eighth across the middle plane
            sign = -1 if e[axis] == 1 else 1
            b, c = (axis + 1) % 3, (axis + 2) % 3
            lo = [(-size[i] if e[i] == 0 else 0.0) for i in range(3)]
            corners = []
            for ub, uc in [(0, 0), (1, 0), (1, 1), (0, 1)]:
                p = [0.0, 0.0, 0.0]
                p[b] = lo[b] + ub * size[b]
                p[c] = lo[c] + uc * size[c]
                corners.append(p)
            if sign < 0:
                corners.reverse()
            bm.faces.new([vert(p) for p in corners])
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=EPS)
    if bm.faces:
        bmesh.ops.dissolve_limit(bm, angle_limit=0.001, verts=list(bm.verts), edges=list(bm.edges))
    bm.normal_update()


def convex(edge):
    """Is a two-faced edge convex (the faces turn away from each other)?"""
    if len(edge.link_faces) != 2:
        return False
    f1, f2 = edge.link_faces
    mid = (edge.verts[0].co + edge.verts[1].co) / 2
    return f1.normal.dot(f2.calc_center_median() - mid) < -EPS and f1.normal.dot(f2.normal) < 1 - EPS


def bevel(bm, edges, offset, segments):
    edges = [e for e in edges if e.is_valid]
    if not edges:
        return []
    out = bmesh.ops.bevel(bm, geom=edges + ordered(v for e in edges for v in e.verts), offset=offset, offset_type="OFFSET",
                          segments=segments, profile=0.5, affect="EDGES", clamp_overlap=True)
    bm.normal_update()
    return out["faces"]


def on_plane(f, axis, value, sign):
    """Is a face on the game plane `axis = value`, facing `sign` along it?"""
    n = game(f.normal)
    return abs(n[axis] - sign) < 1e-3 and all(abs(game(v.co)[axis] - value) < EPS for v in f.verts)


def cut(bm, faces, axis, value):
    """Cuts the faces along the game plane `axis = value`."""
    no = [0.0, 0.0, 0.0]
    no[axis] = 1.0
    co = [0.0, 0.0, 0.0]
    co[axis] = value
    geom = list(faces) + ordered(e for f in faces for e in f.edges) + ordered(v for f in faces for v in f.verts)
    bmesh.ops.bisect_plane(bm, geom=geom, dist=EPS, plane_co=blender(co), plane_no=blender(no))


def rect_faces(bm, axis, value, sign, rect):
    """The faces on a plane whose middle is inside `rect` ((b0, b1), (c0, c1) along the plane's
    other two axes, in order)."""
    b, c = sorted({0, 1, 2} - {axis})
    out = []
    for f in bm.faces:
        if not on_plane(f, axis, value, sign):
            continue
        m = game(f.calc_center_median())
        if rect[0][0] < m[b] < rect[0][1] and rect[1][0] < m[c] < rect[1][1]:
            out.append(f)
    return out


def split_rect(bm, axis, value, sign, rect):
    """Cuts the plane's faces along the rectangle's four sides; returns the faces inside."""
    b, c = sorted({0, 1, 2} - {axis})
    for along, (lo, hi) in [(b, rect[0]), (c, rect[1])]:
        for at in (lo, hi):
            cut(bm, [f for f in bm.faces if on_plane(f, axis, value, sign)], along, at)
    return rect_faces(bm, axis, value, sign, rect)


def inset(bm, mats, axis, value, sign, rect, depth, inner, side):
    """A rectangle of the plane pushed in by `depth` (into the filled side): its face `inner`,
    the walls round it `side`."""
    faces = split_rect(bm, axis, value, sign, rect)
    if not faces:
        return
    before = set(bm.faces)
    out = bmesh.ops.extrude_face_region(bm, geom=faces)
    moved = [g for g in out["geom"] if isinstance(g, bmesh.types.BMFace)]
    vec = [0.0, 0.0, 0.0]
    vec[axis] = -sign * depth
    bmesh.ops.translate(bm, verts=ordered(v for f in moved for v in f.verts), vec=blender(vec))
    bmesh.ops.delete(bm, geom=[f for f in faces if f.is_valid], context="FACES_ONLY")
    bm.normal_update()
    for f in bm.faces:
        if f in before:
            continue
        f.material_index = mats[inner] if f in moved else mats[side]


def band(bm, mats, axis, value, sign, rect, material):
    """A rectangle of the plane painted `material`."""
    for f in split_rect(bm, axis, value, sign, rect):
        f.material_index = mats[material]


def chimney(bm, mats, half):
    """A stack rising from the roof's middle into the empty eighths, clear of the walls."""
    w, top = 0.13, half * 0.75
    lo, hi = (-w, 0.0, -w), (w, top, w)
    corners = [[(lo, hi)[i][k] for k, i in enumerate(bits)] for bits in
               [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1), (0, 1, 0), (1, 1, 0), (1, 1, 1), (0, 1, 1)]]
    vs = [bm.verts.new(blender(p)) for p in corners]
    # sides and top, each counter-clockwise from outside (game coords: y up)
    for quad, mat in [((0, 4, 5, 1), "brick"), ((1, 5, 6, 2), "brick"), ((2, 6, 7, 3), "brick"),
                      ((3, 7, 4, 0), "brick"), ((4, 7, 6, 5), "roof_ridge")]:
        f = bm.faces.new([vs[i] for i in quad])
        f.material_index = mats[mat]
    bm.normal_update()


# The set-back's pent roof (docs/research/build-mode.md C2 item 9): its node holds the whole low
# slab and the high slab's south half, the upper storey's wall looking north over the terrace.
# The pentice stands out over the terrace, as its record's `overhang` lets it (cut into the
# wall instead, it read as a flat band from the game's camera): a soffit just over the
# terrace, an eave board SKIRT_OUT from the wall, three tile courses rising back to the wall.
SKIRT_OUT = 0.32
SKIRT_PITCH = 0.84  # the tiles' rise over their run (about 40 degrees)
SKIRT_LIP = 0.025  # the step at each tile course
SKIRT_SOFFIT = 0.12  # the soffit's height over the terrace, in shares of half a level
SKIRT_FASCIA = 0.2  # the eave board's height, the same way


def skirt_profile(half):
    """The wall's outline from its foot up: (z into the wall, out over the terrace below 0, y,
    the material of the face up to the next point)."""
    courses = 3
    soffit, eave = SKIRT_SOFFIT * half, (SKIRT_SOFFIT + SKIRT_FASCIA) * half
    out = [(0.0, 0.0, "plaster"), (0.0, soffit, "timber"), (-SKIRT_OUT, soffit, "timber"), (-SKIRT_OUT, eave, "roof")]
    for k in range(1, courses + 1):
        z = -SKIRT_OUT * (courses - k) / courses
        y = eave + SKIRT_PITCH * SKIRT_OUT * k / courses + SKIRT_LIP * (k - 1)
        out += [(z, y, "roof_ridge"), (z, y + SKIRT_LIP, "roof")] if k < courses else [(z, y, "plaster")]
    assert out[-1][1] < half, "the slope's top under the node's top"
    return out + [(0.0, half, None)]


# The set-back's kerb (`ledge_*`): a stone plinth step at the upper wall's foot, standing
# LEDGE_OUT over the terrace, and a timber sill plate painted on the wall over it.
LEDGE_OUT = 0.1
LEDGE_KERB = 0.28  # the kerb's height, in shares of half a level
LEDGE_SILL = 0.1  # the sill plate's height, the same way


def ledge_profile(half):
    """As `skirt_profile`: the kerb's face, its top, the sill plate and the wall."""
    kerb = LEDGE_KERB * half
    return [(-LEDGE_OUT, 0.0, "stone"), (-LEDGE_OUT, kerb, "stone_top"), (0.0, kerb, "timber"),
            (0.0, kerb + LEDGE_SILL * half, "plaster"), (0.0, half, None)]


# The upper wall's foot on the terrace, by the high slab's blocks (the low slab is whole): from
# one side wall of the cube to another, as (x, z) points at `d` out from the wall, so that the
# wall's blocks are on the right going along it. A run looks north; an outer corner (the upper
# storey's corner) looks north and west round its south-east block; an inner corner (the L's
# notch) looks into its empty north-west block. Corners are mitred, at (-d, -d) both.
SETBACK_PATHS = {
    "0011": lambda d: [(-0.5, -d), (0.5, -d)],
    "0001": lambda d: [(-d, 0.5), (-d, -d), (0.5, -d)],
    "0111": lambda d: [(-0.5, -d), (-d, -d), (-d, -0.5)],
}


def sweep(bm, mats, profile, path):
    """A profile swept along a path from a side wall to another, each face looking out of the
    wall's blocks; open at the walls. Returns the edges along the path at each profile point,
    as pairs of rounded game points."""
    verts = {}
    along = {}

    def key(p):
        return tuple(round(c, 5) for c in p)

    def vert(p):
        if key(p) not in verts:
            verts[key(p)] = bm.verts.new(blender(p))
        return verts[key(p)]

    def at(i, z, y):
        x, zz = path(-z)[i]
        return (x, y, zz)

    count = len(path(0.0))
    for j, (z, y, _) in enumerate(profile):
        along[j] = [frozenset((key(at(i, z, y)), key(at(i + 1, z, y)))) for i in range(count - 1)]
    for (z0, y0, mat), (z1, y1, _) in zip(profile, profile[1:]):
        for i in range(count - 1):
            f = bm.faces.new([vert(at(i, z0, y0)), vert(at(i, z1, y1)), vert(at(i + 1, z1, y1)), vert(at(i + 1, z0, y0))])
            f.material_index = mats[mat]
    return along


def setback(bm, mats, eighths, half, profile, sharp, edge):
    """A set-back piece: the terrace (the low slab's top) and the profile swept along the upper
    wall's foot in place of its flat faces, the profile's points `sharp` bevelled along the
    path (in `edge`) as every edge reaching a wall is."""
    high = next((h for h in SETBACK_PATHS if eighths == filled_eighths({"low": "1111", "high": h})), None)
    assert high, "a set-back's blocks: low 1111, high 0011, 0001 or 0111"
    shell(bm, eighths, half)
    bmesh.ops.delete(bm, geom=[f for f in bm.faces if game(f.calc_center_median())[1] > EPS], context="FACES")
    for f in bm.faces:
        f.material_index = mats["stone_top"]
    along = sweep(bm, mats, profile, SETBACK_PATHS[high])
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=EPS)
    bm.normal_update()
    wanted = {e for j in sharp for e in along[j]}
    edges = [e for e in bm.edges if frozenset(tuple(round(c, 5) for c in game(v.co)) for v in e.verts) in wanted]
    for f in bevel(bm, edges, BEVEL, 2):
        f.material_index = mats[edge]


def bracket(bm, mats, at, look, half, front, back):
    """A timber console under a soffit at y = 0, standing on the line from `at` (x, z) along
    `look` (a unit (x, z)): its face looking back along the line at `front`, its underside a
    quarter round rising to `back`; every vertex under the soffit more than 0.1 from the cube's
    walls, its top open against the soffit."""
    w = 0.08
    deep, shallow = half * 0.6, half * 0.08
    curve = [(front + (back - front) * math.sin(a), -shallow - (deep - shallow) * math.cos(a))
             for a in (math.pi / 2 * k / 4 for k in range(5))]
    outline = [(front, 0.0)] + curve + [(back, 0.0)]
    (x, z), (dx, dz) = at, look

    def point(t, y, s):
        # t along the line, s across it (to the line's left looking along it: east for south)
        return (x + dx * t + dz * s, y, z + dz * t - dx * s)

    west = [bm.verts.new(blender(point(t, y, -w))) for t, y in outline]
    east = [bm.verts.new(blender(point(t, y, w))) for t, y in outline]
    faces = [bm.faces.new(west), bm.faces.new(east[::-1])]
    for i in range(len(outline) - 1):
        faces.append(bm.faces.new([east[i], east[i + 1], west[i + 1], west[i]]))
    for f in faces:
        f.material_index = mats["timber"]
    bm.normal_update()


# A block jetty, one cell deep: the upper storey's rim over air (`jetty_under_*`, high 0011,
# 0001 or 0111 over nothing) and the lower storey's wall under its soffit (`jetty_back_*`, low
# 0011, 0001 or 0111 under a whole high slab). Their brackets, as (at, look, front, back): the
# rim's hang deepest just behind its face, half a cell apart so their row goes on from node to
# node, one on the diagonal round an outer corner; the back's stand against the lower wall,
# deepest there, one on the diagonal out of an inner corner (two would meet there).
DIAGONAL = math.sqrt(0.5)
JETTY_BRACKETS = {
    "jetty_under_run": [((-0.25, 0.0), (0.0, 1.0), 0.06, 0.36), ((0.25, 0.0), (0.0, 1.0), 0.06, 0.36)],
    "jetty_under_corner": [((0.0, 0.0), (DIAGONAL, DIAGONAL), 0.14, 0.42)],
    "jetty_under_inner": [((-0.25, 0.0), (0.0, 1.0), 0.06, 0.36), ((0.0, -0.25), (1.0, 0.0), 0.06, 0.36)],
    "jetty_back_run": [((-0.25, 0.0), (0.0, -1.0), 0.0, 0.3), ((0.25, 0.0), (0.0, -1.0), 0.0, 0.3)],
    "jetty_back_corner": [((0.25, 0.0), (0.0, -1.0), 0.0, 0.3), ((0.0, 0.25), (-1.0, 0.0), 0.0, 0.3)],
    "jetty_back_inner": [((0.0, 0.0), (-DIAGONAL, -DIAGONAL), 0.0, 0.3)],
}


def jetty(bm, mats, mid, half):
    """A block jetty's piece: its soffit on the middle plane in timber, a bressumer along the
    rim's face at its foot, and the piece's brackets under the soffit."""
    for f in bm.faces:
        if on_plane(f, 1, 0.0, -1):
            f.material_index = mats["timber"]
    if mid.startswith("jetty_under_"):
        for axis, sign in [(2, -1), (2, 1), (0, -1), (0, 1)]:
            band(bm, mats, axis, 0.0, sign, ((-0.5, 0.5), (0.0, half * 0.32)) if axis == 2 else
                 ((0.0, half * 0.32), (-0.5, 0.5)), "timber")
    for at, look, front, back in JETTY_BRACKETS[mid]:
        bracket(bm, mats, at, look, half, front, back)


def build(module, half):
    """The module's mesh as a new bmesh, and the materials its faces index."""
    mid = module["id"]
    family = ("house" if mid.startswith("house_") else "roof" if mid.startswith("roof_") else
              "stairs" if mid == "stairs" else "skirt" if mid.startswith("skirt_") else
              "ledge" if mid.startswith("ledge_") else "jetty" if mid.startswith("jetty_") else
              "plain" if module.get("plain") else "brick")
    side, top, edge = FAMILIES[family]
    names = sorted({side, top, edge} | ({"timber", "glass"} if family in ("house", "stairs") else set()) |
                   ({"roof_ridge", "brick"} if family == "roof" else set()) |
                   ({"roof", "roof_ridge"} if family == "skirt" else set()) |
                   ({"timber"} if family == "ledge" else set()))
    mats = {n: i for i, n in enumerate(names)}
    bm = bmesh.new()
    if family == "skirt":
        # the eave board's two long edges
        setback(bm, mats, filled_eighths(module["occupancy"]), half, skirt_profile(half), (2, 3), "timber")
        return bm, names
    if family == "ledge":
        # the kerb's top edge
        setback(bm, mats, filled_eighths(module["occupancy"]), half, ledge_profile(half), (1,), "stone")
        return bm, names
    shell(bm, filled_eighths(module["occupancy"]), half)
    # one bevel for every piece: an edge running into a wall meets the neighbour's same edge
    bevelled = set(bevel(bm, [e for e in bm.edges if convex(e)], BEVEL, 2))
    for f in bm.faces:
        n = game(f.normal)
        if f in bevelled:
            f.material_index = mats[edge]
        else:
            f.material_index = mats[top] if n[1] > 0.7 else mats[side]
    if mid == "house_window":
        # a window in the wall (filled south, the face looking north at z = 0)
        inset(bm, mats, 2, 0.0, -1, ((-0.24, 0.24), (-half * 0.6, half * 0.5)), 0.08, "glass", "timber")
    if mid in ("house_wall", "house_window", "house_corner", "house_inner_corner"):
        # a timber sill band low on the walls
        for axis, sign in [(2, -1), (2, 1), (0, -1), (0, 1)]:
            band(bm, mats, axis, 0.0, sign, ((-0.5, 0.5), (-half * 0.92, -half * 0.8)) if axis == 2 else
                 ((-half * 0.92, -half * 0.8), (-0.5, 0.5)), "timber")
    if mid == "roof_ridge":
        band(bm, mats, 1, 0.0, 1, ((-0.5, 0.5), (-0.06, 0.06)), "roof_ridge")
    if mid == "roof_chimney":
        chimney(bm, mats, half)
    if family == "jetty":
        jetty(bm, mats, mid, half)
    if mid == "stairs":
        # the treads' shadows: grooves across the riser (filled south, looking north at z = 0)
        for k in range(1, 3):
            y = half * k / 3
            inset(bm, mats, 2, 0.0, -1, ((-0.42, 0.42), (y - 0.025, y + 0.012)), 0.05, "timber", "timber")
    return bm, names


def canonical(bm):
    """The same mesh as triangles in a fixed order: each from its least corner, winding kept, the
    triangles sorted (Blender's own order after an extrude changes from run to run)."""
    bmesh.ops.triangulate(bm, faces=bm.faces[:], quad_method="FIXED", ngon_method="EAR_CLIP")
    tris = []
    for f in bm.faces:
        ps = [tuple(round(c, 5) for c in v.co) for v in f.verts]
        k = ps.index(min(ps))
        tris.append((ps[k:] + ps[:k], f.material_index))
    tris.sort()
    out = bmesh.new()
    verts = {}
    for ps, mat in tris:
        # (a flat one, or one twice: where two blocks touch only along an edge, their bevels'
        # corners overlap there)
        if len(set(ps)) < 3:
            continue
        vs = []
        for q in ps:
            if q not in verts:
                verts[q] = out.verts.new(q)
            vs.append(verts[q])
        if out.faces.get(vs):
            continue
        out.faces.new(vs).material_index = mat
    return out


def ordered(items):
    """Each once, in the order met (a set's order changes from run to run, and with it the file)."""
    return list(dict.fromkeys(items))


def material(name):
    m = bpy.data.materials.get(name)
    if m is None:
        m = bpy.data.materials.new(name)
        if m.node_tree is None:
            m.use_nodes = True
        bsdf = m.node_tree.nodes["Principled BSDF"]
        bsdf.inputs["Base Color"].default_value = COLOURS[name]
        bsdf.inputs["Metallic"].default_value = 0.0
        bsdf.inputs["Roughness"].default_value = 0.9
    return m


def export(obj, path):
    # the object is the scene's only one: each is removed once written
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    props = bpy.ops.export_scene.gltf.get_rna_type().properties.keys()
    want = dict(export_format="GLB", use_selection=True, export_yup=True, export_apply=True, export_texcoords=False,
                export_normals=True, export_materials="EXPORT", export_cameras=False, export_lights=False,
                export_extras=False, export_animations=False, export_skins=False, export_morph=False,
                export_vertex_color="NONE", export_colors=False)
    path.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.export_scene.gltf(filepath=str(path), **{k: v for k, v in want.items() if k in props})


def main(argv):
    root = ROOT
    only = []
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--only":
            while args and not args[0].startswith("--"):
                only.append(args.pop(0))
        else:
            root = Path(a)
    half = level_height(root) / 2
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    made = 0
    for path in sorted((root / "content" / "data" / "modules").glob("*.json")):
        m = json.loads(path.read_text(encoding="utf-8"))
        if m.get("layer") != "volume" or not m.get("mesh") or (only and m["id"] not in only):
            continue
        built, names = build(m, half)
        bm = canonical(built)
        built.free()
        mesh = bpy.data.meshes.new(m["id"])
        bm.to_mesh(mesh)
        tris = sum(len(f.verts) - 2 for f in bm.faces)
        bm.free()
        for n in names:
            mesh.materials.append(material(n))
        for p in mesh.polygons:
            p.use_smooth = False
        obj = bpy.data.objects.new(m["id"], mesh)
        scene.collection.objects.link(obj)
        export(obj, root / "content" / "assets" / m["mesh"])
        bpy.data.objects.remove(obj)
        bpy.data.meshes.remove(mesh)
        made += 1
        print(f"{m['mesh']}: {tris} triangles")
    print(f"SUMMARY {made} module meshes")


if __name__ == "__main__":
    main(sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else [])
