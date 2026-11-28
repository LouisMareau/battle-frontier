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
