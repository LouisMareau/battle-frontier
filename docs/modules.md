# Modules: the pieces the map solver lays

A module is one piece of a building, a wall or a stretch of ground that the editor's solver can lay on a map. You write a module as a small JSON file and a model, and the solver turns, mirrors and fits it for you. This page is for whoever adds one. How a map keeps the pieces laid is in `docs/maps.md` (**Format 4: modules laid**). The design behind it is `docs/research/wfc-modules-format.md`. The code is `crates/content/src/module.rs` and `crates/content/src/socket.rs`.

A step-by-step guide with a worked module and a worked stroke style is `docs/module-guide.md`.

The check, `cargo run -p engine-content --bin content -- check`, reads every module and says what is wrong. Everything quoted below as a message is what it prints, copied from its tests.

## What a module fills

The solver works on **nodes**: a node is the corner where four map cells meet, two slabs high. A module fills some of the eight blocks around that corner: four in the low slab, four in the high slab. In each slab the blocks are written in this order: north-west, north-east, south-west, south-east. North is up the map, east is to the right.

So `"low": "0001"` fills only the south-east block of the low slab. `"high": "0000"` fills nothing above.

## A module file

`content/data/modules/<id>.json`. The id is lowercase letters, digits and `_`, and the file name is the id. This is the sample kit's `wall_outer_corner.json`:

```json
{
  "id": "wall_outer_corner",
  "layer": "volume",
  "mesh": "models/wall_outer_corner.glb",
  "weight": 2,
  "mirror": true,
  "occupancy": {
    "low": "0001",
    "high": "0000"
  },
  "tags": {
    "east": "stone",
    "south": "stone"
  }
}
```

| Field | What it says |
| --- | --- |
| `id` | the module's name; other records and maps refer to it |
| `layer` | `volume` (blocks of the building), `stroke` (pieces down a drawn path, wall or fence: one a cell) or `detail` (a small piece laid on a slot: a railing, a kerb, a tuft; see **Detail layer** below) |
| `mesh` | the `.glb` under `content/assets/`, drawn at the node. Empty only for a module that fills nothing or everything |
| `weight` | how often the solver picks it, 1 to 65535 |
| `mirror` | `true` if its mirror image may be used too (left out when `false`) |
| `plain` | `true` for a piece with no tags: the solver's fall-back, laid only where no tagged piece is left to choose (left out when `false`) |
| `stairs` | `true` for a step one walks up and down a level: its low slab full, two side-by-side blocks of the high one (low `1111`, high `0011` turned); the content check refuses any other blocks (left out when `false`) |
| `overhang` | how far, in cells, its mesh may stand out of its blocks into its node's empty ones: a pent roof over a terrace. Up to `0.4`, never on a `plain` module (the solver's fall-back stays inside its blocks); the mesh test holds the model to it. The set-back's kerb pieces say `0.15` and its pent-roof pieces `0.4` (**Set-backs and jetties**, below). Where a run of it meets another kind of piece its end shows open, so give it tags its neighbours share. Left out when 0 (volume only) |
| `occupancy` | `low` and `high`, as above (volume only) |
| `tags` | words on its faces (volume only; below) |
| `sockets` | words on every face of a `detail` module; on a `stroke` module, on each side (`north`, `east`, `south`, `west`) the stroke goes on through, and none on a closed side (below) |
| `style` | the style a `stroke` or `detail` module is laid for (a stroke style such as `path`, `wall`, `fence`: the world's `strokes`; for a detail piece, the style of its slot, such as a railing's `iron`); those two layers only |
| `post` | `true` for a `stroke` piece with a post in it: a fence's `max_run` counts the cells between posts (left out when `false`) |
| `slot` | what a `detail` module stands on: `edge`, `vertex`, `face` or `cell` (detail only, required there) |
| `needs` | the tags a `detail` slot must carry for the piece to be laid there; written sorted (detail only) |
| `max_run` | the most pieces of this module in a row along a run of slots (detail edge pieces only; left out when 0) |
| `count` | `{ "min": 1, "max": 4, "scope": "group" }`: how many of this module a scope holds. On a `detail` module the scope is `group`, `run` or `building` (below); on a `volume` module it is `map` (every node of the map's blocks) or `building` (each piece of them: blocks a cell or more apart are two buildings, blocks touching at an edge or a corner one), and the kit turns it into a `Count` constraint of the solve. Leave out `min` or `max` for no bound there, not both |
| `walk` | the faces of a `volume` module one walks through, as authored: `["north", "south"]`, turned and mirrored with the module. The kit keeps the walkable nodes of each building in one piece (a `Connected` constraint over every module with `walk`, no anchor). Written in face order; left out when empty (volume only) |
| `not_next_to` | module ids it is never laid beside, in any turn; written in order |

A field with its default value is left out when the file is saved. Run `cargo run -p engine-content --bin content -- format` and the files keep the standard layout.

## Turns and mirrors

You write a module once, in its **canonical orientation**: the one its occupancy and tags describe. The solver also tries it turned a quarter, a half and three quarters clockwise (seen from above), and, if `mirror` is true, mirrored left to right (east and west swap) and then turned. A turn is clockwise, and a mirror comes first, as a tile's `flip` does.

Each way a module is laid is a **variant**. A variant is named by its module, its turn (0 to 3) and its flip. Two ways that come out the same (a wall run turned twice, a mirror of a corner that equals a turned corner) are one variant, and the first is kept. Mirrors are tried before turns, so the plain, unmirrored model is the one used wherever it fits.

A map saves a laid piece by that name, never by a number, so adding a module to the kit moves no piece already laid.

**Weights.** A module's `weight` is shared between its variants. Its variants together weigh `weight x 840`, so `wall_outer_corner` (weight 2) has 4 variants of 420 each, and `wall_run` (weight 1) has 4 of 210. A module that turns into more variants does not get picked more often for it. Weights choose among the tagged pieces that fit a node; a `plain` piece is picked only when none of them is left there, whatever its weight (among plain pieces, weights choose as usual). So a wall started in `house` pieces stays in `house` pieces from corner to corner, instead of a plain stone block showing up in it now and then as a patch of another tone; plain pieces still stand wherever no tagged one fits. The same holds for a step one slab high: it is laid in `stairs` from end to end wherever they fit (the plain `ground_run` only where they don't), so every node along its edge can be walked up; `block_house`'s step ring went from two `ground_run` to all `stairs`.

**How many ways a node can be filled.** Eight blocks give 256 fillings. Told apart only by turning, they are **70** kinds; if a mirror also counts as the same, **55**. A test counts both by brute force.

## Faces

A module has six faces: `north`, `east`, `south`, `west`, `up`, `down`. Two modules may stand side by side only when the faces that touch agree. You never write the **shape** of a face: it comes from the occupancy, and the two blocks across must match.

- A side face reads the two blocks it shows (low slab, high slab), each pair left to right as seen from outside. It is written `s:LL.HH`.
- `up` and `down` read the four blocks of a slab, as `p:abcd` (north-west, north-east, south-west, south-east). `up` is the high slab, `down` the low slab.
- A side face mates when its pair is the other's pair swapped (`s:10.00` mates `s:01.00`). A plan face mates when its string is equal.

The worked example, copied from the test `the_worked_example_has_the_designs_faces`:

| module | north | east | south | west | up | down |
| --- | --- | --- | --- | --- | --- | --- |
| `wall_outer_corner` | `s:00.00` | `s:10.00` | `s:01.00` | `s:00.00` | `p:0000` | `p:0001` |
| `wall_run` | `s:00.00` | `s:10.00` | `s:11.00` | `s:01.00` | `p:0000` | `p:0011` |

The corner's east face `s:10.00` mates the run's west face `s:01.00`: a run laid to the east of a corner joins it. The corner's south face `s:01.00` mates the north face of the run turned three times, `s:10.00`.

## Tags

A shape says whether two faces fit in space. A **tag** says whether they fit in style: a stone wall should not end at a brick one. A tag is written on a face, in `tags`:

```
tag  = name [ "+" | "-" ] [ "@" k ]
name = a lowercase letter, then lowercase letters, digits and _
k    = 0, 1, 2 or 3
```

(The check prints the same rule: `a name of a-z, 0-9 and _ starting with a letter, then + or - if it's chiral, then @0 to @3 on up and down`.)

Two tags mate when their names are equal and:

- **No sign:** `stone` mates `stone`.
- **A sign:** the signs are opposite. `edge+` mates `edge-`, and nothing else. This is for pieces that come in a left and a right: a hinge, a spiral, a stair that winds. `edge+` does not mate `edge+`, and does not mate `edge`.
- **A rotation index** `@k` (only on `up` and `down`): the way a profile on the top or bottom points, 0 north, 1 east, 2 south, 3 west. Both faces carry `@k` and the numbers are equal. `cap@1` mates `cap@1`, not `cap@2`.

Turning a module adds one to every `@k` (`cap@1` becomes `cap@2`); the signs stay. Mirroring a module flips every sign (`rim-@3` becomes `rim+@1`) and turns `@k` into `4 - k` (`cap@1` becomes `cap@3`; `cap@0` and `cap@2` stay). So a module with a chiral tag gets a different mirror image only if it says `mirror: true`.

**A face with no tag mates anything** on the volume layer: leave a face out of `tags` and it fits any neighbour whose shape fits. This is how a plain module serves as a fall-back. Only the volume layer works so. A `detail` module carries a socket on every face of its slot kind (`sockets`; see **Detail layer** below), and an absent one is an error, because nothing could say what it mates. A `stroke` module's sockets say where it's open: a cell of a stroke takes only a piece open exactly on the sides its stroke goes on through (an end one side, a line two opposite, a corner two others, a tee three, a cross four, a lone cell none), turned to fit, and along the stroke the two sockets that face each other must mate.

`not_next_to` lists the modules a module is never laid beside, in any turn or mirror. It works both ways, so naming a module in one is enough.

## What the check says

Each message is printed with `modules/<id>: ` in front for a module, or as the `modules: layer ...` lines for the kit as a whole. What to do:

| The check says | What to do |
| --- | --- |
| `weight 70000: 1 to 65535 (MAX_WEIGHT)` | give it a weight in range |
| `occupancy low "001": four of 0 and 1 (north-west, north-east, south-west, south-east)` | write four `0`/`1` characters |
| `no occupancy: a volume module says which blocks it fills` | add `occupancy` |
| `tags "top": no such face (north, east, south, west, up, down)` | use one of the six faces |
| `tags north: "Stone" is not a tag (...)` | write the tag as in the grammar above |
| `tags east: "cap@1": @k points a profile on up and down only` | move `@k` to `up` or `down`, or drop it |
| `sockets: none on end (every face of a detail edge piece has one)` | put a socket on each face of its slot kind |
| `no style: a stroke module says the stroke style it's laid for` | add `style` |
| `plain, so it has no tags, sockets, walk or not_next_to` | a plain module is untagged: drop `plain`, or the tags |
| `overhang 0.5: 0 to 0.4 of a cell out of its blocks (MAX_OVERHANG)` | let the piece stand out less: 0.4 of a cell at most |
| `overhang on a plain module: the solver's fall-back stays inside its blocks` | drop `overhang`, or make the piece a tagged one beside a plain twin |
| `overhang on the stroke layer: only volume modules stand out of their blocks` | drop `overhang` (stroke and detail modules) |
| `count scope "group": map, building` | a volume module counts over the map or each building |
| `count: min 3 above max 2` | swap or fix the bounds |
| `count: no min and no max: it limits nothing` | give a `min` or a `max`, or drop `count` |
| `count on a module filling nothing: no node holds it` | count a module that fills blocks |
| `count on the stroke layer: only detail and volume modules have it` | drop `count` from a stroke module |
| `walk "top": no such face (north, east, south, west, up, down)` | use one of the six faces |
| `walk names "north" twice` | name each face once |
| `walk on the stroke layer: only volume modules have it` | drop `walk` (stroke and detail modules) |
| `walk on a module filling nothing: nobody walks there` | put `walk` on a module that fills blocks |
| `modules: layer volume: no two walk modules meet through faces they both walk through: walkable nodes never join, so a building holds one at most` | no walk module can stand beside another with both walking through the faces they share: add a face to `walk`, or a module that meets it |
| `no mesh: only a module filling nothing or everything draws none` | name its `.glb`; the check also says when the file is missing |
| `not_next_to "arch", no such module (renamed: write its new id here; deleted: take it out)` | write the new id, or take it out of the list |
| `modules/wall_run: no such module, and 2 maps lay it: hillside (volume node [3, 1] slab 1), wide (volume node [1, 1] slab 0) (renamed: ...; deleted: ...)` | a module id some map still lays is gone from the kit: see **Renaming or deleting a module id** below |
| `modules: layer volume: wall_run (turn 0, mirror 0) has no mate to the east` | that variant has nothing it can stand beside there: add a module with a face that fits (check the tag, or the shape), or fix the tag |
| `modules/wall_run: no plain module fills its blocks (low 0011, high 0000) in every way it's laid: add one with "plain": true, for the solver to fall back on` | add a plain module with the same blocks, like `pillar_run` beside `wall_run` |
| `modules: layer volume has 4100 variants, past MAX_VARIANTS (4096): the solver refuses it (BuildError::Variants(4100)); use fewer modules, or drop "mirror" where a turn gives the same` | the solver holds 4096 variants per layer: remove modules, or `mirror` where the mirror adds nothing |

Not an error, only a note: `modules: volume: plain modules cover 7 of 70 turn classes (63 lack one), 7 of 55 with mirrors (48 lack one)`. A small kit lacks most of the ways to fill a node; the note tells you how many.

A **dead variant** (the `has no mate` line) is checked for the whole kit together: if a variant has no mate in some direction, it is taken out, and then the check goes again, because that may leave another with none. A wall that stands on nothing is the usual case: a module filling only its low slab needs a module under it whose high slab has the same blocks. That is why the sample kit has ground and pillar modules beside its two walls.

**How much memory the check takes.** For each variant and each face, the check keeps a row of bits saying which other variants may stand beyond that face, plus one row of bits for the variants still alive. At the most a layer may hold, 4096 variants (`MAX_VARIANTS`), six faces make 4096 x 6 x 4096 bits, 12 MiB. Measured at that ceiling (a debug build), the volume check peaks at about 13 MB and takes about 0.7 s, and a stroke kit, with four faces, at about 9 MB. A test holds the peak under **32 MiB** (`crates/content/tests/module_kit_memory.rs`). An older version kept a list of numbers for each pair and could take up to 800 MB at the ceiling; the answers are the same.

## Renaming or deleting a module id

A map keeps the id of each module it laid (see `docs/maps.md`, **Format 4: modules laid**). If you rename a module's file or delete it, those maps still name the old id. The game then draws plain grey boxes where the module stood, and the content check says which maps. The steps:

1. **Change the kit.** Rename the file and its `id`, or delete the file. Run `cargo run -p engine-content --bin content -- check`.
2. **Read what the check says.** Each affected node gets a line ending in a hint: `maps/hillside: modules: volume node [2, 1] slab 1: no such module "wall_gone" (renamed: `bake-maps --rename wall_gone=<new id>` names it anew on every map; deleted: `bake-maps --rename wall_gone=` lays its nodes again)`. After those lines comes one line for each missing id, naming every map that lays it and its nodes (the first 8 of a map, then `and N more`), maps in order of their id. It says too when another module's `not_next_to` still names the id. Maps in a chunk file are included.
3. **Put the maps right** with `bake-maps`, from the project folder:
   - **Renamed:** `cargo run -p engine-world --bin bake-maps -- --rename wall_gone=wall_new`. Every record of `wall_gone` is named `wall_new`, with the same place and turn. The new id must be a module of the same layer as the records, or the map is left as it was.
   - **Deleted:** `cargo run -p engine-world --bin bake-maps -- --rename wall_gone=` (nothing after the `=`). The records of `wall_gone` are taken out and the nodes laid again by the solver of their layer (volume, stroke or detail), so nothing is left as plain boxes. Only the nodes that used the id are laid again, with everything round them kept as it is. Neighbours change only when no piece fits beside them as they are; the tool then says `N places round them changed too`. A piece you put by hand loses its `by_hand` mark, since it was laid again. If a spot can't be laid, the map is left as it was and the tool says so.
   - `--rename` can be given more than once, and with `--temporary` it also reads the maps in `temporary/`. Railing pieces are never changed.
4. **Edit the `not_next_to` lists** that still name the id: the tool says which modules, and doesn't change them.
5. **Run the check again.** It should say nothing about the id. Commit the changed map files.

`bake-maps --rename` reads every map once, then reads and writes only the maps that lay the id, and only when their text changes. A map that doesn't lay it is untouched, and running the same command again changes nothing. It refuses when the old id is still a module ("still a module: rename or delete its file first"), and it says `no map lays it` when no map does. There is no editor button for it yet.

**What the plain-box fallback means.** It is only what the game draws for an id it can't find: grey boxes for the map's blocks round the node (nothing at all on a stroke or detail layer). The map still plays, but it looks wrong and the data is not mended. It is a way to keep going, not a state to leave a map in: run the step above.

## The sample kit

The sample kit is nine of the modules in `content/data/modules/` (the starter house kit below adds the rest), all `volume`, with real models made by `tools/blender/make_block_kit.py` (the faces between filled and empty blocks, bevelled, nothing on the cube's walls). Together they make 27 variants, and no variant is dead.

| id | low / high | tags | plain | weight |
| --- | --- | --- | --- | --- |
| `air` | `0000` / `0000` | none | yes | 1 |
| `solid` | `1111` / `1111` | none | yes | 1 |
| `ground_flat` | `1111` / `0000` | none | yes | 1 |
| `ground_corner` | `1111` / `0001` | none | yes | 1 |
| `ground_run` | `1111` / `0011` | none | yes | 1 |
| `pillar_corner` | `0001` / `0000` | none | yes | 1 |
| `pillar_run` | `0011` / `0000` | none | yes | 1 |
| `wall_outer_corner` | `0001` / `0000` | east, south: `stone` | no | 2 |
| `wall_run` | `0011` / `0000` | west, east: `stone` | no | 1 |

`content/data/maps/module_kit.json` lays each of them beside pieces it fits, so you can open it in the editor and see.

### Add a module

Say you want a plain module: a piece with no tags that any neighbour of the right shape may touch. Use `pillar_run.json` as your template.

1. Copy a plain file in `content/data/modules/` (`pillar_run.json`) to `<new_id>.json`. Set `id` to the same name, in lowercase.
2. Set `occupancy` for the blocks it fills. Keep `"plain": true`, `"mirror": true` and leave `tags` out. Pick a `weight` (1 is normal).
3. Set `mesh` to `models/<new_id>.glb`.
4. Make the model. For a placeholder, run `python tools/make_module_meshes.py`: it writes a grey box for every filled block of every module that names a mesh, and keeps a mesh it didn't write unless you pass `--force`. For the kit's own look, run `blender --background --factory-startup --python-exit-code 1 --python tools/blender/make_block_kit.py -- . --only <new_id>` (`tools/blender/README.md`); the same record gives the same bytes. A real model is a `.glb` in `content/assets/models/`, modelled in the node's cube (one cell wide, one level high, its middle the origin; x east, y up, z south).
5. Run `cargo run -p engine-content --bin content -- format`, then `-- check`.
6. Read the check. If it says `has no mate` for your module, the shape of one of its faces has no partner in the kit: add the module that fits it (the ground under a pillar, for instance). If it says nothing but the coverage note, the kit is closed, and the count has gone up by one.

If your module has tags, it also needs a plain module with the same blocks in the kit (the check says so), so the solver can fall back on it.

## The starter house kit

The game's kit, in `content/data/modules/` beside the sample modules, is meant for blocks that make a house. It has a plain module for each of the 55 ways a node's eight blocks can be filled (`block_<low>_<high>`, for example `block_0011_0000`), so any blocks can be laid. On top are 8 decorated pieces with tags: `house_wall`, `house_window`, `house_corner`, `house_inner_corner`, `roof_slope`, `roof_end`, `roof_ridge` and `stairs` (the last four weigh 3 so they show up). Thirteen more are laid only where a recipe forces them (**Write a recipe**, below): `roof_chimney` (low `1111`, high `0000`, tag `chimney` on its up face) where the `chimney` recipe says, and the twelve set-back and jetty pieces (`ledge_*`, `skirt_*`, `jetty_back_*`, `jetty_under_*`: **Set-backs and jetties**, below) where an upper storey's footprint changes. The kit declares no `count` or `walk`, so it has no global constraints. All its models are real: `tools/blender/make_block_kit.py` builds each from its record (stone for plain pieces, plaster, timber and a glass window for the house, tiles for the roof, a stone kerb and a tiled pent roof for the set-backs, timber soffits and brackets for the jetties), and a test (`the_kits_meshes_load_inside_their_blocks`) checks that each stays in its blocks, or within its `overhang` of them, and leaves its cube's walls bare. The check's coverage note reads `55 of 70 turn classes (15 lack one), 55 of 55 with mirrors (0 lack one)`: the 15 are mirror images, which mirrored plain modules cover.

### Author a kit

1. **Start with coverage.** Give every class of blocks your buildings use a plain module (`"plain": true`, `"mirror": true`, no tags). The check's coverage note says what is missing. With all 55, any blocks can be laid.
2. **Decorate.** Copy a plain module's blocks into a new file, give it `tags` on the faces that should only meet the same word (`"west": "house", "east": "house"`), a `weight`, and a mesh. A tagged face mates only a face with the same word or a face with none, so the plain module keeps the kit closed. The solver lays it only where none of the tagged pieces fits (**Weights**, above), so it doesn't break up a run of them.
3. **Make the model** (a placeholder by `make_module_meshes.py`, the kit's look by `make_block_kit.py`, or a `.glb` in the node's cube), then `content -- format` and `content -- check`.
4. **Read the check** (the table above). `has no mate` means a decorated face has no partner: add one or fix the tag.
5. **Try it** in the editor: Build tool (key 5), build something, and see which pieces come out.
6. A **stairs** piece needs `"stairs": true` with low `1111` and high a turn of `0011`.
7. A piece that must stand out of its blocks (a pent roof over a terrace) says how far with `overhang`, 0.4 of a cell at most and never on a plain piece; the mesh test lets it reach that far and no farther (**Set-backs and jetties**, below).

### Write a recipe

A recipe says: where the blocks make this pattern, the marked nodes must take a piece carrying this tag. It is a file `content/data/recipes/<id>.json`:

```json
{
  "id": "chimney",
  "layer": "volume",
  "turns": true,
  "pattern": [
    { "at": [0, 0, 0], "occupancy": { "low": "1111", "high": "0000" }, "tag": "chimney" },
    { "at": [1, 0, 0], "occupancy": { "low": "1111", "high": "0000" } },
    { "at": [-1, 0, 0], "occupancy": { "low": "1111", "high": "0000" } }
  ]
}
```

- `at` is a node offset from the pattern's origin: east, south, up, at most 4 each way. `occupancy` is the blocks that node must hold. `tag` (a plain name, no sign, no `@k`) forces a node to take a piece with that tag on a face; a node with no tag only has to match. `turns: true` also looks for the pattern turned.
- A recipe narrows choices before the solve and never breaks a rule: where it would leave a node with no piece, it is passed over there.
- The check says: `its id must be lowercase letters, digits and _`, `an empty pattern: it matches nothing`, `no node of its pattern has a tag: it forces nothing`, `pattern [x, z, y]: twice`, `more than 4 nodes from its origin`, `a tag on a node holding no block`, and, against the kit, `no volume module fills low 1111, high 0000 with the tag "chimney" on a face: it's never forced`. Only volume recipes are applied so far.
- The game ships seven recipes. `chimney`, in `content/data/recipes/chimney.json`, is the example above with `turns: true` and two more nodes: a flat roof exactly three nodes long (the middle one tagged `chimney`) with its two ends beside it (low `0101` at -2, low `1010` at +2). Without the ends it would put a chimney on every three tops of a long roof. The module `roof_chimney` carries the tag; `content/data/maps/recipe_roofs.json` shows it, with one chimney on the middle of its roof. The six others, `setback`, `setback_corner`, `setback_inner`, `jetty`, `jetty_corner` and `jetty_inner`, lay the set-back and jetty pieces (**Set-backs and jetties**, below): they are the shipped examples of a pattern with a node above its origin (`at` `[0, 0, 1]`) and, for the jetties, of a tag on more than one node.
- **A module carrying a recipe's tag is laid only where a recipe forces it.** Otherwise `roof_chimney` would be picked on every flat top. The solver leaves such a module out of every node's choices, unless it is the only piece that fills those blocks, and takes it back where a recipe forces its tag. A kit built from modules alone, with no recipes, holds nothing back. So a recipe's tag belongs on a module you want only there; a module you want everywhere must not use a tag any recipe forces. The Build tool's Roof place keeps to the same rule: its cycle through the pieces that fill a node's blocks offers a recipe-only piece only at a node where a recipe forces its tag, so a click on a flat top brings up the chimney only on the node where the `chimney` recipe puts one, while a click at a set-back's foot offers the pent roof, the plain piece and the kerb in turn (`docs/editor.md`, **Build**).

<!-- checked: 2139b73+work | crates/content/src/recipe.rs, crates/world/src/volume/window.rs, crates/world/src/kit.rs, crates/world/src/volume.rs, crates/game/src/mapedit/blocks.rs, content/data/recipes/chimney.json, content/data/recipes/setback.json, content/data/recipes/jetty.json, content/data/modules/roof_chimney.json -->

### Set-backs and jetties

An upper storey smaller than the one under it is a **set-back** (the terrace round a tower narrowing as it rises); one bigger is a **jetty** (a storey standing a cell out over the one below). To the solver both are blocks like any other, and every way of filling a node has a plain piece, so they always lay: these pieces only dress the step. They are data, twelve modules and six recipes, with no solver code. The design is `docs/research/build-mode.md` (section C2); how a map keeps them and what the player sees is in `docs/maps.md` (**Volume layer**, the **Set-backs and jetties** paragraph).

**The pieces.** All twelve weigh 6, say `mirror: true`, and come as a run, an outer corner and an inner corner (the notch of an L), each with a side tag of its own along the wall, so that one kind runs on from node to node and a kerb never meets a pent roof. The set-back pieces also carry the tag `setback` on one face, and the jetty pieces' side tag is `jetty`: those are the tags the recipes force, which keeps the pieces to where a recipe puts them (**Write a recipe**, above).

| id | low / high | tags | `overhang` | the model |
| --- | --- | --- | --- | --- |
| `ledge_run` | `1111` / `0011` | east, west: `ledge`; north: `setback` | 0.15 | the terrace, and at the upper wall's foot a stone kerb 0.1 out with a timber sill plate over it |
| `ledge_corner` | `1111` / `0001` | east, south: `ledge`; north: `setback` | 0.15 | the same round the upper storey's corner, mitred |
| `ledge_inner` | `1111` / `0111` | north, west: `ledge`; east: `setback` | 0.15 | the same into the notch of an L |
| `skirt_run` | `1111` / `0011` | east, west: `skirt`; north: `setback` | 0.4 | the terrace, and at the upper wall's foot a pent roof: a soffit 0.06 over the terrace, an eave board 0.32 out from the wall, three tile courses rising back to the wall at 0.48 |
| `skirt_corner` | `1111` / `0001` | east, south: `skirt`; north: `setback` | 0.4 | the same round the corner, mitred |
| `skirt_inner` | `1111` / `0111` | north, west: `skirt`; east: `setback` | 0.4 | the same into the notch |
| `jetty_back_run` | `0011` / `1111` | east, west: `jetty` | none | the lower wall's top under the overhang: the soffit in timber and two consoles against the wall |
| `jetty_back_corner` | `0001` / `1111` | east, south: `jetty` | none | the same round the lower storey's corner |
| `jetty_back_inner` | `0111` / `1111` | north, west: `jetty` | none | the same into the notch, with one console on the diagonal (two would meet there) |
| `jetty_under_run` | `0000` / `0011` | east, west: `jetty` | none | the upper storey's rim over air: the soffit, a bressumer along the rim's foot, two brackets half a cell apart |
| `jetty_under_corner` | `0000` / `0001` | east, south: `jetty` | none | the same round the rim's corner, with one bracket on the diagonal |
| `jetty_under_inner` | `0000` / `0111` | north, west: `jetty` | none | the same into the notch |

The models are built by `tools/blender/make_block_kit.py` from the records, in the kit's own colours (plaster, stone, timber and roof tiles): a set-back piece is its terrace (the low slab's top) with the kerb's or the pent roof's profile swept along the upper wall's foot, mitred at the corners; a jetty piece is its shell with the faces on the middle plane in timber (the soffit), a bressumer band along each rim face, and its brackets as separate pieces of timber under the soffit, more than 0.1 from the cube's walls. Each is well under the 1500 triangles the mesh test allows.

**Standing out of the blocks.** The kit's rule is that a piece stays inside its filled blocks and leaves its cube's walls bare where they are empty, so that any neighbour fits (`the_kits_meshes_load_inside_their_blocks` in `crates/world/src/laid.rs`). A kerb or a pent roof at a wall's foot stands over the terrace, which is the node's empty half, so it cannot keep that rule: either it is cut into the upper wall as a recess, or it is let out. The design first chose the recess (build-mode.md, C2 item 3); the test model showed that the game's camera, looking down at 58 degrees, hides a recess under the wall over it, so from the play distance it read as a flat band and could not be seen at all on a set-back looking east or west, and the user chose to let it stand out (C2 item 9). That is the `overhang` field: how far, in cells, a piece's vertices may lie outside its filled blocks, the side walls included, up to `0.4` (`MODULE_MAX_OVERHANG`), on the volume layer only and never on a plain piece (the solver's fall-back stays inside its blocks; the check refuses all three, **What the check says**). The kerb stands 0.1 out and says `0.15`; the pent roof's eave stands 0.32 out and says `0.4`. Everything else the test asks still holds: inside the cube, no face flat on a wall, 1 to 1500 triangles. A piece that stands out meets its own kind at the side walls, so the three shapes keep a set-back whole round its corners; where a run ends against another kind of piece its profile shows open, which is what happens at the ends of a set-back along one side of a storey whose other sides stand flush (the plain piece there has no profile to meet it).

**The recipes.** A ledge or a skirt is forced where a storey's wall two slabs high stands on the rim of the storey under it. The recipe `setback` tags the node whose low slab is full and whose high slab holds the wall's two blocks, and asks for the wall over it and for the upper storey solid behind the wall (the node south of it, `[0, 1, 0]`, full in both slabs):

```json
{
  "id": "setback",
  "layer": "volume",
  "turns": true,
  "pattern": [
    { "at": [0, 0, 0], "occupancy": { "low": "1111", "high": "0011" }, "tag": "setback" },
    { "at": [0, 0, 1], "occupancy": { "low": "0011", "high": "0011" } },
    { "at": [0, 1, 0], "occupancy": { "low": "1111", "high": "1111" } }
  ]
}
```

`setback_corner` and `setback_inner` are the same on `0001` and `0111`, the solid node behind the wall at `[1, 1, 0]`. A jetty is forced where a wall two slabs high stands one cell out over air with the lower storey's wall right behind it: `jetty` tags the back node (`0011` / `1111`) and the rim node one node north of it (`[0, -1, 0]`, `0000` / `0011`), and asks for the wall over the rim (`[0, -1, 1]`, `0011` / `0011`). `jetty_corner` tags the back corner (`0001` / `1111`), the rim corner at `[-1, -1, 0]` (`0000` / `0001`) and the two rim runs beside it (`[0, -1, 0]` `0000` / `0011` and `[-1, 0, 0]` `0000` / `0101`), under the wall at `[-1, -1, 1]`; `jetty_inner` tags the back inner (`0111` / `1111`), the two back runs beside it (`[0, -1, 0]` `0101` / `1111` and `[-1, 0, 0]` `0011` / `1111`) and the rim inner at `[-1, -1, 0]` (`0000` / `0111`), under the wall at `[-1, -1, 1]`. The corner and inner recipes reach the nodes beside a corner because the run recipe's pattern does not hold there. Every recipe turns, so a set-back or a jetty looking any way is dressed.

Because the pieces carry a forced tag, the solver leaves them out of every other node's choices: a staircase (its steps are a set-back's blocks, but one slab high), a wall one slab thick, an overhang two cells deep and the foot of a wall standing on the ground (which has the rim's blocks, `0000` / `0011`) keep their plain pieces; the set-back and jetty pieces take no other node's place (a map laid again may still change where plain pieces stood: plain pieces are the solver's last resort, **Weights**). Weight alone could not do this: the test model found that a weight of 6 against the stairs' 3 left most long runs mixed with stairs and plain pieces, and that a free rim piece landed on every wall's foot (build-mode.md, C2 item 9). The weights now only share a set-back between the two kinds: which one a set-back gets is the seed's choice, Re-roll may swap it, and two set-backs of one tower may differ. **Hollow rooms.** The inner foot of a wall of a hollow upper room standing on a solid floor holds a set-back's blocks with the wall over it; what tells it from a terrace is the node behind the wall, which the recipes ask to be solid. Behind a wall one cell thick is the open air past it, so no kerb or pent roof is laid inside the room (`a_hollow_upper_room_takes_no_set_back_piece_inside` in `crates/world/tests/setback.rs`). Two limits follow from the pattern reaching only one node: a room whose walls are two cells thick or more is solid behind its inner foot and still takes the pieces indoors, and a hollow upper room standing back from the storey under it, with walls one cell thick, gets no set-back pieces outside either. The jetty recipes need the rim over air, which a room's floor does not give, so no jetty piece is laid inside a hollow room (`a_hollow_upper_room_takes_no_jetty_piece_inside` in `crates/world/tests/jetty.rs`).

**By hand.** The Build tool's Roof place (`docs/editor.md`, **Build**) cycles through the pieces that fill a node's blocks, the recipe-only ones included where a recipe forces their tag at that node, in the kit's order from the piece laid there: at a set-back run `skirt_run`, then the plain `ground_run`, then `ledge_run` (`stairs` fills the same blocks and is tried, but the pieces round it keep their set-back tags, so mid-run it is passed over); at a jetty's back `block_1100_1111`, then `jetty_back_run`. Each click is one undo step and keeps its piece by hand; the Roof ghost shows the piece the next click puts, from the same list; undo gives the pieces back; a re-roll lays a set-back one kind all along and a jetty whole.

**Where to see it, and the tests.** `content/data/maps/setbacks_jetties.json` (24 by 24, laid at seed 0) holds a tower narrowing over three storeys, a jetty along a front, one round a corner and one into an L's notch, every node laid; `crates/world/tests/setbacks_jetties_map.rs` writes it (`SETBACKS_JETTIES_WRITE=1`) and pins it as the map its seed lays. `crates/world/tests/setback.rs` and `jetty.rs` lay each massing over 16 seeds and expect the pieces there and nowhere else, and `node tools/blockcheck.mjs` opens the sample map in the site. Adding a kind of set-back or jetty means three pieces with a side tag of their own, the `setback` or `jetty` tag on one face, an `overhang` if the model stands out, and nothing in the recipes, which force a tag and not a piece; the pin tests to update are in `docs/module-guide.md` (**Tests that pin the committed kit**).

<!-- checked: 2139b73+work | content/data/modules/ledge_run.json, content/data/modules/ledge_corner.json, content/data/modules/ledge_inner.json, content/data/modules/skirt_run.json, content/data/modules/skirt_corner.json, content/data/modules/skirt_inner.json, content/data/modules/jetty_back_run.json, content/data/modules/jetty_back_corner.json, content/data/modules/jetty_back_inner.json, content/data/modules/jetty_under_run.json, content/data/modules/jetty_under_corner.json, content/data/modules/jetty_under_inner.json, content/data/recipes/setback.json, content/data/recipes/setback_corner.json, content/data/recipes/setback_inner.json, content/data/recipes/jetty.json, content/data/recipes/jetty_corner.json, content/data/recipes/jetty_inner.json, crates/content/src/module.rs, crates/world/src/laid.rs, crates/world/src/kit.rs, crates/world/src/volume.rs, crates/world/src/volume/window.rs, crates/game/src/mapedit/blocks.rs, crates/world/tests/setback.rs, crates/world/tests/jetty.rs, crates/world/tests/setbacks_jetties_map.rs, tools/blender/make_block_kit.py, tools/blockcheck.mjs, content/data/maps/setbacks_jetties.json -->

## Detail layer: small pieces on slots

A detail piece is a small thing laid where the map's own shape asks for it: a railing along a drop, a kerb beside a path, a tuft of grass. You don't place one. The editor lists the **slots** of the map, says what is true at each (its **tags**), and the solver lays a piece in a slot only if the piece's `needs` are all among the slot's tags. How the map keeps them is in `docs/maps.md` (**Detail layer**). The design is `docs/research/auto-detail.md`. The code is `crates/world/src/auto_detail.rs` (slots) and `crates/world/src/detail_rules.rs` (rules).

### Slots and tags

A slot has a **kind**, a place in half cells from the map's north-west corner, a slab, a **style** (empty or a name) and tags.

| kind | where | its sockets | what the editor raises it for |
| --- | --- | --- | --- |
| `edge` | the edge between two cells | `start`, `end` | holes of buildings (`hole_edge`), drops of the ground or of a block's top (`cliff_top`, plus `block_top`), the two sides of a stroke (`path_side`, `water_side`, `wall_side`, and `fence_side` for a fence) |
| `vertex` | a cell corner | `join` | the points of the edges of one group, tagged with their junction kind: `end`, `line`, `corner`, `tee`, `cross`, `wall` |
| `face` | a face of a block | none | `exposed`, `grounded`, `wall_base`, `roof`, and the name of a tag on the up face of a module laid over the block (`ridge`, `underside`) |
| `cell` | a cell | none | `grass_border`, `path_side`, `wall_base`, `scatter`, `open` |

Nothing stands beside a ramp, the Abyss, the map's edge or a building's own cell as a `cliff_top`. The tag rules are in code: a new tag name needs a code change, not data. *The check doesn't yet refuse a `needs` that no rule raises: such a piece is never laid.*

### `needs`, `style` and `none`

A piece is a candidate for a slot when its slot kind and its `style` equal the slot's, and every word of its `needs` is a tag of the slot. A piece with no `needs` is a candidate at every slot of its kind and style. A word of `needs` may be a set, `end|line`, and then any one of them will do (the railing posts use this).

**`none`** is always a candidate: "nothing here". It is built in, it weighs the same as a piece of weight 1, and a slot that takes it has no record in the map. A slot whose only candidate is `none` binds nothing. The railings ask for a piece at every one of their slots, so a railing never goes missing.

### Sockets, variants and weights

An edge piece has two sockets, `start` and `end`; a vertex piece has one, `join`; face and cell pieces have none (a `sockets` key there is refused). Where an edge meets a vertex (at its first end, then its second) the two sockets must mate. A detail socket may be a **set**, `rail|post`: two sockets mate when they share a word. `none` says the word `none` on every face, so a piece that may end with nothing beside it writes `rail|none`. A set is allowed on detail sockets only, with plain words (no sign, no `@k`).

A detail piece has one variant, turned 0, plus one turned 2 (start and end swapped) when its two ends differ. Unlike the other layers, **each variant weighs the whole `weight x 840`**: a weight 3 piece with two variants gives two of 2520.

### `not_next_to`, `max_run` and `count`

- `not_next_to` holds across a tie (an edge piece and the vertex piece at its end are never a listed pair) and **along** a line: two edge slots on either side of a straight point are never a listed pair. The along links are built only when some piece names an edge piece in `not_next_to`.
- `max_run: 3` on an edge piece: no more than 3 of it in a row along a run. A run goes from one junction to the next, and closes into a ring when it comes back on itself.
- `count: { "min": 1, "max": 2, "scope": "run" }`: how many of the piece a scope holds. `group` is every slot of one style from one source; `run` is each run; `building` is every group handed in together, so the caller solves a building's groups as one problem. Leave out `min` or `max` for no bound there. A `min` the slots can't hold is refused with a proof.
- `max_run` and a `run`-scoped `count` are for edge pieces; the check says `max_run on a vertex piece: runs are of edge pieces`.

### Seeds, windows and re-roll

The detail layer has its own seed, `wfc.detail.seed` in the map, and it never uses the volume's or the strokes' seed (nor they its). Re-roll detail changes that one number and lays every detail piece again; no block, stroke or wall moves. At seed 0 a railing comes out as it always did. After an edit, the editor lays again only the groups with a slot that is new, retagged, restyled or whose piece no longer fits, and in each only a window of 2 steps along the slots' links, growing to 4, 6 and 8 if it can't be laid, with the pieces just outside kept. If it still can't, the old pieces stay and the status line says so. Pieces put by hand are never moved.

### Add a detail piece

1. Write `content/data/modules/<id>.json` with `"layer": "detail"` and a `slot`. Here is a kerb for the sides of paths (this is the one the world's tests lay, not a committed piece):

   ```json
   {
     "id": "kerb",
     "layer": "detail",
     "slot": "edge",
     "style": "path",
     "needs": ["path_side"],
     "mesh": "models/kerb.glb",
     "weight": 2,
     "sockets": { "start": "kerb|none", "end": "kerb|none" }
   }
   ```
2. Set `needs` to the tags that must be true, and `style` to the slot's style. A path's edge slots have style `path`; a hole's, the hole's railing style. Leave `needs` out to lay it at every slot of its kind and style.
3. Give it a socket on each face of its kind, with `|none` on any end that may stand free.
4. Make the model, run `cargo run -p engine-content --bin content -- format`, then `-- check`, and read what it says (the table above; the messages for the new fields are `no slot: a detail piece says where it stands (edge, vertex, face or cell)`, `needs "Cliff": not a tag, nor tags any one of which will do (...)`, `count: min 3 above max 2`).
5. Open a map in the editor and draw a stroke or block: the piece shows only where the tags match, and nowhere else.

*The game draws a building's railings. It doesn't yet draw other detail records, and no committed module is a detail piece: the 11 railing props are turned into detail modules on the fly (one per prop, the same id) and stay authored as props.*

<!-- checked: dbc756f+work | crates/content/src/module.rs, crates/content/src/socket.rs, crates/world/src/auto_detail.rs, crates/world/src/detail_rules.rs, crates/world/src/detail_layer.rs, crates/world/src/railings.rs, crates/content/tests/detail_modules.rs, crates/world/tests/detail_layer.rs -->

*The page's steps follow the check's own messages and the sample kit's files. I have not added a new module while writing it: the first one to do so should say here whether a step was missing.*

<!-- checked: f028de9+work | crates/content/src/module.rs, crates/content/src/module_use.rs, crates/content/src/socket.rs, crates/content/tests/module_kit_memory.rs, crates/world/src/module_rename.rs, crates/world/src/stroke_layer.rs, crates/world/src/detail_layer.rs, crates/world/src/bin/bake-maps.rs, crates/world/src/laid.rs, content/data/modules/wall_outer_corner.json, content/data/modules/wall_run.json, tools/make_module_meshes.py -->
