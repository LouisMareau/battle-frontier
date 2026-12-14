# Ocean waves: the S0 baseline (frame time and reference frames)

The gate reference for every slice of the 3D water programme (`ocean-waves.md`, Build order): the frame time and the look of the sea, the shore and the foam before any wave work, on WebGPU and WebGL 2. Each later slice measures itself against these numbers with the same commands, and its gate (0, +0.02, +0.05, +0.1 or +0.3 ms; at most +0.5 ms for the whole programme) is a delta against this table.

**Baseline build:** commit `33b564e` ("Research on ocean wave, shore foam and water light physics"), built with `trunk build --release`. **Machine:** the author's Windows 11 desktop, headless Brave/Chrome through `tools/cdp.mjs` (`--use-angle=d3d11`), 1400 x 900, uncapped (no vsync). Absolute numbers are this machine's: compare a slice against a baseline taken in the same session (keep the old build's `build/dist` and serve it with `DIST=`), not against these figures from another day.

## How to measure

```
trunk build --release
node tools/perf.mjs only=maps map=floor_test            # WebGPU, the watercheck's sea and lake over floors 0 to -8
node tools/perf.mjs only=maps map=floor_test webgl=1    # WebGL 2
node tools/perf.mjs only=maps map=test_meadow           # WebGPU, the default map (little water)
node tools/perf.mjs only=maps map=test_meadow webgl=1   # WebGL 2
DIST=<old build/dist copy> node tools/perf.mjs ...       # the same against the build before the slice
```

`map=floor_test` serves the made-up map from `tools/watermaps.mjs` (shared with `tools/watercheck.mjs`); `webgl=1` hides `navigator.gpu`, as `watercheck.mjs --webgl` does. Each run reports the median of 4 one-second windows per scene; take the **best of at least two runs per build, alternating old and new**, since single runs here swing by up to 0.8 ms (the "whole map" and "close" scenes most).

## Frame time

Best of the runs (ms a frame; lower is faster), the median beside it, the number of runs in brackets. Old is the baseline (`33b564e`: two rounds, then two more alternating with the new build); new is S1 + S2 (sea phase, swim surface), whose gate is 0.

| map | backend | scene | old (S0) best / median ms | new best / median ms | best delta |
|---|---|---|---|---|---|
| floor_test | WebGL 2 | close | 3.12 / 3.29 (4) | 3.12 / 3.13 (2) | +0.00 |
| floor_test | WebGL 2 | mid | 3.13 / 3.27 (4) | 3.12 / 3.12 (2) | -0.01 |
| floor_test | WebGL 2 | whole map | 3.10 / 3.19 (4) | 3.12 / 3.12 (2) | +0.02 |
| floor_test | WebGL 2 | whole map, 50% resolution | 3.10 / 3.19 (4) | 3.09 / 3.10 (2) | -0.01 |
| floor_test | WebGL 2 | whole map, high shadows | 3.09 / 3.16 (4) | 3.08 / 3.09 (2) | -0.01 |
| floor_test | WebGL 2 | whole map, no creatures | 3.12 / 3.22 (4) | 3.13 / 3.13 (2) | +0.01 |
| floor_test | WebGL 2 | whole map, no shadows | 3.06 / 3.11 (4) | 3.05 / 3.06 (2) | -0.01 |
| floor_test | WebGPU | close | 2.97 / 3.00 (4) | 2.99 / 2.99 (2) | +0.02 |
| floor_test | WebGPU | mid | 2.96 / 2.97 (4) | 2.95 / 2.96 (2) | -0.01 |
| floor_test | WebGPU | whole map | 2.95 / 3.04 (4) | 2.95 / 2.96 (2) | +0.00 |
| floor_test | WebGPU | whole map, 50% resolution | 2.94 / 2.95 (4) | 2.95 / 2.96 (2) | +0.01 |
| floor_test | WebGPU | whole map, high shadows | 2.94 / 2.97 (4) | 2.94 / 2.95 (2) | +0.00 |
| floor_test | WebGPU | whole map, no creatures | 2.99 / 2.99 (4) | 2.86 / 2.92 (2) | -0.13 |
| floor_test | WebGPU | whole map, no shadows | 2.93 / 2.95 (4) | 2.93 / 2.95 (2) | +0.00 |
| test_meadow | WebGL 2 | close | 3.33 / 3.38 (4) | 3.32 / 3.32 (2) | -0.01 |
| test_meadow | WebGL 2 | mid | 3.36 / 3.44 (4) | 3.34 / 3.35 (2) | -0.02 |
| test_meadow | WebGL 2 | whole map | 3.39 / 3.41 (4) | 3.39 / 3.40 (2) | +0.00 |
| test_meadow | WebGL 2 | whole map, 50% resolution | 3.42 / 3.44 (4) | 3.39 / 3.41 (2) | -0.03 |
| test_meadow | WebGL 2 | whole map, high shadows | 3.41 / 3.42 (4) | 3.39 / 3.41 (2) | -0.02 |
| test_meadow | WebGL 2 | whole map, no creatures | 3.39 / 3.42 (4) | 3.39 / 3.40 (2) | +0.00 |
| test_meadow | WebGL 2 | whole map, no shadows | 3.30 / 3.31 (4) | 3.29 / 3.29 (2) | -0.01 |
| test_meadow | WebGPU | close | 3.15 / 3.17 (4) | 3.15 / 3.15 (2) | +0.00 |
| test_meadow | WebGPU | mid | 3.14 / 3.15 (4) | 3.13 / 3.14 (2) | -0.01 |
| test_meadow | WebGPU | whole map | 3.13 / 3.22 (4) | 3.12 / 3.12 (2) | -0.01 |
| test_meadow | WebGPU | whole map, 50% resolution | 3.15 / 3.21 (4) | 3.16 / 3.17 (2) | +0.01 |
| test_meadow | WebGPU | whole map, high shadows | 3.16 / 3.21 (4) | 3.15 / 3.17 (2) | -0.01 |
| test_meadow | WebGPU | whole map, no creatures | 3.14 / 3.17 (4) | 3.13 / 3.13 (2) | -0.01 |
| test_meadow | WebGPU | whole map, no shadows | 3.14 / 3.16 (4) | 3.12 / 3.13 (2) | -0.02 |

**S1 + S2 against the gate (0):** every scene within 0.03 ms of the baseline's best on both maps and backends, which is the runs' noise (the one larger delta, floor_test WebGPU "no creatures" at -0.13 ms, is faster, and noise too). The S0 figures to hold later slices to: floor_test about 2.95 ms (WebGPU) and 3.10 ms (WebGL 2), test_meadow about 3.15 ms (WebGPU) and 3.35 ms (WebGL 2).

## The watercheck at the baseline

`node tools/watercheck.mjs` and `--webgl` on the baseline build: every part passes except three, on both backends, that fail before and after S1 + S2 alike:

- 3b, the two-sided leaf ("flutters as one"): dark patches 10 to 20% of its top in some frames.
- 5f, the map's edge seam: faces start at y 518 under the water and 540 to 557 under the sand (39 px apart, at most 4). Identical numbers on both builds and backends: a standing failure of `33b564e`, not of the water work.
- 5g, the sea's crest spacing (added with S1): the old phase fails it, as it should (crests 6.33 cells apart 5 to 8 cells out against 3.01 further out on WebGPU, 6.14 against 3.00 on WebGL 2).

Later slices must keep every other part passing and must not make these worse.

## Reference frames

Cropped from the watercheck's screenshots (the editor's 3D view), in `ocean-waves-baseline/`; `s0-` is the baseline, `s1-` after the sea phase fix. The user's own S0 reference frames (the look they want) are asked for separately; these are what the game draws today.

| frame | what | WebGPU | WebGL 2 |
|---|---|---|---|
| sea-crests | the sea from above, the wind onto a straight beach (gust_test, part 5g): crests, their spacing as it shoals, the breaking foam | `s0-webgpu-sea-crests.jpg` | `s0-webgl-sea-crests.jpg` |
| sea-crests after S1 | the same after the phase fix: no wide swath 5 to 8 cells out | `s1-webgpu-sea-crests.jpg` | `s1-webgl-sea-crests.jpg` |
| sea-onshore | a wavy coast from above, the wind onshore (water_test, part 2): shore foam, caustics | `s0-webgpu-sea-onshore.jpg` | `s0-webgl-sea-onshore.jpg` |
| shore-swash | a lake's beach in the default breeze (part 5d): the swash line and its foam | `s0-webgpu-shore-swash-1.jpg` | `s0-webgl-shore-swash-1.jpg` |
| floor-sea | the sea over floors 0 to -8 from an angle (floor_test, part 5b): see-through depth, caustics, crests | `s0-webgpu-floor-sea.jpg` | `s0-webgl-floor-sea.jpg` |
| shore-face | water at its surface over a step down to -1, low view (part 5f): the face seen through the shallows | `s0-webgpu-shore-face.jpg` | `s0-webgl-shore-face.jpg` |

## Changes

- 2026-12-13 (S0, S1, S2): baseline taken; `tools/perf.mjs` gained `webgl=1` and `map=floor_test`; `tools/watercheck.mjs` part 5g (crest spacing) added and part 5f's face band read as each row's darkest over a wave's cycle (the sea's crests pass, a painted band stays).
