# Adding a module and a stroke style: a guide

This page takes you from nothing to a new piece the editor's solver lays, and a new kind of stroke (a hedge, a picket fence) with its pieces. It is a walk-through with two worked examples and a list of what the check and the editor say when something is wrong. The reference for every field is `docs/modules.md`; how a map keeps what is laid is `docs/maps.md` (**Format 4: modules laid**, **Solving, feedback and re-rolling**).

You need a clone of the repository, the `content` tool (`cargo run -p engine-content --bin content -- ...`) and the desktop editor (`cargo run -p engine-game --release`). A module and a style are data, but the committed sample kit is pinned by a few tests that count it, so a new piece in `content/data/modules/` also means updating those tests (**Tests that pin the committed kit**, below).

## The steps, whatever you add

1. **Write the file(s)** in `content/data/modules/` (and, for a new stroke style, one entry in `content/data/settings/world.json`).
2. **Make the model.** A **volume** module: run Blender on `tools/blender/make_block_kit.py` (below); it builds the piece from its `occupancy`, the same bytes every run. A **stroke** module: `python tools/make_module_meshes.py` writes a grey placeholder for every module that names a mesh, and keeps a mesh it didn't write unless `--force`. Either way a real model is a `.glb` in `content/assets/models/`.
3. **Run the checks**, and read every line they print: `cargo run -p engine-content --bin content -- format`, then `-- check`. `format` rewrites every file that isn't in the standard layout, so it may touch files that aren't yours: look at `git status` and commit only your own.
4. **Run the tests and the solver check**: `cargo test --workspace`, then `node tools/wfccheck.mjs`. Some tests describe the committed kit and will fail on a new piece until you update them: see **Tests that pin the committed kit**. Then try it in the editor.

## Example 1: a volume module, from the check to the screen

We add a **stone pillar with a cap**: a piece standing on one block of the low slab (south-east), tagged so that it only joins stone pieces. It is the same shape as the sample kit's `wall_outer_corner`, so we can compare.

The kit already has the plain piece any tagged module needs beside it: `pillar_corner` fills the same blocks (`0001` / `0000`) with no tags. Write `content/data/modules/stone_post.json`:

```json
{
  "id": "stone_post",
  "layer": "volume",
  "mesh": "models/stone_post.glb",
  "weight": 2,
  "mirror": true,
  "occupancy": { "low": "0001", "high": "0000" },
  "tags": { "east": "stone", "south": "stone" }
}
```

What each line means (in short; `docs/modules.md` has the rest): the piece fills the south-east block of the low slab; its east and south faces carry the word `stone`, so it mates only a face with the same word, or a face with none; the other faces carry nothing and mate anything of the right shape. `mirror` lets the solver also use its mirror image.

Check the faces you expect. For `wall_outer_corner`, which has the same blocks and tags, the test `the_worked_example_has_the_designs_faces` fixes them as:

| module | north | east | south | west | up | down |
| --- | --- | --- | --- | --- | --- | --- |
| `wall_outer_corner` | `s:00.00` | `s:10.00` | `s:01.00` | `s:00.00` | `p:0000` | `p:0001` |

so your `stone_post` has the same faces, and the same mates: its east face `s:10.00` mates a `s:01.00` face on the west of the next piece.

Then:

1. Make the model with Blender installed: `blender --background --factory-startup --python-exit-code 1 --python tools/blender/make_block_kit.py -- . --only stone_post` (run from the repository root; `.` is the project). It writes `content/assets/models/stone_post.glb`: the faces between the filled block and its empty neighbours, bevelled, with nothing on the cube's walls so it meets any neighbour. Without a model the check says the mesh file is missing. **Don't use the grey placeholder for a volume module** (`make_module_meshes.py`): its box has a face on each wall of the cube, and `the_kits_meshes_load_inside_their_blocks` fails with `a face on its cube's wall`.
2. `cargo run -p engine-content --bin content -- format` keeps the file in the standard layout (it leaves out default values).
3. `cargo run -p engine-content --bin content -- check`. A tagged module needs a plain one with the same blocks, so the solver has something to fall back on; `pillar_corner` does that. The solver lays the plain one only where no tagged piece fits, so it never stands in the middle of a run of yours. If you used other blocks, add a plain module for them (`"plain": true`, no tags), or the check says `no plain module fills its blocks (low 0001, high 0000) in every way it's laid: add one with "plain": true, for the solver to fall back on`.
4. Open the editor, **Build** tool (key 5, its Walls place), and put a block where a corner of a wall meets the ground. The piece appears wherever its shape and tags fit, never where they don't. If it never appears, see **When nothing shows up** below.

*How it was checked:* the example's shape and tags are the sample kit's own `wall_outer_corner.json`; the faces are from the test above; the check messages are copied from `crates/content/src/module.rs`'s tests. The dry run was done by reading the validator against these files, since the writer had no shell: whoever follows this first should fix any step that fails, here.

## Example 2: a stroke style, from the settings to a drawn line

A **stroke style** is a name the Strokes tool can draw with: `path`, `river`, `wall` and `fence` are the world's four. We add **`picket`**: a low fence of boards, a post every 4 cells at most. A style has two parts: its **entry** in the world's settings (what it does to the ground and how wide it is) and its **kit** (the stroke modules the solver lays down the line, one per cell).

### 1. The style's entry

The styles are in `content/data/settings/world.json`, under `strokes`, and **the file leaves them out while they are the starter four**. The first time you add one you must write all of them: a `strokes` map replaces the starter set, it does not add to it, and a map that draws with `path` would otherwise say `no such style`. Add this key to the world file (the other keys stay):

```json
"strokes": {
  "path":   { "kind": "path",  "terrain": "dirt",  "width": [1, 4] },
  "river":  { "kind": "river", "terrain": "water", "width": [1, 6] },
  "wall":   { "kind": "wall",  "width": [1, 1] },
  "fence":  { "kind": "fence", "width": [1, 1], "max_run": 3 },
  "picket": { "kind": "fence", "width": [1, 1], "max_run": 4 }
}
```

- `kind` says what the strokes do to the ground: `path` paints the cells with `terrain`; `river` lowers them and floods them with a water `terrain`; `wall` and `fence` change no ground (so **no terrain**). A style of a new name uses one of the four kinds.
- `width` is the least and the most cells wide it may be (1 to 8, the least first).
- `max_run` is the most cells **between two posts**; 0 means no rule. Only pieces marked `post` count as posts (below).

### 2. The kit: one piece for each way a cell can be left

A stroke piece lies on one cell, and its `sockets` name the sides it is **open** on (the sides the line goes on through). A cell of a stroke takes only a piece open exactly on the sides its stroke leaves by, turned to fit. So a kit needs a piece for each **junction kind**:

| kind | open on | the sample's pieces |
| --- | --- | --- |
| end | one side | `fence_end` (west) |
| line | two opposite sides | `fence_run`, `fence_post` (east, west) |
| corner | two sides at a right angle | `fence_corner` (east, south) |
| tee | three sides | `fence_tee` (east, south, west) |
| cross | four | `fence_cross` |
| dot | none (a lone cell) | `fence_dot` (no sockets) |

You write each in one orientation. The solver turns it (a quarter at a time, clockwise: north goes east) and, with `mirror`, mirrors it. Along a line, **the two sockets that face each other must be the same word** (strict: a stroke socket mates nothing by default). Use one word for the whole style: `picket`.

Write `content/data/modules/picket_run.json` and the others:

```json
{
  "id": "picket_run",
  "layer": "stroke",
  "mesh": "models/picket_run.glb",
  "weight": 3,
  "sockets": { "east": "picket", "west": "picket" },
  "style": "picket"
}
```

and, beside it, `picket_post` (the same, with `"weight": 1` and `"post": true`), `picket_end` (`"sockets": { "west": "picket" }`, `"post": true`), `picket_corner` (`east` and `south`, `post`), `picket_tee` (`east`, `south`, `west`, `post`), `picket_cross` (all four, `post`) and `picket_dot` (no `sockets`, `post`). That is seven files, which you can copy from the `fence_*` files and rename.

- **`post: true`** marks a piece with a post in it. The style's `max_run` counts the cells **without** a post between two of them: with 4, a run may hold 4 `picket_run` cells in a row and then needs a post. Ends, corners, junctions and dots are posts, so a run's longest stretch is cut at every junction. Without a lone post piece (like `picket_post`), a run longer than `max_run` has no answer and the editor says so (**When a stroke can't be laid**).
- **Weights** are how often a piece is picked among those that fit. `picket_run` 3 and `picket_post` 1 give mostly runs with a post wherever the rule or the dice say so.
- Leave `mirror` out: a turn gives every orientation of these pieces.
- **Side effects of a style:** `wall` and `fence` leave the ground alone; a `path` or a `river` also writes the cells' terrain, and the editor keeps what was there (`under`) so deleting a stroke gives it back. A kit is checked as a whole: if a piece has no partner on one side it is **dead** and the check says `has no mate`.

Then `python tools/make_module_meshes.py`. *It knows only the looks of `path`, `wall` and `fence`: a new style gets the flat path look as a placeholder, which is enough to see the cells; model the real piece later and name it in `mesh`.*

### 3. Check and try it

1. `cargo run -p engine-content --bin content -- format`, then `-- check`. Expect nothing new. The check says `modules/picket_run: style "picket": no such stroke style (fence, path, river, wall)` if the entry is missing from `world.json`, and `settings/world: strokes: "picket": ...` for a wrong `kind` or `width`.
2. The check does not tell you a junction kind is missing from the kit. The editor does, when a stroke needs it: `The picket has no tee piece for 5, 3`. So draw a line, a corner, a branch (tee) and a crossing on a test map.
3. Open the editor, **Strokes** tool: `picket` is in its style list. Draw a long line (more than 4 cells): posts appear at most every 4 cells. Draw it again with **Re-roll** to see other choices. Save, and the map keeps `strokes` and `modules` as in `docs/maps.md`.

## Example 3: constraints and a recipe, in data

A volume module can say how many of it a map or a building must hold, and where people walk. A recipe forces a tagged piece where blocks make a pattern. Both are data; neither changes the starter kit's maps, because the starter kit declares no `count` or `walk`.

**A count.** In the module's file, `"count": { "min": 1, "max": 1, "scope": "map" }` says exactly one in the whole map; scope `building` says it for each building (blocks a cell or more apart are two buildings). Leave out `min` or `max` for no bound there, not both. The solver keeps it when it re-lays a window around an edit. If it can't, the window grows, and at its largest the editor says it can't be laid and keeps what was there.

**A walk.** `"walk": ["north", "south"]` lists the faces of a module one walks through (turned and mirrored with it). Each building's walkable nodes must then stay in one piece: two of them are joined where both walk through the faces they share. Don't give a module a `walk` that no other can meet.

**A recipe.** Copy `content/data/recipes/chimney.json` and its module `roof_chimney.json` (`docs/modules.md`, **Write a recipe**). The module carries the recipe's tag, so it is laid only where the recipe forces it, never freely. Make its mesh as in Example 1, and `content/data/maps/recipe_roofs.json` shows how a map with the pattern comes out. The six set-back and jetty recipes (`setback*.json`, `jetty*.json`) are the shipped examples of a pattern with a node above its origin (`at` `[0, 0, 1]`: the wall two slabs high over the piece) and, for the jetties, of a tag on more than one node; `docs/modules.md` (**Set-backs and jetties**) reads them node by node.

Run `-- format` and `-- check`. Expect one of these if something is wrong (copied from the tests):

| The check says | What to do |
| --- | --- |
| `count scope "group": map, building` | a volume module counts over `map` or `building` |
| `count: min 3 above max 2` | fix the bounds |
| `count: no min and no max: it limits nothing` | give a bound or drop `count` |
| `walk "top": no such face (north, east, south, west, up, down)` | use one of the six faces |
| `walk on a module filling nothing: nobody walks there` | `walk` is for a module that fills blocks |
| `modules: layer volume: no two walk modules meet through faces they both walk through: ...` | add a face to `walk`, or a module that meets it |
| `pattern [0, 0, 0]: no volume module fills low 1111, high 0000 with the tag "chimney" on a face: it's never forced` | a recipe's tag has no module: add one |

A test that loads a kit from data only, grows a volume and re-solves it is `crates/world/tests/declared_constraints.rs`, and `node tools/wfccheck.mjs` runs it as the step "constraints declared in data kept through growth and D2". *Watch out:* the shipped `chimney` recipe forces the middle of any flat roof exactly three tops long, so a count that needs those tops walkable can't be kept there.

## Tests that pin the committed kit

These tests describe the kit in `content/data/modules/`, its recipes and the maps laid with it as they are today, so a new module, style or recipe makes some of them fail. That is expected: update them in the same pull request, and say so in its description. Run `cargo test --workspace` and read which fail.

| Test | What it pins | Fails when | How to update it |
| --- | --- | --- | --- |
| `the_sample_kit_passes_with_its_coverage` (`crates/content/src/module.rs`) | the stroke pieces and their variants, and the volume sample's counts (27 variants, "7 of 70" and "7 of 55") | you add a stroke module (it reads every stroke file in the folder) or change one of the nine sample volume modules | by hand, and there are two asserts. The first is the count of stroke pieces, `(9, 19)`: change it to what the failure shows (`(9, 26)` after the `picket` example). The second is a formula for the stroke variants, `3 * (4 + 2 + 4 + 4 + 1 + 1) + 2`: do not copy a number into it, add your style's variants to it (the `picket` example adds 18, so 50 becomes 68). |
| `the_kits_meshes_load_inside_their_blocks` (`crates/world/src/laid.rs`) | that every volume mesh stays in its node's cube, touches the cube's walls only where its blocks are, has no face on a wall and 1 to 1,500 triangles; and a floor of 63 volume modules with a mesh | the mesh is a placeholder box, or reaches outside its blocks | remake the mesh with `make_block_kit.py` (Example 1). The count is a floor (`>= 63`), so a new module never fails it; leave the `63` alone. |
| `a_house_of_blocks_gets_walls_corners_roof_and_stairs` (`crates/world/src/volume.rs`) | the house in `content/data/maps/block_house.json`, laid again by the solver | a new volume module changes what the solver picks for the house | `cargo test -p engine-world --lib volume::tests::write_the_house -- --ignored` rewrites `block_house.json`. The new map shows in the pull request's diff: read it, and say why the pieces moved. |
| `the_golden_cases_lay_as_pinned` (`crates/world/tests/golden.rs`) | the lines of the committed golden cases in `crates/world/tests/fixtures/wfc_golden.json`, native and in the site | a module or style used by a golden case changes the pieces it lays | run `WFC_GOLDEN_WRITE=<case> cargo test -p engine-world --test golden` with the name of each case the failure shows (comma-separated for several): it lays those cases again and rewrites their `expected` lines. A name that is no case fails the test, and nothing is written. Then run `cargo test --workspace` again (the write run itself may fail once; the rerun must pass). `WFC_GOLDEN_WRITE=1` only fills a case whose `expected` is empty (a new case) and never overwrites one. The changed lines show in the diff; then run `node tools/wfccheck.mjs` so the site lays the same lines. |
| `the_recipe_map_builds_from_the_recipe` (`crates/world/tests/recipe_map.rs`) | the kit's recipes, by id in order (`chimney`, `jetty`, `jetty_corner`, `jetty_inner`, `setback`, `setback_corner`, `setback_inner`), and `content/data/maps/recipe_roofs.json` as its seed lays it | you add, rename or remove a recipe, or a new volume module changes what the solver picks on that map | by hand for the list, in id order. `RECIPE_MAP_WRITE=1 cargo test -p engine-world --test recipe_map` rewrites the map; read its diff and say why the pieces moved. |
| `the_sample_map_file_is_the_map_as_laid` and `the_sample_map_lays_each_case_whatever_the_seed` (`crates/world/tests/setbacks_jetties_map.rs`) | `content/data/maps/setbacks_jetties.json` as seed 0 lays it, and on its four massings 32 set-back pieces (two rings of 24 runs and 8 corners) and 46 jetty pieces, each at its node, over 8 seeds | a new volume module or a changed weight moves a piece on it, or a piece that fills a set-back's or a jetty's blocks and carries `setback` or `jetty` is added | `SETBACKS_JETTIES_WRITE=1 cargo test -p engine-world --test setbacks_jetties_map` rewrites the file (read the diff). The counts and the piece at each node are the cases' own: a new piece of these families means deciding what the cases expect. |
| `bake_maps_renames_and_lays_again_only_the_maps_laying_the_id` (`crates/world/tests/module_rename.rs`) | which committed maps lay `house_wall` and how many records each (`block_house` 9, `recipe_roofs` 6, `setbacks_jetties` 140; `3 maps put right`) | a committed map that lays `house_wall` is added, or laid again with other pieces | by hand: the lines the tool prints for that map, and the count of maps |
| `roof_cycles_the_set_back_and_jetty_pieces` (`crates/game/src/mapedit/blocks.rs`) | the Roof cycle's order at a set-back run (`skirt_run`, `ground_run`, `ledge_run`) and at a jetty's back (`block_1100_1111`, `jetty_back_run`) | a module that fills those blocks is added, renamed or moved in the kit's order | by hand: the two lists, in the kit's order (`docs/modules.md`, **Set-backs and jetties**) |

A module that nothing in these cases uses may leave the house and the golden lines as they are; the counts still change. Never raise a number to make a failure go away without knowing what you added. The solver tests `crates/world/tests/setback.rs` and `jetty.rs` count the set-back and jetty pieces on their massings and expect them nowhere else, so a new piece carrying `setback` or `jetty` changes what they expect too; and `node tools/blockcheck.mjs` (its step 7) reads the same sample map file (8 corners and 24 runs of set-back, 46 jetty pieces with one of each corner kind) before it opens it in the site.

<!-- checked: 2139b73+work | crates/content/src/module.rs, crates/world/src/laid.rs, crates/world/src/volume.rs, crates/world/tests/golden.rs, crates/world/tests/recipe_map.rs, crates/world/tests/setbacks_jetties_map.rs, crates/world/tests/module_rename.rs, crates/world/tests/setback.rs, crates/world/tests/jetty.rs, crates/game/src/mapedit/blocks.rs, tools/blockcheck.mjs -->

## When something goes wrong

### What the check says

The module messages are in the table in `docs/modules.md` (**What the check says**). These are the ones this guide's examples can raise:

| The check says | What to do |
| --- | --- |
| `modules/picket_run: style "picket": no such stroke style (fence, path, river, wall)` | add the style to `world.json`'s `strokes` (all four starter styles with it) or fix the module's `style` |
| `no style: a stroke module says the stroke style it's laid for` | add `"style"` |
| `occupancy on the stroke layer: only volume modules fill blocks` | a stroke module has `sockets`, no `occupancy` |
| `tags on the stroke layer: it has sockets` | write `sockets`, not `tags` |
| `post on the volume layer: only stroke modules have posts` | `post` is for stroke pieces |
| `modules: layer stroke: picket_end (turn 0, mirror 0) has no mate to the east` | a socket word has no partner: use the same word on both pieces |
| `settings/world: strokes: "picket": kind "ditch": one of path, river, wall, fence` | pick a kind |
| `settings/world: strokes: "picket": width 3 to 2: 1 to 8 cells, the least first` | fix `width` |
| `a wall changes no ground, so no terrain` / `a path needs a terrain` | a `wall` or `fence` has no `terrain`; a `path` or `river` needs one |
| `the stroke "path" from [1, 1]: no such style (fence, path, river, wall)` | a map names a style the world doesn't have |
| `modules/stone_post: no plain module fills its blocks (...)` | add a plain module with the same blocks |

### When a stroke can't be laid

The editor says it in the bottom bar, and the Solve section of the Strokes panel keeps the last three reports; nothing is written, the old pieces stay, and the cells are marked red (never saved). The messages (`docs/maps.md`):

- `The picket has no tee piece for 5, 3`: the kit lacks a piece open on exactly the sides this cell needs. Add the piece (end, line, corner, tee, cross or dot).
- `The picket pieces round 8 places can't be laid, the rule "no more than 4 of picket_run in a row" can't be kept, first stuck at 7, 0: change the blocks or the kit`: a run longer than `max_run` with no post piece to cut it. Add a lone post piece (`post: true`, two opposite sockets). This is a proof, so Re-roll is off.
- `A wall and a fence both go through 4, 4: one stroke piece a cell`: two styles meet in one cell; move one stroke.
- `The path from 1, 1 can't join "cell:0,0" and "cell:6,4": a gap of 6 cells between 3, 0 and 6, 4`: the path's anchors are not on one connected part.
- `The path climbs or drops between 2, 2 and 3, 2: its pieces are flat`: the ground steps between two cells of one stroke.
- `... the solver gave up after 100000 steps ...: Re-roll tries another seed`: not a proof; Re-roll lays it from the next seed. (The number is the step allowance: 100,000 for a window, and for a whole floor of more than 3,125 cells 32 steps a cell, so a big floor's report names a bigger number.)

### When a volume window can't be laid

- `the kit has no volume piece for the shape at 3, 4 level 0: change the blocks or the kit`: no module fills the blocks round a node. Add a plain module for that shape (the starter kit has all 55).
- `the volume pieces round 8 places can't be laid, the rule "at least 2 of door, wall among these 8 places" can't be kept, first stuck at ...`: a global rule (a count, a run, a connection) can't be kept in any window. It is a proof of the rule against the blocks; change the blocks or the kit.
- `... can't be laid, no pieces of the kit mate there ...`: the faces of the pieces that fit never agree; check the tags (a tag on a face mates only the same word or a face with none).
- `the volume pieces ... a run of pieces crosses the window's edge twice: Re-roll or an edit nearer tries again`.

### When nothing shows up

- The piece is never chosen: its shape or its tags never fit anywhere a block of that shape stands. Try the shape alone (no tags) to see it.
- The layer is off: **Solve** has a switch for volumes, curves and detail; a layer that is off lays no pieces and marks its places.
- You edited the map's `modules` by hand: don't (`CONTRIBUTING.md`); the solver may lay something else the next time. Pin a piece in the editor instead (Pin).
- The map's `wfc` header has another seed: the same blocks give other pieces with another seed, and Re-roll moves it.

### The solver's own check

Before a pull request that adds a module or a style, run `node tools/wfccheck.mjs` (`docs/maps.md`, **Solving, feedback and re-rolling**): its fuzz harness and golden cases hold the solver to its committed limits. A new module can change the golden lines and the house (above); the harness limits (`wfc_thresholds.json`) move only if a new kit makes solves take more steps, and then the new measure and its reason go in that file.

<!-- checked: f028de9+work | crates/content/src/module.rs, crates/content/src/model.rs, crates/content/src/lib.rs, crates/world/src/stroke_layer.rs, crates/world/src/solve_report.rs, crates/world/src/laid.rs, crates/world/src/kit.rs, content/data/modules/fence_run.json, content/data/modules/fence_tee.json, content/data/recipes/chimney.json, tools/make_module_meshes.py, tools/blender/make_block_kit.py -->
