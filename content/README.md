# content/: the game's own content

Everything the game is made of, as data: one JSON file per record, reviewed and merged
like code. This is what the public game ships.

- `data/<collection>/<id>.json`: the records. Collections: `types`, `creatures`, `moves`,
  `abilities`, `items`, `natures`, `growth_rates`, `egg_groups`, `regions`, `encounters`,
  `parties`, and for the world `settings`, `terrains`, `props`, `maps`, `spawns`, `worlds`,
  `templates`, `fx`, `modules`, `recipes`, and for particle effects `vfx` and `emitters`. Fields: `crates/content/src/model.rs` (the source
  of truth; `modules` in `crates/content/src/module.rs`, `recipes` in `crates/content/src/recipe.rs`, `vfx` and `emitters` in `crates/content/src/vfx.rs`).
  A `vfx` record is one particle system with its emitters inside; an `emitters` record is an emitter shared between systems, which a system's emitter `extends` (one level only: a lane it writes replaces the shared one whole). An emitter's `sim` is `"cpu"` when unwritten, and `"gpu"` is accepted for the later GPU path. The renderer type `ribbon` is reserved in the format and the check refuses it until it is built. The design is in `docs/vfx.md`.
- `assets/`: the pictures and sounds the records name. Paths in records are relative to
  this folder (`"front": "creatures/emberkit/front.png"` is `content/assets/creatures/emberkit/front.png`).
  The particle pictures in `assets/fx/` (a glow dot, an ember, a spark, a smoke puff and the six-frame flipbook `twinkle.png`) are original, drawn by `python tools/make_vfx_art.py`, white with their shape in the alpha (the particle's colour tints them), under this folder's licence like the rest.
- `bundle.json`: generated for the browser (`cargo run -p engine-content --bin content -- bundle content`,
  run by Trunk before each web build); not committed.

Rules:

- Ids are lowercase slugs (`a-z`, `0-9`, `_`), the file name is the id, and records
  refer to each other by id.
- Mechanics are named by `effect` keys the engine knows (moves, abilities), never by a
  record's id or name: a new ability can reuse a mechanic under its own name.
- Only original work goes here: no names, texts, pictures or sounds taken from other
  games. Local placeholders live in `temporary/`, which is never committed; a record here
  with the same id replaces the placeholder.

Check everything resolves: `cargo run -p engine-content --bin content -- check`.

An ability's `effect` must be a key the engine knows (`ABILITY_EFFECTS` in
`crates/content/src/model.rs`): the check flags any other key on a record in `content/`
(`abilities/<id>: effect "<x>", the engine knows no such mechanic`). An empty effect is fine,
and the placeholders in `temporary/` aren't checked.

**Items.** An item's `source` says where it comes from: `drop` (creatures leave it when they're beaten: their `drops` name it), `gather` (found in the world, in a container on a map) or left out (neither: bought, given or a story item). One field, so an item is never both; the check refuses any other word (`items/<id>: source "x" (drop, gather or none: an item is one or the other, never both)`). A container (a prop of category `container`, such as `item_ball`, placed with its `item`) may hold a gathered item or one with no source, never a droppable one, and the check says so (`maps/<id>: "item_ball" at [x, z] holds "fur_tuft", which is droppable: containers hold gatherable items`). The rules are in `docs/content.md` and `docs/maps.md`.

**Diving.** The effect `dive` (`content::DIVE` in code) lets the player take the party
underwater. One ally with it is enough: the party can dive when any member still with the
team has an ability with that effect. A creature with no ability set counts if any ability
its kind can have dives, because its ability is drawn at random in each battle. A lost
member doesn't count. `data/abilities/deep_lungs.json` ("Deep Lungs") is the first; give
the effect to any new ability, under its own name, the same way (`"effect": "dive"`).
Nothing else is needed on a creature, only the ability in its list.

Map makers: the water is where a cell's terrain is water, and the cell's level is the
**floor** under it; the surface is always level 0. So a sea is made of water cells at
levels -1 and below (see the levels above), and the diver can go down as far as the floor of
the cell they swim over. A cell at level 0 with water terrain is a surface with no depth: it
can be swum on but not dived into. The Abyss is never entered, at any depth. A prop that
blocks on a sea floor blocks that cell at every depth.

**Creatures underwater.** Below the surface, creatures swim in the open water around the
diver, with no zone needed. Who comes is set in the map's spawns record (`spawns/<map>.json`)
by `underwater`, a list of pools, each with a `condition` and `pools` by time of day
(`morning`, `day`, `night`), each a list of `[creature, level]`:

```json
"underwater": [
  { "condition": { "underwater": true, "elevation": [-3, -1] },
    "pools": { "day": [["finny", 6]], "night": [["finny", 6]] } } ]
```

A `condition` says where a pool applies, and a field left out matches everywhere:
`underwater` (`true`: only while diving, `false`: only on the surface or on land) and
`elevation` (`[least, most]`, both included: the diver's depth underwater, the cell's level
on land). The pools whose condition matches the diver's depth are put together. Open water
only fills while diving, so a pool with `underwater: false`, or with a lowest level of 0 or
above, is flagged by the check. An `encounter` takes the same `condition`; the wild battle
started from a roaming creature uses the first wild encounter whose condition matches and
whose pools list that creature (with none, the creature is only scenery and starts no
battle). Records without a `condition` load and save as before.

Up to 6 creatures swim at once, 4 to 12 cells from the diver, each at a level of its own
within 4 levels of the diver's, never under the floor or above the surface. They leave when the
diver surfaces, swims off, or is more than 4 levels away. A creature is drawn by how many
levels it is from the diver: on the diver's level at full strength, 1 away dimmed (55%), 2
away faint (25%), 3 or more hidden; it fades to a new look in 0.3 s when the diver changes
level. Only a creature on the diver's level, fully there, can be battled (touch it, or press A
facing it); dimmed and hidden ones can't, and don't block the way. The same holds on land: a
creature on another level can't be battled. The reasons are in `docs/research/underwater-spawns.md`.

Big maps are chunk files: `data/maps/<id>.json` says `"chunk": 64` and lists its
`terrains`, and `data/maps/<id>/<x>_<z>.json` holds each 64 × 64 square's cells as rows of
numbers (terrain index, level, tree area, zone); a square with no file is blank.

Levels: the world's `max_level` is 60 (`settings/world.json`; the check refuses one above 61). In a map's rows a level is one character, 0-9 and a-z for 0 to 35 and A-Z for 36 to 61; chunk files hold the number. `maps/tower_hill.json` is the test map for the top (a hill and a seven-floor tower house), checked in the browser by `node tools/towercheck.mjs`. See `docs/maps.md`.

Levels go from the world's `min_level` (-20, the ocean floor) to its `max_level` (60 in code, unless the file says otherwise), both in
`data/settings/world.json` (a record without `min_level` gets -20). In map rows, 0-9 then a-z
are as ever (0 to 35), A-Z are 36 to 61; -1 to -20 are `!#$%&()*+,-/:;<=>?@[` in that order, and `~` is the **Abyss**. In
chunk files a level is its number, and the Abyss is -128. Maps made with levels 0 to 35 load and save
unchanged.

Water shows the floor beneath it: the sea is at level 0, so a cell below 0 is seen through the
water, in full to 3 levels down, still clearly at 5, faint at 6 and gone from 7 (a deeper floor
is hidden). A floor of water terrain shows as a sandy seabed. The Abyss shows no floor: it reads as bottomless dark water. The sea's colours are
the map's most common oceanic water terrain, so give the map one; floor terrains should not be
water terrains.

The Abyss is a hole with no floor, reserved for quests and zones to come: nobody can walk
onto it, it is drawn as bottomless dark water, and the content check refuses anything placed on it (props,
actors, buildings, floorings, ramps, jump ends, link treelines, the start of new games). Zones,
tree areas and events may cover it. Paint it with the Ground tool's "Paint the Abyss" (or the red Abyss choice in the editor's level
row). The ocean floor is painted like any ground: choose a level from -1 to -20 (PageUp/PageDown
or +/-), tick "Set the level" and paint; the editor never refuses it and adds no water, it only
says in the bottom bar when no water lies beside what you painted.

Ground can be hollow: the editor's Dig tool opens **voids** (holes, tunnels, caverns) under a
cell's top. A map with voids says `"format": 2` and lists them: in rows, `"voids": [{ "at":
[x, z], "from": 3, "to": 5 }]` (open space from level `from`, the floor, up to level `to`,
the ceiling, which is always under the cell's top); in a chunk file, `"voids": [[x, z, from,
to]]` with x and z inside the chunk. Voids of one cell never touch (they merge) and none is in
the Abyss. A map without voids has neither field and is saved exactly as before; a `format`
above 3 is refused. An older build ignores `voids`, so don't publish a dug map to one.
A building's laid floors (`tiles`) and railings (`railings`, which make a map `"format": 3`)
are saved with it, so the game never solves them; see `docs/maps.md`.

A ramp can lie on a dug floor: its `floor` (a level, in a ramp's entry of `ramps`) is the
`from` of the voids under its cells, and it goes down one level to a floor dug there or to the
ground. Left out, the ramp is on the cells' top, and a map with no such ramp is saved as
before. The content check refuses one with no dug floor under a cell, under two levels of room
above it, rock, the Abyss, the map's edge or a floor with no room to walk past its foot, nothing
below it, or another ramp on the same floor; a ramp on the ground is also refused over a hollow
dug a slab under it. An older build ignores `floor` and shows a flat tunnel, so publish such a map
only to builds that have underground ramps. How to make one: the root `README.md`, **Ramps
underground**.

`modules/<id>.json` are the pieces the map's solver (WFC) lays, one corner of the cell grid
each: `id`, `layer` (`volume`, `stroke` or `detail`), `mesh` (a `.glb` under `assets/`; empty
only for a module filling nothing or everything), `weight` (1 to 65535), and when needed
`mirror`, `plain`, `occupancy` (volume: `low` and `high`, four of `0`/`1` each, north-west,
north-east, south-west, south-east), `tags` (volume, by face: `north`, `east`, `south`,
`west`, `up`, `down`; a face left out mates any), `sockets` (the other layers: one on every
face), `not_next_to` (module ids), and the kit's constraints on a volume module: `count`
(`{ "min": 1, "scope": "building" }`, scope `map` or `building`) and `walk` (the faces one
walks through: the walkable nodes of a building stay in one piece). The check names any of these out of place; the
contract is `docs/research/wfc-modules-format.md`. It also checks each layer's modules as one
kit: a variant (a module turned or mirrored) that nothing can stand beside, a module whose
blocks no `plain` module fills, and more variants than the solver takes (4096); and it notes
how many of the 70 ways to fill a node (55 counting mirrors) the plain modules cover. The
sample kit is the nine modules here, laid out in `maps/module_kit.json`; the volume
kit's meshes come from `tools/blender/make_block_kit.py` (a placeholder box per filled block
for a new module: `python tools/make_module_meshes.py`). How to write
one, and how to add one to the kit: `docs/modules.md`. A step-by-step guide with a worked
module, a worked stroke style and what the check and the editor say when it goes wrong:
`docs/module-guide.md`.

`recipes/<id>.json` are patterns of the volume layer: `id`, `layer` (`volume`), `turns` (also
look for it turned) and `pattern`, a list of nodes, each `at` ([east, south, up] from the
pattern's origin, 4 at most each way), `occupancy` (as a module's) and, on the nodes to
force, `tag`: where a map's blocks show the pattern, a tagged node may only take a module with
that tag on a face (when one fits there). The check names a wrong record, and a tagged node no
volume module could take (no module fills its blocks with that tag).

`content chunk MAP` converts a map, `unchunk MAP` converts it back. Worlds (`data/worlds/`)
place maps as pieces on one grid of cells; pieces may touch (a seam, walked across where the
levels match) but never overlap.

Props' real models are glTF files (`.glb`) in `assets/models/`, named by the prop's `model`
field; the Blender add-on (`tools/blender/`) writes both, and a `.glb` dropped on the
editor's asset browser gets its record written. The file keeps everything Blender exports
(materials, rigs, animations); the engine draws its triangles, base colours, textures and
vertex colours, and a rigged model plays its "idle" animation (else its first) in a loop.
A prop without one is drawn from its `parts`, a stand-in made of simple shapes. A prop's `light` is a light it gives off (`kind` "spot", a cone, or
"point", all around; `color`, `intensity` (1 is 1000 W in Blender), `range` in cells, a
spot's `cone` in degrees, `at` and `aim` from its origin before it's turned, `night`: lit by
night only): in Blender, a spot or point light object on the prop. A prop's `sound` is a
speaker on it (`file` under `assets/`, `volume`, `range` in cells, `at`): it loops where
the prop stands, fading with distance. A creature's `light` is the same, carried from its
feet with +z the way it faces (a tail light: `"at": [0, 0.5, -0.4]`, `"aim": [0, -0.3,
1]`); its `sound` is a loop it makes as it goes about, and its `cry` the one-shot it gives
when a battle starts. A prop's `unstackable` means nothing overlaps it
and it overlaps nothing (stairs, beds, shelves); `folders` lists the asset browser's folders
it's in (`Buildings/Inside` and `Buildings/Outside` are what the Build tool offers inside and
outside a building), its category's folder when left out.

A map's `actors` are the people, creatures and things with a life of their own: `id`,
`name`, `look` (`creature:<id>`, `sprite:<picture under assets/>` or `prop:<id>`), `at`,
`level`, `facing` (degrees clockwise from south), `moves` (`still`, `wander` within `area`
(x, z, width, height) or `path` along `path`'s cells), `speed` in cells a second, and its
`events`. The map's `events` and an actor's each have an `id`, a `trigger` (`interact`:
spoken to, `enter`: stepped on, `start`: the map starting), an `area` of cells (a map
event's), `once`, `if` and `unless` (flags), and a `script`: one action a line, in plain
words: `say [Who:] text`, `ask text -> label | text -> label`, `label name`, `goto name`,
`if flag goto name`, `unless flag goto name`, `set flag [value]`, `add flag value`, `clear
flag`, `move who x,z [x,z ...]`, `face who n|s|e|w|player|<actor>`, `wait seconds`, `show
who`, `hide who`, `sound file [volume]`, `camera x,z|who`, `warp map x,z`, `battle
encounter`, `end` (`who` is an actor's id or `player`; `crates/content/src/script.rs`). The
check reads every script: an action that isn't one, a label or an actor that isn't there,
a map or an encounter that doesn't exist. A map's `ambience` lists the sounds of the
place: `file` under `assets/`, `volume`, `when` (`always`, `day`, `night`, `morning`), and
for a sound of one spot its `area` and a `fade` in cells past its edge.

A placed prop (`props` on a map, on a building's floors and outside it) stays on its cells: `at` is their centre, and `offset` (x, z from it, within its cells) is where it stands within them. A placed container has `item`, the one item in it, picked up on foot once (the save's flag `took:MAP:X:Z`, X and Z the cell its centre is in); the prop's record may name an `emptied` look, another prop drawn in its place once the item was taken (`item_ball` becomes `item_ball_taken`, which has no parts and doesn't block, so the ball is gone and walked through).

`templates/<id>.json` keeps things to put down again anywhere: `name`, `size` (cells along
x and z), and `props`, `buildings`, `actors` and `events` as a map has them, placed from the
template's north-west corner with levels from its lowest ground. Its scripts may name
actors it doesn't hold (they're on the maps it's put down on); everything else is checked
like a map's.

Everything in this folder is licensed under Creative Commons Attribution-ShareAlike 4.0
(`LICENSE` here); the code outside it is under MIT or Apache-2.0.
