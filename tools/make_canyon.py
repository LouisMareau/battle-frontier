"""The canyon: a long winding corridor along the bottom of a rocky gorge, 64 cells wide and
256 long, its walls rising to the world's top as stairs of a level or two a cell and, in
stretches, as sheer cliffs, pockets of grass tucked into the walls with encounter zones in
them, and a stream across the middle crossed by a stone ford. Writes
content/data/maps/canyon.json in the rows form; the same map every run (a fixed seed):
    python tools/make_canyon.py
The editor saves over it; to start from the recipe again, run it again."""
import json
import math
import random
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
W, H = 64, 256
FLOOR = 1          # the corridor's level; the stream's bed a level under it
TOP = 20           # the gorge's rim (the world's max_level was 20 when it was made; it is 60 now)
rng = random.Random(20261221)


# ---------------------------------------------------------------- noise
def h(ix, iy, seed):
    n = (ix * 374761393 + iy * 668265263 + seed * 1274126177) & 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    return ((n ^ (n >> 16)) & 0xFFFF) / 65535.0


def smooth(t):
    """0 under 0, 1 past 1, an S-curve between."""
    t = max(0.0, min(1.0, t))
    return t * t * (3 - 2 * t)


def noise(x, y, scale, seed):
    """Value noise, 0 to 1, smooth over `scale` cells."""
    fx, fy = x / scale, y / scale
    ix, iy = math.floor(fx), math.floor(fy)
    tx, ty = fx - ix, fy - iy
    tx, ty = tx * tx * (3 - 2 * tx), ty * ty * (3 - 2 * ty)
    a, b = h(ix, iy, seed), h(ix + 1, iy, seed)
    c, d = h(ix, iy + 1, seed), h(ix + 1, iy + 1, seed)
    return (a + (b - a) * tx) * (1 - ty) + (c + (d - c) * tx) * ty


# ---------------------------------------------------------------- the corridor
def centre(z):
    return 32 + 9 * math.sin(2 * math.pi * z / 96 + 0.4) + 4 * math.sin(2 * math.pi * z / 37 + 1.3)


def half(z):
    return 8 + 2.5 * math.sin(2 * math.pi * z / 53 + 0.7) + 1.5 * math.sin(2 * math.pi * z / 19 + 2.1)


def trail(z):
    return centre(z) + 2.5 * math.sin(2 * math.pi * z / 23)


open_ = [[False] * W for _ in range(H)]      # the ground one walks: the corridor and the pockets
for z in range(H):
    for x in range(W):
        open_[z][x] = abs(x - centre(z)) + 2.4 * (noise(x, z, 6, 1) - 0.5) < half(z)


def majority(grid, times=2):
    for _ in range(times):
        out = [row[:] for row in grid]
        for z in range(H):
            for x in range(W):
                n = 0
                for dz in (-1, 0, 1):
                    for dx in (-1, 0, 1):
                        zz, xx = z + dz, x + dx
                        if 0 <= zz < H and 0 <= xx < W and grid[zz][xx]:
                            n += 1
                out[z][x] = n >= 5
        grid = out
    return grid


open_ = majority(open_)
corridor = [row[:] for row in open_]

# ---------------------------------------------------------------- the pockets
# (z, side, raised): tucked into the walls, none near the stream at z 128
POCKETS = [(12, "w", False), (36, "e", False), (60, "w", True), (84, "w", False), (106, "e", False),
           (150, "e", True), (174, "w", False), (198, "e", True), (222, "w", False), (244, "e", False)]
level = [[FLOOR if open_[z][x] else None for x in range(W)] for z in range(H)]
pocket_of = [[None] * W for _ in range(H)]     # the pocket's index on its cells
chamber = [[False] * W for _ in range(H)]
ramps = []
pockets = []
for k, (zk, side, raised) in enumerate(POCKETS):
    row = [x for x in range(W) if corridor[zk][x]]
    xm = min(row) if side == "w" else max(row)        # the last cell of the corridor on that side
    out = -1 if side == "w" else 1
    depth = rng.randint(4, 6)
    drift = rng.choice([-1, 1]) * rng.randint(1, 2)   # the neck bends, so the chamber is out of sight
    cells = []
    for i in range(1, depth + 1):
        x = xm + out * i
        dz = 0 if i <= 2 else round(drift * (i - 2) / (depth - 2))
        for z in (zk - 1 + dz, zk + dz, zk + 1 + dz):
            cells.append((x, z))
    rx, rz = rng.uniform(3.0, 4.5), rng.uniform(3.0, 4.5)
    cx, cz = xm + out * (depth + rx), zk + drift
    cx = max(2 + rx, min(W - 3 - rx, cx))
    core = []
    for z in range(int(cz - rz) - 1, int(cz + rz) + 2):
        for x in range(int(cx - rx) - 1, int(cx + rx) + 2):
            if 1 <= x < W - 1 and 0 <= z < H:
                e = ((x + 0.5 - cx) / rx) ** 2 + ((z + 0.5 - cz) / rz) ** 2 + 0.25 * (noise(x, z, 3, 10 + k) - 0.5)
                if e < 1.0:
                    cells.append((x, z))
                    chamber[z][x] = True
                    if e < 0.5:
                        core.append((x, z))
    lvl = FLOOR + 1 if raised else FLOOR
    for x, z in cells:
        open_[z][x] = True
        level[z][x] = lvl
        pocket_of[z][x] = k
    if raised:
        # the ramp: the neck's first column, rising into the pocket, its foot on the corridor
        ramps.append({"at": [xm + out, zk - 1], "size": [1, 3], "up": side, "rough": 0.3, "seed": rng.randrange(1, 2**32)})
    pockets.append({"k": k, "core": core, "cells": cells, "centre": (cx, cz), "raised": raised})

# ---------------------------------------------------------------- the walls: terraces by distance from the open ground
INF = 10**6
dist = [[0 if open_[z][x] else INF for x in range(W)] for z in range(H)]
for z in range(H):
    for x in range(W):
        best = dist[z][x]
        for dz, dx, c in ((0, -1, 3), (-1, 0, 3), (-1, -1, 4), (-1, 1, 4)):
            zz, xx = z + dz, x + dx
            if 0 <= zz < H and 0 <= xx < W:
                best = min(best, dist[zz][xx] + c)
        dist[z][x] = best
for z in range(H - 1, -1, -1):
    for x in range(W - 1, -1, -1):
        best = dist[z][x]
        for dz, dx, c in ((0, 1, 3), (1, 0, 3), (1, 1, 4), (1, -1, 4)):
            zz, xx = z + dz, x + dx
            if 0 <= zz < H and 0 <= xx < W:
                best = min(best, dist[zz][xx] + c)
        dist[z][x] = best
for z in range(H):
    for x in range(W):
        if level[z][x] is not None:
            continue
        # the wall rises from the open ground at a rate that changes along the gorge: a
        # stair of a level or two a cell over most of its length (the way route_1's rocks
        # are made), and cliff stretches where it climbs six or seven levels a cell, the
        # rim at the world's top either way; the steps wander a level by a slower noise
        d = dist[z][x] / 3.0 + 1.2 * (noise(x, z, 5, 2) - 0.5)
        cliff = smooth((noise(x, z, 34, 8) - 0.52) / 0.22)      # 0 a stair, 1 a cliff
        # (the stair's rate also swells and slackens every few cells, and each cell gets a
        # small jitter of its own: steps of two here and there, a landing there, never a
        # stair cut to one rule)
        rate = (0.9 + 0.5 * noise(x, z, 11, 9)) * (0.45 + 0.95 * noise(x, z, 6, 12)) + 6.0 * cliff
        rise = 1.0 + rate * max(0.0, d - 0.3) + 1.2 * (noise(x, z, 13, 7) - 0.5) + 0.9 * (noise(x, z, 2.5, 14) - 0.5)
        level[z][x] = min(TOP, max(FLOOR + 1, FLOOR + round(rise)))
        # scree at the foot of the first wall: low heaps of rock here and there
        if dist[z][x] <= 3 and noise(x, z, 3, 3) > 0.74:
            level[z][x] = FLOOR + rng.choice([1, 1, 2])

# ---------------------------------------------------------------- the stream, across the middle
def bed(x):
    return 128 + 3 * math.sin(2 * math.pi * x / 44 + 0.5) + 1.2 * math.sin(2 * math.pi * x / 13)


terrain = [["r"] * W for _ in range(H)]
water = [[False] * W for _ in range(H)]
ford_x = round(trail(128))
for z in range(H):
    for x in range(W):
        if abs(z + 0.5 - bed(x)) <= 1.5:
            water[z][x] = True
for z in range(H):
    for x in range(W):
        if water[z][x]:
            if abs(x - ford_x) <= 1:
                terrain[z][x] = "c"            # the ford: flat stones, dry, level with the banks
                level[z][x] = FLOOR
                open_[z][x] = True
            else:
                terrain[z][x] = "w"
                level[z][x] = FLOOR - 1
                open_[z][x] = False
            pocket_of[z][x] = None

# ---------------------------------------------------------------- the ground's terrains
near_water = [[False] * W for _ in range(H)]
for z in range(H):
    for x in range(W):
        if water[z][x]:
            for dz in (-2, -1, 0, 1, 2):
                for dx in (-2, -1, 0, 1, 2):
                    zz, xx = z + dz, x + dx
                    if 0 <= zz < H and 0 <= xx < W and abs(dz) + abs(dx) <= 2:
                        near_water[zz][xx] = True
for z in range(H):
    for x in range(W):
        if terrain[z][x] in ("w", "c"):
            continue
        if not open_[z][x]:
            terrain[z][x] = "r"
            continue
        k = pocket_of[z][x]
        if k is not None:
            if chamber[z][x]:
                terrain[z][x] = "g"
            else:
                terrain[z][x] = "d"            # the neck, a trodden way in
            continue
        t = "r"
        if noise(x, z, 9, 4) > 0.6:
            t = "s"
        if noise(x, z, 4, 5) > 0.78:
            t = "c"
        if abs(x + 0.5 - trail(z)) < 1.7 + 0.8 * noise(x, z, 7, 6):
            t = "d"
        if near_water[z][x] and level[z][x] == FLOOR:
            t = "s"
        terrain[z][x] = t
for p in pockets:
    for x, z in p["core"]:
        if terrain[z][x] == "g":
            terrain[z][x] = "t"

# ---------------------------------------------------------------- the props
taken = set()
props = []


def free(cells, lvl):
    return all(0 <= x < W and 0 <= z < H and level[z][x] == lvl and (x, z) not in taken and terrain[z][x] not in ("w", "d", "t") for x, z in cells)


def put(prop, x, z, size, turn=None):
    cells = [(x + i, z + j) for i in range(size) for j in range(size)]
    lvl = level[z][x]
    if lvl is None or not free(cells, lvl):
        return False
    taken.update(cells)
    r = {"prop": prop, "at": [x + size / 2, z + size / 2], "level": lvl}
    if turn:
        r["turn"] = float(turn)      # (a turn of 0 is left out, as the records' writer leaves it)
    props.append(r)
    return True


# the pockets: boulders on their rims, small rocks, a bush or two
for p in pockets:
    rim = [(x, z) for x, z in p["cells"] if terrain[z][x] == "g"]
    rng.shuffle(rim)
    want = [("boulder", 2, rng.randint(1, 2)), ("small_rock", 1, rng.randint(1, 3)), ("bush", 1, rng.randint(1, 2))]
    for prop, size, n in want:
        for x, z in rim:
            if n == 0:
                break
            if put(prop, x, z, size, rng.choice(range(0, 360, 15)) if prop != "bush" else None):
                n -= 1
# the corridor: rocks along the walls' feet, never on the trail or the ford
for z in range(H):
    for x in range(W):
        if not corridor[z][x] or level[z][x] != FLOOR or terrain[z][x] in ("d", "s", "c") or pocket_of[z][x] is not None:
            continue
        if near_water[z][x] or abs(z - 128) < 6:
            continue
        foot = any(0 <= z + dz < H and 0 <= x + dx < W and not open_[z + dz][x + dx] for dz in (-1, 0, 1) for dx in (-1, 0, 1))
        r = rng.random()
        if foot and r < 0.045:
            put("small_rock", x, z, 1, rng.choice(range(0, 360, 15)))
        elif foot and r < 0.062:
            put("boulder", x, z, 2, rng.choice(range(0, 360, 15)))
# the terraces: a boulder or a bush now and then, seen from the floor
for z in range(H):
    for x in range(W):
        if open_[z][x] or level[z][x] is None or not FLOOR + 2 <= level[z][x] <= FLOOR + 9 or water[z][x]:
            continue
        r = rng.random()
        if r < 0.004:
            put("boulder", x, z, 2, rng.choice(range(0, 360, 15)))
        elif r < 0.009:
            put("small_rock", x, z, 1, rng.choice(range(0, 360, 15)))
        elif r < 0.012:
            put("bush", x, z, 1)
# the stream's banks: small rocks
for z in range(H):
    for x in range(W):
        if near_water[z][x] and corridor[z][x] and level[z][x] == FLOOR and not water[z][x] and terrain[z][x] != "d" and abs(x - ford_x) > 2 and rng.random() < 0.08:
            put("small_rock", x, z, 1, rng.choice(range(0, 360, 15)))
props.sort(key=lambda r: (r["at"][1], r["at"][0]))

# ---------------------------------------------------------------- the zones: the tall grass of each pocket
MARKS = "abcdefghij"
zone_cells = [["."] * W for _ in range(H)]
zones = []
for p in pockets:
    k = p["k"]
    for x, z in p["cells"]:
        if terrain[z][x] == "t":
            zone_cells[z][x] = MARKS[k]
    zones.append({"mark": MARKS[k], "name": f"Pocket {k + 1}", "count": 3, "appear_inside": True, "stay": [20.0, 45.0]})

# ---------------------------------------------------------------- the file
LEVELS = "0123456789abcdefghijklmnopqrstuvwxyz"


def lc(l):
    return "!" if l == -1 else LEVELS[l]


legend = {"c": "stones", "d": "dirt", "g": "grass", "r": "rock", "s": "sand", "t": "tall_grass", "w": "water"}
used = {ch for row in terrain for ch in row}
record = {
    "id": "canyon",
    "name": "Canyon",
    "width": W,
    "height": H,
    "legend": {k: v for k, v in legend.items() if k in used},
    "terrain": ["".join(row) for row in terrain],
    "levels": ["".join(lc(l) for l in row) for row in level],
    "props": props,
    "ramps": ramps,
    "zone_cells": ["".join(row) for row in zone_cells],
    "zones": zones,
    "ambience": [{"file": "sounds/wind.wav", "volume": 0.35, "when": "always"}],
}


def one_line(o):
    return json.dumps(o, separators=(", ", ": ")).replace("{", "{ ").replace("}", " }")


out = ["{"]
out.append(f'  "id": {json.dumps(record["id"])},')
out.append(f'  "name": {json.dumps(record["name"])},')
out.append(f'  "width": {W},')
out.append(f'  "height": {H},')
out.append('  "legend": {')
items = list(record["legend"].items())
for i, (k, v) in enumerate(items):
    out.append(f'    {json.dumps(k)}: {json.dumps(v)}{"," if i < len(items) - 1 else ""}')
out.append("  },")
for key in ("terrain", "levels"):
    out.append(f'  "{key}": [')
    rows = record[key]
    for i, row in enumerate(rows):
        out.append(f'    {json.dumps(row)}{"," if i < len(rows) - 1 else ""}')
    out.append("  ],")
for key in ("props", "ramps"):
    out.append(f'  "{key}": [')
    for i, r in enumerate(record[key]):
        out.append(f'    {one_line(r)}{"," if i < len(record[key]) - 1 else ""}')
    out.append("  ],")
out.append('  "zone_cells": [')
for i, row in enumerate(record["zone_cells"]):
    out.append(f'    {json.dumps(row)}{"," if i < len(record["zone_cells"]) - 1 else ""}')
out.append("  ],")
out.append('  "zones": [')
for i, r in enumerate(zones):
    out.append(f'    {one_line(r)}{"," if i < len(zones) - 1 else ""}')
out.append("  ],")
out.append('  "ambience": [')
for i, r in enumerate(record["ambience"]):
    out.append(f'    {one_line(r)}{"," if i < len(record["ambience"]) - 1 else ""}')
out.append("  ]")
out.append("}")
path = ROOT / "content/data/maps/canyon.json"
path.write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")
json.loads(path.read_text(encoding="utf-8"))
floor_cells = sum(1 for z in range(H) for x in range(W) if open_[z][x])
print(f"{path.name}: {floor_cells} open cells, {len(props)} props, {len(ramps)} ramps, {len(zones)} zones, the ford at x {ford_x}")
print("pockets:", ", ".join(f"{p['k'] + 1} at {p['centre'][0]:.0f},{p['centre'][1]:.0f}{' raised' if p['raised'] else ''}" for p in pockets))
