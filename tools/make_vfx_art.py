"""The particle pictures the sample visual effects draw, drawn from scratch: a soft glow dot,
an ember, a spark, a smoke puff and a six-frame twinkle flipbook. Writes them into
content/assets/fx/ (or the folder given), where the `vfx` and `emitters` records name them
(`"texture": "fx/glow_dot.png"`).

    python tools/make_vfx_art.py [OUT_DIR]

Every picture is white (the renderer multiplies it by the particle's colour and glow), its
shape in the alpha alone, in steps of 1/8 so it stays crisp under the Pixelation look, with a
clear pixel all round each frame so no neighbour bleeds in under a linear sampler. The same
run always writes the same bytes: the smoke's mottling is a fixed hash, not a random draw.
"""
import math
import sys
from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "content" / "assets" / "fx"
STEPS = 8  # alpha levels above clear


def quantise(a):
    """`a` (0 to 1) to the nearest of STEPS + 1 levels, as a byte."""
    a = min(max(a, 0.0), 1.0)
    return round(round(a * STEPS) * 255 / STEPS)


def frame(size, alpha):
    """A white square `size` wide whose alpha at each pixel is `alpha(x, y)`, x and y from -1
    to 1 across the frame (pixel centres), its border pixel left clear."""
    im = Image.new("RGBA", (size, size), (255, 255, 255, 0))
    px = im.load()
    for j in range(1, size - 1):
        for i in range(1, size - 1):
            x = (i + 0.5) / size * 2 - 1
            y = (j + 0.5) / size * 2 - 1
            px[i, j] = (255, 255, 255, quantise(alpha(x, y)))
    return im


def smooth(t):
    t = min(max(t, 0.0), 1.0)
    return t * t * (3 - 2 * t)


def glow_dot(x, y):
    """A soft round dot: full in the middle, falling off smoothly to clear at the edge."""
    r = math.hypot(x, y) / 0.85
    return (1 - smooth(r)) ** 1.5


def ember(x, y):
    """A hot head near the top and a tail fading down below it: drawn along +y up the picture,
    for a sprite facing its velocity."""
    head = 1 - smooth(math.hypot(x, y + 0.45) / 0.38)
    if y > -0.45:
        along = min((y + 0.45) / 1.25, 1.0)  # 0 at the head, 1 at the tail's end
        width = 0.3 * (1 - along) + 0.04
        tail = (1 - smooth(abs(x) / width)) * (1 - along) ** 1.2
    else:
        tail = 0.0
    return max(head, tail * 0.85)


def star(x, y, reach, width, turn=0.0):
    """Four thin rays out from the middle, `reach` long, `width` thick, turned `turn` radians."""
    c, s = math.cos(turn), math.sin(turn)
    u, v = x * c + y * s, -x * s + y * c
    rays = 0.0
    for a, b in ((u, v), (v, u)):
        if abs(a) < reach:
            rays = max(rays, (1 - smooth(abs(b) / width)) * (1 - abs(a) / reach))
    return rays


def spark(x, y):
    """A four-point star with a solid core."""
    core = 1.0 if max(abs(x), abs(y)) < 0.13 else 0.0
    return max(core, star(x, y, 0.9, 0.16))


def hash01(i, j):
    """A fixed number from 0 to 1 for a lattice point."""
    h = (i * 374761393 + j * 668265263) & 0xFFFFFFFF
    h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
    return ((h ^ (h >> 16)) & 0xFFFF) / 0xFFFF


def value_noise(x, y):
    """Smooth noise from 0 to 1 over a lattice of fixed values."""
    i, j = math.floor(x), math.floor(y)
    fx, fy = smooth(x - i), smooth(y - j)
    top = hash01(i, j) + (hash01(i + 1, j) - hash01(i, j)) * fx
    bottom = hash01(i, j + 1) + (hash01(i + 1, j + 1) - hash01(i, j + 1)) * fx
    return top + (bottom - top) * fy


def smoke_puff(x, y):
    """A lumpy, mottled puff: three overlapping blobs, thinned by noise, for alpha blending."""
    blobs = ((-0.25, 0.1, 0.55), (0.25, 0.15, 0.5), (0.0, -0.2, 0.6))
    body = max(1 - smooth(math.hypot(x - bx, y - by) / r) for bx, by, r in blobs)
    mottle = 0.55 + 0.45 * value_noise(x * 3 + 7, y * 3 + 3)
    return body * mottle * 0.9


def twinkle(k):
    """Frame `k` of 6: a dot pops into a plus, then a big star, turns into an x, shrinks to a
    small plus and fades."""
    def dot(r, a=1.0):
        return lambda x, y: a * (1 - smooth(math.hypot(x, y) / r))

    shapes = [
        dot(0.3),
        lambda x, y: max(dot(0.25)(x, y), star(x, y, 0.55, 0.14)),
        lambda x, y: max(dot(0.3)(x, y), star(x, y, 0.92, 0.14)),
        lambda x, y: max(dot(0.25)(x, y), star(x, y, 0.75, 0.14, math.pi / 4)),
        lambda x, y: max(dot(0.2, 0.75)(x, y), 0.75 * star(x, y, 0.45, 0.14)),
        dot(0.22, 0.4),
    ]
    return shapes[k]


def sheet(size, frames):
    """`frames` alpha functions side by side, one row."""
    im = Image.new("RGBA", (size * len(frames), size), (255, 255, 255, 0))
    for k, f in enumerate(frames):
        im.paste(frame(size, f), (k * size, 0))
    return im


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else OUT
    out.mkdir(parents=True, exist_ok=True)
    pictures = {
        "glow_dot.png": frame(16, glow_dot),
        "ember.png": frame(16, ember),
        "spark.png": frame(16, spark),
        "smoke_puff.png": frame(32, smoke_puff),
        "twinkle.png": sheet(16, [twinkle(k) for k in range(6)]),
    }
    for name, im in pictures.items():
        im.save(out / name, optimize=True)
        print(f"{out / name}  {im.width}x{im.height}")


if __name__ == "__main__":
    main()
