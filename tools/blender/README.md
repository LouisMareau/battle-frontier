# Blender and Battle Frontier

Everything goes both ways through glTF (`.glb`), which Blender reads and writes itself.

## The add-on

`battle_frontier.py` is a Blender add-on (Blender 3.1 and newer).

**Install it:** Edit > Preferences > Add-ons > Install... (Blender 4.2 and newer: the menu
at the top right, "Install from Disk..."), pick `battle_frontier.py`, tick it. The panel is
in the 3D view's sidebar (press N), tab **Battle Frontier**.

**The project is found by itself:** from the `BATTLE_FRONTIER_ROOT` environment variable,
from the folder the add-on runs in, or by looking a few folders deep in your home folder and
drives. You can also set it in the add-on's preferences, or click "Find the project".

**From the project into Blender**

- **Props**: pick one, "Import the prop". A prop with its own model comes in from its
  `.glb`; a stand-in comes in rebuilt from its shapes, one material per colour, ready to be
  remodelled. A lamp's light comes in as a light object on it.
- **Every prop**: "Export and import every prop" brings the whole set in one go, a row per
  category, each prop with its cells and its light, each object knowing which prop it is
  (select one, remodel it, "Add to the project" with "Replace" sends it back). This needs
  Rust's `cargo`; without it, the asset browser's "All props to Blender" button writes the
  same `props.glb`, to import from the exports below.
- **Maps**: pick one, "Export and import the map": the project writes it as a `.glb` and
  Blender opens it (ground, props and trees as linked copies, buildings, each its own
  object). This needs `cargo` too; without it, use the map editor's "To Blender" button
  and import from the exports below.
- **Exports**: anything the game exported (`build/exports/`: maps, buildings, props) can be
  imported from the list.

**From Blender into the project**

Select the objects that make your asset (its meshes, its rig, its lights and speakers) and
click **Add to the project**. Give it an id (lowercase, `_`), a name, a category, whether
it blocks the way, and for windows the sill height. The add-on:

- exports the selection as `content/assets/models/<id>.glb`: meshes, materials with their
  textures, vertex colours, rigs (armatures and skinning), animations and shape keys, all
  as Blender's own glTF exporter writes them (untick "Apply modifiers" to keep shape keys),
  and its lights; never a camera (the game has one camera, its own),
- measures it: its footprint in cells (doors and windows fit openings as wide as their
  footprint; a tree's is its foot's, what stands below a character's height, its trunk and not
  its crown, which spreads over the cells round it, walked under) and its height, and stands it
  on the middle of that footprint,
- writes `content/data/props/<id>.json` laid out exactly as `content format` does, keeping
  what an existing record already had (its stand-in shapes, for instance), with:
  - its **light**, from the first spot or point light selected: 1000 W in Blender is an
    intensity of 1, the light's colour, its spot size is the cone, its custom distance the
    range (else the record's, or 6 cells), where it sits and points from the prop's origin;
  - its **sound**, from the first speaker selected: the sound file is copied to
    `content/assets/sounds/<id>_<file>`, with the speaker's volume and maximum distance:
    the prop plays it where it stands, looping, fading with distance.

Then `cargo run -p engine-content --bin content -- check`, and the prop is in the editor's
Place list (and the Build tool's lists, for building pieces).

**What the engine does with it:** draws the triangles, the materials' base colour and base
colour texture and the vertex colours; lights its light; plays its sound; and, when it has
a rig, poses it with its animation named "idle" (else its first) in a loop, with shadows
(`tools/blender/make_flag.py` makes a sample: a flag pole whose flag waves). The rest of a
material (roughness, normal maps, emission...), shape keys and the other animations stay in
the file untouched, for Blender and for later.

## Conventions

The same as the engine's, so nothing needs converting:

- one Blender unit is one cell (a metre); a level of ground is 1 unit high, a building's
  floor 2;
- the asset stands on Z = 0 with the middle of its footprint at the origin ("Stand it on
  the origin" does that for you when exporting);
- what lies along ramps (category "Along ramps": stairs, a mud slide) is made one cell deep
  and a level high, rising toward +Y: its foot along Y -0.5 on Z = 0, its top along Y 0.5 at
  Z = 1, as wide along X as it should be (the game stretches it, or puts copies side by side,
  to fill a ramp's length). It stays where it was made, and keeps its footprint, whatever
  pokes out past its cell (a pool at its foot, mud spilling over its top);
- its front faces the front view (-Y in Blender, +Z in glTF and in the engine);
- colours: materials' base colour, vertex colours and base colour textures are all kept (a
  mesh painted only for the wind goes out with a white colour layer first: Blender starts a new
  layer as a copy of the active one, which would tint the model by the wind's paint);
- the wind: what it moves is painted for it in Vertex Paint, on a colour layer named
  "wind": its R how far a point sways (0 at its root, 1 at the tips), its G how much it
  flutters (leaves, petals, fur, a cloth's edge), its B its phase (different values on
  different leaves or tufts). **Wind paint from height** (the panel) paints the selected
  meshes to start with: the sway rising from their foot to their top, a phase for each loose
  part, the flutter you ask at the top. Add to the project writes the layer as the model's
  second colour layer (a white one goes first when the mesh has no colours of its own, taken
  out again after) and marks the mesh `bf_wind`; the engine reads it, and importing the prop
  gives the layer back as "wind". What isn't painted stays still in the wind;
- lights: a spot or point light object on the prop, pointing down its -Z as Blender's do;
  1000 W is an intensity of 1. The add-on reads and writes them in Blender's own watts
  (the glTF "Raw" lighting mode of Blender 3.6 and newer, which is all Blender 3.1 to 3.5
  ever does). A `.glb` exported by Blender 3.6 or newer in its default "Standard" mode
  carries physical candela, 54 times as much; the engine notices (an intensity past 10)
  and brings it back. Blender's own File > Import with "Standard" units shows the game's
  lamps 54 times too dim: pick "Raw" there, or import through the add-on.

**From the map editor**: select a placed prop and click "Edit in Blender": Blender opens
with the prop (`open_prop.py`; the program named by `BLENDER`, else `blender` on the PATH,
else the newest under Program Files) in an edit session: the prop is written back to the
project by itself, two seconds after each change (in object mode) and on every Ctrl+S (the
.blend is `build/blender/<id>.blend`), into the space its record is in (`content/`, or
`temporary/` for a placeholder), its record's name, category, flags and folders kept, its
size measured again. The panel says what was saved last, and "Save it to the project now"
does it at once. The editor shows the change within a second. From the browser the button
opens a `battlefrontier://edit/<id>` link, answered by the desktop game (`game --link`).

## Model requests

Every model a request makes comes out in the game's one house style (cel-shaded fantasy, semi-realistic for creatures, environment and lighting, toward Wuthering Waves and Genshin Impact), whatever the pictures show: they give the subject and the shape, the style gives the look. The guide is `house_style.md` (read by `house_style.py`, and put in every prompt of a run); `requests.md`, "The house style", says how a photo or another style is translated and how the director sends off-style work back. A request's `style` (`smooth`, `low_poly`, `accurate`, `agentic`) is the mesh's detail only, and the toon look is nothing a request switches on or off: the game draws every prop and creature with it, and the `"toon": true` the kit still puts in a record is read as if it weren't there. <!-- checked: 9b92f15+work | tools/blender/model_requests.py, tools/blender/request_kit.py, crates/content/src/model.rs -->

Pictures dropped on the map editor's **Requests** window (desktop) become requests in
`private/requests/<id>/`, which a Claude session models when asked to "make the waiting
requests": `requests.md` is its recipe. Each request gets a `model.py` that builds the model
with `request_kit.py` (shapes and metaballs fused into one clean mesh, a material per colour
region, glossy eyes, fur as mesh strands, a rig and an idle for creatures), renders it beside the pictures to
compare, and adds it through `write_prop` (to `temporary/`, or `content/` when the design is
the user's). `model_requests.py` reads and writes the requests from plain Python (`list`,
`start`, `step`, `wait`, `fail`, `note`, `new`; `zoom` and `colours` look closer at a picture:
a box of it enlarged, its main colours measured; `bones` draws the bones the user has drawn over the
pictures in the editor's Bones window, which the run reads the pictures by and rigs the
creature on (`job.chains()`); `lines` draws the lines a run traced on the
pictures, with how far each outline and the picture's own silhouette overlap and where they
part, and the front and side it made from them, `request_lines.py`); the editor's progress
bar runs on what it writes, and its Lines row shows those drawings as they come.
The editor's Start runs `run_claude.py ID`: Claude Code headless on the recipe for that
request, allowed only what it needs, its whole run in the request's `log.txt` (the window's
console); Blender is run through `run_request.py ID [--finish]`. With **"Let me check the
lines first"** ticked (`check_lines`), the run stops once the lines and the front and the side
are drawn and the request waits for the user ("lines ready: check them"); the window shows the
lines with a note for what's off and **The lines look right: go on**, which runs
`run_claude.py ID --go-on [--note "..."]`: the lines kept, the note's fixes made first, then
on from the model (requests.md, "Checking the lines first"). Once a run has made the model, the
panel's **Make it again with these comments** runs `run_claude.py ID --again`: Claude starts
from what the last run made (its `model.py`, its lines and renders, what it said back) and
changes what the user's comments say, keeping the rest; the comments are kept in
`request.json` (`comments`, then `earlier` once made, which the runs after it are told too).
A **grass** request (`"kind": "grass"`) fills its cells to the edges (`cells`; `kit.fit_cells`),
so copies side by side join without a gap, and comes in pieces (each blade or leaf its own) the
engine can thin further off: at most 60,000 vertices a cell as made and 1,000 at its thinnest,
as the engine counts them (`model_requests.GRASS_MOST`, `GRASS_THINNEST`; `kit.finish` refuses
more, counted in a .glb written to the run's folder first); an **environment** one dresses the outdoors (rocks,
bushes, flowers, logs, trees). Asked for **variants** (`variants`, `vary`: how they differ), a
run makes them with the model, each a prop of its own (`kit.variant_preview`,
`kit.finish_variant`, `kit.drop`; requests.md, "Variants"); once made, any request's **Make
variants** runs `run_claude.py ID --variants`: from the model made, kept as it is, the variants
added, everything else as it was.
A picture with several drawings of the same kind of asset (trees, bushes, rocks) makes as many
assets: with **"Process multiple"** ticked, Start has Claude make each drawing a request of its
own (`model_requests.py split`: its crop, its name and height, the request's settings), and
**Make them all** has those made one after another. Drawings outlined in the Outlines window
(`outlines`: a closed line each, with its height and cells) are the only ones made, each cut
to its outline (`split ID --outline K`; `model_requests.py outlines ID` draws them numbered).
A **floor set** (`"kind": "floor"`) makes a set of floor tiles instead (requests.md, "A set
of floor tiles"): the pattern broken into cells, each tile's four edges words that say what
fits beside it, each modelled a cell wide (`kit.floor_tile`), laid out by the game's rules
and rendered from above (`kit.layout`, `floor_wfc.py`), and added as `floor` props of the set
(`kit.finish_floor_set`), which the Build tool's Flooring and the Ground tool's Floors tab lay
by wave function collapse.
`test_run_claude.py` checks the runs against a stand-in for Claude, both halves of a checked
one and one made again included, grass and its variants, the variants of a model made, and a
floor set's laying and its recipe.

## Without the add-on

- `cargo run -p engine-world --bin export-glb -- prop ID | props | map ID | building MAP ID`
  writes `.glb` files to `build/exports/` (`props`: each prop's own file and all of them
  laid out in `props.glb`); the map editor's "To Blender" buttons do the same (or download
  them, in the browser).
- `cargo run -p engine-world --bin export-glb -- check FILE` reads any `.glb` the way the
  engine does and says what's in it: triangles, textures, size, lights, and what it drops
  (cameras) or keeps unread (rigs, animations).
- `cargo run -p engine-world --bin bake-maps` lays the set floors and holes' railings of
  buildings in maps saved before the editor kept them in the map file (`--temporary`:
  `temporary/` too), and writes only the maps that change.
- The volume kit's meshes (the Blocks tool's pieces, `content/data/modules` with `"layer":
  "volume"`): `blender --background --factory-startup --python-exit-code 1 --python
  tools/blender/make_block_kit.py -- [PROJECT] [--only ID ...]` builds each from its
  `occupancy` in its node's cube (the faces between its filled and empty blocks, on the cube's
  middle planes, bevelled; nothing on the cube's walls, so a piece meets any neighbour) and
  writes the `.glb` its `mesh` names. Named pieces add a look of their own (by id, in
  `build`: the house's plaster, timber and window, the roof's tiles and ridge, the stairs'
  grooves, a `roof_chimney`), cut into the faces; only the chimney rises, clear of the walls.
  The same records give the same bytes, run after run. `laid.rs`'s
  `the_kits_meshes_load_inside_their_blocks` checks every piece stays in its blocks.
  `python tools/make_module_meshes.py` still makes a placeholder box mesh for a new module,
  and keeps a mesh it didn't write unless `--force`.
- The hero, the player's character (`content/data/props/hero.json` and `models/hero.glb`): `blender --background --factory-startup --python-exit-code 1 --python tools/blender/make_character.py -- [PROJECT] [ID]` builds it from scratch, its skeleton of 35 bones and its fourteen clips named as the game plays them, the same bytes run after run (the design is the vault note "Player character design"). It stops rather than export a clip under another name when the file already has an action of that name (Blender would call the clip's "idle.001").
- A model made elsewhere: put it in `content/assets/models/` and set `"model":
  "models/<file>.glb"` in the prop's record; or drop the `.glb` on the editor's asset
  browser, which writes the record (its size measured, its first light read from the file).

## Testing the add-on

```bash
blender --background --factory-startup --python-exit-code 1 --python tools/blender/test_addon.py -- . build/blender-project
```

It works on a scratch copy (`build/blender-project`), never on `content/`, except that the
project exports a map to `build/exports/`. It also makes a small creature and a pot through
the requests' kit there: one mesh with its regions and eyes, a rig with every vertex
weighted, the idle, the renders, the prop in `temporary/` (or `content/` for a design of the
user's), the request done, and the engine reading the rig and the idle; its fur painted for
the wind (the strands swaying to their tips, the body still), and a shrub painted from its
height going out and coming back with its "wind" layer; and a set of floor tiles laid out by
the game's rules, added as floor props of the set where they were modelled, a tile the next
run doesn't make taken away.
It builds the hero there too (`make_character.py`): its 35 bones on one skin, its fourteen clips each as long as the game takes it, every bone only turned but the root (which moves) and the face states (which scale), never two face states at once, its record a character on one cell still written `"toon": true` (a key the game reads as if it weren't there, every prop being drawn toon), the engine reading its rig, clips and wind, and every clip back by name from its `.glb`. <!-- checked: 9b92f15+work | tools/blender/test_addon.py, tools/blender/make_character.py -->
