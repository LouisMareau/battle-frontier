# Dig tool: hollows inside solid ground (storage, mesh, walking, save format)

Date: 2026-11-27. First version (nothing to update yet). Written against the code as F-175 left it (`Level = i8`, `ABYSS`, `WorldMap::ground_at`, `min_level`), see `docs/research/negative-elevation.md`.

## Question

The card "Dig tool for carving tiles in the map editor" wants a Dig tool that removes the tile under the mouse, sets the dug cell to the removed tile's elevation, and keeps digging at that elevation, making holes, tunnels and caverns inside mountains. A column today holds one height; it must be able to hold open space under solid ground. How should a column store a hollow, how does digging set the elevation, what do walking and collision do in a hollow, what changes in the mesh, and how is it saved so that every existing map loads and re-saves unchanged?

## Answer in one paragraph

Keep `WorldMap.level` exactly as it is (the column's top, which everything already reads) and add a sparse, sorted list of **voids**: `Void { cell, from, to }`, open space from level `from` (its floor, the top of the solid below) up to level `to` (its ceiling, the underside of the solid above), with `min_level <= from < to < level(cell)` (at least one solid slab of roof). The column is then a stack of one-level-thick slabs, slab `s` filling the heights `s * level_height .. (s + 1) * level_height`; slab `s` is solid when `s < level` and no void covers it, and the whole map is a grid of cell x slab voxels with the heightfield's top bevels kept on top. Digging slab `s` of a cell: if `s == level - 1` the top simply drops to `s` (no void: this is the old "sink the ground" and costs nothing in storage); otherwise a void `[s, s + 1)` is added or merged with the voids touching it. The Dig tool's elevation is the picked slab `s` (the floor of the dug cell), kept on the tool until reset, so each later click digs slab `s` of the cell under the mouse. Walking works on *floors*: a cell has the top floor (`level`) and one floor per void (`from`); a step needs the same floor level on both cells plus headroom, so the single-valued `edge_level` / `ground_steps` / `can_step` gain a floor argument and the walker gains a floor level. The save format adds an optional `voids` list (row maps: in the record; chunked maps: per chunk, cell-local) and an optional `format: 2` written only when a map has voids, so every existing file loads and re-saves byte for byte; undo needs no new code because the editor's undo clones the whole `WorldMap`. Meshing follows one rule, "a face wherever solid meets open", applied to the voids and to the existing cliff faces, which must be split where a void opens onto them (a tunnel mouth).

## Findings

1. **Everything reads one level per cell, and about 135 call sites say so.** `WorldMap.level: Vec<Level>`; `level_at` and `ground_at` return it (`crates/world/src/lib.rs:97,257,263`); `level_at`/`.level[`/`ground_at`/`edge_level` are used 135 times in 22 files (`trees.rs` 11, `lib.rs` 23, `mesh.rs` 17, `ramps.rs` 13, `mapedit.rs` 12, `zones.rs` 10, `ramps.rs` in the editor 9, ...; counted with a grep over `crates/`). Replacing `level` by a per-cell span list would touch all of them, the cells texture and the chunk format. Keeping `level` as the top and adding voids on the side leaves every one of them correct for the surface, which is what trees, grass, props, buildings, ramps, zones and the far view are about. <!-- checked: f435b16 | crates/world/src/lib.rs, crates/world/src/mesh.rs -->

2. **The "tile" the player sees is already a level slab.** A cell at level `l` has its top at `l * level_height` (`ground_y`, `lib.rs:510-517`; `y = l as f32 * level_height`, `mesh.rs:1466`) and a cliff face runs from the top down to the neighbour's top or the skirt (`mesh.rs:1548-1578`, `face(...)` samples rows every 0.5). Levels go from `min_level` (-20) to `max_level` (9) and `ABYSS` (F-175: `crates/content/src/model.rs:2562-2590`, `docs/research/negative-elevation.md`). So the voxel reading (cell x one level) costs no new unit and matches what Ground's "set the level" already edits. <!-- checked: f435b16 | crates/world/src/lib.rs, crates/world/src/mesh.rs, crates/content/src/model.rs -->

3. **The mesh builds the surface only.** `ground_region_all` (`mesh.rs:1386-1624`) emits for each cell one top (`cell_top`, with CHAMFER bevels from `Edges::of(level, flat, x, z)`, which compares only the tops: `mesh.rs:771-786`), side faces where `e.low[k]` (the neighbour's top is lower or the cell is at the map's edge), rounded-corner faces, ramp walls, kickers for jumps, meadows, tufts and blades. A neighbour that is `None` (off the map or Abyss) ends a face at `hole_foot` (`mesh.rs:735`). Nothing is drawn under a top, and no face has a hole in it: the side face is one continuous strip from the top to the foot. A tunnel entrance in a cliff needs that strip cut. <!-- checked: f435b16 | crates/world/src/mesh.rs -->

4. **The cells texture and shader are not affected.** `cells_texels` stores one terrain and one level per cell (`mesh.rs:567-614`, `shader.wgsl:526,561-566`); the shader uses the level only to blend terrains on equal levels (`shader.wgsl:1209,1223,1263`). Voids are drawn from vertex colours in the cliffs mesh, so the texture stays as it is. (Unconfirmed: that a horizontal quad in the cliffs mesh is shaded like a rock face, not like a top; to be tried in the mesh item.) <!-- checked: f435b16 | crates/world/src/mesh.rs, crates/render/src/shader.wgsl -->

5. **Walking is single-valued per cell on purpose, and a floor already has a level name.** `edge_level` returns the top (or the ramp's height) and `None` for off-map and Abyss; `ground_steps` needs the two edges within 0.5 level; `can_step(blocked, from, to)` combines `blocked`, `ground_steps` and `wall_between(.., self.level[a])` (`lib.rs:488-539`); `blocked` is a `Vec<bool>` per cell (`lib.rs:450`). Placed props, actors and buildings carry their own `level` (`Placed.level`, `Actor.level`, `Building.level`), and `ground_y(px, pz, level, lh)` already takes the level, and `ramp_of` already requires `level_at == p.level`. So "which floor am I on" exists as data for everything except the walker, whose level is today implied by its cell (`crates/game/src/mapedit/walk.rs`, level read around `412` and `611`). A void floor is just another level value for a cell. <!-- checked: f435b16 | crates/world/src/lib.rs, crates/game/src/mapedit/walk.rs -->

6. **Undo is a whole-map clone, so voids are undone for free, and one stroke is one step.** `checkpoint()` pushes `self.map.clone()` (`crates/game/src/mapedit.rs:1210-1223`, up to 80 steps, fewer on big maps by `UNDO_CELLS`), `undo`/`redo` swap the whole `WorldMap` and call `everything_changed` (`mapedit.rs:1237-1253`). A `Vec<Void>` inside `WorldMap` is cloned with it (sparse, so cheap). One `checkpoint()` per mouse-down gives one step for a click and one for a drag. The tool's own state (the remembered elevation) lives in the editor, not the map, and is not restored by undo: say so in the help text. <!-- checked: f435b16 | crates/game/src/mapedit.rs -->

7. **The tools are an array; hotkeys are positions.** `enum Tool` and `Tool::ALL` (`mapedit.rs:113-142`) show a name, a help line and a number key by position (`mapedit.rs:2279-2282`: `position + 1`). A new tool goes last, or every existing number key moves. <!-- checked: f435b16 | crates/game/src/mapedit.rs -->

8. **Saved forms have a natural place for an optional field, and old files must not change.** `Map` is `#[serde(default)]` with `skip_serializing_if` on every optional field (`model.rs:1922-1984`); no `deny_unknown_fields` anywhere in `crates/` (grep count 0), so an old build reading a new file ignores `voids` silently. `Chunk` is the same (`model.rs:2088-2100`), `is_blank` decides whether a chunk file is written and must learn about voids (`model.rs:2115`). There is no version field today. Committed maps: `test_meadow.json` (row form), `route_1.json` + `route_1/0_3.json`, `east_field.json` + `0_0.json`, `1_0.json` (chunked). <!-- checked: f435b16 | crates/content/src/model.rs, content/data/maps -->

9. **The stream/digest side must see a dig.** The editor re-meshes by region after an edit and compares big maps by digest (`same`, `Quick`, `lib.rs:29-81`; `crates/game/src/mapedit/stream.rs`, 5 level hits). A change to `voids` that no digest covers would not be redrawn. Not read in full: to be checked in the data-model item. <!-- checked: f435b16 | crates/world/src/lib.rs, crates/game/src/mapedit/stream.rs -->

10. **`floors.rs` and `ramps.rs` need no model change.** `crates/world/src/floors.rs` has no level reference at all (flooring is laid on the top); `ramps.rs` reads `level_at` for ramp height, tests and `ramp_cover` and only ever on tops. The card names them because they are mesh neighbours; what they need is the rule that digging refuses their cells (below). <!-- checked: f435b16 | crates/world/src/ramps.rs, crates/world/src/floors.rs -->

## Design

### Storage

```rust
/// Open space inside a column: its floor at `from` (the top of the solid below, in levels),
/// its ceiling at `to` (the underside of the solid above).
pub struct Void { pub at: [i32; 2], pub from: Level, pub to: Level }

WorldMap { ..., pub voids: Vec<Void> }   // sorted by (z, x, from)
```

Invariants, restored by `WorldMap::normalize_voids()` after every edit and on load:

- `min_level <= from < to < level(cell)` (so at least one solid slab of roof: a void reaching the top is just a lower top); the cell is not the Abyss and is inside the map.
- Voids of one cell do not overlap or touch (touching ones merge: `to == next.from` is one void); between two there is at least one solid slab.
- Sorted by `(z, x, from)`, so the order is canonical (stable saves and diffs). Lookup `voids_at(x, z) -> &[Void]` by `partition_point` on that key. A hash index is not needed (a map with 100 000 voids binary-searches in 17 steps).

Why not "a list of solid spans per cell" in place of `level`: it is the same information turned inside out (solid = `[min_level, level)` minus the voids), but it makes the 135 readers of `level` choose a span, changes the saved form of every map and the cells texture, and gains nothing for a mountain with a few tunnels. If a later feature needs floating solids (a bridge, an overhang) voids can be extended to `Span { from, to, kind }`; the on-disk list is already per-span.

Derived queries (all on `WorldMap`, all pure, all unit-testable):

- `solid(x, z, s: Level) -> bool`: false off the map and on the Abyss; false when `s >= level`; false when a void covers `s`; true otherwise (also below `min_level`: bedrock). This single predicate is what the mesh and the picking use.
- `floors_at(x, z) -> impl Iterator<Item = Floor>` with `Floor { level, room: Option<Level> }`: the top floor (`level`, unbounded room) and one per void (`from`, room `to - from`). Used by walking.
- `headroom_ok(room) -> bool`: `room >= HEADROOM_LEVELS`. `level_height` is not in the committed settings (only `max_level: 9` is), so the constant is unconfirmed: the tool must refuse (status line: "too low to walk in") only if the tunnel is kept below the player's height; see Uncertainties. A one-slab tunnel is allowed to exist as a crawl hole but is not walkable.
- `dig(x, z, s: Level) -> Dug` with `Dug::{Nothing, Lowered, Opened}`: the operation the tool calls; see next.

### How digging sets the elevation

Elevation is the slab's `s`: the dug cell's new floor is the *bottom* of the removed tile (the top of the tile below). The tile under the mouse is found by a ray through the voxel grid (a 3D DDA over cells x slabs, step in height `level_height`; first solid slab entered; the face it was entered through decides `s` and the cell is the voxel's own). A click on a top at level `l` hits slab `l - 1`; a click on a cliff face between heights `5 h` and `6 h` hits slab 5 of the cell that owns the face.

- **First dig** (the tool has no elevation): `dig(cell, s)` and the tool remembers `dig_level = Some(s)`; the status line says "Digging at level s".
- **Next digs**: the cell under the mouse is the cell the ray meets (still the voxel grid), and the slab dug is `dig_level`, wherever on the cell the pointer is. If slab `dig_level` of that cell is not solid ("open already", "above the top", "below `min_level`") nothing happens and the status line says why. Dragging digs every cell the pointer crosses at `dig_level`: this is what makes a tunnel.
- **Reset** (the tool forgets the elevation): Esc, right click, leaving the tool, loading another map, or Alt+click which picks a new elevation. Level keys (the editor's `+`/`-`, `mapedit.rs:2769,2772` per F-175) step `dig_level` by one while the tool is active, so a cavern can be dug in layers without a new pick.
- **`dig(x, z, s)`**:
  1. refuse (`Nothing`) if the cell is off the map, the Abyss, water (`walk == "water"`), on a ramp (`ramp_at`), under a building, a flooring tile, a jump end, or has a placed prop/actor standing on its top; the same refusals as F-175's Abyss brush, one shared helper `WorldMap::diggable(x, z, content)`; refuse if `s < min_level` or `s >= level` or slab `s` is not solid;
  2. `s == level - 1`: `level = s`, voids unchanged (the cell lowers one level, as Ground's "set the level" would; its terrain stays); result `Lowered`;
  3. otherwise add void `[s, s + 1)` and `normalize_voids()` (merge with a void ending at `s` or starting at `s + 1`); result `Opened`.
  A lowered cell whose neighbours' voids are now at its top (`to == level`) is turned back into a lower top by normalisation: the roof is gone and the void becomes plain ground.
- The inverse (Fill) is out of scope; `normalize_voids` and `solid` make it a one-function addition.

### Walkability and collision

- **Surface rules are untouched.** `blocked` (terrain, trees, props, Abyss) and everything about tops keep their meaning for the top floor; trees, grass, meadows, props, buildings, ramps, zones, tufts and the far view stay on tops only. A void floor has no grass, no meadow, no tufts, no trees and no placed things in this first version (the validator reports a prop, actor, building, ramp, flooring tile, jump or Start on a level that is not the cell's top: one rule list with F-175's Abyss rules).
- **Floors.** A floor is `(cell, level)`. A walker stands on one. A step from floor `l` of cell A to cell B is allowed when B has a floor at exactly `l` (the top floor if `level(B) == l`, or a void with `from == l`), both rooms pass `headroom_ok`, and nothing else blocks: for the top floor `blocked[B]`, `wall_between`, ramps as today; for a void floor only the above (no `blocked`, no building walls: nothing is built under a mountain). Two voids connect at the same `from` only when their rooms overlap over the body's height, which is the same test (`from` equal and `to - from` large enough on both).
- **Cliffs stay cliffs.** A floor at `l` in A and a floor at `l + 1` in B is not a step (a drop or a rise of a level is a ledge, never walked, as `ground_steps`' `< 0.5` rule says today). A tunnel mouth cut into a cliff is walkable when the void's floor equals the outside ground's level at the mouth (outside cell's top == `from`): then it is the same floor and the step rule above covers it; the mouth between a void and an outside cell whose top is lower than `from` is a ledge.
- **The walker needs a floor.** `can_step(blocked, from, to)` and `ground_steps(from, to)` get a floor `level` parameter (`can_step_on`, `ground_steps_on`; the old names stay and pass the cell's top, so the 135 callers that mean "the surface" are unchanged). `edge_level(x, z, d)` gains `edge_level_on(x, z, d, floor)`: returns `floor as f32` for a void floor, the existing value for the top. The walker's state carries `floor: Level` (set at spawn to the top; changed by a step onto a different-floor cell only through `can_step_on`'s result).
- **Camera and height.** `ground_y(px, pz, floor, lh)` already takes the level and returns `floor * lh` (+ ramp part only when `level_at == level`), so the player stands right with no change; the camera's idea of the ground height must use the walker's floor.
- **Abyss.** An Abyss cell has no voids (normalisation drops them) and `solid` is false everywhere on it.

### Mesh

The rule is the voxel one: **draw a face where a solid slab meets an open one.** Open means: off the map, Abyss, at or above the neighbour column's top, or inside one of its voids.

- **New faces (voids).** Per void `[from, to)` in cell C, in the cliffs mesh in the side colour (`side_color(terrain)`, with `shade`): a floor quad at `from * lh` facing up and a ceiling quad at `to * lh` facing down (always: the roof slab is solid above and the floor slab is solid below, by the invariants); on each of the four sides, a wall over the slab range where the neighbour is solid, facing into the void (normal pointing to C's centre). Walls are cut into runs by the neighbour's own openings, so two voids that meet make an opening and no face between them. No faces where the neighbour is open.
- **Changed faces (existing cliffs).** The side face of cell C (`mesh.rs:1548-1578`) spans from the bevel `y - c` down to the neighbour's top (`foot`, or the hole foot). Subtract the void ranges of C from that span: the face is built per solid run (`face(...)` called once per run, rows still every 0.5), and where a run is bounded by a void the cut edge is straight (no bevel). Symmetrically, nothing is added for the neighbour's voids on this side (they are below its top, which is below C's face range).
- **Unchanged.** Tops, bevels (`Edges::of`), kickers, ramps' walls, grass, meadows, tufts, trees, far view and cells texture. A cell with a void keeps its top (the roof's surface is the mountain's surface).
- **Regression guard.** The mesh of a map with no voids must be vertex-for-vertex what it is today: build the void geometry in a separate function (`void_faces(map, region, lh) -> Mesh`, merged into `cliffs` by the caller) that returns an empty mesh immediately when `map.voids` is empty, and take the face-splitting branch only when the cell has a void.
- **Seams.** Extend the `open_seams` / `sky_through` tests in `ramps.rs` (they walk the meshes for gaps) to maps with voids: no gap between a void's floor/ceiling quad and its walls, none between a tunnel mouth and the cut cliff face, none at a region edge when the region boundary cuts a cavern in two.
- **Seeing inside.** With a roof, a cavern is not visible from above. Not part of the mesh item; the editor needs a cut-away (hide everything above the working level over the tool's cells) for the tool to be usable beyond tunnels from a cliff. Recommended as its own item (below).

### Save format

Row form (maps up to `ROWS_MAX`, cells in the record), new optional list, written only when non-empty:

```json
"voids": [ { "at": [12, 7], "from": 3, "to": 5 } ]
```

Chunk form (`data/maps/<id>/<cx>_<cz>.json`), per chunk, written only when non-empty and cell-local:

```json
"voids": [[4, 7, 3, 5]]   // x, z within the chunk, from, to
```

so a dig edits only the chunks it touches. Both sorted `(z, x, from)`. `Chunk::is_blank` also requires `voids.is_empty()`. `Cells` (the decoded cells) gains `voids: Vec<Void>` in map coordinates and `with_chunks` / `blit`'s counterpart cut and join them.

Version: `Map.format: u8`, `#[serde(default, skip_serializing_if = "is_default")]`; absent or 1 means the form of today. A save writes `"format": 2` **only when the map has voids**, so every existing file (none has a void) re-saves identical to the byte; a map whose last void is filled goes back to no `format` field. The loader accepts `format <= 2`; `format > 2` is refused with "this map was made by a newer editor" rather than loaded with data dropped (the only protection the field gives; an old build reading format 2 ignores `voids` silently, as no struct denies unknown fields, so publishing a dug map to someone on an old build shows them the mountain without its tunnels, and their next save would drop them; the editor's publish dialog should say so once, in the docs item).

Validator (`crates/content/src/lib.rs`, next to F-175's checks): a void outside `min_level..max_level`, with `from >= to`, at or above the top (`to >= level`), in the Abyss, off the map, overlapping or touching another void of the cell, unsorted (a warning: normalisation fixes it), and (see walking) any prop, actor, building cell, ramp cell, flooring tile, jump end or Start on a floor that is a void's. A chunk's void outside the chunk's own square is dropped by the loader and reported.

`diff.rs` (`cells_painted`, used by the review and publish views) should list the voids of a changed chunk as "N voids changed" (to be checked; not opened).

## Functions that must change

- `crates/content/src/model.rs`: `Void`, `Map.voids`, `Map.format`, `Chunk.voids`, `Cells.voids`, `Chunk::is_blank`, `Map::cells` (read both forms), `Map::with_rows`, `Map::with_chunks`; round-trip and old-fixture tests (`model.rs` tests near `2403-2458`); `Settings` unchanged. `crates/content/src/lib.rs`: the validator rules above. `crates/content/src/diff.rs`: voids in the chunk summary.
- `crates/world/src/lib.rs`: `WorldMap` (field, `new`, `from_chunks`, `records`, `resize` which crops voids), new `voids_at`, `normalize_voids`, `solid`, `floors_at`, `diggable`, `dig`, `headroom_ok`; `can_step` / `ground_steps` / `edge_level` get `_on(floor)` variants; `blocked` unchanged for the top (note the Abyss rule it already has); the `same()` digests, if they cover cells.
- `crates/world/src/mesh.rs`: `ground_region_all` (split the side faces by the cell's voids; call `void_faces`), new `void_faces`, `face` (or its callers) for runs; `cells_texels` untouched.
- `crates/world/src/ramps.rs`, `floors.rs`: no change except tests (seams with voids).
- `crates/game/src/mapedit.rs`: `Tool` (+ `Dig` last in `ALL`, name, help line, panel), `checkpoint` call at stroke start, the pick (`last_ray` use), `keep_selection` unchanged. `crates/game/src/mapedit/walk.rs`: walker floor, `can_step_on`, the ledge code at about `611`, camera height. `crates/game/src/mapedit/stream.rs`: the dirty set and digests must include voids (3x3 cells around a dig, plus the chunk's save). A new `crates/game/src/mapedit/dig.rs` module in the style of `jumps.rs` / `ramps.rs` (tool state `DigTool { level: Option<Level> }`).
- `tools/`: `mapcheck.mjs`, `worldcheck.mjs`, `floorcheck.mjs`, `levelcheck.mjs` must be run (not edited) after the format change; add `tools/digcheck.mjs` only if the tester item finds a pattern that fits `mapcheck.mjs`.

## Acceptance criteria

1. **Old maps unchanged.** Every file under `content/data/maps` (row and chunked) loads to the same `WorldMap`, re-saves to the identical bytes, and its mesh is vertex-identical to before the change (`voids` empty means an empty void mesh and no face splitting).
2. **Storage.** `dig` on a top at level `l` yields `level = l - 1` and no void; on a slab under the top yields a void `[s, s+1)`; adjacent digs merge (`[3,4)` + `[4,5)` = `[3,5)`); a gap of one solid slab keeps two voids; a void reaching the top is turned into a lower top; digging an open slab, the top or above, below `min_level`, an Abyss, water, a ramp, a building, a floor tile, a jump end or a prop cell changes nothing and says why.
3. **Elevation.** The first dig on a face picks `s`; ten drags later every dug cell has a void with `from == s`; reset forgets `s`; `+`/`-` move it.
4. **Round trip.** A map with a hole, a tunnel and a cavern saves and loads (row form and chunked, voids split across a chunk boundary) to equal `WorldMap`s, saves a second time byte-identically, and carries `"format": 2`; the same map with every void filled has no `format` and no `voids`; `format: 3` is refused.
5. **Validator.** Each bad void listed above is reported; a valid map is quiet.
6. **Mesh.** Floor, ceiling and wall quads for a void with correct normals; no quad between two connected voids; the cliff face of a neighbour of a tunnel mouth has an opening exactly as tall as the void; the extended `open_seams` and `sky_through` find no gap with a hole, a tunnel and a cavern, including across the region boundary.
7. **Walking.** On a void floor the walker steps along it and out through a mouth whose floor equals the outside ground, is blocked by the tunnel's walls, by a room lower than `HEADROOM_LEVELS`, by a ledge of a level, and never reaches the Abyss; the same walker on the surface behaves as today (`can_step` tests unchanged and passing).
8. **Undo.** One click is one undo step, a drag is one, redo restores the voids and the mesh (`everything_changed`), and the map is dirty after both.
9. **Editor.** Dig is in the toolbar (last, so keys 1 to 7 keep their tools), has a help line and a status line naming the level; `cargo test` and the node checks (`mapcheck`, `worldcheck`, `floorcheck`, `levelcheck`) pass.

## Uncertainties

- **What "sets the dug cell to the removed tile's elevation" means.** I read it as: the dug cell's floor is the bottom of the removed tile, and later digs keep that floor level (that is what makes tunnels). The other reading, "the dug cell's *top* is set to the elevation of the tile" (lowering the cell, nothing hollow), is Ground's "set the level" and is the `s == level - 1` case here. If the user meant something else (for instance digging always from the top, each click one deeper), only the tool's pick rule changes, not the storage. Worth one line to the user before the tool item starts.
- **Headroom.** `level_height` and the player's height are not in `content/data/settings` (only `max_level` is); I did not find the value. `HEADROOM_LEVELS` (2 is the guess) must come from them. A one-slab tunnel being impassable might surprise players: decide in the data-model item.
- **Terrain of a hollow.** The design draws floors and walls in the rock side colour and gives hollows no terrain, grass or props. Giving a hollow its own terrain (a cave floor of sand or water) would need a per-void terrain field in the format (`Void.terrain: Option<u16>` fits without a version bump to 3); left out on purpose.
- **Shading of horizontal quads in the cliffs mesh** (finding 4) and whether the cliff relief (`RELIEF`, `mesh.rs:912`) looks right on a ceiling: only a screenshot (`tools/shot.mjs`) can say.
- **Stream and digest paths** (finding 9) and `diff.rs` were not read in full; the compiler and the first test will find a missing digest, but a dig that is not redrawn is silent.
- **Camera**: where the camera sits when the walker is in a tunnel under 5 levels of rock, and the cut-away for editing, belong to the camera and to F-180 (underground ramps, which waits for this card).
- No build or test was run (no shell); everything here comes from reading the code and F-175's note.

## Recommendations

1. Ask the user to confirm the reading of "elevation" (first Uncertainty) before the Dig tool item.
2. Data model item: `Void`, `voids`, `normalize_voids`, `solid`, `floors_at`, `diggable`, `dig`, `headroom_ok`, with tests for acceptance 2; include the `same()` digest and `resize`.
3. Save item: `Map.voids`, `Map.format`, `Chunk.voids`, `is_blank`, `Cells.voids`, the validator rules and an old-format fixture (acceptance 1, 4, 5); do not touch the committed maps.
4. Mesh item: `void_faces` and face splitting behind the empty-voids guard; vertex-identity test on the committed maps; seam tests (acceptance 6).
5. Walking item (not on the card now: add it): the walker's floor, `can_step_on`, `ground_steps_on`, `edge_level_on`, camera height (acceptance 7). The card has no item for it and the Dig tool is not testable end to end without it.
6. Dig tool item: `Tool::Dig` last, `dig.rs`, voxel pick, stroke checkpoint, status line (acceptance 3, 8, 9).
7. Optional item: a cut-away above the working level so a cavern can be seen while editing.
8. Documentation: the format-2 warning for old builds, the tool's help and the `README.md` / `content/README.md` map sections.

## Changes

2026-11-27: first version.
