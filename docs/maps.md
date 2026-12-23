# Maps

What a map is made of and the rules of its world: cells, levels, ramps, jumps, diving, dug ground, terrains, water, wind, props, containers and the items in them, buildings, zones, actors and sound. Moved from the README, text unchanged. The editor that makes maps is in [editor.md](editor.md).

## Cells, ramps and jumps

A map is a grid. Each cell has a terrain and the level its ground stands at; a level is one
cell high: half a building's floor, which is the main character's height plus some room
(`settings/world.json`: 1.5 + 0.5 cells), so floors of buildings stack on every other step. Cells are stored as rows of characters
(`terrain` with a `legend`, `levels` as 0-9, then a-z, then A-Z (up to 61), below 0 and the Abyss as symbols: see
**Levels below 0 and the Abyss** below, `areas` for tree areas), props as a
list (`prop`, `at` in cells, `level`, `turn`, `scale`, `offset`, and a container's `item`: **Containers and gatherable items** below), the flooring out of doors as
`floors` (each cell's `tile` and `turn`, `flip` for one mirrored, `by_hand` for one put by
hand). A placed prop stays on
its cells once it's put down (`at` is their centre): it can stand anywhere within them
(`offset`), as far as its model leaves room; one that fills its cells, and every building,
stays exactly where it was put. A **ramp** (`ramps`: `at` its north-west cell, `size` along x
and z, `up` the way it rises, n, e, s or w, `rough` 0 to 1, `seed`) is a row of cells along
the top of a step in the ground, one cell deep and as long as you like, whose ground goes
down from their level to the ground past its foot, which must be a level down (one level
only: 2 down to 1, never 2 down to 0; the content check says so, and refuses one more than a
cell deep, on water, or over a building or another ramp). Its cells keep their level (the
upper one) and their terrain; the engine shapes their ground in place of the cliff, a little
uneven, each ramp its own way (bumps, its slope rounder in places and straighter in others
along it; none at its foot and top, which meet the ground flush), ragged rock showing down
its middle, and walls up its sides to the step's top either side; the cliffs and the ground
beside it meet its ground and its walls with nothing open between them (a higher cell's
outer corner over a ramp comes down square onto it rather than cut round). A **jump**
(`jumps`: `from` and `to`, two cells in a line with one cell between them, along x or z,
`one_way` when it's jumped from `from` only) takes the player from one end to the other over
the cell between, whatever's there (a ditch, a stream, a fence); its ends are on one level,
neither on water, on a ramp nor under a building, and each pair once (the content check says
so). Each end it's jumped from has a little ramp of its own ground poking out of its edge
towards the other, in the style of the cell's own edges: its top one slope from flush with
the cell's top up to its lip, a bevel round it at 45 degrees (its corners mitred), straight
down from there as a cliff goes; its terrain on top (grass on grass, dirt on dirt), rock
showing down its bevel and its sides as it stands taller above the ground.

## Map size and chunk files

A map is 2048 cells a side at most (a cell is about a metre: two kilometres); past 256 a side,
it's kept in **chunk files** (the editor switches to them, and the content check says so of a
record in rows). A big map is stored as **chunk files** instead: the record keeps its lists and says
`"chunk": 64` with a `terrains` list, and the cells live in `data/maps/<id>/<x>_<z>.json`,
one file per 64 × 64 square, as rows of numbers (the terrain's index in that list, with no
limit, and the level as a number: -20 to 60, -128 for the Abyss) with the tree areas and zones
the same way. A square with
no file is blank, so a large, mostly empty world costs little; an edit touches few files. The
editor reads either form and saves the one the map asks for ("Chunk files" in the inspector,
or in the New map box); `content chunk MAP` and `unchunk MAP` convert; `content check` reads
every chunk file. On the GPU a map is held square by square whatever its storage: the squares
within reach of the camera are built (a few per frame, nearest first) and the far ones dropped,
and an edit rebuilds only the squares it touched and works out again only what it can reach,
so even a 2000 × 1500 map takes any stroke or undo in under 26 ms a frame (Performance, big
maps).

## Levels below 0 and the Abyss

**Levels below 0 and the Abyss.** The ground goes from the world's `min_level` (-20, the ocean
floor) to its `max_level`, both set in `settings/world.json`; a record that doesn't say
`min_level` gets -20, and one that doesn't say `max_level` gets 60 (the code's default, and
what the game's world says; it was 20 before, too low for a seven-storey tower on a hill, a storey being two levels). The check refuses a `max_level` above 61, the highest level a row can write (`LEVEL_TOP`), and a building whose top floor stands above `max_level`. A level below 0 stands that many levels down, cliffs and ramps as above
(a ramp can go from 0 down to -1; none goes down from the lowest level). A cell can also be
the **Abyss**: a hole with no floor, kept for quests and zones to come. No ground, grass or
trees are drawn on it: it reads as bottomless dark water (see below); the cliffs round it go straight down to four levels under the
map's lowest ground (or under 0, if none is lower). Nobody walks onto it or out of it, no creature spawns on it, and the
content check refuses anything put on it: a prop, an actor, a building, a flooring, a ramp, a
jump's end, a link's treeline or the start of new games (zones, tree areas and events may
cover it). In rows, 0-9 and a-z keep their meaning (levels 0 to 35), the capitals A-Z are levels 36 to 61 (`A` is 36, `Y` is 60, `Z` is 61; they used to read as a-z, but the editor never wrote them, and no committed map has one), and the levels below 0 have characters of their own:

| level | -1 | -2 | -3 | -4 | -5 | -6 | -7 | -8 | -9 | -10 | -11 | -12 | -13 | -14 | -15 | -16 | -17 | -18 | -19 | -20 | Abyss |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| row | `!` | `#` | `$` | `%` | `&` | `(` | `)` | `*` | `+` | `,` | `-` | `/` | `:` | `;` | `<` | `=` | `>` | `?` | `@` | `[` | `~` |

In chunk files a level is its number, and the Abyss is -128. Maps made with levels 0 to 35
need nothing done to them: they read and save as before, character for character (a test
reads every map in `content/data/maps` and writes it back to the same text).

## Diving

**Diving.** With an ally whose ability has the `dive` effect (see `content/README.md`), the
player can walk from the shore onto water at its surface and swim. Water stops
them without such an ally. On water, **R** (`E`, PageDown or the right bumper; the "Next"
button) dives one level down and **L** (`Q`, PageUp or the left bumper; "Previous") rises one
level, each press moving exactly one level; they do nothing on land. The rules:

- A water cell's level is its floor. The surface is its body's (the sea's at 0, a lake's
  at its lowest rim; see "Water over the floor"), and the depth counts levels down from it,
  so a diver on a lake raised to 3 floats at level 3 and is at level 2 a level down. A dive
  stops at the floor ("Too
  shallow: the floor is here"), at the world's `min_level` ("No deeper than this"), and never
  enters the Abyss ("Nothing below: the Abyss"). At the surface, rising says "Already at the
  surface"; without a diver, diving says "No ally can dive".
- Under water a step is allowed onto a cell whose floor is at or below the current depth. A
  shallower floor is a wall, and so is a prop that blocks on the sea floor.
- Land can be stepped onto only at the surface, onto ground level with it. Ledges, jumps, free
  movement and crossing into the next map are off while swimming.
- The player sinks and rises smoothly, the camera follows, and the HUD adds "Depth N" (or "At
  the surface") to the map's name.
- At the surface of the sea, out where its waves move the water drawn, the player bobs up and
  down with them, exactly as far as the surface under them moves (the camera stays level). By
  the shore, on inland water and under water there's no bobbing, as the water doesn't move
  there.
- The depth isn't saved: loading a game stands the player at the surface.

## Dug ground: holes, tunnels and caverns

**Dug ground: holes, tunnels and caverns.** The **Dig** tool (last in the toolbar, key 8) takes
the block of ground under the pointer out of a hill, and nothing else: it remembers nothing
between clicks. A click removes the block the pointer is on, a top, a cliff's face or the wall,
floor or ceiling of a hollow. Digging the top block of a cell just lowers the cell a level;
digging a block under the top opens a **void** there and leaves the ground above as a roof (a
void always keeps at least one level of roof: one that reaches the top is a lower top). Voids
that touch merge. A drag takes one block from each cell the pointer crosses, the one it is on
when it gets there; the ground is read as it was when the stroke began, so a cell is never dug
twice in one stroke. To make a tunnel, click a cliff's face to open a hole, then click the back
wall of that hole, and so on, a cell deeper each time. The bottom bar says what was dug ("lowered
a level", "hollowed at level N") or why a cell wasn't. Ramps, buildings and the Abyss
aren't dug, and a top with a prop, an actor, a flooring or a jump's end on it isn't lowered (a
tunnel may still pass under it). A click or a drag stroke is one undo step; one that digs
nothing leaves none.

**The seabed can be dug.** A cell of the sea (water whose surface is 0) is lowered a level like
dry ground: it stays water, so the sea just gets deeper there, and its surface stays at 0. Two
things about water are still refused, each with its own message in the bottom bar. A lake's or
river's water (a surface above 0) isn't dug, because a lake's surface is that of its lowest rim
cell, so digging that cell would lower the whole lake ("a lake's water isn't dug, only the
sea's"). And no hollow opens under water: only the top of a water cell goes down ("no hollows
under water, only its floor goes down"); this may change when sealed caves come. The lowest
level still stops a dig, as on dry ground. The pointer's outline is red where a dig would be
refused. Build's blocks and the curve strokes (river, path) don't change: they still refuse water.

A column is stored as before, its top level, plus a sparse sorted list of voids (`at`, `from`,
`to`: the floor and ceiling of the open space, in levels). Everything on the surface (grass,
trees, props, buildings, ramps, zones, the far view) still reads the top. Each void is drawn
with a floor, a ceiling and rock walls, and a cliff it opens onto gets a mouth exactly as tall
as the void. A room of one level is a crawl hole: it can exist, but a character (1.5 cells
tall) is not meant to walk in it; two levels is the least that can be walked.

## Walking under a hill

**Walking under a hill.** The player stands on one **floor** of a cell: a tunnel's or a cavern's
floor (the void's `from`), or the cell's top. A step goes from the floor you are on to a floor of
the next cell that is level with it, and nothing else, so a tunnel under a hill's top is walked
without climbing the hill: the top is a level or more above the tunnel's floor, which is a ledge,
not a step. You change floor only where the ground itself changes: a tunnel's **mouth** (the
tunnel's floor level with the ground outside) or a **ramp**. Free movement follows the same
rules and slides along a tunnel's wall; the drawn height and the camera follow the floor. A room
needs two levels of height to be walked in (a crawl hole of one is never entered), and nobody
walks into the Abyss. Underground, stairs, jumps, ledges, swimming, crossing into the next map
and going inside a building are off (they are the surface's). Creatures and people stay on the
surface: one on the hill above doesn't block the tunnel below, nor the other way round, and a
walker in a tunnel can't talk to someone through the roof. Event areas (`enter`) carry no level, so
they still fire under a hill. A saved game stores the cell only, and a walker placed on a cell
with a tunnel stands on its top. The editor's `underfloor` hook gives the floor while
underground (empty on the surface).

## Ramps underground

**Ramps underground.** A ramp's `floor` says which floor of its cells it lies on. Left out, it is
the cells' top, as ever (every saved ramp is one, and a map with no underground ramp is saved
byte for byte as before). `"floor": -1` puts it on the tunnel or cavern floor dug at level -1
under its cells. Like a ramp on the ground it is a row one cell deep along the top of a step, it
goes down **one** level, and its foot is on the floor a level below, past its cells: another
tunnel's or cavern's floor, or the ground outside when a tunnel's mouth is a level above it.
It has one rule more than a surface ramp, since there is a roof: every cell of it needs two
levels of room above its floor. The content check and the editor refuse, and say why:

- its cells have no dug floor on that level ("there's no dug floor on level N");
- the room above a cell is under two levels ("no room to walk above it");
- past its foot is rock, the Abyss or the map's edge, or a floor with under two levels of room;
- there is no level below it (the world's `min_level`);
- another ramp is on the same cell and floor (a surface ramp and an underground one can share a
  column: they are different floors);
- a ramp on the ground over a hollow whose roof is one slab thick (the ramp's slope would cut
  through the roof).

Props and what lies along ramps (stairs, a mud slide) go on surface ramps only: none on a tunnel
floor. The Dig tool doesn't dig a cell with a ramp of either kind, so the roof over an
underground ramp can't be lowered.

*Linking a tunnel to the surface.* Two ways, as the ground outside the mouth lies:

1. **Level with the floor.** Dig the tunnel at the level of the ground outside: click the
   cliff's face at the block whose floor is the outside ground's level, then click into the
   hole, cell by cell. The mouth is open ground: nothing to place, you walk in.
2. **A level under the floor.** Dig the tunnel one level above the ground outside and lay a ramp
   from its mouth: Ground tool, **Ramps** tab, a drag along the tunnel's last cell with the
   pointer on its floor. The ramp's foot is the ground outside; the cell past it must be ground a
   level lower than the tunnel's floor, never two.

*Joining two tunnels (or a cavern).* Dig them a level apart and lay a ramp on the upper one's
floor, towards the lower one: its foot is the lower floor. Each ramp is one level; for a deeper
cavern, chain them (tunnel, ramp, a landing, ramp). A cavern reaches a tunnel the same way. A
cavern with no way in is allowed (sealed), if you want one for a quest.

*Making one in the editor.* Dig first, so the floors exist. With the Ramps tab open, the pointer
picks the floor under it: a tunnel's floor seen through its mouth, or, over the hill, the
working level where the cell is dug on it. The bottom bar says "A ramp dug on level N, 2 cells
long, its foot to the east". Picking, "Another look", Remove and Delete work as on the ground,
one undo step each. Where it can't be, the bar says why (the list above). The ramp tab hints
the same under ground.

*An older build* ignores `floor` on a ramp and shows it as a flat tunnel (its next save drops
it): publish a map with an underground ramp only to builds that have it, as with voids.

## The camera under a roof

**The camera under a roof.** When the walker is in a tunnel or a cavern, the camera cuts the
rock away over its room, so the room is seen as a room: everything above the room's ceiling inside a
cylinder about 3 cells wide round the line from the camera to the walker, and the near wall of
the room in front of the walker (a narrower tube), with a soft, dotted edge. Where the cut goes
through solid rock it shows the rock's section, dark, just under the walker's feet (never the
sky through the hill). The cut eases in as
the walker goes under, and out again over about half a second once they're outside; on the
surface nothing is cut and the ground is drawn as before. Props and people are cut with the
ground. The `ceilingcut` hook gives the amount (`0.00` to `1.00`). Not cut yet: grass blades on
a hill's top can show inside the cut, and the editor doesn't use the cut for the Dig and Ramps
tools, so aim at a cavern through its mouth or by the working level, as above. Shadows and
indirect light under a cut roof haven't been looked at.

## Underground ramps and the checks

**Underground ramps and the checks.** The rules above are in Rust (`Ramp::problems_on`, the
content check's `check_ramps`) and have tests there (`cargo test -p engine-content -p
engine-world -p engine-game`), among them: both links walked there and back, the ramp's height,
no open seam and no sky through its mesh from eight views, the saved form, and the walker's
floors. `WorldMap::unreached_floors` lists the walkable dug floors nobody can reach on foot (a
sealed cavern, a tunnel with no mouth or ramp), and a test runs it over every map in
`content/data/maps` (none may have one). `node tools/undercheck.mjs` is the browser check: on a
made-up dug map it walks in through a mouth's ramp, along a tunnel, up a dug ramp into a cavern
and back out, checks the walker's floor and height, the walls and the top it can't go through,
the camera's cut (and no sky through the hill), and the saved ramps' `floor`.
`node tools/rampcheck.mjs` still covers ramps on the ground; the other map checks (`levelcheck`,
`mapcheck`, `worldcheck`) hold no ramp or void logic and only need to pass. The design is in
`docs/research/underground-ramps.md`.

## Saved form of dug maps

**Saved form.** In rows, a map with voids has `"voids": [{ "at": [12, 7], "from": 3, "to": 5 }]`;
in chunk files each chunk has `"voids": [[4, 7, 3, 5]]` (x and z within the chunk, from, to), so
a dig touches only the chunks it is in. A map with voids is written with `"format": 2`; one
without has neither, so every map made before digging existed loads and re-saves to the same
text, and a map whose last void is filled goes back to the old form. A file with a `format`
above 6 (the newest, see below) is refused ("made by a newer editor") rather than opened with
parts missing. *An older build of the game reads a dug map without its voids, and its next
save would drop them: publish dug maps only to builds with the Dig tool.* The content check
reports a void with its floor not under its ceiling, outside `min_level` to `max_level`, in
the Abyss, reaching the top, touching or overlapping another, off the map, out of order or
outside its chunk, and voids in a map with no `format` 2.

**Format 3: buildings laid.** A building's floors keep what the editor laid for them: every
cell of a set-tile floor has its tile in the floor's `tiles` (as a hand-put one does, but not
`by_hand`), and a floor with a railed hole has a `railings` list: `{ "prop": "iron_baluster",
"at": [x, z], "turn": 90 }`, one per piece, `at` in half cells from the building's `at`, kept
sorted. A map is saved in the oldest format that holds it: one with a `railings` list says
`"format": 3`; one with voids only stays at 2; one with neither has no `format`, so old maps
re-save to the same text. A file with a `format` above 6 is refused. *A build that has the Dig
tool but not the bake refuses a format 3 map; only a build older than the Dig tool reads it
without its railings, and its next save would drop them.* The content check reports a
building that is not laid yet (a cell of a set-tile floor with no tile, a railed hole with no
`railings`), a railing piece whose prop is gone, and railings in a map with no `format` 3. A
map made before the bake (its buildings have set floors or railed holes) is laid when the
editor opens it, which marks it changed. Until then the game draws a building that is not laid
with every bare cell of a set-tile floor showing the floor's own tile unturned and no railing
pieces on its railed holes (edges of a style with no pieces are still drawn plainly). *Railings are now kept in the map's `modules` instead (**Detail layer**, below): a map with a `railings` list still loads, and its next save or bake moves the pieces there and makes it format 4.* Run
`cargo run -p engine-world --bin bake-maps` (add `--temporary` for the maps in `temporary/`)
on such maps, for instance old local ones: it lays every map file's buildings and rewrites
only the files that change.

## Format 4: modules laid

**Saved form.** A map can keep what the editor's solver (wave function collapse) laid on a grid of nodes, a node being the corner where four cells meet (see `docs/modules.md`). It is saved in five parts, each left out when empty, after `floors`, in this order:

- `blocks`, the volume layer's input: `{ "at": [4, 7], "slab": 3 }`, a cell and the slab on it, with an optional `style`. One block to a place, kept in order: row by row (z, then x), then up. A block fills open space only (above the cell's top or in a void, never its ground); adding one is the inverse of digging a slab, refused where a dig would be (a ramp, a building, the Abyss) and on any water, the sea included (the Dig tool alone may dig the seabed), or where something stands in that slab (more in a later section).
- `strokes`, the curve input: `{ "style": "path", "points": [[8, 14], [10, 14]], "width": 2, "seed_salt": 0 }`. `points` are in half cells from the map's north-west corner (`width` 1 and `seed_salt` 0 are left out), two or more of them. A path may also have `anchors`, `["cell:2,16", "actor:mira", "start"]`, the places it must join (left out when empty). Kept in order by style, then points.
- `modules`, what was laid: `{ "layer": "volume", "at": [5, 8], "slab": 0, "module": "wall_outer_corner", "turn": 1 }` (the detail layer's records read `at` in half cells: **Detail layer**, below). `at` is the node, from `[0, 0]` to the map's width and height; `slab` is the low slab of the node's two. `turn` (0 to 3, quarter turns clockwise), `flip` (mirrored first) and `by_hand` (put by hand, and kept as it is whenever the solver runs again) are left out when they are 0 or false. Kept in order by layer (its name), then row by row, then up.
- `under`, what lay on a cell before a path or river first changed it: `{ "at": [12, 9], "terrain": "grass", "level": 2, "voids": [[-2, 0]] }`, its terrain, its top and its voids (`voids` left out when it has none). One a cell, kept row by row, and only while some path or river still covers the cell.
- `wfc`, one entry per layer that has something laid: `"wfc": { "volume": { "seed": 1, "v": 1 } }`, the seed it was laid with and `v`, the solver's version then.

The sample is `content/data/maps/module_kit.json`: nine modules laid beside the ones that fit them, with a `wfc` header of seed 1 and `v` 1.

**The game never solves.** It draws what `modules` holds, each module's model at its node, mirrored first and then turned, as it was laid. `v` is only a marker for whoever lays the map again: the game never reads it to decide anything, so a map with a different `v` draws the same. Only the editor lays modules. The checks' map-editing hooks (`stroke:`, `solve:`, `review:`, `requests`) are ignored while the game is playing too, so a page script can't re-solve the played map.

**A module that is gone.** If a laid module's id is no longer in `content/data/modules/` (it was renamed or deleted), the content check says `maps/<id>: modules: volume node [5, 8] slab 3: no such module "wall_outer_corner"`, followed by what to do and one line naming every map that lays the id, and the game draws plain grey boxes there, one for each of the map's blocks round that node (nothing on another layer), rather than crashing or leaving a hole. Fix it with `bake-maps --rename old=new` (the module was renamed) or `bake-maps --rename old=` (it was deleted: only the nodes that used it are laid again, and neighbours change only when no piece fits beside them as they are, which the tool then says); the steps are in `docs/modules.md` (**Renaming or deleting a module id**).

**Chunk files.** A chunked map keeps `blocks`, `strokes`, `modules` and `under` in the chunk files, in the same record form, as a chunk's voids go in its file; only `wfc` stays in the map's own record. In a chunk, `at` is within the chunk. A node belongs to the chunk of its south-east cell, so on the map's last column or row its `at` equals the chunk's size. A stroke is in the chunk of its first point's cell, and keeps its half-cell coordinates for the whole map, because it can run out of the chunk. Rows and chunks hold the same data, and `content chunk` and `unchunk` carry them across.

**Order, and what a save keeps.** Every list is kept in the order above, so saving a map changes only the records that changed: edit one module's `turn` and one line of the file differs. A map using none of these lists is written exactly as before (a map with a floor `railings` list says `"format": 3`, voids only `"format": 2`, none no `format`; railings kept as detail records are format 4). A map with any of them says `"format": 4`, and one with `under` or a stroke with `anchors` says `"format": 5` (and one with wall openings `"format": 6`: **Format 6: wall openings**, below). A file with a `format` above 6 is refused ("made by a newer editor"), and the content check reports a map with these lists whose `format` is lower than 4, or lower than 5 with `under` or anchors. *A build older than the module bake reads such a map without them, and its next save would drop them: that is why they have a format of their own.*

The content check also reports a block outside the world's levels; a stroke with fewer than two points, off the map, of a style the world doesn't have, wider or narrower than its style allows, or with the same point twice in a row; anchors that aren't `cell:x,z`, `actor:<id>` or `start`, that aren't on this map, or on a style other than a path; an `under` entry off the map, out of order, twice, of a terrain that doesn't exist, with its top outside the world's levels or its voids not apart and under the top, or kept on a map with no path or river; a module turned past 3, or flipped when its module has no `mirror`, a module of another layer, two entries in one place, a list out of order, a layer with something laid and no `wfc` entry (or an entry with nothing laid), and `v` 0.

<!-- checked: f028de9+work | crates/content/src/model.rs, crates/content/src/lib.rs, crates/content/src/module_use.rs, crates/world/src/laid.rs, crates/world/src/module_rename.rs, crates/world/src/bin/bake-maps.rs, content/data/maps/module_kit.json -->

## Format 6: wall openings

**Saved form.** A door or a window can stand at any point on a wall face of the volume layer, not on a cell, so a facade need not be symmetric. Each is one record of the map's `wall_openings` list, after `under`: `{ "kind": "wooden_door", "at": [4, 7], "side": "s", "slab": 0, "u": 10, "v": 0, "w": 14, "h": 24 }`. `at`, `side` (`n`, `e`, `s` or `w`) and `slab` name the face of the block at that cell and slab that looks toward that side into open space. `u` is where the opening's centre is along the face, counted from the face's left end as seen from outside (on a south face from its west end, on a north face from its east end, on an east face from its south end, on a west face from its north end), and `v` is where its bottom is above the slab's floor; `w` and `h` are its width and height. All four are in sixteenths of a cell (a level is one cell high, so up is the same unit). `w` and `h` are left out when they are the kind's own: the prop's footprint width less a tenth of a cell at each end (3 sixteenths in all, so a one-cell door is 13 wide, the hole the old buildings' doors and windows cut) and its height (`round(height × 16)`). `kind` is the id of a prop of category `door` or `window`. The box may carry on past the face's ends along a straight wall, and up into the slabs above, as long as every face it covers is a block's exposed face. Nothing in the record is a cell index for the opening itself, so the same record can later stand on a round wall. The list is kept row by row (the cell's z, then x), then by slab, side (`n`, `e`, `s`, `w`), `u` and `v`, and left out when empty.

**Chunk files.** A chunked map keeps each opening in the chunk file of the cell it names, `at` within the chunk, as blocks are; the map's own record has none.

**Order, and what a save keeps.** A map with wall openings says `"format": 6`; a map without them is written exactly as before, so every map made before them loads and re-saves to the same bytes. *A build that reads format 5 refuses such a map rather than opening it and dropping its openings on the next save.* The old Build tool's doors and windows (`openings` on a building's floors) are a separate list with their own drawing and walking, untouched: a map with both draws both, and a map saved before this format loads and re-saves unchanged.

**How they are drawn and kept.** The solver never sees the openings, so re-solving, a re-roll or a pin cannot lose one. When the pieces are drawn, each wall piece the opening's box reaches is cut open against it (a piece may be cut by two or three of them), the kind's model stands in the hole and a timber reveal as deep as the old buildings' walls lines it. Where the solver had laid a `house_window` in the hole, the editor writes a plain `house_wall` over it by hand, turned as it was, in the same undo step. Taking out a block, building in front of a wall, raising the ground in front of it (the Ground brush, or an old-style building settling its cells) or making the map smaller past it, so that an opening's face is no longer open or no longer on the map, takes the opening away in the same step; undo gives both back. A door through a one-block wall, on both opposite faces, lets the walker through; a window never does. The editor's tool is in [editor.md](editor.md) (**Build**, Doors and windows). Templates that stamp blocks do not carry openings yet.

**What the check says.** The content check reports an opening whose kind is no prop, or a prop that is not a door or a window; a side that is not `n`, `e`, `s` or `w`; an opening with no size (no `w` and `h`, and a kind with no footprint or height) or one more than 64 cells either way; a `v` below 0 (its bottom under the slab's floor); a face with no block there, or with a block or the ground in front of it (past the map's edge is open); a box that leaves the wall (a face it covers past the end of the run or above the storey's top with no block, or one that is not exposed); two openings overlapping on one wall (the same side and the same line; the two faces of one wall don't overlap); an opening off the map, a list out of order, a chunked map's record with its own list, an opening in a chunk file outside its square (it is dropped), and a map with openings whose `format` is lower than 6.

<!-- checked: 2139b73+work | crates/content/src/model.rs, crates/content/src/lib.rs, crates/world/src/lib.rs, crates/world/src/laid.rs, crates/game/src/mapedit/openings.rs, crates/content/tests/map_openings.rs, crates/world/tests/wall_openings.rs -->

## Volume layer: blocks and their pieces

**What it is.** The editor's Build tool (`docs/editor.md`) saves one thing you chose, the `blocks`, and one thing the solver made from them, the `modules` of layer `volume`. Every corner where blocks meet (a node, see above) holds the eight blocks round it. Its piece must fill exactly those blocks, so the pieces always follow the blocks.

**Adding and removing.** `add_block` puts a block in open space and `remove_block` takes it out and hands back its style, so undo is exact. Add is refused where a dig is (water, a ramp, a building, the Abyss), where the slab is ground, where a block already is, past the map's levels, and where a floor, a jump end, a prop or a character is in the way. Remove is refused on an empty place or under a prop or character. Either one takes with it the doors and windows whose wall it closes or removes (**Format 6: wall openings**, above), in the same undo step. A dig that would leave a block floating is refused. The content check reports a block in the ground ("the block at x, z slab s is in the ground (the cell's top is T): a block fills open space"); a block inside a void is fine.

**Window solving.** An edit lays again only its **window**: the nodes within 2 cells of the changed blocks (and one slab up and down), plus any node that has a block and no piece. The nodes just outside the window keep their pieces and bind its edge. A piece put by hand (`by_hand`) is never moved. If the window can't be laid it grows to 4, 6 and then 8 cells. The solve is seeded from the map's id, the layer, the `wfc` seed, the window's first node and the solver's version, so the same edit on the same map gives the same pieces everywhere. What is laid replaces only the `modules` records inside the window, in order and all at once: a record outside is never touched, and one inside that keeps its module is written back as it was. So the saved diff of a one-block edit shows only records near it.

**The starter kit has no global constraints.** It holds a plain piece for every one of the 55 ways eight blocks can be filled, and a plain piece mates with any neighbour. So with the starter kit a window can't fail: every paint or remove commits. Global constraints (a minimum count of a piece, or a link that must stay connected) are only in code so far (`Rules::globals`); there is no data form for them yet.

**When a window can't be laid (decision D2).** With a kit that has such constraints, a window that fails even at 8 cells lays nothing. The map keeps its old pieces there, the editor marks the nodes unsolved (never saved) and offers Re-roll where another seed could help (**Solving, feedback and re-rolling**, below), and no piece that breaks a rule is ever written. The edit to the blocks itself stays.

**Recipes.** A recipe (`content/data/recipes/<id>.json`, see `docs/modules.md`) is data that narrows the window's nodes before the solve. It is checked by the content check; the game never reads it.

**Set-backs and jetties.** An upper storey smaller than the one under it (a set-back: a terrace, a tower narrowing as it rises) or bigger (a jetty: a storey standing a cell out over the one below) is only blocks, and the solver lays it with its plain pieces whatever its shape. Twelve pieces of the kit dress the step, through six recipes and no solver code (`docs/modules.md`, **Set-backs and jetties**). Where a wall two slabs high stands on the rim of the storey under it, the node at its foot takes a `ledge` (a stone kerb with a sill plate) or a `skirt` (a tiled pent roof whose eave stands 0.32 cell out over the terrace, its slope rising to about knee height); where a wall two slabs high stands one cell out over air, the lower wall's top takes a `jetty_back` piece (a timber soffit with consoles against the wall) and the rim over the air a `jetty_under` piece (the soffit, a bressumer along the rim's foot and a row of brackets). Each comes as a run, an outer corner and an inner corner (the notch of an L), so a set-back or a jetty is dressed all round, outside and into its inner corners, and a run is one kind from end to end: the pieces' side tags keep a kerb from meeting a pent roof; which kind a set-back gets is the seed's choice (both weigh the same), so Re-roll may swap it, and two set-backs of one tower may differ. Everything else stays as it was: a staircase (its steps are a set-back's blocks, one slab high), a wall one slab thick, an overhang two cells deep and the foot of a wall on the ground keep their plain pieces, because a piece carrying a recipe's tag is out of every other node's choices. Plain pieces are the solver's last resort (`docs/modules.md`, **Weights**), so an old map laid again may take house, roof or stairs pieces where it had plain ones. *What the player sees.* Under a jetty, the cell beside the lower wall is roofed by the soffit and its brackets, as any block overhead roofs the floor under it; on a terrace, the kerb or the pent roof runs along the upper wall's foot, and the pent roof hangs out over the terrace's inner edge (whether a walker there passes through its eave was not tried). The pieces are the outer surface only, as every piece of the kit is: a massing of blocks is solid inside (`solid` draws nothing), so there is no room under a set-back or a jetty to see them from. Inside a hollow upper room on a solid floor, the foot of its walls holds a set-back's blocks, but the set-back recipes also ask for the upper storey solid behind the wall, so a room with walls one cell thick gets no kerb or pent roof indoors, and no jetty piece either (a room's floor is no rim over air); a room whose walls are two cells thick or more still takes them indoors, and a hollow room standing back a cell from the storey under it gets no set-back pieces outside (`docs/modules.md`, **Hollow rooms**). The Build tool's Roof place cycles these pieces by hand (`docs/editor.md`, **Build**): at a set-back's foot a click offers the pent roof, the plain piece and the kerb in turn, at a jetty's back the plain piece and the jetty piece, each click one undo step that keeps its piece by hand, and a recipe-only piece is offered only where a recipe forces its tag. Undo and Re-roll treat them as any other laid piece. The sample map is `content/data/maps/setbacks_jetties.json`: a tower narrowing over three storeys, a jetty along a front, one round a corner and one into an L's notch, every node laid, written by its test as seed 0 lays it.

<!-- checked: 2139b73+work | content/data/recipes/setback.json, content/data/recipes/jetty.json, content/data/modules/skirt_run.json, content/data/modules/ledge_run.json, content/data/modules/jetty_under_run.json, content/data/modules/jetty_back_run.json, crates/world/src/volume.rs, crates/world/src/volume/window.rs, crates/world/src/kit.rs, crates/game/src/mapedit/blocks.rs, crates/world/tests/setback.rs, crates/world/tests/jetty.rs, crates/world/tests/setbacks_jetties_map.rs, tools/blender/make_block_kit.py, content/data/maps/setbacks_jetties.json -->

**The game.** It draws the saved pieces and never solves. A block's top is a floor to walk on, a block overhead roofs the floor under it, and a laid `stairs` piece carries you one level up or down. `solid` stays about the terrain only; blocks count as ground for walking. The test map is `content/data/maps/block_house.json`, a two-storey house with a `wfc` header of seed 1.

<!-- checked: 2139b73+work | crates/world/src/volume.rs, crates/world/src/volume/window.rs, crates/world/src/lib.rs, crates/content/src/lib.rs, crates/content/src/recipe.rs, content/data/maps/block_house.json -->

## Curves layer: strokes and their pieces

**What it is.** The editor's Strokes tool (`docs/editor.md`) saves the `strokes` you drew, the ground they changed (`under`), and the pieces the solver laid along them: the `modules` of layer `stroke`, one per cell, `at` the cell (`slab` 0). The style table is in the world's settings as `strokes` (left out while it is the starter set): `"path": { "kind": "path", "terrain": "dirt", "width": [1, 4] }`, `"river": { "kind": "river", "terrain": "water", "width": [1, 6] }`, `"wall": { "kind": "wall", "width": [1, 1] }` and `"fence": { "kind": "fence", "width": [1, 1], "max_run": 3 }`. A style's `kind` says what it does to the ground, `width` the widths it allows, and `max_run` the most cells between two posts. A new style is a new name. A river's terrain must be a water terrain.

**Snapped to cells.** A point is in half cells, so it sits on a cell's middle, edge or corner, and its cell is the point halved and rounded down. Each segment goes through every cell the straight line between its points touches, side to side: where the line crosses a corner it takes one of the two cells beside it, so the cells always make a 4-connected chain. The same stroke drawn the other way goes through the same cells. A stroke 2 cells wide or more also covers every cell whose middle is within half its width of the line. *Strokes are snapped to cells and will not feel gridless:* a diagonal is a staircase of cells and the pieces sit in their cells' middles. This is not Tiny Glade's free-form technique, and we don't claim it is.

**Junctions.** All strokes of one style make one network: where two go through a cell, they join there. A cell's junction kind comes from the sides its strokes leave by (the same rule as the railings): end, line, corner, tee, cross, or a single cell. Different styles never join, and two styles in one cell is an error.

**The ground.** A **path** writes its style's terrain on its cells, as the Ground tool's brush does. Water it crosses stays as it is (the path fords it), and so does a cell a river covers. A **river** lowers its cells with the Dig tool's own `dig`, a level at a time, to one flat bed, and gives them its style's water terrain. The bed is flat because of the water rules: a body of water has one surface, at its lowest edge cell (Water over the floor, below), so a river that stepped down would be dry above its lowest cell. The bed goes down to the lowest of its cells' tops and of the surfaces of the water it runs into (a lake, the sea at 0). Rivers that touch are one body with one bed, and water already there stays as it is. A hollow the dig opens just under the bed is sealed. **Walls** and **fences** don't change the ground. A path can't go on the Abyss or a building. A river can't go anywhere the dig refuses: a ramp, a building, the Abyss, a top something stands on, or below the world's lowest level. A refused stroke changes nothing.

**Deleting gives the ground back.** Before a path or river first changes a cell, what was there (terrain, top and voids) goes into `under`. Whenever a stroke changes, every cell it reaches is worked out again from `under` and the strokes still on it, and an entry no stroke covers any more is dropped. So deleting a stroke gives back exactly the ground it covered and keeps what other strokes do there, and changing a stroke gives the same map as deleting it and drawing it again. Draw and delete a stroke, and the map saves byte for byte as before.

**Window solving.** An edit lays again only the pieces round the stroke's cells as they were and as they are, plus the cells of other styles whose ground it changed. The window is every cell within 2 links of those cells along the network. The pieces just outside keep theirs and bind its edge. If the window can't be laid, it grows to 4, 6 and then 8 links. The solve is seeded from the map's `wfc.stroke` seed, the style's name, the `seed_salt`s of the strokes through the window, the window's place and the solver's version, so the same strokes and seed give the same pieces. The editor gives a map the `wfc.stroke` header (seed 1, the solver's version) with its first stroke, keeps a seed it already has, and takes the header away with its last stroke. Re-roll changes a stroke's `seed_salt`. Only the `modules` records in the window change.

**The rules a lay follows.** A cell takes only a piece open exactly on the sides its strokes leave by, and along every link the two sockets that face each other must mate (strict: nothing mates by default here, unlike the volume layer, `docs/modules.md`). A style with `max_run` (the fence) has a post at least every so many cells along each run between junctions. A path's anchors must all be on one connected part of the network. This is checked on the network before solving, and in the solve.

**When it can't be laid (decision D2).** The ground change stays, nothing is laid, the old pieces stay, and the editor shows the report and marks its cells (never saved): a gap between two anchors ("The path from 1, 1 can't join "cell:0,0" and "cell:6,4": a gap of 6 cells between 3, 0 and 6, 4", the nearest two cells of the two parts and the cells between them), an anchor not on the map or not on the path or beside it, a step in the ground between two cells of a stroke (the pieces are flat), a junction kind the kit has no piece for, two styles in one cell, or a window that doesn't fit at its widest.

**The game.** It draws the saved pieces, each at its cell's middle on its ground, and never solves: only the editor lays them. Walls and fences don't block walking yet. The kit is 19 modules in `content/data/modules/` (`path_*`, `wall_*`: end, line, corner, tee, cross, dot; `fence_*` with posts), described in `docs/modules.md`. `tools/curvecheck.mjs` checks all of this in the built site: paths with every junction kind, a walled yard, a fence, a river from a hill down to the sea, an anchored path and its gap report, a change that touches nothing outside its window, delete and one undo, the same strokes giving the same pieces, and the game drawing them without the solver.

<!-- checked: dbc756f+work | crates/world/src/curves.rs, crates/world/src/stroke_ground.rs, crates/world/src/stroke_layer.rs, crates/world/src/wfc/local.rs, crates/game/src/mapedit/stroke_edit.rs, crates/content/src/model.rs, crates/content/src/lib.rs, crates/world/src/laid.rs, tools/curvecheck.mjs -->

## Detail layer: railings and other small pieces

**What it is.** After the volume and the stroke layers, the editor lists the **slots** of the map (the edges of a building's holes, the drops, the sides of strokes, the faces of blocks, cells), tags each, and lays small pieces in them: `docs/modules.md` (**Detail layer**) says what a piece is and how to add one. Railings are the first pieces on it. What it lays is saved as `modules` of layer `detail`; it is never solved by the game.

**Saved form.** `{ "layer": "detail", "at": [11, 6], "slab": 2, "module": "wood_railing", "turn": 1 }`.

- `at` is in **half cells** from the map's north-west corner, the unit strokes use: even, even is a cell's corner, one odd is an edge between two cells, odd, odd is a cell's middle. On the other layers `at` is a node, so this layer reads `at` twice as fine.
- `slab` is the level the piece stands on. A building's floor is its level plus the floor's number times the levels of a floor.
- `turn` is quarter turns clockwise. For a span along a wall it is 0 along x and 1 along z, plus 2 for the piece turned round; for a post it is the way of the first span at its point.
- One place may hold two records on this layer (two railing styles have posts on the same point), so the check's "two modules there" counts the module too. On the volume and stroke layers a place still holds one.
- A detail record naming a railing prop is a railing piece: a prop id is accepted as a module id here. Any other unknown module is refused.

**Chunk files.** A record lives in the chunk of the cell its point is in (the point halved and rounded down), with `at` in half cells from the chunk's corner. On the map's last row or column the cell is the chunk's last.

**`wfc.detail`.** `"wfc": { "detail": { "seed": 0, "v": 1 } }` is added with the first detail record and left out with the last. The seed is the detail layer's own: it is never mixed with the volume's or the strokes', so changing it moves detail and nothing else in the file. At 0 a railing comes out exactly as the old solver put it. A group's seed comes from its source (a building floor, a style, a place) and this seed, so the same map gives the same pieces everywhere.

**Moving old railings.** A format 3 map keeps its railings on its floors (`railings`). The editor, `bake-maps` and the first save move them into `modules` (the `at` becomes the building's `at` doubled plus the piece's, in half cells) and the map becomes format 4 with a `wfc.detail` header. When the map is read, a detail record standing on an upper floor of a building is taken back onto that floor as its railing, so the game and the Build tool keep their building view; a record on a ground floor or off any building stays a record. *A build older than this reads a format 4 map without the detail records, and its next save drops them.* The content check names a railed hole with no detail records on its edges ("not laid yet"), and a piece of a prop that is gone.

**After an edit.** The detail layer finds what changed by reading the map, never by being told: a slot is dirty when it is new, changed its tags or style, shares a corner with a slot that went, or its laid piece no longer fits it. Each group with a dirty slot is laid again in a window of 2 steps along its links, growing to 4, 6 and 8, with the records at the window's edge kept; the new records replace the old ones in the window all at once, and nothing outside it is touched. A window that can't be laid keeps the old pieces and the editor says so. A piece put by hand is never moved. A blocks (Build), Strokes, old-style building, Dig or Ground edit does this inside its own undo step, so one Ctrl+Z takes back the edit and its detail together. An old-style building edit means placing, turning, moving or deleting one and putting down a template that has buildings; Ground means a level or terrain paint. A held stroke (Ground, Dig) lays its detail once, when the stroke ends, never on every frame. *Editing a terrain record itself (its pattern, which decides what counts as grass) does not lay detail again: the next edit round those cells or Re-roll detail does.* *A building's railings are still laid again by style on their floor when its hole changes: an edit to a hole may change the other holes of that style on the floor.*

**Re-roll detail.** The editor's button sets `wfc.detail.seed` to the next number (never 0 again), keeps pieces put by hand, and lays every group whole from the new seed. Blocks, strokes, the volume and stroke pieces and their seeds don't change. It is its own undo step. A group that can't be laid keeps its old pieces.

<!-- checked: f028de9+work | crates/world/src/detail_layer.rs, crates/world/src/bake.rs, crates/world/src/railings.rs, crates/content/src/building.rs, crates/content/src/model.rs, crates/content/src/lib.rs, crates/game/src/mapedit/detail.rs, crates/game/src/mapedit/build.rs, crates/game/src/mapedit/dig.rs, crates/world/src/lib.rs, crates/game/src/mapedit/templates.rs, crates/game/src/mapedit.rs -->

## Solving, feedback and re-rolling

**The path from an edit to the file.** The editor *solves* after an edit: it picks the pieces (modules, `docs/modules.md`) that fit the blocks, strokes and slots round the change, and *bakes* them into the map as `modules` records (Format 4, above). The game only reads the baked records. Each layer solves in a **window** round the edit and leaves every piece outside it alone: the volume layer's nodes within 2 cells, the curves layer's cells within 2 links, the detail layer's group of slots within 2 steps. A window that can't be laid grows to 4, 6 and then 8. A blocks (Build) or Strokes edit lays its own layer and then the detail round it, and one Ctrl+Z takes back both. An old-style building, Dig or Ground edit (level and terrain paints) has no layer of its own to lay: it lays the detail round what it changed, in its own undo step, and a Dig or Ground stroke does so when it ends. Editing a terrain record itself does not re-lay detail.

**What a failed solve does (decision D2).** Nothing is written. The map, the bake and the seeds stay byte for byte as they were, what you chose (the block, the stroke) stays, and no piece that breaks a rule is ever saved. The editor then says why, in the bottom bar and in the **Solve** section of the Build and Strokes panels (the last three reports):

- *Which place and which rule.* A report names the places in the window (the first is where the solver got stuck, in cells and levels; detail positions in half cells, `3.5, 4 level 1`) and the rule that couldn't be kept in words, made from the kit's data: "at least 2 of door, wall among these 8 places", "no more than 3 of post in a row", "the walkable places in one piece". The bar shows the first line, the Solve section adds the first six places and the last pieces tried. The culprit place is ringed in yellow on the map. A message never carries debug text.
- *Four kinds.* The kit has **no piece for a shape** (change the blocks or the kit); the pieces that fit **can't be arranged** under the rules (the same); the solver **gave up** before it knew (it ran out of steps or backtracks: another seed may work); a run of pieces **crosses the window's edge twice** (another seed or an edit nearer may work).
- *Unsolved marks.* The places whose old piece is kept, or has none, are marked in red. The marks are the editor's alone and are never saved: they are worked out again from the map when it is opened, and on undo, redo and when a layer is switched back on. So a map reopened shows what still doesn't fit. *The detail layer doesn't work its marks out again yet: they come from the report of the edit that failed.*

**Re-roll.** When another seed could lay the pieces (never after "no piece" or "can't be arranged": those are proofs, and the button says why it is off) **Re-roll** lays them again from the next seed, as one undo step. It uses the marked places, or else the window laid last. In the Build panel it adds 1 to the `wfc.volume` seed; in the Strokes panel it adds 1 to the `seed_salt` of the strokes through the cells; **Re-roll detail** adds 1 to `wfc.detail.seed`. A re-roll that fails changes nothing, seed included (detail is the exception: a group may lay while another doesn't, so its seed moves first). If the new seed gives the same pieces the bar says so. The same seed always gives the same pieces.

**Pinning by hand.** A piece marked `by_hand` is kept as it is by every solve and re-roll round it, however far the window grows. In Build, Alt held with Walls (a click, or a drag over several blocks; again to unpin) pins the pieces round a block; in the Strokes panel **Pin its pieces** / **Unpin its pieces** works on the picked stroke's pieces; one undo step each. A pin has one limit: a piece whose own blocks change (or a stroke piece whose links no longer fit) is replaced, since it can't stay. Detail pieces put by hand are kept in the same way; there is no Pin button for them yet. The mark is saved in the record (`by_hand`, Format 4, above), so it travels with the map.

**Layer switches.** The Solve section has a checkbox for each layer: volumes, curves and detail. A layer that is off isn't solved: an edit is made, no pieces are laid for it, and its places are marked. Switching it on lays what was left, as one undo step (none when nothing changed). Detail keeps what changed meanwhile, so switching it on lays round everything changed since. The switches are the editor's session only, never saved.

**Adding pieces.** To add a module or a stroke style, with the messages the check and the editor give when it goes wrong, follow `docs/module-guide.md`.

**The kit's own tests.** `cargo test --workspace` already holds the solver's checks (a deliberately broken kit gives the message and leaves the map as it was; pinned pieces survive 200 rounds of edits and re-rolls; undo restores exactly). `node tools/wfccheck.mjs` is the solver's whole check, to run before a pull request that touches solving or a kit (`docs/development.md`):

1. the **fuzz harness**: about 2,500 random block and stroke edits on fixed seeds, in five specs (`volume_starter`, `volume_random` and `volume_count` for blocks, `curves_styles` for strokes, and `detail_edits`: 14 maps of 20 block and stroke edits, each followed by the detail re-lay, with a small kit of detail pieces of its own because the game ships none yet), each result checked by a checker that doesn't trust the solver (one piece per node, every piece filling its blocks, neighbours mating, counts and run lengths kept, nothing outside the window moved, a failure leaving the bake as it was, undo exact). It must stay within the limits in `crates/world/tests/fixtures/wfc_thresholds.json` (the 99th percentile of solver steps, the share of edits that fail, the total steps), each with the reason it is there. A table of its measures is printed; `WFC_FUZZ_REPORT=1` also prints the limits it would commit;
2. the **walkability oracle**: the solver's idea of what connects, against `WorldMap::unreached_floors`, over every map in `content/data/maps` and random block maps;
3. the **golden cases**: a committed set of solves (`wfc_golden.json`) laid in `cargo test` and in the built site (WebAssembly) must give the same lines. Its kinds are `floors`, `volume`, `curves` and `detail`; the `detail` case (`detail_house`, the block house with seed 3) carries its own detail pieces in the file and pins 62 lines. This part needs `trunk build --release` and Chrome, so it runs only here; `native` skips it.

It takes about 26 seconds with the site built, 9 of them the harness. Each part prints `ok` or `FAIL` with its time; `FAIL` lines above it say which edit or limit broke. A limit is raised only with a new measure and a reason in the same file, never to make a failure go away. A new layer or kit adds its own cases to the harness (`crates/world/src/wfc_fuzz.rs`).

<!-- checked: 2139b73+work | crates/game/src/mapedit/build.rs, crates/game/src/mapedit/dig.rs, crates/game/src/mapedit/templates.rs, crates/game/src/mapedit.rs, crates/world/src/solve_report.rs, crates/world/src/volume/window.rs, crates/world/src/stroke_layer.rs, crates/world/src/detail_layer.rs, crates/game/src/mapedit/solve.rs, crates/game/src/mapedit/blocks.rs, crates/game/src/mapedit/strokes.rs, crates/game/src/mapedit/detail.rs, crates/world/src/wfc_fuzz.rs, crates/world/tests/fixtures/wfc_thresholds.json, tools/wfccheck.mjs -->

## Flooring out of doors

**Saved form.** The map's `floors` list keeps one entry per floored cell: its `tile`, its `turn`, `flip` when it is mirrored, and `by_hand` when it was put by hand. The game draws exactly what the list holds. **The game never solves:** it doesn't lay a set's tiles, and it doesn't fix a tile that doesn't fit. Only the editor lays them (the Ground tool's Floors tab), with the solver (wave function collapse) that the building floors use.

**What a lay touches.** A set's tiles are laid to fit: every two side by side share the word on the edge between them, and past the set's cells only what may end there faces out (its rims, or the words some tile has all round). A tile put by hand never moves: the cells round it are laid to fit it. When you paint with a set, only a **window** is laid again: the cells you painted plus the set's cells up to 2 cells round them (a square, cut to the set's cells). Every cell just outside the window keeps its tile and binds the window's edge, and nothing farther away changes. If the window can't be laid, it is widened to 4, 6 and then 8 cells round. Taking a cell away (the brush "None", or another flooring painted over it) lays again the set's cells next to it, in a window round them, so no slab's half is left facing the hole. Each step of a stroke writes its whole window at once, or nothing. The press that starts a stroke is the undo point, so one click or one drag is one undo step, and undo puts the `floors` list back exactly as it was. **Lay it again** lays all of the set's cells (except those put by hand) another way. The same edit on the same map gives the same tiles every time: the window's seed comes from the map, the window's place and the solver's version.

**Large floors.** A lay of all of a set's cells (**Lay it again**, a new floor in a building) is not limited to about 150 × 150 cells any more: a flagstones floor of 256 × 256 cells lays whole, in a fraction of a second. The solver's step allowance grows with the number of cells laid: 32 steps a cell, never fewer than the 100,000 steps of a window (so up to 3,125 cells nothing changes, and a 256 × 256 floor may take 2,097,152). Flagstones need about 5 steps a cell, so the allowance leaves plenty of room. Windows keep the 100,000 steps, and the volume, curves and detail layers still solve under them even when they lay a whole map.

**Unsolved marks.** If even the widest window can't be laid (for example a set whose tiles have rims on two sides only, painted as one cell, which would need rims on all four), nothing is written. The cells keep what they had, the status line says why ("The marble can't fit at 3,2: …: nothing changed, the cells are marked"), and the window's cells are marked in red. The marks belong to the editor only. They are never saved, they clear as soon as a lay covers those cells, and they go on undo, redo and when a map is opened. During a stroke, cells that couldn't be laid yet are tried again with the next step's cells, so a set with rims fits once the shape is whole.

<!-- checked: 134f1a5 + E-359 + E-364 work | crates/world/src/floors.rs, crates/world/src/wfc/solver.rs, crates/world/src/wfc/local.rs, crates/game/src/mapedit/floors.rs -->

## Water over the floor

**Water over the floor.** Water is a surface of its own, drawn over the floor. The sea's surface is at level 0, and every cell below 0 is under it. Each pond, lake or river (a group of water cells that touch side to side) has its own flat surface, at the level of its lowest edge cell, so a lake dug into a plateau fills up to its rim and a pond on a plateau stays at its own level. A water cell's level is its floor; cells above the surface are dry bank. A body that would sit below 0 is raised to 0. The water is see-through: the floor, and the props and creatures standing on it, show through it as they are drawn, lit and in the sun's shadows. The water dims them with depth, red first, so a floor reads as itself to 3 levels down, then goes teal, then blue, and is gone at 7 levels, where only the water's own colour is left. That colour also darkens and turns bluer with depth, in soft painted bands (their edges near 0.8, 2.2, 4.5 and 7 levels, wavering along the shore): at 8 levels it keeps 0.35 of its red, 0.45 of its green and 0.7 of its blue. A water cell right at its surface (a level-0 water tile beside land, or every cell of a lake that sits on one level) has a sand floor of its own a hair under the surface, with the same bevelled edge as the deeper tiles where it drops to deeper water, so the shallows no longer end in a flat, straight cut. Its level part is shown over a seabed one level down that deepens toward a deeper cell beside it, so the two meet with no line; the bevel strip is see-through and shows the real sand slope. The shore edge shows once and stays put as the camera turns, and no gap shows the sky at its edge (the walls of such a cell come down from the bevel, even at corners and steps down to deeper water). At the map's edge, a shore cell bevels down like the land beside it and the two meet with no gap, unless the next map has water at the same level there, in which case the surface runs on flat; the land reaching into it stays as it was. The surface is painted: a light turquoise veil over the shallows, ripples as long soft strokes with a dab of light along them (bolder in wind), flat cream foam with a crisp edge and a second, broken line a little out from the shore; the sea keeps its rolling waves and breaking foam. Near a shore (3 to 5 cells out) the strokes turn to run along it and stay evenly spaced, as far from the map's origin as the map sits. The shore moves slowly: the foam lines come and go with the swash, one wave in about 5 seconds, never faster. Up a beach the water runs further than it used to: about 0.4 cell on a calm shore and up to about 0.9 cell where the wind blows onto it, leaving a darker wet band. Then it draws back up to 0.4 cell below its line, showing wet sand, before the next wave. The water's edge draws back only where a beach is on the water's own level, not down a cliff to deeper water. The sea's waves reach as before (about 0.45 cell plus up to 0.7 with the swell), on the same 5 second wave. By day the sun's light, gathered by the waves, plays on what's seen through the water as a slowly moving web of pale lines (caustics): strongest to a level down, about half as strong at 3, faint at 5 and gone at 7, none in shadow, none at night and none over the Abyss. A prop under the surface is dimmed as if it stood at the floor behind it. A floor deeper than 7 is hidden, so painting it is for the map's logic, not for the eye. A water cell's own floor is drawn as silty seabed (and so is a water cell above its surface, a dry bank, which used to read as flat water). The surface casts no shadow; the floor under it keeps its own. The Abyss shows no floor at all: it reads as bottomless dark water, which blends into the floor around it with no seam. Waves and foam are drawn on all of it. Near the camera the sea's surface itself rises and falls with its waves, about 0.15 cell either way in the calm swell (a little more in the wind and where it shoals), its crests where the painted ones are; within 6 cells of a shore it heaves in place rather than rolling in. The sun's streak follows the moving surface, its steps sliding with each wave as it passes (the light sees a small share of the wave's slope, so the streak stays in its flat toon steps and still widens with the wind), and a swimmer at the surface bobs with it. It never moves at a shore, over a water cell right at its surface, on a ramp, over inland water or at the map's edge, fades out over two cells where a river meets the sea (see below), and never by more than 0.39 of the depth under it, so a trough never shows the floor and the waterline never moves. Far from the camera (beyond about 30 to 44 cells) it is flat. The water is the map's own: the most common oceanic water terrain among its terrains (else its most common water), so give the map one. Floor terrains should not be water terrains. Water whose cells all sit on one level, at 0 or above, is see-through too, over its seabed a level down; a body whose cells sit at different levels fills up to its lowest edge cell.

**Where a river or lake meets the sea.** The water changes gradually there, over about four cells (two on each side of the line where the two kinds of water touch), instead of switching at a cell's edge. The colour fades from the inland water's to the sea's, the sea's rolling waves fade out going up the river and the river's ripples fade in, and the dark line the river cells' walls used to show through the sea is gone: in the band those walls read as seabed. It applies where inland water (a terrain whose `water` is `inland`) touches the sea (an `oceanic` terrain, or any cell under level 0) on the same surface level, with water all the way between. Water at another level, or with land between, keeps its hard edge, and a map with only one kind of water looks as it did. Beaches keep their own swash and foam in each kind. The sea's surface rising and falling with its waves (see above) fades with the blend too: it is still on the line where the two waters touch and moves fully only two cells out to sea, easing in between, so the swell no longer stops at a straight edge by the river (a swimmer bobs the same). The width is set in `SHARE_BAND` in `crates/render/src/shore.rs` (2 cells each side). The sea is a marine blue only a touch deeper than inland water (`ocean`: `#2f7fc4` deep, `#78cde6` in the shallows, against `water`'s `#3f97d4` and `#8fd3f2`), so at the same depth the two read as close kin and the blend between them is gentle.

**The Ground tool and the water.** The water is never in the way of the editor's pointer. Painting a terrain, setting the level (PageUp and PageDown) and the right-click eyedropper all go by the floor under the water, as if the surface weren't there: the cell they pick is the cell whose floor the pointer is over, at that floor's own level (a sea cell at -4 gives level -4, a sunken lake's cell gives its own level). Aiming at the water's surface itself lands a few cells farther on than it looks, because the pointer ray goes through the surface to the floor behind it, the same way you see the floor through it. The Ground tool's hover and brush square, and the editor's other floor, ramp, start and jump-end marks, show through the water onto the floor they mark, on sea, deep sea and sunken lakes. Hills, props, roofs and underwater cliffs in front of a mark still hide it, and the water tints a mark with depth as it does the floor. The water's own look is the same with or without the marks, and the game (not the editor) draws no marks through water.

## Containers and gatherable items

**What a container is.** A container is a prop of the `container` category placed with one item in it, the placed prop's `item` (`{ "prop": "item_ball", "at": [47.5, 249.5], "level": 0, "item": "potion" }`). A container always holds one item, and only a container holds one. The item is a **gatherable** item (its record's `source` is `gather`: Potion, IDP and Reinforced IDP today) or one with no source (a story item, a bigger bag), never a droppable one (`source` `drop`, the creatures' materials): an item is dropped or gathered, never both ([content.md](content.md)). The same item may sit in as many containers as you like, each taken on its own. The prop's record may name an `emptied` look, the prop drawn in its place once its item was taken (an open chest, the rubble scattered; without one it stays as it is). The container that comes with the game is the **item ball** (`item_ball`): a red and white ball on one cell, which blocks the way while it holds its item, and whose emptied look, `item_ball_taken`, has no parts and doesn't block, so a ball taken is gone and walked through. Route 1 has three, holding a Potion, an IDP and a Reinforced IDP.

**Picking it up.** On foot, A in front of a container takes its item: it goes in the Bag, the line says what was found ("Found Potion!"; a bigger bag says what grew), a short pickup sound plays (two bright notes: `sounds/pickup.wav` under the map's space's `assets/`, `content/assets/sounds/` for the game's maps), and the save remembers the container emptied with the flag `took:MAP:X:Z` (the map's id, then the cell the container's centre is in). From then on it is drawn as its emptied look when it has one, and walked through when that look doesn't block; A on it again says "Nothing more in it.". With no room left in the pocket the line says so instead ("Found Potion, but there's no room left in Consumables."), nothing plays, the flag stays unset and the item waits in the container for another visit. The flags are saved with the story, so a taken container stays taken after a save and a load. What the Bag does with the item is in [game.md](game.md).

**What the check says.** The content check (`cargo run -p engine-content --bin content -- check`) reads every placed prop and says, for a droppable item in a container, `maps/route_1: "item_ball" at [7.5, 231.5] holds "fur_tuft", which is droppable: containers hold gatherable items`; for an item that isn't there, `holds "pebble", no such item`; for a container with no item, `the container "item_ball" at [7.5, 231.5] holds nothing: pick its item (Select it: Holds)`; and for an item on a prop of another category, `"rock" at [3.5, 0.5] holds an item but isn't a container`. A gathered item, an item with no source and one item in several containers pass. In the editor the same rule is the Select tool's **Holds** picker ([editor.md](editor.md)).

<!-- checked: 772c451+work | crates/content/src/model.rs, crates/content/src/lib.rs, crates/game/src/mapedit/events.rs, crates/game/src/mapedit/stream.rs, crates/world/src/lib.rs, content/data/props/item_ball.json, content/data/props/item_ball_taken.json, content/data/maps/route_1.json, tools/make_sounds.py -->

## Terrains, meadows, water, wind and the rest of a map's data

- **Terrains** are painted per cell; the border between two is drawn by the ground shader
  (the four nearest cells vote with noise and priority), so edges come out organic and
  corners round without border tiles. Patterns (grass, meadow, tall grass, dirt, sand,
  cobbles, rock, water) are procedural; a terrain can also have a look of its own (`pattern`
  "custom", `look`): its two colours in blotches (`scale`, `sharpness`, `balance`, `grain`),
  how glossy (`shine`), what of it glows of itself (`glow`, lit by nothing: at night as by
  day), pulsing (`pulse`) and drifting (`flow` along `angle`), and up to four `layers` over
  it, each `patches`, `stones`, `cracks`, `dots`, `streaks`, `veins` or `ripples` of its
  `color`, its `scale`, `amount` and `softness`, its own glow, pulse and drift, and its
  `relief` (sunken or raised: the light falls on it so). The palette carries a terrain's look
  (`world::mesh::palette`, 19 rows) and the ground shader draws it (`own_look`), the glow
  after the light, the relief tilting it. The Ground tool lists the terrains by kind
  (`category`, else the pattern's name; a look of its own, its name), a group folding where
  two or more share one (in its first one's colour, its variants under it), each terrain a
  row as wide as the panel with two icons at its right end: **Duplicate** makes a variant of
  it (the same ground growing something else) and **Edit** (or a double-click) opens the
  Terrain window: its name, group and how it's walked, its colours, cliffs, reach and how
  it's drawn, each a box with its title set in its edge, and its look (its base, its glow,
  and its layers, each a card that folds), showing on the map as it changes; under what
  scrolls, Close, and Delete for one no map uses. The **+** by the Terrain section's title
  makes a new kind, a terrain of its own look from a preset (volcanic rock, a lava lake,
  arcane moss with its glowing meadow, a crystal field, snow, ice, a swamp, autumn leaves,
  dunes, ash, mossy flagstones, glowing moss). The panel's sections fold (Terrain folded
  still shows the one picked, under its group's name); under **Terrain details**, the
  terrain's Rigidity (how stiff what grows on it is, to the wind and to feet alike: see the
  meadows below) and Grows
  here's plants are cards whose headers line up (colour and name, how often and ✕), their
  settings in boxes; the Paint tab's brush is pinned at the Toolbox's foot. Its **Paint the
  Abyss (reserved)**, in red, makes holes with no floor of what it paints, whatever the level
  picked (never under a building, a prop, an actor, a flooring or a jump's end: the bottom bar
  says what's there); a right-click on the Abyss picks it. Raised cells get
  cliff faces of rock (layered
  slabs, cracks, lumps; in the terrain's side colour), every edge bevelled: the top edge
  goes down, the ground at the foot comes up into it (not water), and an outer corner
  standing on one level all round is cut off down its height. Tall grass is tufts of the
  engine's own blades, or grass props grown through it: a tall terrain's `growth` lists props
  of category `grass`, each with its `weight` (how often it's picked against the others), and
  says how they grow: `density` (how many to a cell on average, up to 32), `scale` (the
  smallest and the biggest, against the prop as made), `patchy` (how much it thins out in
  patches a few cells across: 1, bare in places) and `turn` (each turned its own way). They
  stand on the cells' ground (down their bevels, not on a corner cut away), the same each
  time, moving in the wind as their props do. Or `tiled` (grass made to fill its cells, as a
  grass request makes it): each whole over its footprint's cells, lined up with them, so
  copies side by side join; the cells go in blocks (the largest footprint's, up to 8 cells a
  side, so never split between two squares), each block one footprint picked by its props'
  weights and laid with copies of them, a cell-sized one where a bigger one doesn't fit (another
  terrain, level or a ramp in the way; else the blades), turned by quarter turns (half turns
  when longer than wide), standing on the lowest of their cells' tops (down a rim's bevel, never
  over it in the air); a ramp's cells keep the blades. Grown grass is drawn as **copies** of
  its model (`render::grass`): the model is on the GPU once, in levels (`world::grass::thin`:
  each about half the pieces of the one before, a piece being what's joined together, a blade
  or a leaf, those kept a little wider across, about the line down their middle, never longer,
  taller or leaning further, so the grass never swells as the eye draws away; one as wide as
  its cells, a mat, on every level, and one resting on another, a seed head on its stalk, with
  it), and each copy a small record. Each frame a compute pass culls the copies to the eye's sight and
  draws each at the finest level that costs no more than it looks big (about 1.5 vertices to
  a pixel of the ground it covers and of a quarter of it standing up), those just outside the
  sight, casting their shadows in, at their thinnest, the draws indirect; the sun's shadow
  draws them two levels thinner. A field then costs about what the picture it fills does,
  however finely its grass is made; on WebGL 2 (no compute shaders) the CPU culls the same way.
  A grass prop grows when at its thinnest it costs at most 1,000 vertices a cell
  (`world::mesh::GROWN_MOST`; scattered, its vertices times how many to a cell; tiled, shared
  by its cells: a model of one piece can't be thinned) and as made at most 60,000
  (`GROWN_HEAVIEST`); else the blades grow in its place. The Ground tool's **Grows here**, with a tall
  terrain picked to paint, sets it (tiled when the first prop ticked fills its cells; says about
  how many vertices a cell it costs up close and far off, and which are too heavy to grow, with
  their weights); a
  grass prop's inspector has **Grows in**, the tall terrains it grows through. A grass prop is
  still placed by itself like any other.
- **Meadows** are blades of grass and flowers the engine grows itself, through any terrain
  but water (`growth.meadow`; on tall ground in place of the engine's own tufts, with grass
  props or alone), made on the GPU as they're drawn, Ghost of Tsushima's way
  (`render::blades`). A meadow has `plants`, each a `blade`, a `flower` (a stem with a head of
  `petals` round its heart) or a `model` (a grass prop's: one blade or a few, a flower), with
  its `weight`, its `height` (or a model's `scale`), `width`, `lean`, `bend`, its
  colours at its foot and tip (its terrain's where it has none), a flower's `petal`, `heart`
  and `bloom`, `clusters` (how much it keeps to clusters of its own a few cells across),
  `glow` (how much it glows of itself: a flower its petals and heart, a blade its tip) and
  `rigidity` (its own stiffness, 0 to 1, in place of its terrain's: soft grass and stiff reeds
  in one meadow, flowers that barely nod);
  and how it grows: `density` (how many to a cell, up to 128), `patchy`, `clump` and
  `clumping` (clumps of a Voronoi pattern whose blades are alike: as tall, leaning out from
  their middle), `toon` (lit in the toon look's steps, else as the ground). Each blade is
  placed on the CPU (`world::meadow`: on the cells' ground, never under a building or a
  floor, the same every time) as a small record, and made in the vertex shader from nothing
  but which point of its template it is: a curve from its foot to its tip (leaning its own
  way, curving over, narrowing to its point; its normals rounded across it and turned half
  way up, lit as the ground is), bent by the wind from its rooted foot, its tip going furthest
  (as a blade painted for the wind would: no weight at its root, the most at its tip), as far
  as the wind's strength and its gusts say (`wind_give`: a breeze shows, a fifth of the
  height at 0.1 and a third at 0.2, a gale lays it nearly flat; what's painted for the wind
  goes by the same; neighbouring blades lean together as a gust front rolls through, each
  keeping only a small sway of its own: see The wind below), less by its terrain's
  Rigidity: no plant has a sway setting of its own, how much anything sways being the
  wind's and the rigidity's to say;
  and whoever walks through it pushes it aside (`trampled`: the frame's `pushers`, the walker,
  the actors where they stand or step and the creatures roaming as much as they're there, the
  nearest the camera first, up to `MAX_PUSHERS` with the ghosts of where each has just been;
  each pushes what's within its reach away from its feet, the more the nearer, blades by up to
  their height and a bit, flowers nodding away; what's painted for the wind gives way too, by
  its sway weight, so grass props and bushes part round a walker while a tree's crown over
  their head never moves: the push only takes what's about their feet; behind them the grass
  springs back over a time that goes by their weight (`trample.rs`: a small creature's trail
  gone in a moment, a person's in about a second, the heaviest creatures' in nearly two):
  ghosts of where each was follow it along its trail, each bending the grass as much as is
  left, and a point gives to whichever bends it most). The checks turn it off with
  `trample:off`. A terrain's **Rigidity** (0 to 1, in its window) stiffens what grows on it
  from the ground up: a meadow's blade or a grass model's sway weight loses that much, so it
  stays still that far up its spine and its tip gives that much less, to the wind and to
  whoever tramples it alike. How fine each is drawn goes by how many
  pixels a cell spans where it stands: from 40 every blade, under it fewer (the share drawn
  going with the pixels a cell covers, so the picture holds about as many blades whatever the
  distance), each kept one wider across and growing in as it comes, under 10 shorter, none
  under 3 (the ground's colour carries the meadow there); a blade drawn 28 pixels tall in
  seven rows, 9 in three, else one triangle, a flower in full, simpler or as a dot. A compute
  pass culls them each frame into lists by shape and template, the draws indirect (on WebGL 2
  each patch of 8 x 8 cells is drawn whole, as many of its blades as its nearest point needs,
  and the vertex shader leaves out the rest); the sun's shadow draws them a template simpler.
  A meadow's models are copies of their props (`render::grass`), thinned and shortened
  further off the same way. Their looks change as they're drawn; what grows where once the
  squares are built again. The Ground tool's **Grows here** sets it for the terrain picked:
  plants added from presets (meadow grass, tall grass, a short lawn, reeds, dry grass;
  daisies, poppies, bluebells, buttercups, lavender, clover) or from the grass props, each a
  card; a grass prop's inspector has **In meadows**. The game's own Tall grass grows tall
  blades with shorter ones and the odd buttercup among them; its Meadow short grass with
  daisies, buttercups, bluebells and poppies (the last two in clusters). A record leaves out
  what's as a plant, a meadow or a growth has it by default (a blade writes no petals).
- **Water** is a terrain's `water`: `inland` (lakes, ponds, rivers; what's drawn as water is
  inland unless it says otherwise) or `oceanic` (the Sea terrain). Inland water ripples the
  way the wind blows (barely when it's calm; from a cell or so out, clear of the shore's own
  waves) and lands small waves, their foam, on the shore the wind blows to; the sea's waves are rough by default and always roll in to the land,
  shorter and steeper as it shoals, breaking in foam near the shore, rougher when the wind
  blows to the land and calmer when it blows out to sea. Both are lighter in the shallows,
  and the sun glints on them. Where water meets a `beach` (sand is one) it washes up and back:
  up quickly, back slowly, each stretch of the beach in its own time, as far as the sea's
  waves or the wind pushing inland water onto that shore say, the sand it reached wet and
  darker (fading up the beach, no edge to it), foam along its edge. The renderer keeps a field of how far each cell is from the
  shore, which way the land is from there (smoothed), and which water a beach is near on its
  own level (`crates/render/src/shore.rs`), made again when terrain is painted; the water's
  edge runs along it, wavering. Where inland water meets the sea, the two blend over about
  four cells (see "Water over the floor").
- **The wind** is the world's (`settings/world.json`'s `wind`: the way it blows to, in
  degrees clockwise from north up the map, its strength from calm to a gale, how much of it
  comes in gusts; the editor's Post-processing window), and moves only what's painted for it:
  a model's "wind" colour layer (see Blender: R sway, G flutter, B phase), a
  stand-in's `wind` (its `sway` and `flutter`, rising with height: the asset inspector's
  Wind sliders; the trees, bushes and flowers that come with it have one), the tall grass.
  It leans downwind, sways about that and flutters (up and down and across the wind, never
  by the way a point faces: the faces meeting at a mesh's edges, as round a leaf made thick,
  move as one), the taller the further, shadows included, on the GPU (`swayed` in the vertex
  shaders). It bends about its foot, never stretched: however hard the wind, a point never
  goes further from its foot than it stands, never under it, and never looks taller from the
  camera than it does calm. **Gusts** are fronts of stronger wind rolling downwind (`gust_at`): long across
  the wind (some 30 cells) and short along it (some 10), going as fast as the wind has blown
  (about 4 cells a second in a light breeze, 10 at strength 0.6), a finer part of them a
  little slower so a front grows and fades as it goes. Grass and what's painted for the wind
  lean by the gust where they stand (`gust_lean`): half way in a steady wind, nearly all the
  way in a front, little in a lull. On top of that they sway in waves that roll downwind with
  the fronts (some 29 cells apart, a lean of up to three quarters more or less than the
  gust's), each blade keeping a small sway of its own, so a field sways together, a wave
  going through it (a wood moves as one), and never every blade in step. The water's waves
  and ripples grow under a gust (`gust_swell`: about a quarter bigger at a front's peak at
  gusts 0.5, up to half at 1, a little smaller in a lull; their speed and where their crests
  are never change). **Gusts 0** has no fronts: the wind is even, and the grass and props
  still sway, together, in those waves rolling downwind (and flutter), around a lean of half
  the wind's give; the water is as in a steady wind. **Gusts 1** adds the fronts: lulls where
  the grass leans little, and peaks that lay it nearly flat. Strength 0 stays still whatever
  the gusts. The clouds' shadows drift the wind's way too. How far each of these has gone is
  added up frame by frame, so a change of wind (its way, its strength) turns them smoothly,
  nothing jumping.
- **Abilities** (`moves`) hold what an ability does in battle, its level-ups, what it
  becomes and its timeline; **FX** records hold hand-drawn flipbooks on simple meshes
  (sheets under `assets/fx/`), made in the editor's FX editor. A timeline can also play a
  particle system with a `vfx` clip (Glow Dance does), see [vfx.md](vfx.md); `fx` records
  and their clips work as before.
- **Props** are the asset database: footprint in cells, height, whether they block, whether
  they are `unstackable` (nothing overlaps them and they overlap nothing: stairs, beds,
  shelves, wells...), the asset browser's `folders` they're in, a `light` they give off (a
  spot: colour, intensity, range, cone, where it sits and points from the prop's origin,
  at night only or always; lamp posts and wall lamps have one), and a stand-in model made of
  simple shapes (`parts`) until a real model (glTF, `model`) comes. Trees and flora can't be
  scaled; the rest can be scaled down. Every prop (a character is one, and so are a building's walls, roofs and floor tiles), every creature and every piece the solver lays, whatever its layer (volume, stroke or detail: the kit's walls, set-backs, jetties, roofs and stairs, the strokes' pieces, the detail layer's railings and other small pieces), models and plain boxes alike, with the doors and windows cut into block walls and their reveals, is drawn with the toon look, which `settings/world.json`'s `toon` describes (the editor's Post-processing window), banded light and ink lines, with one exception: the Build tool's see-through ghosts are drawn with no ink line ([editor.md](editor.md), **Build**). No record says whether a thing is toon, and the `toon` an old record carries is read as if it weren't there and never written back (the records that come with the game no longer carry it). A prop of category `railing` is a piece of a railing
  style (`railing`: its `style`, a `span` along one cell edge, modelled from x -0.5 to 0.5,
  or a `post` on a point where spans meet or end; a span's two `ends` say what each needs of
  the point there, a post `takes` some of those words and stands `at` some kinds of point:
  `end`, `wall`, `line`, `corner`, `tee`, `cross`; a `weight` for how often). A railing is
  put together from its style's pieces by wave function collapse (`world::railings`): each
  span and point starts with every piece that fits it, the one with the fewest left is
  decided by weight from a seed (the same railing every time), and what no longer agrees
  with its neighbours goes. This happens in the editor, when a building is built or changed;
  the pieces are saved with the building (`railings`) and the game never solves at runtime,
  it only reads them. The styles that come with it: wood (balusters, now and then a
  panel between posts), iron (bars, now and then a ring) and stone (a balustrade with piers);
  a style is new as soon as one span says it, and the asset browser edits a piece's
  `railing` in its inspector. A prop of category `floor` (a cell's flooring, modelled a cell
  wide) may be a tile of a set of them (`floor`: its `set`, its four `edges`' words going
  round from the north, -z, then east, south and west, as modelled; a `weight`; `turns`: it
  may be laid a quarter, a half or three quarters turned): a set is laid by wave function
  collapse (`world::floors`), every two cells side by side agreeing on the edge between them
  (the same word on both), so a pattern runs on across cells (a long slab over two, a border
  round a medallion, planks running on). Past the cells laid only what may end there faces
  out: with an edge called `rim` in the set, rims (and they face nothing else: a border all
  round, round a hole too); else the words a tile has on all four edges (the joints between
  plain stones: never half a slab); else anything. The flagstones come with it (small
  stones, a slab, a long slab whose two halves meet along `long`). A prop of category `ramp` lies along ramps (stairs, a mud
  slide): its `ramp` says how (`along`: `stretch`, one stretched along the ramp, or `repeat`,
  copies side by side, one per its width; `rise`: how high its model rises, a level when it
  was made, 1 cell; `ends`: how much of either end keeps its size when stretched, a
  parapet, a post). Its model is made one cell deep, as wide as its footprint, rising along
  -z from its foot (z 0.5, on the ground) to its top (z -0.5); on a ramp it's turned up the
  ramp's way, made a level high, its foot on the ground at the ramp's foot and its top on the
  ground at its top, and laid from one end of the ramp to the other. One goes on a ramp; the
  ramp's ground under it goes straight from foot to top (a hair under that line), and it's
  walked on, never in the way. The samples: `stone_stairs` (stretched, its low walls kept)
  and `mud_slide` (a `wedge`: a box whose top slopes down from its back to its front). A prop of category `container` holds one item on a map (**Containers and gatherable items**, above): its `emptied` names the prop drawn in its place once the item was taken; the item ball (`item_ball`, taken: `item_ball_taken`) is the one that comes with the game. <!-- checked: 8906f56+work | crates/content/src/model.rs, crates/world/src/mesh.rs, crates/world/src/buildings.rs, crates/world/src/laid.rs -->
- **Tree areas** are cells the player can't cross. The engine fills them with trees from
  the area's settings (which trees, spacing, size range, density, trees all along the edge,
  seed): the same trees every time, and painting a few cells changes only the trees near
  them (each spot tried has its own dice). Each tree keeps the room its crown takes: two
  trunks stand at least 0.6 of their crowns' radii together apart (0.45 along the edge, so it
  reads as a wall), and the area's spacing at least, so real-size trees make a canopy and
  bushes fill in between. The sample trees are real size (a cell is about a metre): a pine
  13 cells tall with a crown 4.6 across, a round tree 10 tall and 6.4 across; an area's size
  range scales them (0.85 to 1.2: 8 to 16 cells).
- **Buildings** have a footprint of cells (any shape, in one piece), floors two levels each
  (each with its flooring, never empty: a floor of a set's tile is laid with the set, afresh
  from a seed of the building's and the floor's, round what was laid by hand. The editor
  does this laying, and the railings' (wave function collapse), whenever a building is built
  or changed, and saves the result (`tiles`, `railings`): the game never solves at runtime,
  it only reads what was saved, so a change to the solvers or the tile sets re-looks no saved
  building until it is laid again; any cell may have a flooring of its own, a set's tile with
  its `turn`, and above the ground floor a cell may be a hole, open down to the floor below,
  with a railing of a style along its edge or none: an inner balcony), walls along the
  outline in a style (plaster, planks, bricks, stone, logs; any segment of a floor's walls
  may have a style of its own, outside and inside apart: an inside face is as its outside
  unless it has its own or the building has one for all its insides, `inner_wall`, and its
  own is kept whatever its outside becomes; `tiles`, `holes`, `walls`, `inner` on a floor),
  doors and windows in them (an opening is as wide, in cells, as its asset: a 2-cell span
  only offers 2-cell doors), what stands inside each floor, pillars on points of the outline,
  a roof (gabled on a rectangle unless `flat_roof` asks for a flat one; flat with a parapet
  on any other shape), things hung on its walls (`anchors`, outside or `inside`) and what
  stands outside next to it (`outside`). Stairs on a floor open the floor above over them
  (nothing stands there) or, on the top floor, a flat roof; under a gabled roof they're
  refused. Walls block and doors let the player through; a building flattens the ground
  under it and clears trees.

- **Worlds** stitch maps together: a world record (`worlds/<id>.json`) places maps as
  pieces on one grid of cells (`"pieces": [{ "map": ..., "at": [x, z] }]`). Where two pieces
  touch they share a seam; walking off a map's edge goes on in the piece there, where the
  levels match on both sides (the content check notes seams whose levels differ; it refuses
  pieces that overlap). Interiors are walked into in place (the floors above fade away, and
  the walls facing the camera go down to their foot).
- **Templates** (`templates/<id>.json`) are things on a map kept to be put down again
  anywhere as they are: props (on their cells and within them), buildings with what's
  inside and outside them, actors with their events, events with their scripts, from the
  template's north-west corner and its lowest ground. Select's "Capture an area" takes
  everything wholly inside the cells dragged; "Make a template" on a selected prop,
  building or actor takes that one. Drag one from Select's list onto the map (any map) and a
  copy goes down there: on the ground there, ids made unique on that map (Bo comes back as
  `bo_2`, his events too), the scripts' cells moved along and their actors renamed; it's
  refused off the map or onto another building. Ctrl+S saves the templates changed (kept
  in the browser); a template naming placeholders is kept in `temporary/`.
  Dragging a prop from the asset browser onto the map puts it down too.
- **Stairs** take the walker up: standing in front of a flight's bottom step and walking
  the way it rises, it climbs to the floor above (or out onto a flat roof), the building
  cut away above it; walking back down past the top step takes it down. Upper floors are
  walked within the building, around the stairwells and what blocks there.
- **Zones** are areas creatures roam (`zone_cells` rows, `zones`), and **links** send
  creatures out of a treeline (edge cells of a tree area) to a zone: they walk out of the
  trees, roam the zone for a while, then walk back in. Creatures move freely, not cell by
  cell, around whatever blocks, and stay inside their zone while roaming (`crates/world/src/spawn.rs`).
  Who lives in each zone, by time of day, is the map's **spawns** record
  (`spawns/<map>.json`), kept apart from the map because it names creatures: the editor
  saves it in `temporary/` while it names placeholders, in `content/` once it only names
  the game's own creatures (the check refuses a `content/` record naming a placeholder).
  The Zones panel's **Underwater** section edits the pools of the open water: each has a
  condition (Underwater: Any, Yes or No; "Only at some depths") and a creature list per
  time of day. While the player dives, creatures also swim in the open water around them
  (up to 6, 4 to 12 cells away, each at its own level), drawn by their distance in levels
  from the diver: full on the diver's level, dimmed 1 away, faint 2 away, hidden 3 or more.
  Touching a creature, or pressing A facing it, starts a wild battle only when it is on
  the player's level and fully shown (the first wild encounter whose `condition` matches
  and lists it; none, no battle). Details: `docs/research/underwater-spawns.md`,
  `content/README.md`.
- **Actors** are the people, creatures and things on a map with a life of their own
  (`actors`): each looks like a creature, a picture or a prop, stands at a cell, and keeps
  still, wanders an area (a few steps, a rest, a look around) or walks a path round and
  round, a cell at a time on the ground the player walks, never through anyone. **Events**
  (`events`, and an actor's own) are what happens: spoken to (facing it, A), stepped on, or
  when the map starts; once only if asked, and only with a flag set or unset. Each has a
  **script**, one action a line, that reads like stage directions: `say Bo: Hello.`, `ask
  Yes -> yes | No -> no` with `label` and `goto`, `if`/`unless flag goto`, `set`/`add`/`clear
  flag`, `move bo 12,8 12,11` (the way found on the ground; `move player` too), `face bo
  player`, `wait 1`, `show`/`hide`, `sound sounds/chime.wav`, `camera 12,6` and `camera
  player`, `warp map x,z`, `battle encounter`, `end` (`crates/content/src/script.rs`; the
  content check reads every script and names what's wrong). A dialog box types the lines
  out (A: all of it, then on), choices pick with up and down; the walker and the actors'
  own ways wait while a script runs, so a script is a cinematic: people walking about, the
  camera gliding, lines said. Flags are what the story remembers (`world::events::Machine`
  runs scripts; the editor is their host, the game will be next). The test meadow has Bo
  (a talk with a choice and the camera going to the well), Pip wandering, a signpost to
  read and the well's cells to step into.
- **Sound**: a prop's `sound` loops where it stands (the stone well hums), a creature's
  loops as it roams and its `cry` plays when a battle starts, and a map's `ambience` is
  the sounds of the place (wind always, crickets by night), everywhere or within an area
  with a fade past its edge; scripts play one-shots. Everything is heard from the walker
  (or the view), fading with distance (`crates/game/src/audio.rs`: Web Audio in the
  browser, which plays nothing before the first click or key, rodio on the desktop). The
  sample sounds are made from scratch by `tools/make_sounds.py`.
- **Particle systems**: a map's `vfx` list holds the systems the place plays of itself (fireflies over a meadow: `system`, `at` in cells on the ground, `lift` above it, `size` the rect an area system covers, `[w, d]` cells centred on `at` along the map's axes, left out for the system's own size, and `params` for the system's user parameters), and a prop's `vfx` list those it plays where it stands (`system`, `at` from its feet, turned with it, `params`; an area system at its own size). They play as long as the map is open; a system that doesn't loop plays once. Not to be mistaken for `ambience`, which is sounds. The editor's **Effects** tool puts a map's entries down, moves, resizes and deletes them, each change one undo step ([editor.md](editor.md), **Effects**); a prop's are written in its record. The test meadow has fireflies at night and a glow on the well. What a system is made of, and how a point or an area system is placed, is in [vfx.md](vfx.md). <!-- checked: afa5613+work | crates/content/src/model.rs, crates/world/src/vfx_places.rs, crates/game/src/mapedit/vfx_place.rs -->
- **Animation**: a prop whose model has a rig plays its "idle" animation (else its first)
  where it stands, skinned on the GPU with shadows (`crates/world/src/anim.rs` samples the
  pose, the renderer's skinned pipelines draw it, its joints read from a storage buffer on
  WebGPU and from a uniform buffer on WebGL 2, a model's first 256 there; the flag pole's
  flag waves).
  The walker is the hero (`props/hero.json`, its rigged model `models/hero.glb` made by `tools/blender/make_character.py`, 1.5 cells tall, drawn at its own size), in the editor's Walk and the overworld alike (the main menu's backdrop has no one walking); without the hero's record, or when its model can't be read, the stand-in (`stand_in_character`) walks in its place. The walker, when its character's model has a rig, plays its clips by name for what it does, each fading into the next over 0.12 s (`world::anim::Animator`, picked in `crates/game/src/mapedit/walk.rs`): `idle` standing; `walk` and `run` (Shift or B held) going round once every two cells as far as it goes, not by the clock, so the feet keep to the ground at any pace, a run taking over from a walk as far round as the walk was; `jump_forward` over a jump and `drop` down a ledge, each played once over exactly the move's time, then `land` or `land_hard` once down (the next step cuts the landing short, and walking straight on plays none); `swim` at the surface and `swim_under` below it. A clip played once (`pickup`, `kick`, `throw`; `pickup` as A opens a container not emptied yet) holds it still till it's over, the arrows and A waiting as they do for a dialog; never while it moves or swims. A clip its model lacks plays its idle as far through, and where the model doesn't say how long a clip lasts (the stand-in has no model) the walker's own lengths count: `idle` 2 s, `walk` 0.42, `run` 0.24, `swim` 1, `swim_under` 1.2, `crouch` 1.6, `jump` 0.8, `jump_forward` 0.43, `land` 0.25, `drop` 0.34, `land_hard` 0.35, `pickup` 0.9, `kick` 0.7, `throw` 0.9 (`crouch` and `jump`, in place, have nothing in the game that plays them yet). Its rigged parts are posed every frame whether the top bar's Animate is on or off; the stand-in, made of shapes, bobs a little as it steps, as before.
