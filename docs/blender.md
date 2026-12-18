# Blender

How props, buildings and maps go to Blender and come back as glTF, and how the wind is painted on a model. Moved from the README, text unchanged. The add-on has its own page in `tools/blender/README.md`.

Props, buildings and maps go to Blender, and models made in Blender come into the game, as
glTF (`.glb`). A prop with a `model` (a `.glb` under its space's `assets/models/`) is drawn
with it, textures included; one without keeps its stand-in made of shapes. The map editor
exports the map ("The map to Blender", in its panel), the selected prop (Place), every prop in one file laid out
by category (the asset browser's "All props to Blender") and a building (its inspector) to
`build/exports/` (a download in the browser); so does `export-glb`. The Blender add-on in
`tools/blender/` finds the project on the computer, imports its props (models, or stand-ins
rebuilt from their shapes, lamps with their lights) one at a time or all at once, exports
and imports maps, and adds a selection to the project as a prop: the `.glb` and its
record, measured and laid out as the project's own, its light read from a spot or point
light object on it and its sound from a speaker (see `tools/blender/README.md`); one made to
lie along ramps (category "Along ramps": one cell deep, rising along +Y from its foot at Y
-0.5 to its top at Y 0.5) stays where it was made and keeps its footprint. The file
keeps materials, rigs and animations as Blender writes them: the engine draws base colours
and textures, and a rigged model plays its "idle" animation (`crates/world/src/anim.rs`
poses it, the renderer skins it, shadows included); a camera never goes into a model, the
game has its own. What the wind moves is painted for it in Vertex Paint, on a colour layer
named "wind": its R how far a point sways (0 at a stem's or a trunk's foot, where hair grows;
1 at the tips), its G how much it flutters (leaves, petals, fur, a cloth's edge), its B its
phase: when it sways (one for a whole plant, its leaves leaning together, never through each
other, and only fluttering apart; different values for what moves apart, tufts of hair, a
flag); the game adds how high the point stands, so taller things bend further, and where it
is. What's joined is painted the same where it's joined (a leaf where its stalk ends on it),
or it parts as it moves; the model kit's `plant_wind` paints a plant so. The add-on's "Wind
paint from height" starts one (the sway rising from the foot, a phase for each loose part);
Add to the project writes it as the model's second colour layer and marks it (`bf_wind`),
which the engine reads (`export-glb check` says "painted for the wind") and the import gives
back as "wind". Unpainted, a model stays still. Same frame everywhere: one unit is a cell (a metre), the asset on the ground at
the origin, its front to Blender's front view. Models made from the editor's requests come
through the same add-on (`tools/blender/requests.md`, `request_kit.py`).

## The hero: its skeleton and clips

The player character (`hero`, see [game.md](game.md)) is made by a script, `tools/blender/make_character.py`, not by hand. Its mesh is temporary; its skeleton and its fourteen clips are what lasts, so a final character skinned to the same bones plays every clip as it is.

Run it from the project root (Blender 5.2):

```bash
blender --background --factory-startup --python-exit-code 1 --python tools/blender/make_character.py -- .
```

It writes `content/assets/models/hero.glb` and `content/data/props/hero.json` through the add-on, byte for byte the same every run. The record is a character of one cell that blocks; the script still writes it `"toon": true`, a key the game reads as if it weren't there (every prop and creature is drawn with the toon look) and the committed record no longer carries. The script sets the footprint itself, because the outstretched arms of the T-pose would otherwise measure two cells. Colours are the sombre palette of the design (the vault note "Player character design", part 3), and no material glows. The script refuses to build when the file already has an action named like a clip, because Blender would rename the new one `idle.001` and the game would not find it; it deletes nothing, so a hand-polished action is never lost. The export passes `export_vertex_color="ACTIVE"` (`tools/blender/battle_frontier.py`), which keeps the wind paint on its own colour layer in Blender 4.2 and newer; the hair's tufts, the ponytail and the scarf's end are painted for the wind. <!-- checked: 9b92f15+work | tools/blender/make_character.py, tools/blender/battle_frontier.py, crates/content/src/model.rs -->

**The skeleton** has 35 bones, in a T-pose, the hero facing Blender's -Y with its left at +X, standing on the origin, one unit a cell. Each `.L` bone has a `.R` twin mirrored across the middle, with the twin's parent.

| Bone | Parent | What it moves |
|---|---|---|
| `spine.1` | none (the root) | hips to belly: the whole body |
| `spine.2` | `spine.1` | belly to chest |
| `neck` | `spine.2` | the neck |
| `head` | `neck` | the head |
| `jaw` | `head` | the chin |
| `eye.L`, `eye.R` | `head` | the eyes |
| `lid.L`, `lid.R` | `head` | the eyelids (blinks) |
| `brow.L`, `brow.R` | `head` | the brows |
| `face_smile`, `face_o`, `face_happy` | `head` | one mouth or eye shape each, shown by scale |
| `hair.1`, `hair.2` | `head`, `hair.1` | the swoop of hair over the forehead |
| `tail.1`, `tail.2` | `head`, `tail.1` | the ponytail |
| `shoulder.L`, `shoulder.R` | `spine.2` | the shoulders |
| `arm.1.L`, `arm.1.R` | `shoulder` | the upper arms |
| `arm.2.L`, `arm.2.R` | `arm.1` | the forearms |
| `arm.3.L`, `arm.3.R` | `arm.2` | the hands |
| `leg.1.L`, `leg.1.R` | `spine.1` | the thighs |
| `leg.2.L`, `leg.2.R` | `leg.1` | the shins |
| `leg.3.L`, `leg.3.R` | `leg.2` | the feet |
| `scarf.1`, `scarf.2` | `spine.2`, `scarf.1` | the scarf's end down the back |
| `satchel` | `spine.1` | the satchel (the Bag) on the right hip |

The exact heads and tails are `BONES` in the script. Only two things are keyed besides rotations: the root `spine.1` moves (the bob, the crouch), and the three face states scale (0 hidden, 1 shown). That is what makes a clip portable: on a body of other proportions, keep the rotations and rescale the root's move and the stride.

**The clips**, with how long each lasts. Six loop (`idle`, `walk`, `run`, `swim`, `swim_under`, `crouch`); the others play once.

| Clip | Length (s) | Clip | Length (s) |
|---|---|---|---|
| `idle` | 2.0 | `drop` | 0.34 |
| `walk` | 0.42 | `land_hard` | 0.35 |
| `run` | 0.24 | `pickup` | 0.9 |
| `swim` | 1.0 | `kick` | 0.7 |
| `swim_under` | 1.2 | `throw` | 0.9 |
| `crouch` | 1.6 | `jump` | 0.8 |
| `jump_forward` | 0.43 | `land` | 0.25 |

What plays each in the game is in [game.md](game.md). Every length is a whole number of hundredths of a second (the clips are keyed at 100 frames a second). The game needs an `idle`, and a clip a model lacks plays its `idle`.

**Adding or polishing a clip.** Each action is stashed as its own track, so the `.glb` carries every clip by name, and the add-on's "Import the prop" brings the rig and the clips back into Blender. Add a mesh skinned to the same bones, or edit an action, and export again with the same names. Two rules:

- **Key the three face states' scale to 0 in every clip**, unless the clip shows one. With no clip playing, all three show at once, so a clip that leaves them unkeyed shows a mouth and an eye that should be hidden.
- **Keep the rotations-only rule**: a new clip moves nothing but the root and the face states' scale.

**Known limit:** feet slide a little in `walk` and `run`. A leg 0.45 cell long can't cover a cell in one stride without it. A production body with longer legs won't.

**Checks.** `tools/blender/test_addon.py` (section 3b2) builds the hero in a scratch project and checks the 35 bones on one skin, the fourteen clips at their lengths, that only the root moves and only the face states scale, that at most one face state shows at any frame, the record, that `export-glb check` reads the rig, the clips and the wind paint, and that every clip comes back by name through "Import the prop". The line for the script in `tools/blender/README.md` says how to run the test.
