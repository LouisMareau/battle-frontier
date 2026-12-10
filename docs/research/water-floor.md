# Water over the ocean floor: where the surface sits and how the floor shows through

Date: 2026-11-27. First version. Updated 2026-12-08: water became a surface of its own (section below). Updated 2026-12-09: see-through water, then at-surface cells, bluer depth, the painted surface and caustics. Updated 2026-12-10: seams, ripples near the shore, calmer foam and a stronger swash. Updated 2026-12-10 (later): a bevelled floor at the level-0 shore (first section).

## Update 2026-12-10 (later): a bevelled floor at the shore, the edge shown once, no gap at the map's edge (adjusts the sections below)

Card "Fix shore portion of water shader". Three bugs at a level-0 shore tile beside a drop to -1; each is fixed and measured. Where the sections below disagree on the points here, this one is right. Checked against `mesh.rs`, `shader.wgsl`, `shore.rs`, `scene.rs` and `tools/watercheck.mjs` in the work tree.

**1. Flat sand** (`ground_region_surfaced`, `crates/world/src/mesh.rs`).

- Cause: a water cell right at its surface had no floor geometry. Its top went into the sheet, so there was no bed to bevel, and the sand under it was only painted by the shader, flat.
- Fix: such a cell now also gets a real floor in `tops`, `BED_SINK` = 0.02 under the surface (the solid sheet is drawn first with `LessEqual`, so a floor exactly level with it would show through). It has the same `Edges` bevel as deeper cells. Its faces to deeper water now come down from that bevel (`rim` and `e.round = we.round` are gone), so the bevel meets the face's top, at -`CHAMFER`, with no slit. The 2026-12-10 no-slit test now asserts that top, nothing over it, and the floor's bevel within `BED_SINK` under it.
- Tests: `a_cell_at_its_surface_has_a_floor_bevelled_down_to_deeper_water_as_deeper_cells_do` (failed before). `a_water_cell_at_its_surface_has_no_top_of_its_own…` became `…has_its_floor_a_hair_under_it_and_a_deeper_one_keeps_its_floor`.

**2. Doubled edge that moved with the camera** (`water_top`, `floor_through`, `water_layer`, `shader.wgsl`).

- Cause: two things drew a second edge. The see-through water painted a fake flat bed down the top quarter-level of the shore cell's wall (`RIM_OPEN`, `floor_through` returning -1), and that band's foot shifted with the view. And the mesh started the wall at the surface, over the new bed's bevel foot.
- Fix: `RIM_OPEN` and the -1 fake-bed path are gone. A ray that meets a shore cell's floor or face now shades what is really drawn there, at `max(real depth, surface_depth(depth_under(hit)))`, so the bevel and the wall get the solid part's tint and the wall meets the deeper floor with the same depth. New `over_bevel` (mirrors the `Edges` low sides and cut corners, `BEVEL` 0.22 = `CHAMFER`) makes `at_surface` false over the bed's bevel: the opaque `fs_water` covers only the level part, and the bevel strip goes through `fs_water_absorb` / `fs_water_add` over the real floor.
- Twins: `BEVEL`, `shallow_depth`, `over_bevel` in `shore.rs` (2 tests); `scene.rs` pins them and asserts `RIM_OPEN` is gone. GPU scene test `a_rim_at_its_surface_shows_its_bevel_and_one_shade_down_its_face` fails on the old shader (0.62 against 0.65) and passes now (1.80).

**3. Gap at the map's edge** (the sheet's `wl` in `mesh.rs`).

- Cause: `wl` returned the cell's own level for an off-map neighbour, so the sheet stayed flat to the map's edge, while the land beside it bevelled down C. That left an open triangle, with nothing under it.
- Fix: an off-map neighbour counts as level only where `beyond` has water there. Otherwise the surface bevels down the edge as the land does, and the edge face starts at -C.
- Test: `a_cell_at_its_surface_on_the_maps_edge_is_bevelled_as_the_land_beside_it_with_no_gap` (new `corner_pond` map; failed with "surface 0 against land -0.2"). `the_water_meets_the_shore_with_no_ground_under_it_showing` now has the hill pond flat with a `Sea` beyond and bevelled with `Alone`.

**Check:** `tools/watercheck.mjs` part 5f (5e is the wind card's water-under-the-gusts part), on `floor_test` at noon in the calm. Before is the old game (HEAD `80423b7`) built on its own, measured before the rebase; after is the tree rebased onto `bc561f1` (wind enhancements), re-run:

| | WebGPU before | WebGPU after | WebGL 2 before | WebGL 2 after |
|---|---|---|---|---|
| (1) bevel strip light / level part (bar under 0.9) | 1.00 FAIL | 0.79 ok | 0.97 FAIL | 0.74 ok |
| (2) face band, pitch 25 (bar 15) | 33.8 FAIL | 10.8 ok | 37.8 FAIL | 4.7 ok |
| (2) face band, pitch 40 (bar 15) | 3.7 ok | 6.1 ok | 3.8 ok | 6.2 ok |
| (3) seam step (bar 4 px) | 51 FAIL | 0 ok | 52 FAIL | 0 ok |

Before: 45 ok and 3 FAIL on each backend, all in the shore part (then lettered 5e). After, on the rebased tree: 52 ok on both, with the wind part 5e and the shore part 5f passing (`node tools/watercheck.mjs` and `--webgl`, exit 0). Wind's 5e reads, WebGPU / WebGL 2: sea gusts against none 1.82x / 1.80x, lake 2.06x / 2.09x, far lake 1.53x / 1.53x, wave speed with gusts / without 37 / 35 px and 36 / 33 px. The old stripe doesn't show at pitch 40; pitch 25 catches it. The earlier border check (part 5b) still reads 10 apart on the sea seam and 11 on the lake.

**Runs:** `cargo test --workspace` passes on the rebased tree (world 149, render 52, game 163 with 10 ignored). `tools/check.mjs` passed on the fixed build before the rebase (fpsMedian 60, worst gap 17.9 ms) and was not re-run after it. **Frame time** (`tools/perf.mjs only=maps`, best of 3 alternating runs, before to after): on test_meadow (little water) close 3.22 to 3.22 ms, mid 3.19 to 3.21, whole map 3.19 to 3.21, high shadows 3.23 to 3.25, no shadows 3.21 to 3.19. On `floor_test`, a sea-heavy map (70% sea or water, depths 0 to -8 and the Abyss; old is main `bc561f1` built on its own, new is the rebased tree): close 3.00 to 3.01, mid 2.97 to 2.97, whole map 2.97 to 2.95, 50% resolution 2.95 to 2.96, no shadows 2.94 to 2.94, high shadows 2.94 to 2.93, no creatures 2.99 to 2.99. Every scene is within 0.02 ms, which is noise: the 8 extra `cell_at` loads per pixel on the opaque water path cost nothing measurable. (`floor_test` is a watercheck test map, so it was added to the bundle by a scratch copy of `perf.mjs` for this timing.)

**Gotchas:** `watercheck.mjs` uses a fixed debugging port (9503), so two runs at once share one Chrome and fail at random. A `git archive` copy sharing the work's `CARGO_TARGET_DIR` builds the fixed wasm (file times look up to date): give the old build its own target dir. A shared browser profile can serve the other build from the page's offline cache.

**Still open:** the face to deeper water, seen from the deep side, still reads as a straight edge at the cell's border (as every cliff does). 

<!-- checked: bc561f1 + this card's uncommitted work tree | crates/render/src/shader.wgsl, crates/render/src/shore.rs, crates/render/src/scene.rs, crates/world/src/mesh.rs, tools/watercheck.mjs -->

## Update 2026-12-10: no seams, steady ripples near the shore, calm foam, a swash that draws back (adjusts the 2026-12-09 sections below)

Card "Fix water shader". Four things looked wrong at the shore; each is fixed and measured. Where the sections below disagree on the points here, this one is right. Checked against `mesh.rs`, `shader.wgsl`, `shore.rs`, `scene.rs` and `tools/watercheck.mjs` in the work tree.

**1. Seams at level-0 water tiles** (`ground_region_surfaced`, `crates/world/src/mesh.rs`).

- Cause: the walls of a water cell right at its surface hung from the bevel of its (removed) land top, 0.22 (`CHAMFER`) below the edge. That left an open slit under the sheet's edge, and through the see-through deeper water it showed the sky, most at corners and steps, where `RIM_OPEN` (colour only) can't hide it. The sheet itself had no holes.
- Fix: for an at-surface cell, the walls take the sheet's own edges for their top (`rim = we`) and the corners round only where the sheet does (`e.round = we.round`). Down to lower dry ground the sheet still bevels to -`CHAMFER`. No shader constant moved.
- Test: `a_cell_at_its_surface_closes_down_to_deeper_water_with_no_slit_under_it` (fails before, passes after).
- Measured, oblique view of a stair of shallows (sky-coloured pixels below the horizon): 294 before, 1 after.
- Not settled: in an artificial probe (sand below 0 on a map with no sea terrain) light-blue patches stayed (505 px). The mesh covers every point, so it is most likely the water colour of a map with no sea terrain, not a seam; not chased, and not a case from the card.

**2. Ripples near the shore** (inland branch of `water()`).

- Cause: the stroke phase `u = dot(pg, go)` used world-grid `pg` while the direction `go` turned toward the shore, so the phase's slope grew with the distance from the world's origin (median 4.6 times `STROKES` at the origin, 225 at +1000 cells): strokes bunched into hairlines on maps far from the middle. The existing check never saw it because its maps sit near the origin.
- Fix: two stroke sets cross-faded over `near` (3 to 5 cells, as before). The wind set keeps its plane phase `ph` (open water is unchanged). The shore set uses the unwobbled shore distance: `ph_shore = -shore_d * STROKES - wind_c.x + fbm(pg * 0.35 + 5.3) * 1.2`, `shore_d = depth + shore_wobble(pg)`. `lines`, `dab`, `broken` and `slope` blend the two. The sea is untouched.
- Twins in `shore.rs`: `STROKES` (pinned by the scene test) and `hash2`, `noise`, `fbm`, `shore_wobble`, `shore_at`. Test `the_ripples_keep_their_spacing_by_a_turning_shore_anywhere_in_the_world`: phase slope over `STROKES`, 3% / 50% / 97%, 1.6 to 5 cells out. Wind set 0.75 / 1.04 / 1.31 at the origin and 0.74 / 1.02 / 1.30 at +1000; shore set 0.71 / 1.01 / 1.28 and 0.73 / 1.00 / 1.25 (target 0.5 to 2).
- Check: `tools/watercheck.mjs` part 5c, new map `ripple_test` (a round lake with an island, at z 12 and at z 192): the share of neighbouring pixels that are a light/dark step apart. Before 10.3% against 19.1% (1.85 times, fail). After 1.9% against 2.3% (1.18 times) on WebGPU and 2.3% against 2.2% (0.93 times) on WebGL 2; the bar is within 25%.

**3. Foam and 4. the swash** (`water()`, `swash()` and helpers).

- Cause of the shaking foam: the inland edge width, the broken line's distance and its gaps all ran on the wind's lap clock (`g.wind_c.y`, 1.0 + 1.3 x wind Hz: 1.26 Hz at the default wind), so the line jumped about 0.24 cell twice a second. The gaps' `along = dot(pg, perp(land))` also sheared far from the origin. Cause of the weak edge: inland reach `0.12 + 0.5 * onshore` (0.12 cell on most shores), a 3.2 s period, and the water's own line never moved.
- Constants (`shader.wgsl`, twins in `shore.rs`, pinned by the scene test): `SWASH_INLAND` = `SWASH_SEA` = 5.0 s (inland was 3.2), `BACKWASH` = 0.4 cell. Inland `swash_reach` = `0.38 + min(1.2 * onshore, 0.5)`, so 0.38 to 0.88 cell (was 0.12 to 0.22 at the default wind); the sea's `0.45 + 0.7 * swell` is unchanged. `swash_front` = `mix(reach * up, -BACKWASH, back)`, smooth over the wrap. Wet sand `0.24 + 0.08 * up` dark (was 0.2), reaching from `reach * 0.5` to `reach + 0.15`.
- Foam: the inland foam lines now run on `swash_cycle` (the swash's own clock): edge width `0.1 + 0.1 * (0.4 + on) * up`, the broken line at `0.6 + 0.12 * sin(cycle * TAU)` cells, its gaps `noise(pg * 1.1 + time * 0.05)` (no shear). The lap clock fed nothing and is gone: `WindClock::lap` is removed and `wind_c.y` is sent as 0.
- Edge: where a beach is on the water's own level (`!deeper`), `ground_color`'s shore branch splits water and land at `swash_edge`, so the water draws back up to `BACKWASH` below its line, showing wet sand, and its foam follows. Not for a cliff down to deeper water.
- Test: `the_swash_goes_up_the_beach_and_draws_back_below_the_line_slowly` (a 4 to 6 s period; reach at least 0.35 on a calm shore and 0.6 with the wind at 0.2 onshore; at or below -0.25 for at least 10% of the cycle; no jump at the wrap).
- Check: `tools/watercheck.mjs` part 5d, east beach of the `water_test` lake, about 7 s over 5 rows, default wind. Before: 1.77 direction changes a second of the outer foam line, waterline moved 0.30 cell, reach 0.30: all three fail. After: 0.28 to 0.55 changes a second (bar 0.8), waterline moved 1.12 cells, reach 1.12 (bars 0.5 and 0.6).
- The card's pixel-XOR foam metric was not used: the browser captures only about every 0.3 s, and at that gap a smoothly moving thin line changes most of its pixels (71% after, 64% before), so it can't tell travel from jitter.

**Runs:** `cargo test --workspace` passes (render 50, world 147). `tools/watercheck.mjs` 44/44 on WebGPU and 44/44 with `--webgl`. The Ground-tool pick part and, once, "the sea rolls in still" failed intermittently in some runs on both builds, before and after, with the mark or the sea's motion missing in every frame: judged harness stalls, not this change. **Frame time** (`tools/perf.mjs only=maps`, three runs, best of each scene, before to after): close 3.72 to 3.69 ms, mid 3.77 to 3.58, whole map 3.58 to 3.70, 50% resolution 3.56 to 3.86, no shadows 3.55 to 3.65, high shadows 3.53 to 3.58, no creatures 3.50 to 3.57; the slowest scene 3.77 against 3.86 ms. Runs were noisy on a shared machine (up to 5.4 ms); no clear cost. An idle back-to-back run would settle it.

**Still open:** the blocky darker patches in deeper water are the stepped floor seen through it, which is right. `tools/check.mjs` was not part of these items (the review item runs it).

<!-- checked: 5d457d2 + this card's uncommitted work tree | crates/render/src/shader.wgsl, crates/render/src/shore.rs, crates/render/src/scene.rs, crates/world/src/mesh.rs, tools/watercheck.mjs -->

## Update 2026-12-09 (later): at-surface cells see-through, bluer depth, painted surface, caustics (supersedes parts of the update below)

Card "Improve water tiles". Water cells right at their surface now show a floor too, the depth tint is bluer, the surface is painted, and the floor gets caustics by day. Where the 2026-12-09 section below disagrees, this section is right; the lines it replaces are listed at the end. Everything here is checked against `shader.wgsl`, `shore.rs`, `scene.rs` and `tools/watercheck.mjs` in the work tree.

**At-surface cells** (`water_top`, `layered`, `bed_through`, `surface_depth` in `shader.wgsl`):

- A water cell at its body's surface has no geometry under its sheet, so it can't go through the see-through pass (nothing would be behind it). It stays in the solid pass (`fs_water`, `fs_water_cut`), and `water_top` works out the same result the absorb/add pair gives: an undrawn `SEABED` bed, lit as a floor is (sun, received shadows, editor dim and grid, fog), seen through `absorb(surface_depth(under), down)`.
- `surface_depth(under) = max(SURFACE_DEPTH, 2 * under)`, `SURFACE_DEPTH = 1.0`, `under` the depth smoothed over the four nearest cells' centres (`depth_under`). At the edge with a cell D levels deeper, `under` is D/2, so the bed is D deep there, as that cell's floor is: no seam. The first target was 0.3; at 0.3 a flat level-0 lake read as mud and its ripples stopped registering (watercheck's "its water moves" 0.0%), so it was raised to 1.
- `layered()` is shared by `water_layer` (the see-through pair), `water_top` and the dry tops the wavering shoreline reaches into (`ground_shaded`; before, those drew opaque old-style water and showed as light-blue squares at a lake's corners).
- The open top of an at-surface cell's face, seen from the see-through pass, is now that cell's floor: `floor_through` returns -1 there (was 0, pure water colour) and `water_layer` shows the bed as `water_top` does.
- Ripples, calm-water glints and sea crests hide the floor as foam does (folded into `shine`), so the surface pattern shows over a clear floor. The land patch, the swash, the lapping lines and the cliff-foot shade still come from `ground_color`, which now takes the same `depth_shade` as the see-through water.

**Depth tint** (twins in `shore.rs`, tested; the scene test checks the shader lines):

- `ABSORB = (0.42, 0.2, 0.05)` (was 0.36, 0.21, 0.07). Straight down, each channel: 1 level `0.657, 0.819, 0.951`; 3 levels `0.284, 0.549, 0.861`; 5 levels `0.061, 0.184, 0.389`; still none from `FLOOR_GONE` = 7.
- `DEEP_TINT = (0.35, 0.45, 0.7)` per channel replaces the scalar `DEEP_DARK` 0.55: as dark overall (luminance 0.45) and bluer. `DEEP_FULL` is still 8.
- Painted bands: `depth_shade` takes `painted_depth(depth, wobble)` with `DEPTH_BANDS = (0.8, 2.2, 4.5, 7.0)`, `BAND_SOFT = 0.35` (each edge's width), `BANDED = 0.7` (the rest smooth) and the edges moved by `shore_wobble x 1.5`. It is 0 at the surface, so the at-surface border and the dry shore tops still match. The floor still fades by the true depth (`absorb`).

**Painted surface** (`water()`, `layered()`):

- Shore-distance colour in 3 soft washes (`washes()`, 70% banded). The fallback sea colours `SEA_SHALLOW`/`SEA_DEEP` are the designer's `#7fd0c8` / `#1f5f9e`.
- Inland ripples as long soft strokes (`STROKES` 1.25 a cell, threshold 0.80-0.93, broken into strokes about 3 cells long), `STROKE_LIGHT` 1.15 of the shallow colour, a white dab (`DAB` 0.12) along each, strength 0.25 + 0.75 x wind; within 3-5 cells of the shore they turn to run along it.
- Foam `PAINT_FOAM` (`#f4fbf6`), cut at `smoothstep(0.45, 0.55)`; inland, an edge line plus a broken line 0.6 cell out moving with the laps. The sea keeps its rolling waves, breaking foam and wash; crests take the stroke colour and dab at 0.3. The beach swash is unchanged (`FOAM`).
- `VEIL` 0.22: a wash of the water's own colour over the floor, as much as the floor shows, so deep water (and the editor's marks on it) isn't dimmed.

**Caustics** (`caustic_web`, `caustics`, `caustic_fade`, `daylight` in `shader.wgsl`; twins `CAUSTIC_LIGHT`, `CAUSTIC_CELL`, `caustic_fade`, `daylight` in `shore.rs`, tested):

- An animated Voronoi-edge web (distance to the second nearest point minus the nearest, 3 x 3 cells, points circling at 0.3 Hz, warped by noise): `CAUSTIC_CELL` 0.9 cell drifting about 0.22 cell/s, plus a layer 1.9 times wider at half strength drifting the other way at about 0.14.
- They multiply `through` (and the undrawn bed) by `1 + caustics`, at most `CAUSTIC_LIGHT` 0.35 more, tinted `CAUSTIC_TINT` (`#e8fff0`). The colour target is `Rgba16Float`, so this brightens. Multiplying lights each floor's own colour (sand, `SEABED`, rock faces, boulders, trunks), is absorbed on the way up, is hidden under foam and strokes, and leaves out the fog's share and the Abyss.
- `caustic_fade(d) = (1 - smoothstep(1, FLOOR_GONE, d))^2`: 1 to a level down, 0.55 at 3, 0.07 at 5, 0 from 7, never more than `floor_visibility`.
- Sun only: times `lit_by_sun` (none in shadow) and `daylight()`. No day/night flag reaches the shader, so `daylight` reads the sun light's colour: `smoothstep(0.6, 1.0, red / blue)` is 1 for the day keys (noon, dawn, morning, dusk, all warm) and 0 for the moon (`0x8fa8ff`) and the twilight's blue.
- Not in the shadow map or the indirect light.

**Measured** (browser, made-up maps, top-down, calm wind, noon; WebGPU and WebGL 2):

- At-surface / -1 border, sea: was (47,117,173) vs (143,146,124), 96 apart in red; after the at-surface item 8 apart; on the final water, 10 apart on WebGPU and 11 on WebGL 2 (lake 2 and 5). `tools/watercheck.mjs` now asserts at most 20 per channel.
- Floor blue/red at 1 / 3 / 5 levels, sea: 0.87 / 1.19 / 1.98 before the card; 1.05 / 1.31 / 2.23 on WebGPU and 1.07 / 1.30 / 2.38 on WebGL 2 at the end (lake 1.14 / 1.46 / 2.58 on both).
- Caustics: on the floor a level down 24.4% (WebGPU) and 15.5% (WebGL 2) of the pixels change between frames 0.4 s apart; where the floor is gone (-8) and on dry grass, 0.0%. At night (`period:23:30`) none show.
- The Abyss stays dark: light 65.0 against 86.7 for the -8 sea beside it (WebGL 2: 64.3 against 94.7).
- `tools/watercheck.mjs` 40/40 on both backends (7 new checks for the above); `tools/check.mjs` passes on both; `cargo test` 420 passed, 0 failed, 10 ignored.

**Frame time** (`tools/perf.mjs only=maps`, test_meadow, 1400 x 900, same machine; each step against the build before it, in its own session, so absolute values differ between steps):

| Step | Backend | Close | Mid | Whole map |
|---|---|---|---|---|
| Painted surface | WebGPU | 3.32 to 3.41 ms | 3.33 to 3.44 | 3.38 to 3.55 |
| Painted surface | WebGL 2 | 3.68 to 3.91 ms | 3.68 to 3.94 | 3.64 to 4.02 |
| Caustics | WebGPU | 3.36 to 3.34 ms | 3.32 to 3.33 | 3.32 to 3.34 |
| Caustics | WebGL 2 | 3.56 to 3.57 ms | 3.60 to 3.65 | 3.73 to 3.68 |

The at-surface item was not timed. test_meadow has little water in view, so these show mostly the cost away from water; a map that is mostly sea was not timed.

**Lines of the 2026-12-09 section below that this replaces:** the `ABSORB` values and the straight-down table; "darkens toward `DEEP_DARK` = 0.55"; "Result per pixel: floor x `absorb` + water colour x (1 - `absorb`)" (now also the veil, the marks and the caustics); "The solid pass now draws only water cells right at their surface ... by `ground_color` as before"; the `water_layer` formula (now `layered`); "Waves, foam, swash and glints are unchanged"; the Rim paragraph's "`floor_through` returns 0 there"; and, in Still not done, "foam still hides the floor below it entirely" (foam and marks still hide it, as intended) and "night was not checked" (caustics checked by night).

<!-- checked: 042ed0c + this card's uncommitted work tree | crates/render/src/shader.wgsl, crates/render/src/shore.rs, crates/render/src/scene.rs, tools/watercheck.mjs -->

## Update 2026-12-09: see-through water that darkens with depth (supersedes the opaque `floor_through` colour below)

The water is now drawn **over what is really there**: floors, boulders and tree trunks under it keep their own lighting, shadows and look, and the water dims them channel by channel, red first, so a floor goes teal, then dark, then is gone. Where the text below says the floor is an unlit flat colour mixed in at `FLOOR_CLEAR`, or that props are hidden, this section is right. Everything here is checked against `shader.wgsl`, `shore.rs` and `scene.rs`.

**Absorption** (`shader.wgsl`, twins in `shore.rs`, tested; a scene test checks the constants and the `absorb` body match):

- `ABSORB = vec3(0.36, 0.21, 0.07)` per level (linear red, green, blue). `absorb(depth, down) = exp(-ABSORB * depth / max(down, 0.5)) * floor_seen(depth)`: Beer-Lambert over the water the view crosses, at most twice the depth, times the old fade, so the floor is still gone from `FLOOR_GONE` = 7. `FLOOR_FULL` is still 3.
- Straight down, each channel: 1 level `0.698, 0.811, 0.932`; 3 levels `0.340, 0.533, 0.811`; 5 levels `0.083, 0.175, 0.352`; 7 levels `0, 0, 0`.
- `FLOOR_CLEAR` is gone. `floor_through` now returns only this transmittance (no floor colour): it ray-marches as before (`FLOOR_STEPS` 10) and returns `absorb` of the depth where the view meets a top or a face. The Abyss and no hit give 0.
- The water's own colour darkens toward `DEEP_DARK` = 0.55 of itself (was 0.6) as `depth_shade` rises, reaching it at `DEEP_FULL` = 8 levels (unchanged), still blended over the four nearest cells (`depth_under`), the Abyss counting as fully deep. The first try (`ABSORB` 0.30, 0.12, 0.07 and `DEEP_FULL` 12) was too weak: measured, band 3 was 0.82-0.85 and band 5 0.58-0.59 of band 1. Brightness is mostly green, and the water's own light replaces the floor's as depth grows, so green and blue absorption rose and the body darkens by 8 levels.
- Result per pixel: floor x `absorb` + water colour x (1 - `absorb`).

**Pipelines** (`scene.rs`, `shader.wgsl`):

- The solid pass now draws only water cells **right at their surface** (`at_surface`; `fs_water`, `fs_water_cut`), by `ground_color` as before, and discards the rest. A water cell's own top that still exists (under its surface) is drawn as `SEABED` with rock faces in `ground_shaded`, so floors read as terrain.
- The see-through draws run in the second pass (`clear_pass`), after the sprites and before the fade draws, twice over the water mesh: `water_absorb_pipeline` (`fs_water_absorb`, blend zero/source colour, so it multiplies what is there by `through`, no depth write) then `water_add_pipeline` (`fs_water_add`, blend one/one, writes depth), each with a `_cut` twin for the cut view. Both go through the warm-up. `water_layer` computes `through = floor_through * (1 - abyss) * (1 - foam)` and `add = (body * (1 - through) + glint) * (1 - fog) + fog colour * fog * (1 - through)`, so the fog is applied once.
- Why not blend in the solid pass: its targets include the `LOOK` uint target, which cannot blend, and per-target blend is not guaranteed on WebGL 2. The surface stays out of the shadow map; it still receives shadows. Waves, foam, swash and glints are unchanged.
- **Rim:** a water cell at its surface has no top and no bevel, so the top `RIM_OPEN` (0.25 level) of its side wall is open; `floor_through` returns 0 there, so the rim reads as water instead of a dark line (this was the one bug found in testing).

**Measured (browser, WebGPU and WebGL 2 agree within a few units):**

- Test map of floors at -1 to -8 under the sea, shot from above. Sand band 3 / band 1 brightness `0.75-0.77`, band 5 / band 1 `0.48-0.51`; teal at band 3 in every view; open water by band 7-8; both boulders and the tree trunk show, dimmed; the tree's shadow lies on the floor; no step at cell edges; the Abyss dark.
- Two views stay above target: the oblique sea view (0.83 / 0.65) and the narrow lake (0.92 / 0.69), because the water's own shallow colour is set by distance to shore, not depth.
- Frame time (`tools/perf.mjs`, whole map, same machine and session, before vs after): final re-check WebGPU 3.80 to 3.89 ms, WebGL 2 4.05 to 4.05 ms (the first run read 3.88 to 3.86 and 4.22 to 4.22 ms; the runs sit near 3.85 ms whatever the scene, so most of it is not the water). `tools/watercheck.mjs`, `tools/check.mjs` and `cargo test --workspace` pass.

**Still not done:** no refraction; a prop under the water is dimmed as if it stood at the floor behind it; ramps and night were not checked; diving and swimming still assume the surface is at 0; foam still hides the floor below it entirely. Fallback B (light the floor found by `floor_through`) was not needed.

<!-- checked: HEAD | crates/render/src/shader.wgsl, crates/render/src/shore.rs, crates/render/src/scene.rs -->

## Update: water is now a surface (supersedes the technique below)

The shading-inside-the-ground technique below was replaced. Water is now its own mesh, drawn opaque in the main pass, never in the shadow-map pass (it still receives the sun's shadows). Where the text below disagrees with this section, this section is right. What changed:

- **Bodies and surfaces** (`crates/world/src/water.rs`, `WorldMap::water_surfaces`): a body is a 4-connected group of water cells. Its surface is the lowest level among its edge cells (a cell with a non-water 4-neighbour; the map's edge doesn't count), or its highest level if it has none; a surface below 0 is raised to 0. Dry cells below 0 and the Abyss stay under the sea at 0. A water cell's own level is its floor; depth is surface minus level, and cells above the surface are dry bank. Map files are unchanged.
- **Mesh** (`crates/world/src/mesh.rs`): one flat quad per cell under the surface, at the surface height, following the cells exactly. A water cell at its surface loses its ground top (the surface takes its place); deeper cells keep their floor as ground. Stream (`crates/game/src/mapedit/stream.rs`) redraws every square of a body whose surface moved.
- **Render** (`scene.rs`, `shader.wgsl`, `shore.rs`): `water_pipeline` and `water_cut_pipeline` draw the surface just before the ground. `floor_through` walks the view ray down from the surface (10 steps, at most `FLOOR_GONE` levels) to the first top or face: a dry top shows as terrain, a face as rock, a water cell's floor and the Abyss show nothing. How much shows is `floor_seen(depth)` with `FLOOR_FULL` 1, `FLOOR_GONE` 5 and `FLOOR_CLEAR` 0.8. New depth tint: `depth_shade` = smoothstep(0, `DEEP_FULL` = 8, depth) moves the colour toward `DEEP_DARK` (0.6) of its deep colour; depth is blended over the four nearest cells so cell edges show no step. The Abyss counts as fully deep. Rust twins `DEEP_FULL` and `depth_shade` are in `shore.rs`, tested.
- **Gone:** `ground_shaded` no longer mixes water over ground below y = 0; the floor is plain ground. The Abyss top at `hole_foot` stays.
- **Kept:** waves, ripples, foam and swash read the shore field as before; a water cell right at its surface is drawn by `ground_color` as before.
- **Limits:** no refraction; props and actors under the surface are hidden. A sea running off the map's edge has no closing side. Diving and swimming still assume the surface is at 0 (follow-up). WebGL 2 frame time was not measured.

## Update 2026-12-08: underwater floors to 5-6 levels (findings and target)

**Built (checked against the code).** `FLOOR_FULL = 3.0` and `FLOOR_GONE = 7.0` in `shader.wgsl` and `shore.rs`; `FLOOR_CLEAR` 0.8, `DEEP_FULL` 8, `DEEP_DARK` 0.6 and `FLOOR_STEPS` 10 unchanged; `floor_through` shows a water cell's top as `SEABED` and its face as rock, at `floor_seen`; the Abyss stays bottomless. This supersedes the "`FLOOR_FULL` 1, `FLOOR_GONE` 5" and "a water cell's floor shows nothing" lines of the first update and of the Technique section below, which describe the earlier design. Tested in the running game (WebGPU): floors clear to 5, faint at 6, gone from 7, no step at cell edges, frame time 3.45 ms against 3.40 ms. WebGL 2 not measured. The "Before" tables below are the state before this change.

Card "Water shader should show underwater tiles up to a certain depth (~5-6)". Measured on a built site (`trunk build --release` at 52127cf, WebGPU in Chrome, noon, no clouds' shadows, toon colour steps off) with a made-up 40 x 30 map: a grass shore at x 0-3 and a grass row at z 14, both at level 0; bands of floor cells along x at depths 1, 2, 3, 4, 5, 6 and 8 (x 4-8, 9-13, 14-18, 19-23, 24-28, 29-33, 34-39); sand floors at z 0-13, ocean-terrain floors at z 15-29. All of it is under the sea at level 0. The camera looked straight down (pitch 89), at 55 and at 35. Screenshots and the script are in the work session's room folder, not in the repository.

**Today (before).** Colour at the middle of each band, straight down (sRGB, averaged over 13 x 13 px; the 55 and 35 pitch views agree):

| depth | sand floor | ocean-terrain floor | `floor_seen` (FLOOR_FULL 1, FLOOR_GONE 5) |
|---|---|---|---|
| 1 | 202,195,160 (sand) | 69,145,182 (water) | 1.00 |
| 2 | 197,185,160 (sand) | 35,100,162 (water) | 0.84 |
| 3 | 165,163,163 (grey: half sand, half water) | 60,131,174 (water) | 0.50 |
| 4 | 97,115,150 (blue-grey, a trace of sand) | 46,114,162 (water) | 0.16 |
| 5 | 58,96,149 (water) | 24,79,137 (water) | 0 |
| 6 | 48,88,141 (water) | 52,121,159 (water) | 0 |
| 8 | 37,81,133 (water) | 20,72,127 (water) | 0 |

1. **A dry floor already shows, but only to about 3 levels.** It reads as sand at 1 and 2, turns grey at 3, leaves a trace at 4 and is gone from 5: the `floor_seen` curve exactly. Bands 5, 6 and 8 look the same apart from a slight darkening (`depth_shade`).
2. **A water-terrain floor never shows.** `floor_through` returns no floor when the view meets a water cell's top or face (`if (water_kind(c.x) > 0) { return u; }`, `shader.wgsl` ~1346). That holds at every depth, from 1 down, so a deep lake or a sea painted with water terrain is plain water colour everywhere. The ocean-terrain half's colour differences come from the wave pattern, not the depth. A raised lake (water cells under a surface above 0) goes through the same branch, so it behaves the same way. It was not shot separately.
3. **The depth tint does not hide the floor.** In `water()` the colour darkens toward `c1 * DEEP_DARK` by `depth_shade` *before* the floor is mixed in at `vis * FLOOR_CLEAR`. Where the floor shows, how much shows depends on `floor_seen` alone. The tint only darkens the water part (sand band 5 vs 8: 58,96,149 vs 37,81,133).
4. WebGL 2 was not shot (the run used WebGPU).

**Target (for the constants item and the water-floor item).**

- **Fade:** `FLOOR_FULL = 3.0`, `FLOOR_GONE = 7.0` (were 1 and 5), in `shader.wgsl` and `shore.rs` alike. `floor_seen` then gives 1.0 at depths 1-3, 0.84 at 4, 0.50 at 5, 0.16 at 6 and 0 from 7. The floor is fully seen to 3, still clearly there at 5, faint at 6 and gone at 7: the card's ~5-6. `FLOOR_CLEAR` stays 0.8.
- **Ray reach:** `floor_through`'s stride already scales with `FLOOR_GONE` (`FLOOR_GONE * lh / down / FLOOR_STEPS`), so the ray reaches 7 levels with no other change. That is 0.7 levels a step instead of 0.5. A top's hit point is exact (it solves for `t`), so keep `FLOOR_STEPS = 10`. Raise it to 14 only if the tester sees a face or ledge missed at 5-6.
- **Depth tint:** leave `DEEP_FULL = 8` and `DEEP_DARK = 0.6` as they are, and keep the order (tint, then floor), so the tint never hides the floor (finding 3). The falling `floor_seen` is what makes a deeper floor read as deeper.
- **Water-terrain floor colour:** the terrain's palette row 3 (its `side`: ocean `#4f6f80`, water `#5b7d8f`) is grey-blue, too close to the water itself: at 0.8 it would read as the murky grey of today's band 3. Use a fixed seabed for a water cell's **top** instead: a shader constant `SEABED` = `to_linear(#a89a78)` (sandy silt, a little darker and greyer than the `sand` terrain's `#ecd9a1`), varied by `0.85 + 0.3 * fbm(pg * 0.5)` so it reads as ground rather than a flat fill. Its **face** (a step between two water cells) shows `to_linear(pal(t, 3).rgb) * 0.8`, as a dry face shows its rock. Visibility is the same `floor_seen((w.y - hit.y) / lh)` as a dry floor. The Abyss stays bottomless (its early return is kept). There's no Rust twin: the colour is the shader's alone.
- **Acceptance (the tester's matrix, same map):** sand bands 1-3 read as sand; band 5 is visibly sand-tinted, about halfway between band 3 and the open water; band 6 has a trace; bands 7+ (8 here) look like open water. The ocean-terrain half follows the same steps with the seabed colour. There's no hard line at the band edges or between surface quads, and nothing changes for a water cell right at its surface (`ground_color` path).

## Question

Cells can now sit below 0 (down to -20) and there is an Abyss cell with no floor (docs/research/negative-elevation.md, F-175). The sea has to be drawn over that floor so the ground shows through down to about 5 levels and is gone deeper, the Abyss reads as bottomless dark water, and the shore effect (colour by shore distance, waves, foam, swash) keeps working on WebGL 2 without a costly extra pass. Where does the surface sit, how does the shader learn the floor, which technique, and how do we know it works?

## Answer in one paragraph

Water today is not a surface at all: it is a terrain painted on a cell's top, at that cell's own level, and its "depth" is faked from the distance to land. The data has no water surface for a floor cell to sit under (F-176 says as much), so the rule has to be made: **sea level is fixed at level 0 (y = 0)**; every cell below 0 (and every Abyss cell) is under that sea, wherever it is; water terrain at level 0 and above behaves exactly as today (an inland lake at level 5 keeps its own surface, so a map with only levels 0-9 renders as before). The floor needs no new geometry and no extra pass: the ground mesh of a cell at -3 is already there at y = -3 x level_height, so `fs_ground` shades every ground fragment whose world y is below 0 *as seen through water*: depth d = -y / level_height (`g.world.z` is already the level height), floor weight `vis = 1 - smoothstep(1, 5, d)` (full at d <= 1, gone at d >= 5), blended into the water body colour before the foam goes on. The floor terrain is the cell's own terrain from the cells texture (r: terrain, g: signed level; both already there since F-175), cliff faces under the waterline are tinted by the same rule so a beach next to deep floor meets the water exactly at y = 0, and the one missing piece of geometry is the Abyss: it currently has no top, so it would show the clear colour; it needs a flat top. *As built, that top is at `hole_foot` (where the neighbours' faces stop), not at y = 0: see Abyss below.* The CPU side needs three small changes: the shore field must count cells below 0 as water (and compare their *surface* level, `max(level, 0)`), a "sea terrain" must be chosen for those cells (carried in the shore texture's existing fourth channel), and the Abyss top. Cost: ALU only on submerged fragments, zero extra fetches (the dry vote reuses the four cells already loaded), no extra pass.

## Findings

1. **Today's water is a terrain on a cell's top.** `fs_ground` calls `ground_color` for tops and bevels (`rocky < 0.999`); in it, `water_kind(t)` (palette row 2, blue: 0 none, 1 inland, 2 oceanic) over the four nearest cells decides `wt`; if water and (no land among the four, or the shore field says `d < 0`) it calls `water(kind, wt, pg, min(d, 0), land)` and the cell top itself is just geometry at the cell's level. `water()`'s colour is `mix(c2 * 0.9, c1, smoothstep(0, 2.2 or 4.5, depth))` with `depth = max(-d, 0)`, `d` from `shore_at` (distance to land, texture `shore`, binding 4); oceans darken again from 5 to 16 cells. So "depth" is the distance from land in cells, never a floor. Foam, wave crests, wave slope and the swash up a beach all read `d` and `land` only. <!-- checked: f435b16 | crates/render/src/shader.wgsl -->

2. **The shader already knows each cell's terrain and signed level.** The `cells` texture is `[terrain, level as u8, focus, 255]` per cell (ring of one cell round the map); `cell_at` sign-extends the level (`shader.wgsl:563-568`, done by F-175). The floor's terrain and depth are therefore available at no cost; `pal(t, 0/1)` gives its two colours, `terrain_shade(t, pg, ..)` / `vote(ts, f, pg, true)` its drawn look (pattern, borders), as the dry branch of `ground_color` already does. <!-- checked: f435b16 | crates/render/src/shader.wgsl, crates/world/src/mesh.rs -->

3. **The fragment knows its own height.** `fs_ground` has `i.world` (y in world units) and `g.world.z` is the level height. So depth below sea level is `-i.world.y / g.world.z` for tops, bevels and cliff faces alike (a face is part of the same shader; its `rocky` weight draws the rock colour of the higher cell). No vertex data is needed. <!-- checked: f435b16 | crates/render/src/shader.wgsl -->

4. **Level equality is the shore rule, and it breaks at the sea.** `shore_texels` treats a cell as wet only if its terrain has a water kind, and a land cell learns which water it is near only from water cells with the *same level byte* (`shore.rs:56-57,99`); `shore_window` (the incremental update) invalidates on a level or wet change (`shore.rs:138`). A beach at level 0 next to a floor cell at -1 would see no water, no swash, no foam. The shore field texture is `Rgba32Float` (`scene.rs` `field_texture`), a = "water terrain + 1". <!-- checked: f435b16 | crates/render/src/shore.rs, crates/render/src/scene.rs -->

5. **The ground mesh has what a submerged floor needs and lacks what the Abyss needs.** `ground_region_all` emits a top at `l * level_height` for each cell with `ground_at` (`mesh.rs:1408,1466`); for the Abyss `level` is None, nothing is emitted (`continue`) and neighbours' faces stop at `hole_foot`, 4 levels under the lowest ground (`mesh.rs:730-745,1437-1440`). Water terrain cells are flat (`flat` closure, `mesh.rs:1411`). So an Abyss cell shows whatever is behind the world (clear colour) unless something is drawn there. <!-- checked: f435b16 | crates/world/src/mesh.rs -->

6. **Where the data says nothing about the sea.** F-176's design note: "The data has no water surface (water is a terrain on a cell), so where the sea is drawn is the water card's call." Painting at a negative level is never refused and never adds water (docs/research/ocean-floor-editing.md). So whatever sits below 0 must get its water from a rule, not from data. <!-- checked: f435b16 | docs/research/negative-elevation.md -->

7. **Inference on cost.** The ground fragment already does four `cell_at` loads plus four bilinear `shore_at` loads and, near water, `vote`; a submerged fragment needs the same loads (the floor's dry vote reuses `ts`). The only new work is a few ALU operations per fragment with y < 0, and `vis == 0` (d >= 5) skips the floor entirely. No new texture, no extra render pass, nothing depth-dependent like a copy of the scene (which WebGL 2 would make a second pass). Not measured: no shell was available to build or run.

## Decisions

**Where the surface sits.** Sea level is level 0, a constant (`SEA_LEVEL = 0` in levels, y = 0). Rejected: "the level of the nearest land" (a floor cell next to a cliff at level 3 would put the sea on the cliff top, and the surface would change from cell to cell with no way for a mapper to predict it) and a per-map setting (more to author, none of the cards ask for it; it can be added later as `Settings.sea_level` without changing the technique, the shader would read it from a uniform instead of 0). Consequences: (a) every cell with level < 0, and every Abyss cell, is under the sea; (b) a water-terrain cell at level >= 0 keeps its own surface at its own level, so lakes on plateaus and all existing maps are unchanged; (c) a water-terrain cell at level < 0 is treated as submerged floor with the *water* terrain's colour as its floor (nothing to show): mappers paint sand or rock at -3, not water. Note for F-176's wording: "painting a negative elevation under a water surface" should read "painting a negative elevation: the sea at level 0 covers it".

**How the shader learns the floor.** From the existing cells texture (own terrain = floor terrain, signed level = floor depth) and `i.world.y`. Add one thing: which water terrain colours the sea over negative cells (they hold a floor terrain, not a water one). Compute it on the CPU, once per map: the terrain of the most common oceanic water cell in the map (kind 2), else the most common water cell, else none (then the shader uses a fixed deep blue). Carry it in the shore texture's `a` for every submerged cell (as `sea + 1`, the same meaning as today for water cells), so the shader's `cell_water(c)` is: terrain `t` if `water_kind(t) > 0`, else `shore.a - 1` when the level is below 0, else -1. No new texture or uniform.

**Technique (recommended, WebGL 2 safe).** Submerge shading inside `fs_ground`, as in finding 3:

- `d = max(-i.world.y, 0) / g.world.z` (levels); `vis = 1 - smoothstep(FLOOR_FULL, FLOOR_GONE, d)` with `FLOOR_FULL = 1.0`, `FLOOR_GONE = 5.0` (WGSL consts, mirrored by a Rust `floor_visibility(d)` in `shore.rs` for tests, as the shader's constants are elsewhere).
- When `d > 0` the fragment is under water: the "water" is `water(kind_of_sea, sea, pg, d_shore, land)` as for a water cell, with the floor's colour (the existing dry path: `vote(ts, f, pg, true)` + `voted_shade`, or its rock colour on a face) mixed into its body colour by `vis` *before* waves darken it and the foam goes on, so waves and foam read as on the surface and are drawn over the floor. Add the floor and `vis` as two parameters of `water()` (`floor: vec3, vis: f32`, `vis = 0` for all existing callers: identical output).
- A cliff face crosses y = 0 at the cell edge, so the waterline between a level-0 beach and deeper floor is exact and straight: rock above, the face tinted below; no mesh needed for the surface.
- Surface and shore rules: in `shore_texels`, `wet(i)` is water terrain **or** level < 0 (incl. Abyss), and the level compared is the surface level `max(level as i8, 0)`, so a beach at 0 sees the sea at -1 as water on its level and keeps its swash, `near()` and foam. `shore_window` must treat any level change below 0 as a wet change (it already invalidates on `a[1] != b[1]`). The shore field's `d` then plays its present role (waves, foam, swash, wobble edge) for every submerged cell. In `ground_color` replace `water_kind(tv[k]) > 0` by `cell_water(...)` and the level-equality vote `c.y == own.y` by the same surface level.
- The fake colour-by-shore-distance (`mix(c2 * 0.9, c1, smoothstep(0, ..., depth))`) stays: it is the body colour the floor fades *into*, so deep water goes to `c2` as today. A map without negative levels never has `d > 0`, so it renders as before (`vis = 0`, same `cell_water` result).

**Alternative rejected: a translucent surface over a drawn floor.** A quad at y = 0 over every submerged cell with alpha by depth, floor drawn opaque below. It needs the depth to be known per pixel (the surface's alpha depends on how far the floor is under it, i.e. a per-vertex guess or a depth read), blending order against props and the walker (there is a fade pipeline with a separate depth pass, `fade_depth_pipeline` + `fade_pipeline`, `scene.rs:1305`, which doubles the geometry's draw), a second mesh for every sea cell (the whole ocean, up to 256 x 256 cells a map), and on WebGL 2 no depth-texture read for refraction without another pass. Its only advantage is real parallax and objects seen through it. Cost is high and the analytic one gives the same top-down look.

**Abyss.** A cell with level -128 gets nothing but sea: no floor colour at all (`vis = 0`), the body colour pushed to a dark gradient (e.g. `c2 * 0.35`, deeper at the middle of the hole than at its rim, but never lighter than the floor-faded shallows next to it), waves, glints and foam from `water()` as for any sea cell. To have something to draw, `ground_region_all` emits for each Abyss cell a flat top at `hole_foot`, the depth where the neighbours' faces already stop (it used to `continue`; the mesh test `ground_below_0_stands_on_its_level_and_the_abyss_has_no_floor` now expects one upward quad per cell at the foot and no rock; `ground_steps`/walking stay as they are because they use `ground_at`, not the mesh). *The first version of this note proposed a quad at y = 0. It was dropped because the ground's tops are drawn into the sun's shadow map, so a quad at sea level would cast a shadow, several cells wide next to a -5 or -10 floor, onto the open sea beside it. A top at `hole_foot` closes the pit with nothing above any floor.* The neighbours' faces going down into the pit are shaded as water by the shader (dark by map position, so they look the same from any angle) and no rock shows on them; `far_region` drops Abyss corners to the same foot. Seam rule: no bright line where an Abyss cell meets a floor cell, because the transition is the same `vis`: next to an Abyss cell the floor cell is at its own depth and fades by its own d, and the Abyss cell is at `vis = 0`; blend the Abyss darkness over half a cell from its rim using the cells texture (an Abyss neighbour among the four nearest cells counts as a fraction, like the vote's weights) so there is no hard edge.

**Existing look kept.** Waves, crests, wave slope, breaking foam and the swash read `d`, `land`, `depth` from the shore field, which now also covers submerged cells; only the colour under them changes. Wind and night: the floor colour goes through the same lighting and `fog` as the water (it is mixed before `lit`), so night darkens it with the sea.

**Known limits (state them to mappers).** No refraction or parallax. Props, characters, creatures and trees standing on a floor cell are drawn by `fs_map*` and are *not* tinted by depth (a prop at -4 shows in full colour); a follow-up can apply the same `vis` to `shade_map` if the diving card needs it (it would need a sea colour: a uniform or a read of the palette). Cliff coasts whose land is above level 0 get no foam at the waterline unless added: the optional stretch is a foam band where a `rocky > 0.999` fragment has `|y| < 0.1 * level_height`.

## Acceptance criteria

1. A map with only levels 0-9: every committed map renders identically (pixel diff within noise) before and after; `tools/watercheck.mjs`, `terraincheck.mjs` and `frames.mjs` pass.
2. Floor cell at -1 next to level-0 land: floor terrain clearly visible through the water, waves and foam on top, shore swash on the beach unchanged.
3. Steps -1, -2, -3, -4, -5, -6, -10 from a beach: floor visibility falls smoothly, about full at d <= 1, nothing of it at -5 (identical to -6 and -10 within noise).
4. Abyss patch: dark, no floor colour, no terrain pattern, surface motion and foam still there; no hard bright line at its edge with a -1 or a -5 cell.
5. A cliff coast (land at 3, floor at -3): the face is rock above y = 0 and tinted below, with a straight waterline.
6. Inland lake on a plateau at level 5 unchanged; a lake whose cells are negative gets the sea.
7. Frame time within a few percent of before on WebGL 2 (`tools/perf.mjs`), WebGPU and day and night.
8. Rust tests: `floor_visibility` (1 -> 1, 5 -> 0, monotonic), `shore_texels` with a negative-level cell wet and compared at surface level (a beach at 0 near a -1 cell knows its water), the sea-terrain choice, `shore_window` invalidating on a change under 0, the Abyss top at `hole_foot` in `ground_region_all`, and the old `shore.rs` tests unchanged.

Screenshots to take (same camera, day and night, WebGL 2 and WebGPU): shallow 1, 3, 5, 6 and 10, the Abyss patch, a beach, a cliff coast, an inland lake, each before (baseline) and after.

## Uncertainties

- **No screenshots and no numbers yet.** This session has no shell: the two "before" coast screenshots asked for were not taken, and nothing was built or run. To take them from a clean checkout: build the site (Trunk, as `tools/cloudflare-build.sh`), then `node tools/watercheck.mjs` (writes `screenshots/water-*.png` on its made-up sea coast) and `node tools/shot.mjs "<state commands>" wait=8000 out=screenshots/before-coast.png`; the state command that opens a given map was not looked up. Frame times: `node tools/perf.mjs`. Whoever has a shell should take these before the shader item starts and keep them in the room.
- Whether the most common oceanic terrain is the right "sea" for maps with several waters; a map with none (a floor, no water terrain anywhere) falls back to a fixed blue: confirm with the art owner.
- The incremental editor update (`shore_window`, `scene.rs` set_world_ground) and whether the editor's overlay shows floors correctly through the sea (editor focus dimming already multiplies `col`).
- Whether `i.world.y` on bevels near the waterline gives a visible stepped edge where `vis` crosses zero; the smoothstep should hide it, to confirm by eye.
- *Settled:* the Abyss top changes F-175's "an Abyss has no top mesh". It was built at `hole_foot`, not y = 0 (shadow reason above), and the pit walls read as dark water with wave streaks running vertically.

## Recommendations

1. Shader item: add `SEA` constants, `cell_water`, surface-level equality, `water(.., floor, vis)` and the submerge step in `fs_ground`; keep `vis = 0` paths byte-identical for maps without negatives.
2. `shore.rs`: wet = water terrain or level < 0, surface-level comparison, `sea` terrain into `a`, `floor_visibility` helper and tests; `scene.rs`: pass the sea terrain (or compute it inside `shore_texels` from the kinds slice: no new parameter if it uses the cells it already has).
3. Abyss item: the flat top at `hole_foot` in `ground_region_all` (update the F-175 test), the dark gradient and the half-cell blend at its rim in the shader.
4. Ask F-176's engineer to word the editor hint as "the sea at level 0 covers it" and to keep floor terrains non-water.
5. Follow-ups, not in this card: tint props and actors under water (for diving, F-177), foam on cliff waterlines, optional `Settings.sea_level`.
6. Tester: take the before shots first (finding in Uncertainties), then the matrix in the acceptance criteria.

<!-- checked: f435b16 | crates/render/src/shader.wgsl, crates/render/src/shore.rs, crates/render/src/scene.rs, crates/world/src/mesh.rs -->
