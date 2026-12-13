"""Placeholder meshes for the modules (content/data/modules/*.json): for a volume module one box
for each block it fills, in its node's cube (one cell wide, one level high, its middle the
origin; x east, y up, z south, as the game lays it). Plain modules come out stone grey, tagged
ones a warmer brick, so a test map shows which is which. A stroke module is drawn on its cell's
ground (the cell's middle at the ground the origin): a middle piece and an arm to each side it
has a socket on, by its style (a flat dirt path, a stone wall, a wooden fence with two rails and
a post where it has `post`). Writes the .glb its `mesh` names under content/assets/; a module
with no mesh (nothing or everything filled) is skipped, and so is a mesh this script didn't
write (the volume kit's real ones, from tools/blender/make_block_kit.py) unless `--force`.

    python tools/make_module_meshes.py [--force]
"""
import json
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "content" / "data"
ASSETS = ROOT / "content" / "assets"
PLAIN = [0.62, 0.6, 0.56, 1.0]
TAGGED = [0.72, 0.42, 0.3, 1.0]
# a block's corner in the cube, by its place (nw, ne, sw, se) and slab (low, high)
PLACES = [(-0.5, -0.5), (0.0, -0.5), (-0.5, 0.0), (0.0, 0.0)]
# the six faces of a box: normal, then four corners (0 or 1 along x, y, z), counter-clockwise
# seen from outside
FACES = [
    ((1, 0, 0), [(1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 0, 1)]),
    ((-1, 0, 0), [(0, 0, 1), (0, 1, 1), (0, 1, 0), (0, 0, 0)]),
    ((0, 1, 0), [(0, 1, 0), (0, 1, 1), (1, 1, 1), (1, 1, 0)]),
    ((0, -1, 0), [(0, 0, 1), (0, 0, 0), (1, 0, 0), (1, 0, 1)]),
    ((0, 0, 1), [(1, 0, 1), (1, 1, 1), (0, 1, 1), (0, 0, 1)]),
    ((0, 0, -1), [(0, 0, 0), (0, 1, 0), (1, 1, 0), (1, 0, 0)]),
]


def level_height():
    world = json.loads((DATA / "settings" / "world.json").read_text(encoding="utf-8"))
    return (world.get("character_height", 1.5) + world.get("level_padding", 0.5)) / 2


def boxes(occupancy, height):
    """Positions, normals and indices of a box per filled block."""
    pos, nor, idx = [], [], []
    half = height / 2
    for slab, bits in enumerate([occupancy["low"], occupancy["high"]]):
        for place, bit in enumerate(bits):
            if bit != "1":
                continue
            x0, z0 = PLACES[place]
            y0 = -half if slab == 0 else 0.0
            for normal, corners in FACES:
                base = len(pos)
                for cx, cy, cz in corners:
                    pos.append((x0 + cx * 0.5, y0 + cy * half, z0 + cz * 0.5))
                    nor.append(normal)
                idx += [base, base + 1, base + 2, base, base + 2, base + 3]
    return pos, nor, idx


def cuboids(boxes_lo_hi):
    """Positions, normals and indices of boxes given as (low corner, high corner)."""
    pos, nor, idx = [], [], []
    for lo, hi in boxes_lo_hi:
        for normal, corners in FACES:
            base = len(pos)
            for cx, cy, cz in corners:
                pos.append(tuple(lo[i] + (hi[i] - lo[i]) * c for i, c in enumerate((cx, cy, cz))))
                nor.append(normal)
            idx += [base, base + 1, base + 2, base, base + 2, base + 3]
    return pos, nor, idx


# a stroke style's look: (half the width of its middle and arms, its height, its colour)
STROKE_LOOKS = {
    "path": (0.3, 0.04, [0.55, 0.42, 0.28, 1.0]),
    "wall": (0.15, 1.5, PLAIN),
    "fence": (0.03, 0.0, [0.5, 0.33, 0.2, 1.0]),
}
# where each side's arm goes: (axis, sign)
ARMS = {"north": (2, -1), "east": (0, 1), "south": (2, 1), "west": (0, -1)}


def stroke_boxes(m, height):
    """A stroke module's boxes: its middle and an arm to each open side (a fence's two rails),
    and a fence's post."""
    half, tall, _ = STROKE_LOOKS.get(m.get("style"), STROKE_LOOKS["path"])
    sides = list(m.get("sockets", {}))
    out = []
    if m.get("style") == "fence":
        ys = [(0.35 * height, 0.42 * height), (0.65 * height, 0.72 * height)]
    else:
        ys = [(0.0, tall * height)]
        out.append(((-half, ys[0][0], -half), (half, ys[0][1], half)))
    for side in sides:
        axis, sign = ARMS[side]
        for y0, y1 in ys:
            lo, hi = [-half, y0, -half], [half, y1, half]
            if sign > 0:
                lo[axis], hi[axis] = -half, 0.5
            else:
                lo[axis], hi[axis] = -0.5, half
            out.append((tuple(lo), tuple(hi)))
    if m.get("post") or (m.get("style") == "fence" and not sides):
        out.append(((-0.08, 0.0, -0.08), (0.08, 0.9 * height, 0.08)))
    return out


def glb(pos, nor, idx, color):
    """A one-mesh glTF binary."""
    bin_pos = b"".join(struct.pack("<3f", *p) for p in pos)
    bin_nor = b"".join(struct.pack("<3f", *n) for n in nor)
    bin_idx = b"".join(struct.pack("<H", i) for i in idx)
    bin_idx += b"\0" * (-len(bin_idx) % 4)
    blob = bin_pos + bin_nor + bin_idx
    lo = [min(p[i] for p in pos) for i in range(3)]
    hi = [max(p[i] for p in pos) for i in range(3)]
    doc = {
        "asset": {"version": "2.0", "generator": "tools/make_module_meshes.py"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1}, "indices": 2, "material": 0}]}],
        "materials": [{"pbrMetallicRoughness": {"baseColorFactor": color, "metallicFactor": 0.0, "roughnessFactor": 0.9}}],
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": len(bin_pos), "target": 34962},
            {"buffer": 0, "byteOffset": len(bin_pos), "byteLength": len(bin_nor), "target": 34962},
            {"buffer": 0, "byteOffset": len(bin_pos) + len(bin_nor), "byteLength": len(idx) * 2, "target": 34963},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(pos), "type": "VEC3", "min": lo, "max": hi},
            {"bufferView": 1, "componentType": 5126, "count": len(nor), "type": "VEC3"},
            {"bufferView": 2, "componentType": 5123, "count": len(idx), "type": "SCALAR"},
        ],
    }
    text = json.dumps(doc, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    body = struct.pack("<II", len(text), 0x4E4F534A) + text + struct.pack("<II", len(blob), 0x004E4942) + blob
    return struct.pack("<III", 0x46546C67, 2, 12 + len(body)) + body


def ours(path):
    """Was the .glb written by this script (or is there none yet)?"""
    if not path.exists():
        return True
    data = path.read_bytes()
    length = struct.unpack("<I", data[12:16])[0]
    return json.loads(data[20:20 + length]).get("asset", {}).get("generator") == "tools/make_module_meshes.py"


def main():
    force = "--force" in sys.argv[1:]
    height = level_height()
    for path in sorted((DATA / "modules").glob("*.json")):
        m = json.loads(path.read_text(encoding="utf-8"))
        if not m.get("mesh") or m.get("layer") not in ("volume", "stroke"):
            continue
        if m["layer"] == "stroke":
            pos, nor, idx = cuboids(stroke_boxes(m, height))
            color = STROKE_LOOKS.get(m.get("style"), STROKE_LOOKS["path"])[2]
        else:
            pos, nor, idx = boxes(m["occupancy"], height)
            color = PLAIN if m.get("plain") else TAGGED
        out = ASSETS / m["mesh"]
        if not force and not ours(out):
            print(f"{out.relative_to(ROOT).as_posix()}: kept (not a placeholder; --force writes over it)")
            continue
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(glb(pos, nor, idx, color))
        print(f"{out.relative_to(ROOT).as_posix()}: {len(idx) // 36} boxes")


if __name__ == "__main__":
    main()
