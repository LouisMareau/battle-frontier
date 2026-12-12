"""Placeholder meshes for the modules (content/data/modules/*.json): one box for each block a
module fills, in its node's cube (one cell wide, one level high, its middle the origin; x
east, y up, z south, as the game lays it). Plain modules come out stone grey, tagged ones a
warmer brick, so a test map shows which is which. Writes the .glb its `mesh` names under
content/assets/; a module with no mesh (nothing or everything filled) is skipped.

    python tools/make_module_meshes.py
"""
import json
import struct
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


def main():
    height = level_height()
    for path in sorted((DATA / "modules").glob("*.json")):
        m = json.loads(path.read_text(encoding="utf-8"))
        if not m.get("mesh") or m.get("layer") != "volume":
            continue
        pos, nor, idx = boxes(m["occupancy"], height)
        out = ASSETS / m["mesh"]
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_bytes(glb(pos, nor, idx, PLAIN if m.get("plain") else TAGGED))
        print(f"{out.relative_to(ROOT).as_posix()}: {len(idx) // 36} boxes")


if __name__ == "__main__":
    main()
