# The engine

How the code is laid out, how the light works, how the game keeps its pace and how fast it draws. Moved from the README, text unchanged.

## Layout

| Crate | What |
|---|---|
| `crates/content` (`content`) | The content model (`model.rs`: records, maps as rows or as chunk files, worlds and their seams; buildings and their checks in `building.rs`; ramps and their rules in `ramp.rs`; `diff.rs`: what a pull request changes, its files by kind and a record's fields field by field, for the editor's review; the particle systems and their shared emitters, `vfx` and `emitters` records, with their check, in `vfx.rs`: see [vfx.md](vfx.md)), loading spaces from disk or bundles, the game's own over temporary records, validation of every reference, bundles. The `content` tool: `check`, `bundle`. |
| `crates/core` (`rules`) | The battle rules, no rendering, no platform code: `battle.rs` (rounds by Speed, actions, damage, locks, battle sizes), `moves.rs` (upgrade tracks, Focus/Chain/Storm, MP cost, level texts), `mon.rs`, `ai.rs`, `config.rs` (every tuning number), `dex.rs` (the content made fast to look up: indexes, type chart and roles, ability effects). A port of the prototype's `src/engine/*.js`; `tests/battle.rs` is its `tests/battle.test.js`. |
| `crates/world` (`world`) | Maps as the engine works on them: the record decoded into a grid and back (`lib.rs`), procedural tree areas (`trees.rs`: each tree keeping its crown's room, each spot its own dice, placed again after an edit only where it can move them: `Woods`), the meadows' blades and flowers placed (`meadow.rs`: in clumps alike, thinner in patches, each plant by its weight, the same every time), grown grass's models thinned into levels (`grass.rs`: each blade kept widened across, about the line down its middle), which cells block, where walls are and who can step where (up and down ramps too), ramps' ground (`ramps.rs`: the slope down a level, the unevenness, the rock), buildings' geometry (`buildings.rs`; railings put together from their style's pieces, `railings.rs`; floors laid with a set's tiles to fit, `floors.rs`; cut away above a floor, the walls facing the camera there down to a stub), roaming creatures (`spawn.rs`), glTF models in and out (`gltf_in.rs`, `gltf_out.rs`, the `export-glb` tool), rigs and their clips (`anim.rs`: a pose sampled from a clip, two clips' poses blended node by node, and the `Animator` playing a model's clips one after another, round and round, once or as far as its model goes, each fading into the next), the geometry (`mesh.rs`: cell tops, bevelled where the ground steps down or up, lumpy cliff faces with their outer corners cut, tall grass, props' stand-in models from their parts; every vertex's wind: sway, flutter, phase, height above its foot), the FX meshes and sheets (`fx.rs`), the particle systems' simulation (`vfx_sim.rs`: a `vfx` record made ready to play, its emitters' lanes of modules run on the CPU at a fixed step of 1/60 s with seeded dice and no call into libm, so every target gives the same particles; events, nested systems and the caps; `Effects` playing up to 16 systems to the frame cap; it draws nothing and knows no map, the stage hands in the ground and what it reads; `vfx_places.rs`: where a map's and a prop's `vfx` lists play, as the places their systems start from; for an emitter that runs on the GPU it still owns the schedule and spawns each particle, handing it to the render crate: see [vfx.md](vfx.md)), and the timeline maths (`timeline.rs`: poses, frames, beats, the camera, the impact). |
| `crates/render` (`render`) | The renderer on wgpu 30: battle maps (`map.rs`: ground, boxes, cutouts, the battle spot), world maps (cell tops and cliff faces through the ground shader, which draws terrain borders from a texture of the cells and rock on the faces and bevels; vertex-coloured props and trees), billboards, discs, rings, rectangles, glows, rain, the particle systems' sprites and meshes (instanced: a unit quad or one of the `fx` shapes and a per-particle buffer; blended, added or cut out, lit or full bright, soft against what's solid, their glow written beside the colour for the bloom and the indirect light, the glowing see-through ones in a pass of their own; see [vfx.md](vfx.md)), the sun's shadow map, day/night light and fog, the picture in linear light past white (Rgba16Float), what shines written beside the colour for the bloom and bounced as indirect light by radiance cascades in compute shaders (`gi.rs`, `gi.wgsl`; see Light below), the bloom, the exposure and the tone map in the blit, the toon look (banded light for every prop, building and creature and for every piece the solver lays, whatever its layer, models and plain boxes alike, their meshes and billboards flagged toon as they're made whatever their records say, an old record's `toon` read and ignored; the ground, the water, the effects and the trainers' pictures in a battle are drawn smooth, and a meadow's blades go toon only when its terrain asks; ink lines found in the blit from a second target the solid things write their looks to, each pixel's toon, distance and facing, so the editor's see-through ghosts, drawn by the fade pass, get none; colour steps over everything; the clouds' shadows, each pixel put back in the world from its distance, cast from the clouds' height and changing shape), the wind (what's painted for it swaying in the vertex shaders, shadows too; its gusts', swaying's and the water's motions added up frame by frame), the water (inland ripples and the sea's waves, foam, the swash up a beach, from the shore's field: `shore.rs`, worked out again round a change only; with it a second field, the sea's share per cell, 0 in a river and 1 in the sea and fading over four cells between them, which the shader reads to blend the two kinds of water's colour and waves), trees and props seen through round the walker (a dithered cone from the eye), the post-processing (`Retro`: the pixelation, the scene drawn small, its pixels whole squares of the screen's, as dense as asked and bigger or smaller with the camera's zoom, in 15-bit colour; an old handheld's LCD, its colours and the gaps between its pixels) and a small blurred copy of the picture for frosted glass (`frost_view`, which the game hands egui) (`scene.rs`, `shader.wgsl`); grown grass as copies of its models in levels (`grass.rs`, `grass.wgsl`) and the meadows' blades and flowers made as they're drawn (`blades.rs`, `blade_lod.wgsl`, `blades.wgsl`, `blades_draw.wgsl`), both culled on the GPU; the particles of the emitters that ask for it (`sim: "gpu"`) stepped on the GPU where compute runs (`particles_gpu.rs`, `particles_gpu.wgsl`: the capability probe, the one resolver that picks the CPU or the GPU for an emitter, and the compute pass that writes the same instance buffer the particle draws read; the CPU step stays the reference and the only way on WebGL 2; see [vfx.md](vfx.md)). Draws into its own target (what's solid, then what's see-through), then blits into the host's pass. What reads storage buffers or runs compute shaders on WebGPU has its own way on WebGL 2 (the skinned models' joints from a uniform buffer, the grass and the blades culled on the CPU), so WebGL 2 works as well as WebGPU. |
| `crates/game` | The program (eframe 0.36, as GBMapping): `app.rs` (menu, loading, battle, results, frame stats, test hooks), `editor.rs` (the content browser), `mapedit.rs` (the map editor; `mapedit/build.rs` the Build tool, `mapedit/rooms.rs` inside and outside a building, `mapedit/assets.rs` the asset browser, dropped files and the disk watch, `mapedit/requests.rs` the model requests' window, its Bones window and their files, `mapedit/review.rs` a pull request reviewed in the editor (its changes marked everywhere they show, Review by Claude), `mapedit/builds.rs` the Builds panel (the game built into a folder by cargo or Trunk, cancelled and taken back), `mapedit/welcome.rs` the editor's Menu, its welcome and where new games start, `mapedit/stream.rs` the maps on the GPU square by square, `mapedit/around.rs` the maps around the open one and stepping into them, `mapedit/dock.rs` the panels docked or floating, their toggles and the layout kept, `mapedit/post.rs` the Post-processing window, `mapedit/ramps.rs` the Ground tool's ramps, `mapedit/abilities.rs` the Abilities window, `mapedit/timeline.rs` the Timeline panel, the preview, the FX editor and the Drawing window, `mapedit/timeline_vfx.rs` the `vfx` clips played in that preview, `mapedit/worlds.rs` the World view, `mapedit/walk.rs` walking (across seams too), `mapedit/zones.rs` zones, links and roaming creatures, `mapedit/actors.rs` the actors alive, `mapedit/events.rs` the story, the dialog box and the Events tool, `mapedit/sounds.rs` what's heard, `mapedit/vfx.rs` the particle systems played on the map, in the editor and the overworld alike (spawned by id, stepped over the map's ground, culled by their bounds, their pictures loaded), `mapedit/templates.rs` templates captured and dropped, `mapedit/models.rs` props' models, their rigs posed and exports to Blender), `audio.rs` (the mixer: Web Audio and rodio), `director.rs` (turn flow, event playback, the animation + timing state machine), `stage.rs` (battlers, motions, effects, camera; the light through the day; the particle systems a timeline's `vfx` clips play), `vfx_draw.rs` (the bridge from the particle systems' runtime to the renderer: a batch of instances per renderer per emitter, a point light per particle of a light renderer, the pictures to load, the `vfx:` command read), `lights.rs` (the lamps and the particles' lights kept to the renderer's 32 together: the particles' to the Options' budget, nearest first, then the lamps, the farthest going first), `hud.rs` and `menu.rs` (egui), `input.rs` (A/B/d-pad/L/R and the player's keys and controller buttons for them; tap, hold-release and rhythm reads), `pads.rs` (controllers through gilrs, and which device is listened to), `layout.rs` (the HUD's layout groups, frosted buttons, the ring from one to the next), `play_hud.rs` (the overworld's HUD: the Team, its list, its board of cards and a creature's details, Settings, Exit), `team.rs` (who of the team fought in the last battles, the main, the order the team goes into a battle, the board's order, lifeforce), `presets.rs` (battles from encounters), `platform.rs` (clocks: the steady one and the local time of day; files, hooks), `title.rs` (the main menu over the world, its tweens, the fonts, the Options in tabs and their categories), `shot.rs` (the tests' pictures of windows, drawn on the GPU). |
| `tools/` | `serve.mjs`, `check.mjs`, `frames.mjs`, `perf.mjs`, `encounters.mjs` (which encounters the checks play, by kind), `mapcheck.mjs`, `buildcheck.mjs`, `tilecheck.mjs` (the Build tool cell by cell: flooring, walls, holes), `floorcheck.mjs` (floors laid with a set of tiles, in a house and out of doors, and tiles put by hand, mirrored and with a symmetry), `rampcheck.mjs` (ramps made, refused, walked, saved; stairs and a slide laid along them), `undercheck.mjs` (tunnels, dug ramps and a cavern walked, the camera's cut under a roof, saved), `jumpcheck.mjs` (jumps made, refused, jumped over and back, a ledge jumped down, one way, their ends' level kept, saved), `abysscheck.mjs` (the editor's Water on Hidden: the Abyss dark, the sea's cliffs under it not sea-blue; `--webgl` on WebGL 2), `divecheck.mjs` (diving and rising a level at a time, the floor, the Abyss, the surface), `grasscheck.mjs` (grown grass drawn as copies in levels, culled on the GPU; `--wind`: the engine's blades never longer than they are in a gale, and every kind of plant never taller on screen in the wind than calm; lying over sideways it may look longer), `bladecheck.mjs` (a meadow's blades and flowers made and culled on the GPU), `levelcheck.mjs` (the Ground brush painting levels on the cell under the pointer), `zonecheck.mjs`, `assetcheck.mjs`, `dropcheck.mjs` (items and a creature's drops edited in the asset browser, the content check's words on them, saved), `worldcheck.mjs`, `eventcheck.mjs` (the test meadow's story, its flag waving; `--webgl` on WebGL 2), `explorecheck.mjs` (the overworld: the story, the cottage walked into, its walls facing the camera down, another as the camera turns), `templatecheck.mjs`, `postcheck.mjs` (the toon look), `vfxgpucheck.mjs` (particles simulated on the GPU: a fountain asking for the GPU and one for the CPU in the map editor; on WebGPU the first is stepped by compute and both draw alike, `--webgl` falls back to the CPU), `gicheck.mjs` (the indirect light: the ground lit by lava and by glowing moss, a plateau's shadow, the Light section; `--webgl` on WebGL 2), `abilitycheck.mjs` (an ability, its timeline, an FX drawn and exported), `timelinebattle.mjs` (a battle playing an ability's timeline), `pwacheck.mjs` (the site installs as an app: `url=` for the deployed one), `menucheck.mjs` (the main menu, the Options, the Editor's welcome), `layoutcheck.mjs` (the editor's panels docked, floating, dragged and dropped, pinged and kept), `padcheck.mjs` (controllers, through stand-ins for the Gamepad API), `hudcheck.mjs` (the overworld's HUD, the Team's list and board of cards, the Bag's window with a stack dragged to other cells, the pixelation and the LCD), `watercheck.mjs` (the wind and the water: foam on the downwind shore, the sea rougher onshore, what sways, a two-sided leaf fluttering as one, the clouds' shadows going with the wind, the Wind section), `surfacecheck.mjs` (the water's surface at the sea's 0 and a lake's rim, darker over deeper floor, the Abyss darkest, water painted into a pit), `blender/` (the Blender add-on, its test, `make_flag.py` for the rigged sample), `make_sounds.py` (the sample sounds), `make_icons.py` (the app's icons), `make_vfx_art.py` (the sample particle pictures under `content/assets/fx/`), `vfxcheck.mjs` (the sample particle systems playing in the browser), `shot.mjs`, `cdp.mjs` (headless Chrome). |

## Light

The scene is drawn in linear light that goes past white (an Rgba16Float target): a glow of
2 is twice white, a lamp's hot spot brighter still, and the blit brings it to the screen's
range with the exposure and a tone map (the world settings' `light`, the Post-processing
window's **Light** section): a soft shoulder by default, which keeps every colour as it is
up to 0.8 and bends what's brighter under 1, so a glow keeps its hue where a clamp would
white it out; or filmic (an ACES fit) for a film's contrast. Everything solid writes what
shines of it to a third target beside its colour and its look: the ground's own glow (a
terrain's look, its layers'), the meadows' glowing blades and flowers; the bloom blurs that
(at half size, halved and doubled again through a few levels, Kawase's dual filter), with
whatever of the picture is brighter than `threshold`, and the blit adds it. The toon look's
colour steps and ink lines come after the tone map, on the picture as the screen sees it.

The indirect light is Alexander Sannikov's radiance cascades, fitted to a 2.5D cell world
and run in compute shaders each frame (`crates/render/src/gi.rs`, `gi.wgsl`): what glows
lights what's round it with a soft falloff, in the shadow of walls and cliffs, and the lamps'
light bounces off the ground's colour. Over a square region round the camera's target
(`gi_range` cells each way, 32 by default; snapped to the probes' grid, so nothing swims as
the camera moves):

1. A height pass from straight above (the shadow pipelines with `fs_height`: the ground, its
   cliffs, buildings and props, never the trees) writes how high what blocks light stands at
   each of the region's 256 x 256 texels.
2. The field: at each texel, what shines there and the ground's height, per world map
   (`gi_map`): the terrain's own glow worked out as the ground shader draws it, the lamps'
   light on the ground times the ground's colour (one bounce), and what the screen showed
   shining there last frame but the ground (the blades: found from the looks' distances);
   nothing from under a crate, a floor or a roof. The blocking heights, a texel wider each
   way, so a thin wall counts whole.
3. Four cascades, coarsest first (`gi_cascade`): the finest has 128 x 128 probes half a
   cell apart (at the default reach) sending 4 rays each over the first cell; each coarser
   one half as many probes, four times the directions, over an interval four times as long
   (1 to 4 cells, 4 to 16, 16 to 64). A ray adds up what shines along it, nearer counting
   more; it stops at anything standing higher than its probe's ground (a wall, a step up:
   the edge's own glow seen a little); what lies lower counts less (a flat receiver can't
   see below itself). Past its interval it takes the coarser cascade's rays from the four
   probes round it, those on another level counting little. The steps never cross a wall.
4. The probes (`gi_resolve`): per probe of the finest, the light from all round, the way
   most of it comes from, and whether it stands under something (in a wall: the lighting
   leaves it out, so a wall's face takes the probes beside it). The lighting (`indirect` in
   `shader.wgsl`) blends the four probes round a point, more of the light on the side it
   comes from, fading up off the ground and at the region's edge, and adds it to the sun's
   and the lamps' (the sun's shadow map and the lamps are as they were); on a toon surface
   it stays smooth under the steps. Emitters cast soft shadows for free: the gather's
   occlusion is the shadow.

The cost is fixed, whatever the map: the height pass over the region, 65k texels of field,
four cascades of 65k rays (about 6 million texel steps), 16k probes; under a millisecond on
a desktop GPU. The Options' **Indirect light** turns it off for machines that can't keep up,
and the Light section's strength and reach tune it. WebGL 2 has no compute shaders: there
the lighting binds blank probes and keeps the lamps and the bloom (fragment passes).

A GPU test (`a_glow_lights_the_cell_beside_it_and_not_the_one_behind_a_wall`) draws a lava
band, a thin wall and grey ground at night, and reads back that the ground beside the lava is
lit, the ground behind the wall is not, and nothing is with the light off (and that WebGL 2's
limits draw the same frame without it); `tools/gicheck.mjs` does the same on the built site
with a plateau's shadow, glowing moss, the Options' switch and the Light slider.

The particle systems' particles shine the same way. A sprite or mesh particle with a `glow` over 0 is drawn its colour times its glow (the terrain's 0 to 4 scale) and also written to what shines: a cut-out particle from the solid pass as the billboards would (its alpha 0, a blade's), a blended or added one in a pass of its own after the see-through pass, added onto the target with its coverage taking the ground's alpha down (the indirect light's screen term counts a pixel's shine times one minus its alpha, so a spark covering the ground counts there, a round glow's see-through corners unmask nothing, and the ground's own glow under a glowing particle is counted twice, which is accepted), clamped to 4 a channel as written and again as the bloom and the screen term read it, since added particles pile up. So a glowing particle blooms like a terrain of the same glow whatever the threshold and, on WebGPU, lights the ground within about 2 cells under it through the screen term, one frame late; on WebGL 2 it draws and blooms with nothing beside it lit, as the lava does there. A `light` renderer makes a point light per particle, merged with the lamps nearest the camera's target first within the Options' Particles budget (1, 4 or 8 lights on top of the lamps; when the 32 are full the farthest lamps go): it lights every lit surface and, through the field's lamp bounce, the ground's indirect light on WebGPU, and pushes no glow orb. A lit particle takes the pictures' tint of the time of day, the lamps and the indirect light, as a cut-out billboard does, its glow added to that light. `tools/vfxlight.mjs` checks all of this on the built site, on WebGPU and with `--webgl`; [vfx.md](vfx.md) has the rest. <!-- checked: 3186cd7+work | crates/render/src/scene.rs, crates/render/src/shader.wgsl, crates/render/src/gi.wgsl, crates/game/src/lights.rs, crates/game/src/vfx_draw.rs -->

## Frame pacing

Nothing in a battle steps per frame: the rules are event-driven, animations and timing
windows run on a millisecond clock (`performance.now()` in the browser), so the battle
looks and plays the same at 60 or 120 Hz. Timing presses are stamped with the time of the
frame that sees them (at most one frame late, against windows of ±110 ms or more). The
renderer reuses its buffers (the sprite buffer only grows), so a frame allocates very little.
The overworld walks cell by cell at a fixed pace, whatever the screen's rate. Every pipeline draws
once offscreen at startup, so a browser that compiles shaders on first use doesn't do it
mid-battle.

Measured on 2026-10-14 (RTX 3080), a triple battle played by the AI:

| Where | Frames per second | Worst frame, per second |
|---|---|---|
| Desktop build (DX12/Vulkan, 144 Hz screen), 20 s | 144-145 | 7-10 ms (one frame = 6.9 ms) |
| Browser, headless Chrome on WebGPU, 60 s (`tools/frames.mjs`) | 56-58 (headless Chrome ticks at ~57 Hz) | 18-19 ms; one frame over 25 ms (25 ms, a battle restarting) |

The only long frame on either is the first one, while the battle loads.

## Performance

The aim is 120 frames per second on a 120 Hz screen, 60 at least on modest machines. `F3`
shows the details in the game (time per frame, draw calls and triangles in the scene and the
shadow, what was left out of sight, the graphics settings). In the Options, **Graphics** sets
the 3D scene's resolution (100, 75 or 50% of the screen's, smoothed up), the shadows (off,
low, medium, high: a 1024 to 4096 shadow map), the indirect light (on or off) and the effects' particles (Few, Normal or Many: how many are spawned of what the systems ask for, and how many lights of theirs are drawn) for machines
that can't keep up (the pixelation sets the resolution itself: the scene drawn that small
costs less still).

What keeps it fast:

- World meshes (ground, cliffs, props, trees, buildings) are built square by square (64 cells,
  only the squares within reach of the camera, a few per frame; the far ones are dropped) and
  cut into 16 x 16 cell pieces with their bounds; a piece out of the camera's sight isn't drawn,
  nor one out of the sun's in the shadow pass (a square's box out of sight: all its pieces left
  out at once). A big map costs what's in reach, not its size, and an edit rebuilds the squares
  it touched: on a 320 x 240 map a prop placed costs 6 ms.
- An edit works out again only what it can reach, however big the map: the trees round it
  (`trees::Woods`), the ground's squares and the cells' texture round the cells it changed
  (only that box sent), the props' squares where the list changed, a building's digest when it
  changed, the lights and sounds when what gives them off did. An undo step's copy of the map
  is made in memory grown at once.
- An idle frame looks at what's near, not at all of a big map: the props within reach are
  posed (tested for reach before their model is looked up), the sounds within earshot heard,
  the maps around keep their lamps and blocked cells from when they came, and the checks'
  hook of what lies along ramps is worked out again only when the props or the ramps change.
- Nearest first, and props without cut-outs on a shader with no `discard`: the GPU drops what's
  hidden before shading it. The ground (the costliest shader) is drawn last, under the rest.
- The ground shader skips the border votes wherever a cell and its neighbours have one
  terrain: most of the ground.
- The map editor sends props, trees and buildings to the GPU as separate layers: placing a
  prop doesn't send the forest again.
- Test hooks on `<body>` are written only when they change.
- Lamps are spot lights in the shader, the 32 nearest the camera each frame (no shadows from
  them). Creatures carry lights the same way (`light` on a creature record, from its feet and
  the way it faces): battlers on the stage and creatures roaming the editor's maps. Billboards
  are lit by the lamps too, as if they faced them.

Shadows are looked up a little off each surface, along its normal (1.5 shadow texels), with
a margin of half a texel: both in world units, so shadows start at their casters' feet at any
zoom (a fixed margin in the light's depth used to part them by up to a world unit). The sun's
view moves in whole shadow texels, so shadow edges stay still when the camera moves, and its
coverage grows in steps when the camera zooms out.

`tools/perf.mjs` measures it uncapped (Chrome without vsync or its 60 FPS limit): frames per
second are then what the machine could do. `tile=N` plays a map made of N x N copies of the
test meadow (added to the served bundle, nothing written); `profile=NAME` samples where the
time goes. Measured on 2026-10-15 (RTX 3080, WebGPU), before and after the work above:

| 3840 x 2160, the meadow x 16 (160 x 120 cells, 1M triangles) | Before | After |
|---|---|---|
| Close view | 1009 fps (0.99 ms) | 1610 fps (0.62 ms) |
| Mid view | 555 fps (1.8 ms) | 1080 fps (0.93 ms) |
| The whole map in view | 471 fps (2.1 ms) | 727 fps (1.4 ms) |
| Walking (close camera) | not measured | 895 fps (1.1 ms) |
| A prop placed in the map editor: worst frame | 57 ms | 7.4 ms |

At 1400 x 900 on the meadow itself (2026-10-19), the menu runs at ~540 fps uncapped and the
map editor's views at ~420 to 470 (about 2.2 ms a frame, most of it the same on any map). A
320 x 240 map (`tile=8`, 1.8M triangles in view) draws whole at 4K at
379 fps, and a prop placed on it costs 6 ms (`only=editing`).

Big maps (2026-10-19, RTX 3080, real-size trees; the editing scene paints a stroke of eight
cells of each kind and undoes; the last column is the build before edits and idle frames
cost what they touch, measured the same day):

| `perf.mjs tile=N creatures=0`, 1400 x 900 | 1000 x 750 (`tile=25`: 12,000 props) | 2000 x 1500 (`tile=50`: 47,000 props, a million cells of woods) | 2000 x 1500, before |
|---|---|---|---|
| A close view (the camera 14 cells off) | 373 fps | 354 fps | 107 fps |
| The whole map in view | 151 fps | 158 fps | 83 fps |
| Walking | 405 fps | 360 fps | 101 fps |
| A prop placed: worst frame | 9 ms | 20 ms | 34 ms |
| A stroke of terrain, of water | 9 ms, 11 ms | 17 ms, 13 ms | 24 ms, 27 ms |
| A stroke a level up, of a wood's cells | 14 ms, 9 ms | 13 ms, 15 ms | 99 ms, 59 ms |
| An undo | 14 ms | 20 ms | 98 ms |

An edit costs what it touches, not the map's size. The trees are placed again only where it
can move them (`world::trees::Woods`: the spots on the cells that changed are tried again,
then, in the order of placing, those near a tree that came or went, until nothing more
changes: the same trees as placing them all, which took 35 ms for a million cells of woods).
What changed in the cells is found by looking the map over row by row, eight bytes at a time:
the ground's squares are hashed again round it and the cells' texture sent only there (the
shore's field worked out again round it). The props' squares are hashed again where the list
changed (what stayed the same at its start and its end is passed over), a building's digest
only when it changed (Debug-formatting all 5,000 took 23 ms an undo), and the lights and
sounds are placed again only when what gives them off changed. An undo step's copy of the map
is made after what undo lets go is freed, in memory grown at once: made a piece at a time, a
big map's copy grew the browser's memory in thousands of small steps (25 ms more). The tools'
marks over cells cover only what the camera sees. `streamcost` says what a change's costliest
frame of the last two seconds spent its time on, step by step (`rest`: the rest of the frame).

An idle frame costs what's in view too. On the biggest, half of a close view's frame went to
looking props up by their id with the standard library's hash (SipHash), each of the 47,000
every frame: for the checks' hook of what lies along ramps, for the props with a rigged model
to pose, for the sounds to hear. Now that hook is worked out again only when the props or the
ramps change (among the props on a ramp's cells), a prop's reach is tested before its model is
looked up, and only the sounds within earshot go further. The renderer tests a square's box
before its pieces; the maps around keep their lamps and blocked cells from when they came
(they were worked out every frame, and every step across a seam); and the walker finds the
building it's in without listing every building's cells. A close view on the 2000 x 1500 map
keeps the processor 2.7 ms a frame (9.4 before), the 40 x 30 meadow's 2.2.
