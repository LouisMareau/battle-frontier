# Modules: the pieces the map solver lays

A module is one piece of a building, a wall or a stretch of ground that the editor's solver can lay on a map. You write a module as a small JSON file and a model, and the solver turns, mirrors and fits it for you. This page is for whoever adds one. How a map keeps the pieces laid is in `docs/maps.md` (**Format 4: modules laid**). The design behind it is `docs/research/wfc-modules-format.md`. The code is `crates/content/src/module.rs` and `crates/content/src/socket.rs`.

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
| `layer` | `volume` (blocks of the building), `stroke` (pieces down a drawn path, wall or fence: one a cell) or `detail`. `detail` isn't built yet |
| `mesh` | the `.glb` under `content/assets/`, drawn at the node. Empty only for a module that fills nothing or everything |
| `weight` | how often the solver picks it, 1 to 65535 |
| `mirror` | `true` if its mirror image may be used too (left out when `false`) |
| `plain` | `true` for a piece with no tags: the solver's fall-back (left out when `false`) |
| `stairs` | `true` for a step one walks up and down a level: its low slab full, two side-by-side blocks of the high one (low `1111`, high `0011` turned); the content check refuses any other blocks (left out when `false`) |
| `occupancy` | `low` and `high`, as above (volume only) |
| `tags` | words on its faces (volume only; below) |
| `sockets` | words on every face of a `detail` module; on a `stroke` module, on each side (`north`, `east`, `south`, `west`) the stroke goes on through, and none on a closed side (below) |
| `style` | the stroke style a `stroke` module is laid for (`path`, `wall`, `fence`: the world's `strokes`); stroke modules only |
| `post` | `true` for a `stroke` piece with a post in it: a fence's `max_run` counts the cells between posts (left out when `false`) |
| `not_next_to` | module ids it is never laid beside, in any turn; written in order |

A field with its default value is left out when the file is saved. Run `cargo run -p engine-content --bin content -- format` and the files keep the standard layout.

## Turns and mirrors

You write a module once, in its **canonical orientation**: the one its occupancy and tags describe. The solver also tries it turned a quarter, a half and three quarters clockwise (seen from above), and, if `mirror` is true, mirrored left to right (east and west swap) and then turned. A turn is clockwise, and a mirror comes first, as a tile's `flip` does.

Each way a module is laid is a **variant**. A variant is named by its module, its turn (0 to 3) and its flip. Two ways that come out the same (a wall run turned twice, a mirror of a corner that equals a turned corner) are one variant, and the first is kept. Mirrors are tried before turns, so the plain, unmirrored model is the one used wherever it fits.

A map saves a laid piece by that name, never by a number, so adding a module to the kit moves no piece already laid.

**Weights.** A module's `weight` is shared between its variants. Its variants together weigh `weight x 840`, so `wall_outer_corner` (weight 2) has 4 variants of 420 each, and `wall_run` (weight 1) has 4 of 210. A module that turns into more variants does not get picked more often for it.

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

**A face with no tag mates anything** on the volume layer: leave a face out of `tags` and it fits any neighbour whose shape fits. This is how a plain module serves as a fall-back. Only the volume layer works so. A `detail` module carries a socket on every face (`sockets`, same words), and an absent one is an error, because nothing could say what it mates. A `stroke` module's sockets say where it's open: a cell of a stroke takes only a piece open exactly on the sides its stroke goes on through (an end one side, a line two opposite, a corner two others, a tee three, a cross four, a lone cell none), turned to fit, and along the stroke the two sockets that face each other must mate.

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
| `sockets: none on north (every face of the detail layer has one)` | put a socket on each face of that layer |
| `no style: a stroke module says the stroke style it's laid for` | add `style` |
| `plain, so it has no tags, sockets or not_next_to` | a plain module is untagged: drop `plain`, or the tags |
| `no mesh: only a module filling nothing or everything draws none` | name its `.glb`; the check also says when the file is missing |
| `not_next_to "arch", no such module` | fix the id, or remove it |
| `modules: layer volume: wall_run (turn 0, mirror 0) has no mate to the east` | that variant has nothing it can stand beside there: add a module with a face that fits (check the tag, or the shape), or fix the tag |
| `modules/wall_run: no plain module fills its blocks (low 0011, high 0000) in every way it's laid: add one with "plain": true, for the solver to fall back on` | add a plain module with the same blocks, like `pillar_run` beside `wall_run` |
| `modules: layer volume has 4100 variants, past MAX_VARIANTS (4096): the solver refuses it (BuildError::Variants(4100)); use fewer modules, or drop "mirror" where a turn gives the same` | the solver holds 4096 variants per layer: remove modules, or `mirror` where the mirror adds nothing |

Not an error, only a note: `modules: volume: plain modules cover 7 of 70 turn classes (63 lack one), 7 of 55 with mirrors (48 lack one)`. A small kit lacks most of the ways to fill a node; the note tells you how many.

A **dead variant** (the `has no mate` line) is checked for the whole kit together: if a variant has no mate in some direction, it is taken out, and then the check goes again, because that may leave another with none. A wall that stands on nothing is the usual case: a module filling only its low slab needs a module under it whose high slab has the same blocks. That is why the sample kit has ground and pillar modules beside its two walls.

## The sample kit

The sample kit is nine of the modules in `content/data/modules/` (the starter house kit below adds the rest), all `volume`, with placeholder models of one box per filled block. Together they make 27 variants, and no variant is dead.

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
4. Make the model. For a placeholder, run `python tools/make_module_meshes.py`: it writes a grey box for every filled block of every module that names a mesh. A real model is a `.glb` in `content/assets/models/`, modelled in the node's cube (one cell wide, one level high, its middle the origin; x east, y up, z south).
5. Run `cargo run -p engine-content --bin content -- format`, then `-- check`.
6. Read the check. If it says `has no mate` for your module, the shape of one of its faces has no partner in the kit: add the module that fits it (the ground under a pillar, for instance). If it says nothing but the coverage note, the kit is closed, and the count has gone up by one.

If your module has tags, it also needs a plain module with the same blocks in the kit (the check says so), so the solver can fall back on it.

## The starter house kit

The game's kit, in `content/data/modules/` beside the sample modules, is meant for blocks that make a house. It has a plain module for each of the 55 ways a node's eight blocks can be filled (`block_<low>_<high>`, for example `block_0011_0000`), so any blocks can be laid. On top are 8 decorated pieces with tags: `house_wall`, `house_window`, `house_corner`, `house_inner_corner`, `roof_slope`, `roof_end`, `roof_ridge` and `stairs` (the last four weigh 3 so they show up). It has no global constraints. Their models are placeholder boxes from `tools/make_module_meshes.py`, grey for plain and brick for decorated, not real models yet. The check's coverage note reads `55 of 70 turn classes (15 lack one), 55 of 55 with mirrors (0 lack one)`: the 15 are mirror images, which mirrored plain modules cover.

### Author a kit

1. **Start with coverage.** Give every class of blocks your buildings use a plain module (`"plain": true`, `"mirror": true`, no tags). The check's coverage note says what is missing. With all 55, any blocks can be laid.
2. **Decorate.** Copy a plain module's blocks into a new file, give it `tags` on the faces that should only meet the same word (`"west": "house", "east": "house"`), a `weight`, and a mesh. A tagged face mates only a face with the same word or a face with none, so the plain module keeps the kit closed.
3. **Make the model** (a placeholder by `make_module_meshes.py`, or a `.glb` in the node's cube), then `content -- format` and `content -- check`.
4. **Read the check** (the table above). `has no mate` means a decorated face has no partner: add one or fix the tag.
5. **Try it** in the editor: Blocks tool, build something, and see which pieces come out.
6. A **stairs** piece needs `"stairs": true` with low `1111` and high a turn of `0011`.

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
- The game ships no recipe yet.

<!-- checked: dbc756f | crates/content/src/recipe.rs, crates/world/src/volume/window.rs, content/data/modules/ -->

*The page's steps follow the check's own messages and the sample kit's files. I have not added a new module while writing it: the first one to do so should say here whether a step was missing.*

<!-- checked: 2987a72 | crates/content/src/module.rs, crates/content/src/socket.rs, content/data/modules/wall_outer_corner.json, content/data/modules/wall_run.json, tools/make_module_meshes.py -->
