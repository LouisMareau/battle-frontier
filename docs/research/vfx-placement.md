# Placing VFX systems in the world, at a point or over an area

Date: 2026-12-17. First version (card "Placing VFX systems in the world, at a point or over an area", design item st_88649d35). Read at `afa5613` plus the work folder (no code changed by this note). Nothing was built or run: every statement about behaviour is read from the code, and the few that are not are in Uncertainties.

## Question

The user wants to put a VFX system on a map from the map editor (pick, place, move, delete, undo, see it play, saved in the map), a system that **loops unless its own parameters say otherwise**, and a **placement type in the system's core parameters**: `point` (as the map's `vfx` list plays today) or `area` (the placed instance covers a rect whose size is set where it is placed, and the system says how its particles spread over it: random, grid, and the like). What are the exact data, runtime and editor rules, so that four code slices, a check and the docs can be built without anyone guessing, and so that the committed one-shots, `test_meadow`, `stone_well` and every golden fixture stay as they are?

## Answer in one paragraph

Keep `loop` exactly as it is in the file (default false, skipped when false) and make only `new_vfx` start a *new* system with `looping: true` and `duration: 2.0`; nothing migrates and every committed file writes back byte for byte. Add `placement` (`"point"` default, skipped; or `"area"`) and an `area` block (`distribute` random | grid | jittered | edge, `spacing`, `jitter`, a default `size` `[w, d]` in cells) to `VfxSystem`, and `size: [w, d]` to `MapVfx` (skipped when unwritten, so `test_meadow` writes back as now). At run time an area is **a rect in the anchor's frame centred on the anchor** (axis-aligned to the map for a map entry, turned with a prop or clip); `Instance` holds the resolved size, and `initial_position` adds a **base point drawn with the particle's own dice** (only for an area instance, so a point instance draws nothing new and is bit-identical) to the existing offset and shape draw; the base point's height follows the map's ground (`Reads.ground`, relative to the ground at the centre, so `lift` still means what it means) and is level on the battle stage. Bounds grow by the half size, reach is measured to the nearest point of the rect, the GPU path is untouched because `GpuSpawn.position` is the CPU's. In the editor add an **eleventh tool, "Effects"** (clicked, no key; the Zones precedent for a ground area), not a row in Place; every change goes through `checkpoint()`, and `placed_vfx_stale` is set in `everything_changed()` so undo and redo re-spawn the right systems. `meadow_fireflies` is not touched in this card.

## Findings

1. **Loop today.** `VfxSystem.looping` is serialised as `loop`, `skip_serializing_if = "is_default"`, default false (`crates/content/src/vfx.rs` l.79). The runtime loops only when `looping && duration > 0` (`Program::loop_steps`, `crates/world/src/vfx_sim.rs` l.880), so `"loop": true` with `"duration": 0` is already "until stopped, no restart" (the meadow fireflies are exactly that). A map entry's doc says "one that doesn't loop plays once" (`crates/content/src/model.rs` l.2279-2282). `new_vfx` builds `VfxSystem { id, name, duration: 2.0, ..Default::default() }` (`crates/game/src/mapedit/vfx_save.rs` l.61). <!-- checked: afa5613+work | crates/content/src/vfx.rs, crates/world/src/vfx_sim.rs, crates/content/src/model.rs, crates/game/src/mapedit/vfx_save.rs -->

2. **Where a placed system's position comes from.** `world::vfx_places::places` turns each `MapVfx` into `PlacedVfx { system, at, forward: Z, params }` with `at.y = ground_at(floor x, floor z) * level_height + lift` (`crates/world/src/vfx_places.rs` l.26-32); the editor spawns them with seed `1 << 32 + index` and `Anchor { at, forward }` and re-spawns the whole list only when `places != placed_vfx.0` (`crates/game/src/mapedit/vfx.rs` l.67-97). So today a *move* would stop and restart everything (the list changed), and deleting entry *i* shifts the seeds of every later entry. `placed_vfx.1` is the list of keys of the plays that succeeded, so it can be shorter than `places` when `Effects::play` refuses (too many playing, no such system). <!-- checked: afa5613+work | crates/world/src/vfx_places.rs, crates/game/src/mapedit/vfx.rs -->

3. **Why an area is a base point, not a new shape.** A particle's spawn runs the lane's modules with the particle's own dice (`ps.dice[i]`, `particle_op`), and `initial_position` writes `ps.position[i] = offset + at` where `at` is the shape draw (`vfx_sim.rs` l.2452-2470). Positions are kept in the anchor's frame (x right, y up, z forward), so a particle moves with its anchor (`Anchor`, l.1103; `Frame`, l.1142). `Reads` already carries the anchor's `Frame` and the `Ground` of the step (l.2327-2346), and the GPU path spawns on the CPU (`GpuSpawn { position, ... }`, l.1511) and only updates on the GPU. So the base point can be drawn where `initial_position` runs, from data the spawn already has, and neither `set_gpu`, `particles_gpu.rs` nor the WGSL has to know about it. The fireflies' 16 by 2 by 16 `box` is the same idea baked into one emitter (`content/data/vfx/meadow_fireflies.json`; docs/vfx.md l.685). <!-- checked: afa5613+work | crates/world/src/vfx_sim.rs, content/data/vfx/meadow_fireflies.json -->

4. **Bounds and reach.** `Instance::bounds()` returns the record's box at the anchor, rotated by the frame (`vfx_sim.rs` l.1846); the draw culls on it (`crates/game/src/vfx_draw.rs` l.68; the preview reads it too, `vfx_preview.rs` l.350). `in_reach()` is `(anchor.at - focus).length() <= max_distance` (l.1876), called by `Effects::advance` (l.2776). A wide area measured from its centre would go dormant while the camera looks at its edge, so reach must be measured to the rect. The existing test pins `bounds()` and `in_reach` for a point (`crates/world/tests/vfx_sim.rs` l.1433-1435): it must stay as written. <!-- checked: afa5613+work | crates/world/src/vfx_sim.rs, crates/game/src/vfx_draw.rs, crates/game/src/mapedit/vfx_preview.rs, crates/world/tests/vfx_sim.rs -->

5. **Editor constraints.** `Tool::ALL` has ten entries on ten digit keys (`crates/game/src/mapedit.rs` l.145-170, l.3156); the toolbar tooltip prints `n · help` with `n` the entry's position + 1 (l.2566-2567), so an eleventh would show "11" as a key that does not exist and must be special-cased. Select picks props and buildings only (l.3464). Zones has its own selection (`zone_sel`), panel (`zones_panel`, l.2645) and ground quads: the precedent for an area on the ground. Undo and redo swap the whole map (`checkpoint` l.1424, `undo` l.1461, `redo` l.1470); `keep_selection` clamps the other tools' selections (l.1442-1458); `everything_changed()` (l.1413) sets the `need_*` flags but **not** `placed_vfx_stale` (set only at l.1327 and l.1407, map load and the like), so after an undo the map's and the props' systems would go on playing the old list. Setting it in `everything_changed()` is cheap, because `spawn_placed_vfx` compares the new list with the old one and returns when nothing changed, and it also fixes the same stale state for a prop's `vfx` after an undo of a prop. <!-- checked: afa5613+work | crates/game/src/mapedit.rs -->

6. **Page commands and hooks.** `vfx:<id>[@x,z][&Name=value]` and `vfx:off` are in `crates/game/src/app.rs` l.1095-1111 (parsed by `vfx_draw::command`); the page reads the hook `vfxplaced` (set at `mapedit/vfx.rs` l.75 and l.95) and `vfx` (the count of playing systems, `mapedit.rs` l.1957). `platform::set_hook(name, value)` is how a hook is made. <!-- checked: afa5613+work | crates/game/src/app.rs, crates/game/src/mapedit/vfx.rs, crates/game/src/mapedit.rs -->

7. **Content checks today.** A system's lines are in `VfxSystem::problems` (`vfx.rs` l.1483: `duration {} s: 0 to 60`, `bounds: extent {:?}: over 0 on every side`); a map entry's in `crates/content/src/lib.rs` l.1708-1714 (no such system, a parameter the system lacks, `at {:?}, off the map`). `PropVfx` is checked elsewhere and is out of scope. Unknown keys in a system survive in `extra` (l.108), so a file that already had an unrelated `placement` key would be re-read as the new field: none of the committed files has one (the pinned test would show it). <!-- checked: afa5613+work | crates/content/src/vfx.rs, crates/content/src/lib.rs -->

8. **Pins that bound the design.** `crates/content/tests/vfx_samples.rs` (the four systems, five emitters, `test_meadow`'s and `stone_well`'s lists byte for byte), `crates/world/tests/vfx_samples.rs` (where `test_meadow` places them), `map_solver_lists.rs` (every committed map's bytes), the golden, fuzz and bench fixtures in `crates/world/tests/`, and `tools/vfxcheck.mjs`'s thresholds (vault note *VFX check lock-in before and after*). Everything below is arranged so that none of them is edited. <!-- checked: afa5613+work | crates/content/tests/vfx_samples.rs, crates/world/tests/vfx_samples.rs -->

## Decisions

### D1. Loop by default

- `loop` stays a plain bool, default false, skipped when false. The committed `glow_flash` and `glow_dance` (one-shots, no `loop` key) are read as false and played once, exactly as now; the fireflies keep their `"loop": true`. No migration, no rewrite of any file. This also keeps `the_committed_systems_and_emitters_are_pinned` untouched.
- A file's meaning is therefore "no `loop` key = once". The new default lives where a system is *made*: `new_vfx` starts with `looping: true` and **`duration: 2.0`** (a 2 s loop). Why 2.0 and not 0: a loop only restarts when `duration > 0` (`loop_steps`), so with 0 "loop" would be inert and a burst scheduled at a time could never fire again; 2.0 also keeps the documented "two seconds long" of New and its tests. The author sets 0 for an ambience whose emitters run unbounded (as the fireflies do).
- A non-looping system placed by a map entry, a prop entry, `vfx:` or a clip **plays once**, as now (`MapVfx` doc, `model.rs` l.2282). The tool shows a one-shot as "plays once" in its list so it is not a surprise that it ends; nothing re-triggers it until the list changes or the map reopens (same as today).
- Rejected: a file-level default of true with an explicit `"loop": false` in the two samples. It would rewrite two committed files and the pinned test, and gain nothing the editor default does not give.

### D2. `placement` and the `area` block

File shape, next to `duration`, `loop` and `seed`:

```json
{ "id": "meadow_motes", "duration": 0, "loop": true,
  "placement": "area",
  "area": { "distribute": "jittered", "spacing": 2, "jitter": 0.6, "size": [16, 16] },
  "emitters": [ ... ] }
```

- `placement`: `"point"` (default, unwritten) or `"area"`. Follow the other enum-like fields (`VFX_PIXEL_STYLES` pattern): a `String` plus a `VFX_PLACEMENTS: [&str; 2] = ["point", "area"]` constant, so an unknown word is a check line, not a parse failure, and the file writes back what was read. Unwritten or empty means point.
- `area` (skipped when it is the default; all fields skipped when default): `distribute` (`"random"` default | `"grid"` | `"jittered"` | `"edge"`), `spacing` in cells (default 1.0; used by grid, jittered and edge, ignored by random), `jitter` 0 to 1 of the spacing (default 0.5; used by jittered and edge, ignored by random and grid), `size` `[w, d]` in cells (default `[8, 8]`; the size used where no instance gives one). The block may be present with `placement: point` and is then inert (the editor's System node hides it).
- Instance size: `MapVfx.size: [f64; 2]`, `skip_serializing_if = "is_default"`, i.e. `[0, 0]` is "unwritten: the system's default". It is ignored for a point system (no check line: the author may switch the system later).
- **Shape: a rect, axis-aligned to the map for a map entry, `at` its centre.** Why: cells are a rect grid, the editor's Zones and every other area on the map are rects, and a rect is what a drag draws. A disc is a later `area.shape` (omit now; the field set above does not preclude it). In the runtime the rect is in the anchor's frame (x right, z forward), so for a map entry (`forward = Z`) it is map-aligned, for a prop it turns with the prop, and for a clip it turns with the actor.
- **Composition with `initial_position`.** For an area instance, every new particle first draws a base point (below) from *its own dice*, then `initial_position` writes `base + offset + shape draw`. There is no new per-emitter state. For a point instance nothing is drawn and the module writes `offset + shape draw` as before, so every point system and every golden, fuzz and bench fixture stays bit-identical (dice are only consumed on the area path). An emitter with no `initial_position` module puts all its particles at the base-less centre: this is documented, not checked (an emitter may extend a shared one; a check could not see it cheaply). Per-emitter offsets (e.g. fireflies lifted to 1 to 2 cells) keep working on top of the base.
- **Base point draws** (local x right, z forward; `w, d` the instance size; `s` spacing; `j` jitter; counts per axis clamped to 256 so a tiny spacing cannot exhaust the dice or time; every result clamped into the rect):
  - random: `x = (u - 0.5) * w`, `z = (u - 0.5) * d`.
  - grid: nodes at `(i - (nx-1)/2) * s` with `nx = floor(w / s) + 1` (likewise z); the particle picks node `i`, `k` with `dice.below(nx)`, `dice.below(nz)`. The lattice is centred on the rect, so with `at` on a cell centre and `s = 1` the nodes are cell centres for an odd count and cell corners for an even one; the author aligns by placing. Stateless: no particle needs to know the others.
  - jittered: a grid node, plus `(u - 0.5) * j * s` on each axis.
  - edge: perimeter `P = 2(w + d)`, `n = max(1, floor(P / s))` points; the particle picks `k = dice.below(n)`, walks `k * P / n` (plus `(u - 0.5) * j * P / n`, wrapped) from the north-west corner clockwise.
  - Every draw uses the existing `unit(dice)` and `dice.below` so the stream is reproducible from the seed.
- **Ground.** The base point follows the map: its height is `ground.height(world x, world z) - ground.height(anchor x, anchor z)` (the ground under the particle relative to the ground at the centre, where `places()` put the anchor, so `lift` and the emitter's own `offset.y` still add on top). `Reads.ground` is the closure the editor and the overworld already pass (`tick_vfx`, `mapedit/vfx.rs` l.132) and it is a `Flat` on the battle stage, so there the offset is 0 and the area is a flat rect at the anchor. Cost: one `Ground::height` call per new particle of an area instance. A cliff inside the rect makes a base point jump by a level (0.5 cell by default): that is the map's ground and what an author wants for a meadow.
- **Bounds and reach.** `Instance::bounds()` for an area instance adds `w/2` to the local x half extent and `d/2` to the local z half extent, then rotates as it does now (so a prop-turned area keeps a box that contains it); the y extent stays the record's and **the author must size `bounds.extent.y` for the ground's relief** (uncertainty U2). `in_reach(focus)` for an area measures to the nearest point of the rect: take `focus - anchor.at` in the anchor's frame (`local_way`), clamp x to ±w/2 and z to ±d/2, and the distance is the length of the remainder. The point branch keeps today's line so `crates/world/tests/vfx_sim.rs` l.1433-1435 passes unchanged.
- **GPU path (F-259).** Unchanged: `GpuSpawn.position` is the spawn lane's output on the CPU, which now includes the base point. `Instance::set_gpu`, `particles_gpu.rs` and `particles_gpu.wgsl` are not touched; `the_gpu_follows_the_cpu_step_by_step` and `tools/vfxgpucheck.mjs` prove it.
- **Spawn counts and density.** Counts and rates stay the emitters' (the quality scale applies as now). Spreading the same particles over a bigger rect lowers the density: **an area system does not scale its rate with its area**, so the same system on a 4 by 4 and a 16 by 16 plays the same number of particles. That is explicit and predictable; the author raises the rate or places several. A `System.Area` attribute (cells squared) a rate could multiply is the follow-up if this proves a nuisance (U3).
- **What other users do with an area system.** `Effects::play` keeps its signature and plays an area system at its default size (centred on the anchor, turned with it): a clip (the Timeline panel and `stage.rs` ~l.448 plays), a prop's `PropVfx` entry, and `vfx:` all work with no change in their code. A new `Effects::play_sized(id, params, seed, anchor, size: Option<[f64; 2]>)` takes the instance's size (None: the default); `PlacedVfx` carries `size: Option<[f64; 2]>` (the entry's, None where unwritten) and `spawn_placed_vfx` calls `play_sized`. Nested systems a handler spawns play at their default size.
- **`Instance::bytes` / `hash`.** Unchanged for a point instance (the golden pins). The size is not hashed: it shows in the particles' positions, which are.
- **Content check lines** (worded as docs/vfx.md "What the check says": `<field> <value>: <rule>`; one test per message; the `{what}` prefix is the system's or the map entry's, as today):
  - `placement "ring": point or area`
  - `area.distribute "ring": random, grid, jittered or edge`
  - `area.spacing 0 cells: over 0`
  - `area.jitter 1.5: 0 to 1`
  - `area.size [0.0, 4.0]: over 0 on both sides` (no upper bound: a map entry's rect is bounded by the map's edge)
  - map entry: `{what}: size [0.0, 4.0]: over 0 on both sides` (only when written)
  - map entry: `{what}: its area at [x, z], size [w, d], reaches off the map` (the rect `at ± size/2` within `0..width`, `0..height`, using the system's default size where the entry has none, and only when the system is an area one).
- **`meadow_fireflies` stays as it is** in this card: the lock-in thresholds and the pinned tests hold it and a 16 by 16 baked `box` is a valid point system. Converting it to an area system (and dropping the box) is a later card with its own re-lock; the new check uses a made-up system.

### D3. The editor: an eleventh tool, "Effects"

- **A tool, not a row in Place.** Place is the prop asset browser, with footprints, turns and a ramp/level flow; a system has no footprint, an area is drawn by dragging, an entry needs a list, a selection and a parameters panel, and none of that fits a prop's placement preview. Zones is the precedent: a tool with its own selection, panel and ground quads. A prop's own `vfx` list (out of scope) stays in the prop editor.
- **Reachable without a key.** All ten digits are taken, so the eleventh is clicked only. The toolbar's tooltip must not print "11": add an `Option<u8>` or test `n > 10` and print the help alone. `Tool::ALL` chunks of 3 make a fourth row; nothing else assumes ten (the digit keys list at l.3156 stays as it is).
- **Interaction** (`crates/game/src/mapedit/vfx_place.rs`, the Zones module's shape):
  - a panel with a list of the map's `vfx` entries (`n. system, at, plays once / loops, point/area`), a picker of the content's systems (name, space, a point or area badge), and for the selected entry its `at`, `lift`, `size` (area) and its `params` as fields typed by the system's `user` table, reusing the Preview panel's sliders (`vfx_preview.rs`);
  - a click on the ground places a point system there (x and z free as `vfx_point` gives them, not snapped); for an area system a click places it at its default size and a drag draws the rect (`at` the centre, `size` the drag);
  - a click on an entry's gizmo selects it; a drag moves it; the corner handles of the selected area resize it; Delete removes it;
  - gizmo: a ring on the ground and the bounds box for a point, the rect's outline (and the bounds box) for an area, the selected one brighter.
- **Undo, redo, saving.** Every change calls `checkpoint()` first, as the other tools do, and sets `placed_vfx_stale = true`; `everything_changed()` sets it too (Finding 5), so undo and redo re-spawn the right systems. The entry is saved in the map's `vfx` list by the usual map save; nothing else in the map file changes. `keep_selection` clamps the tool's selection (`vfx_sel`) to `map.vfx.len()`.
- **A move follows without restarting; a resize or a params change re-spawns.** `spawn_placed_vfx` diffs per index instead of replacing the whole list: an entry whose `system`, `params` and `size` equal the playing one's and only `at` or `forward` differ gets `set_anchor` on its playing instance; any other difference stops that instance and plays a new one with the same seed. So `placed_vfx.1` becomes one `Option<u64>` per place (`None` where `play` refused), kept aligned with `places`. Seeds stay `PLACED_SEEDS + index`: placing at the end, moving, resizing and params edits leave every other entry untouched, and *deleting* entry i restarts the later ones (their index, hence their seed, changed): accepted and documented (restarting an ambience is invisible for a loop). The existing early-out `places == placed_vfx.0` stays as the first test.
- **Page command and hook for the check.** `vfxplace:<id>@x,z[~w,d]` (beside `vfx:` in `app.rs`; `~w,d` the size, omitted: the default; works only on the map editor screen) places an entry as a click would and selects it; so the check can drive the rest, `vfxmove:<index>@x,z`, `vfxsize:<index>~w,d`, `vfxdel:<index>` and `vfxsel:<index>` do what a drag, a resize, Delete and a click do; undo uses whatever page command or key the other checks use (the tool item names it). Hooks: `vfxplaced` (existing; must fall and rise with delete and undo) and the new **`vfxsel`** (the selected entry's index, or empty), written whenever the selection changes; the page reads it as `data-vfxsel`.

### D4. The System node

- Rows: `placement` (an enum field, point | area) beside `duration`, `loop`, `seed`; when `area`, indented rows `distribute` (enum), `spacing` (cells), `jitter` (0 to 1, shown for jittered and edge), `size` (two floats, the default size). Edits go through `set_field` (`vfx_view.rs` l.678) and `own_field` (`vfx_fields.rs` l.338), one Undo step each, as the existing three; the JSON tab shows them (it prints the record).
- The Preview panel plays an area system at its default size at the camera's target (centred), using `play_sized(..., None)`, and draws the same rect outline on the ground; until the runtime item is merged the preview stays on point.
- A system that is a loop shows "loop" ticked as soon as it is made (D1); an existing one-shot shows it unticked and is untouched.

## Acceptance criteria

Numbered, checkable statements; each item's holder proves its own and the review checks them all.

Content item
1. `cargo test -p engine-content` passes with `crates/content/tests/vfx_samples.rs` and `map_solver_lists.rs` unedited: the four committed systems, five emitters, `test_meadow`'s and `stone_well`'s lists, and every committed map, write back byte for byte.
2. A system file with no `placement` and no `area` reads as a point system and `to_text` writes no `placement` or `area` key; a file with `"placement": "area"` and an `area` block writes back what it read, and a point system with `placement: "point"` written explicitly keeps it as read.
3. `MapVfx` with no `size` writes none; with `"size": [16, 8]` it round-trips; `[0, 0]` is "unwritten".
4. The check says, each with one test that quotes it: `placement "ring": point or area`; `area.distribute "ring": random, grid, jittered or edge`; `area.spacing 0 cells: over 0`; `area.jitter 1.5: 0 to 1`; `area.size [0.0, 4.0]: over 0 on both sides`; for a map entry, `size [0.0, 4.0]: over 0 on both sides` and `its area at [x, z], size [w, d], reaches off the map`; and says nothing about a committed file (`cargo run -p engine-content --bin content -- check` is clean as before).
5. No committed file contains `placement`, `area` or a vfx entry `size`.

Runtime item
6. For a point system, every golden, fuzz and bench fixture and threshold (`crates/world/tests/vfx_golden.rs`, `vfx_fuzz.rs`, `vfx_bench.rs`, `fixtures/vfx_thresholds.json`) passes unedited; `Instance::bytes` and `hash` of a point instance are unchanged; `vfx_sim.rs` l.1433-1435 passes unchanged.
7. For each distribution a golden case exists, and the same seed gives the same bytes twice (and different seeds differ).
8. Every particle of an area instance lies within the rect (its local x within ±w/2, z within ±d/2) at spawn, for each distribution; on a ground with relief, its base height equals the ground's there minus the ground at the centre; on `Flat` it is 0.
9. Grid points are exactly `spacing` apart and centred on the rect; edge points lie on the perimeter; jittered points stay within half a spacing times `jitter` of a grid node (clamped to the rect); counts per axis are clamped to 256.
10. `bounds()` of an area instance grows by half the size on the local x and z axes (and a turned anchor's box still contains the rect); `in_reach` of an area is true with the camera's target at `max_distance` from the rect's edge but past `max_distance` from the centre, and false beyond `max_distance` of the edge.
11. A point system is unchanged by `play_sized(.., Some(size))`; an area system played by `play` uses its default size, centred on and turned with its anchor; `PlacedVfx` carries the entry's size (None where unwritten).
12. `set_gpu`, `particles_gpu.rs` and `particles_gpu.wgsl` are not in the diff; `the_gpu_follows_the_cpu_step_by_step` passes with an area system.

Tool item
13. Placing, moving, resizing, deleting and changing params each push one `checkpoint()` step; undo and redo re-spawn exactly the systems of the restored list (`vfxplaced` falls and rises; a taken-back placement stops playing; a redone one plays); this holds after an undo that is not the tool's (a prop undone re-spawns its `vfx`).
14. A move calls `set_anchor` on the playing instance (same key, no restart); a resize, a `system` or a params change re-spawns that entry only; every other entry keeps playing with its key.
15. The entry is written in the map's `vfx` list, nothing else in the map file changes, and saving then reopening the map keeps `system`, `at`, `lift`, `size`, `params`.
16. The tool is reachable by click only; its tooltip does not name a key; the ten digits still choose the first ten tools.
17. The page command `vfxplace:<id>@x,z[~w,d]` (and `vfxmove`, `vfxsize`, `vfxdel`, `vfxsel`) works as above and the hook `vfxsel` follows the selection (empty when none).
18. Unit tests in the module cover place, move, resize, delete, undo, redo and the hook, in the style of `mapedit/vfx.rs`'s.

System-node item
19. `new_vfx` makes a system with `looping: true` and `duration: 2.0`; its saved file has `"loop": true` and no `placement` key; the committed samples and `the_committed_systems_and_emitters_are_pinned` are unchanged.
20. The System node shows `placement`; choosing `area` shows `distribute`, `spacing`, `jitter` (for jittered and edge) and `size`; each edit is one Undo step; the JSON tab shows the keys; choosing `point` hides the rows but keeps the block as written.
21. The Preview plays an area system at its default size at the camera's target and outlines the rect (or, if the runtime item is not merged, stays on point and the result says so); `tools/vfxeditcheck.mjs` is updated where the new system now carries `"loop": true` (l.149).

Check item
22. `node tools/vfxplacecheck.mjs [--webgl]` uses a made-up map and a made-up area system written into the bundle (never `test_meadow` or the samples), with one point and one area entry; the hook `vfxplaced` counts both; for each of the four distributions the area's particles light pixels inside the rect's screen footprint and none in a band outside it (read against the same map without them), the point one at its cell.
23. Through the page commands the check places, moves, resizes and deletes an entry and brings it back with undo (the hook falls and rises, `data-vfxsel` follows), then saves, reloads and finds the entry; New in the Visual effects panel makes a looping system.
24. `vfxcheck.mjs`, `vfxeditcheck.mjs` and `vfxgpucheck.mjs` give the same results on WebGPU and `--webgl`; `cargo test --workspace --no-fail-fast` passes; the desktop is tried by hand (place a point and an area, undo, redo, save, reopen) and its screenshots kept outside the project.

## Uncertainties

- **U1. An emitter without `initial_position`** puts every particle at the rect's centre (the base is only added there). Confirm by a test that is also the docs' sentence; if authors trip on it, draw the base at the particle's spawn instead (before the lane, changing the dice order for area systems only).
- **U2. Relief and the y bounds.** `bounds.extent.y` is the author's; a meadow on stepped ground can have particles above or below its box and be culled too early. Not confirmed on real maps; the check item's made-up map should include a step and read the margin.
- **U3. Density.** No automatic density scaling is a choice, not a fact; whether authors want one (`System.Area`) is for the user to say after trying it. Not confirmed.
- **U4. Per-index diffing in `spawn_placed_vfx`** has to keep `placed_vfx.1` aligned with `places` when a play is refused (`MAX_INSTANCES`); not read in detail beyond Finding 2, so the tool item should write that test first.
- **U5. The undo-time page command.** Not found in this read; the tool item should reuse whatever the other editor checks use (a key event or an existing command) and say which.
- **U6.** The check's pixel margins cannot be known before a run: the check item records what it saw before and after, as the lock-in did.

## Recommendations

Each is an item already on the card; the notes below are what was found to fix in them.

1. **Content:** as D2 and criteria 1 to 5. `placement` as a string plus `VFX_PLACEMENTS`; `VfxArea` with a hand-written `Default` (random, 1.0, 0.5, [8, 8]) and every field skipped when equal to it; `MapVfx.size` with `is_default`.
2. **Runtime:** as D2 and criteria 6 to 12. Put the resolved size on `Instance`, the draw in a small `fn base_point(dice, area, ground, frame) -> Vec3` called from `Module::InitialPosition` through a new `Reads.area: Option<AreaDraw>` (built in `Reads::of`), keep `Anchor` as it is (it is built by literal in `mapedit/vfx.rs` l.92 and elsewhere), add `Effects::play_sized`.
3. **Tool:** as D3 and criteria 13 to 18; set `placed_vfx_stale` in `everything_changed()`, make `placed_vfx.1` one `Option<u64>` per place, special-case the tooltip of an eleventh tool.
4. **System node:** as D4 and criteria 19 to 21; `new_vfx` gets `looping: true`, duration 2.0.
5. **Check:** as criteria 22 to 24; page commands `vfxplace`, `vfxmove`, `vfxsize`, `vfxdel`, `vfxsel` and the hook `vfxsel` are named here so the tool and the check agree; a free Chrome port as the card says.
6. **Docs:** as the card lists; add the placement part, the map table's `size`, and the sentence about `initial_position` and density (U1, U3).
7. **Later, not in this card:** converting the fireflies to an area system (with a new lock-in), a disc area, `System.Area`, an `area.follow_ground` switch, an "Effects" row in the prop editor.

## Changes

- 2026-12-17: first version.
