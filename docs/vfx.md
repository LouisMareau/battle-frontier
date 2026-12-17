# VFX: the particle systems

A VFX system is a particle effect written as data: a burst of sparks when a move hits, fireflies over a meadow at night, smoke from a chimney. It is modelled on Unreal's Niagara. This page is the design the build cards work from, decided with the code in front of us. **Built so far:** the record, its two collections, its checks and its review diff, in the content crate (see **What the content crate does now** below). **Not built yet:** the simulation, the renderers and the editor, so no system plays in the game. Where it says what the code does today, that was read at commit `66ab016`. The findings behind every decision, with their stamps, are in `docs/research/vfx-niagara-mapping.md`. How a move's timeline plays an effect today is in [editor.md](editor.md) (**Abilities, the Timeline, the FX editor and the World view**); what glows and how is in [maps.md](maps.md) (**Terrains, meadows, water, wind and the rest of a map's data**) and [engine.md](engine.md) (**Light**).

## The decisions in short

- A **new collection `vfx`**, one system per file, its emitters inside; a second collection `emitters` for emitters shared between systems, which a system's emitter `extends` field by field and lane by lane. The old `fx` flipbooks, every battle timeline and every map stay exactly as they are.
- A move plays a system from its timeline through a **new clip kind `"vfx"`**, with user parameters on the clip. Maps and props get their own spawner lists later, in that order.
- Niagara's stages are **ordered module lists** from a fixed catalogue the engine knows. There is no scripting. Every number can be a constant, a user parameter, a seeded random range, a curve over age or an attribute.
- The simulation runs **on the CPU at a fixed step of 1/60 s**, as a pure function of the record, the parameters, the seed and the step count, and never calls the maths library, so the desktop, WebGPU, WebGL 2 and the tests give the same particles. Particles are drawn **instanced**. The CPU step is the reference and the fallback everywhere; a **GPU path** is an optional accelerator on the desktop and WebGPU for cosmetic emitters, chosen per emitter and built as its own card, F-259, after the simulation and renderer cards.
- A glowing particle uses the **same `glow` scale as the terrain (0 to 4)**, is drawn additively and is also written to the target the bloom reads, so it blooms like terrain glow; on WebGPU that also feeds the indirect light near the ground. A **particle light** is a point lamp from a small reserved budget.
- **Day and night** come from one `lit` flag per renderer: additive particles are full bright by default, alpha-blended ones take the tint, the lamps and the fog. Pixelation needs only a one-pixel minimum size and a dither option. Soft edges read the distance the solid pass already stores.
- The **editor is a pane of the map editor**: a stack graph of module nodes in one lane per stage, typed pins, a draft with its own undo, a live preview on the open map as the Timeline has, and Save, Publish and Review through the existing flow.
- The **budget** is one Options row (Particles: Few, Normal, Many) and hard caps. The **tests** pin a golden fixture natively and in WebAssembly, a fuzz harness bounds the cost by deterministic counts, and the editor is tested headlessly.

## The record

A system is `content/data/vfx/<id>.json`, Rust type `VfxSystem`. It has `spawn` and `update` module lists (the system stage), a `user` parameter table, `bounds`, `scalability`, `duration`, `loop` and `seed`, and `emitters`. Each emitter has an `id`, `max_particles`, `spawn` and `update` (the emitter stage), `particle_spawn`, `particle_update`, `on` (event handlers) and `renderers`, or `extends` a shared emitter from `content/data/emitters/`, one level only: a shared emitter does not itself extend another, so the check is that the name exists and the chain is one long. **The override rule:** a field the system's emitter writes wins; a module list it writes (`spawn`, `particle_update`, `renderers`, any lane) **replaces the inherited lane whole**, never merges by module id, so what plays is always one list read in one place and the review diff shows the lane as one change; `id` and `extends` are never inherited. A shared emitter may bind `User.` parameters, and the check requires every system that extends it to declare them. The content card pins the rule with a test. A module is `{ "module": "<name>", ...inputs }`; list order is execution order. Attribute names carry a namespace: `System.`, `Emitter.`, `Particle.`, `User.` and the read-only `Engine.` (`Engine.Age`, `Engine.Owner.Position`, `Engine.Target`, `Engine.Night`, `Engine.Hours`, `Engine.Quality`). An event handler's action `spawn_system` nests another system; the check refuses cycles and a nesting deeper than 3.

Types are `float`, `int`, `bool`, `vec2`, `vec3`, `color` (linear RGBA, may exceed 1) and `enum`. A bare JSON value is a constant; the other bindings are one-key objects: `{"user": "Colour"}`, `{"range": [a, b]}`, `{"curve": [[0,0],[0.2,1],[1,0]]}` (by normalised age, piecewise linear), `{"attr": "Particle.Age"}`. Units are the world's: cells, seconds, degrees; a position is local to the anchor, x right, y up, z forward, as an `fx` mesh's is.

The first catalogue: `spawn_rate`, `spawn_burst`, `initial_position` (point, sphere, box, disc, cone), `initial_velocity`, `initial_lifetime`, `initial_size`, `initial_color`, `initial_rotation`, `gravity`, `drag`, `curl_noise`, `wind`, `attractor`, `scale_by_age`, `colour_by_age`, `kill_below_ground`, `ground_bounce`, `emit_on_death`, `emit_on_collision`. The catalogue says which stage a module may stand in.

Renderers are `sprite`, `mesh` and `light`; `ribbon` is reserved in the format and refused by the check until it is built. A sprite or mesh renderer has `texture`, an optional `flipbook` (the same sheet layout as an `fx`), `blend` (`"alpha"`, `"additive"` or `"cutout"`), `glow` (0 to 4), `lit`, `pixelated`, `facing` (`"camera"`, `"upright"`, `"velocity"`, `"ground"`), `soft` (cells), `pixel_style` and, for lights, `night_only`. A `light` renderer carries the prop light's fields (kind, colour, intensity, range) with bindable values. Every module, renderer and handler may carry an `id`; the editor writes them, and a `layout` map on the system keeps the node positions by id.

One of the three worked examples, a hit burst with the colour and size a move can set:

```json
{
  "id": "fire_burst",
  "name": "Fire burst",
  "duration": 0.6,
  "seed": 7,
  "bounds": { "centre": [0, 1, 0], "extent": [2, 2, 2] },
  "user": {
    "Colour": { "type": "color", "default": "#ff8a3d" },
    "Size": { "type": "float", "default": 1.0, "min": 0.2, "max": 3.0 }
  },
  "scalability": { "max_distance": 30 },
  "emitters": [
    {
      "id": "sparks",
      "max_particles": 64,
      "spawn": [{ "module": "spawn_burst", "count": 24, "at": 0.0 }],
      "particle_spawn": [
        { "module": "initial_position", "shape": "sphere", "radius": 0.15, "offset": [0, 0.8, 0.5] },
        { "module": "initial_velocity", "shape": "cone", "axis": [0, 1, 0], "angle": 70, "speed": { "range": [1.5, 3.5] } },
        { "module": "initial_lifetime", "seconds": { "range": [0.3, 0.6] } },
        { "module": "initial_size", "size": { "range": [0.06, 0.14] }, "scale": { "user": "Size" } },
        { "module": "initial_color", "color": { "user": "Colour" } }
      ],
      "particle_update": [
        { "module": "gravity", "accel": -4.0 },
        { "module": "drag", "amount": 1.2 },
        { "module": "scale_by_age", "curve": [[0, 1], [1, 0]] }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 2.0, "lit": false }
      ]
    },
    {
      "id": "flash",
      "max_particles": 1,
      "spawn": [{ "module": "spawn_burst", "count": 1, "at": 0.0 }],
      "particle_spawn": [
        { "module": "initial_lifetime", "seconds": 0.15 },
        { "module": "initial_position", "shape": "point", "offset": [0, 0.8, 0.5] }
      ],
      "renderers": [
        { "type": "light", "kind": "point", "color": { "user": "Colour" }, "intensity": { "curve": [[0, 1.5], [1, 0]] }, "range": 4 }
      ]
    }
  ]
}
```

The other two examples (a looping night ambience with the scalability fields, and a projectile with a nested system spawned on an event) are in the research note, decision D4.

A shared emitter, `content/data/emitters/ember_sparks.json`:

```json
{
  "id": "ember_sparks",
  "name": "Ember sparks",
  "max_particles": 64,
  "spawn": [{ "module": "spawn_burst", "count": 24, "at": 0.0 }],
  "particle_spawn": [
    { "module": "initial_position", "shape": "sphere", "radius": 0.15 },
    { "module": "initial_velocity", "shape": "cone", "axis": [0, 1, 0], "angle": 70, "speed": { "range": [1.5, 3.5] } },
    { "module": "initial_lifetime", "seconds": { "range": [0.3, 0.6] } },
    { "module": "initial_size", "size": { "range": [0.06, 0.14] } },
    { "module": "initial_color", "color": "#ff8a3d" }
  ],
  "particle_update": [{ "module": "gravity", "accel": -4.0 }, { "module": "drag", "amount": 1.2 }],
  "renderers": [{ "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 2.0 }]
}
```

An emitter inside a system that extends it, keeping the shared spawn modules and renderer, halving the particle count and replacing the update lane whole (gravity and drag repeated, a fade added):

```json
{
  "id": "sparks",
  "extends": "ember_sparks",
  "max_particles": 32,
  "particle_update": [
    { "module": "gravity", "accel": -4.0 },
    { "module": "drag", "amount": 1.2 },
    { "module": "scale_by_age", "curve": [[0, 1], [1, 0]] }
  ]
}
```

## What the content crate does now

The record, the checks and the review diff are built in `crates/content` (`vfx.rs`, with `lib.rs`, `model.rs` and `diff.rs`); nothing reads them yet at play time. The examples above are pinned by tests, apart from number spelling: the writer prints `30.0` where an example says `30`, and the tests pin that list.

- **Types.** `VfxSystem` and `VfxEmitter` (one type, used as a shared record and as a system's element). An emitter's lanes are unwritten or written, so an unwritten lane is inherited through `extends` and a written one, even `[]`, replaces it whole. `sim` is unwritten for `"cpu"`. A renderer keeps keys it does not know, so a reserved `ribbon` reads and writes back as it was. Every record takes unknown fields in stride. The module catalogue, with the stage each module may stand in and each input's type, is in the code (`VFX_CATALOGUE`).
- **Collections.** `vfx` and `emitters` load from `content/` and `temporary/` and from bundles like every other collection, the game's record winning over the temporary one. A timeline clip has an optional `params` map, skipped when empty, so no existing clip is written differently, and `"vfx"` is a clip kind. A golden test pins an `fx`-only move's JSON.
- **Checks.** `content check` reports every problem with a path to the emitter, module or renderer, for example `emitters[a].renderers[0]: type "ribbon" isn't built yet: ribbons come later (use sprite or mesh)`. It covers: an unknown module, or one in a stage it may not stand in; an unknown parameter or a wrong type, against the catalogue and the `user` table; the limits (512 particles an emitter, 1024 a system, 8 emitters, 32 modules a lane, 16 curve points, 32 user parameters, a nesting depth of 3 hops); a `sim` that is not `cpu` or `gpu`; an event raised and no handler for it; a `ribbon` renderer; a missing texture or flipbook sheet under `assets/`; a `spawn_system` target that does not exist, nested systems that loop back and nesting that is too deep; an `extends` that names no shared emitter, a shared emitter that itself extends another (one level only) and an `extends` loop; a `User.` parameter a shared emitter binds that the extending system does not declare; and a vfx clip whose `params` do not match the system's `user` table (a vfx clip needs a system; `params` on any other clip is refused). Every message has a test that pins its exact words. The check does not yet refuse `"gpu"` on a non-cosmetic emitter: it only checks the word, and that rule waits for the GPU card, F-259.
- **Review diff.** A system's or an emitter's changes show field by field: emitters by id, module lists lane by lane (a module by its `id`), parameters by name. A reordered lane gets its own `order` line, and short lists are printed as they are. A change to `layout` alone, the nodes moved on the canvas, is one line. `vfx` and `emitters` are in the review's list of edited collections.

Layout keys are still the editor card's to write; the research note `docs/research/vfx-content-model.md` recommends `<emitter>.<node>`, `System.<id>` and `User.<Name>` so emitters that extend the same shared emitter do not collide.

## Playing a system

A timeline clip `{ "kind": "vfx", "who": "target", "at": 0.3, "seconds": 0.8, "what": "fire_burst", "params": { "Colour": "#ff7733" } }` plays the system anchored on its actor's feet. `seconds` 0 means the system's own `duration`; at the end spawning stops and the live particles finish. `Clip` gains a `params` map, skipped when empty, so no existing clip serialises differently, and the content check verifies every key against the system's `user` table and every value's type. A system has an optional `seed`, and the spawner adds an instance seed from the clip's place in the timeline, never the wall clock, so one clip plays the same particles every time. A map's `ambience` list and a prop's `vfx` list come as later slices.

## The old `fx` flipbooks

Today an `fx` record is a hand-drawn flipbook on a few meshes (billboard, quad, sphere, dome, ring) anchored on an actor, and the only thing that names one is a move's timeline clip of kind `"fx"`; the game's own content has no `fx` record and no such clip, so every existing one lives in the author's local placeholders. Their record, check, editor and clip kind stay exactly as they are, and an old file reads and writes the same bytes after the change, because every record type takes unknown fields in its stride. <!-- checked: 66ab016 | crates/content/src/model.rs, crates/content/src/lib.rs, content/data -->

Nothing is converted automatically. An opt-in editor action, "Convert to system", writes a *new* `vfx` record from an `fx` and leaves the `fx` alone: per mesh, one emitter of one particle whose lifetime is `frames / fps`, a sprite renderer (`facing: "upright"`, `blend: "cutout"` so the billboard keeps its cut-out look, `lit` carried over) or a mesh renderer with the same sheet, columns, frames, fps and `pixelated`. Two tests guard the old path: a golden of an `fx`-only move's JSON, unchanged before and after, and a `vfx` clip naming a missing system failing with the check's message. The battle effects written in code (`Effect::Orb`, `Burst`, `Gather`, `Wave`, `Pocket`) stay until a system matches each.

## Simulation

The step lives in `crates/world`, with no dependency on the renderer: a fixed 1/60 s step with an accumulator and at most 4 steps a frame, an integer clock, and every random draw from the solver's `Dice` (splitmix64), one stream per emitter instance for spawn counts and per-particle seeds, one per particle for its bindings. The step calls nothing in libm (no `sin`, `cos`, `exp`, `powf`, `mul_add`): directions come from a 256-entry table of unit vectors, curves are piecewise linear, the noise is a hashed value noise, forces are multiply-adds. So the state after `n` steps is a pure function of the record, the user parameters, the seed and `n`, the same bytes natively and in WebAssembly. The output per frame is a list of instance batches per renderer and a list of point lights, handed to the renderer in `Frame`; sprites and meshes are drawn with a per-particle instance buffer, a pattern the grass and the blades already use on every backend.

Why not on the GPU first: WebGL 2 has no compute shaders and no storage reads in vertex shaders, the renderer's rule is that a GPU-only feature exists only as a faster path with a CPU twin that draws the same, and two implementations of one random stream do not stay bit-equal across drivers, so review diffs, golden tests and the editor's scrubbing would disagree between machines. **The user asked for a GPU simulation in the first cut, and the director decided how it fits:** the CPU step stays the reference and the fallback everywhere; the GPU path is an optional accelerator on the desktop and WebGPU for cosmetic emitters, chosen by an emitter `sim` field that defaults to `"cpu"`; it is its own card, F-259 ("Optional GPU simulation path for cosmetic emitters"), after the simulation and renderer cards, inside the goal. `sim` takes `"cpu"` or `"gpu"`, nothing else: `"gpu"` asks for the accelerator, and the runtime grants it only on a backend with compute shaders and only for an emitter the check accepts as cosmetic (no event raised or handled, no light renderer, no collision module); everywhere else, and on WebGL 2 always, that emitter runs the CPU step. The check refuses `"gpu"` on a non-cosmetic emitter. The golden tests stay on the CPU path, and the GPU path is tested as a renderer is, by a frame test and a visual check, never bit for bit.

## Glow, bloom and light

What WebGL 2 lacks today is exactly one thing: the indirect light. The radiance cascades run in compute shaders, the renderer builds them only on a device that can (`Gi::can_compute`) and binds blank probes otherwise, and the shader's `indirect()` returns black at once when they are absent. Lost there: the spill of glow onto neighbours (lava lighting the ground beside it, lamps bounced off the ground). Kept: a glow's own colour, what it writes to the `emit` target, the bloom, the 32 lamps and the sun, all of them fragment work. The glow of a look, a layer or a blade is 0 to 4 in content, drawn as colour times glow into the HDR target; the bloom reads `emit` plus whatever is brighter than the world's `threshold`, and adds the blur times the world's `bloom`. <!-- checked: 66ab016 | crates/render/src/gi.rs, crates/render/src/scene.rs, crates/render/src/shader.wgsl, crates/content/src/model.rs -->

So particles are specified on the WebGL 2 baseline. An emissive particle is `rgb * glow` (0 to 4, the content scale), drawn additively, and a renderer with `glow > 0` also adds `rgb * glow * alpha` into `emit` through a second colour target on the see-through blend pipelines (a multi-target draw, as the solid pass already does; valid on WebGL 2), clamped to 4 per channel so additive overdraw cannot blow the frame to white. It then blooms like a terrain of the same glow whatever the threshold, and on WebGPU the indirect light's screen-glow term picks it up where it sits within about 2 cells over the ground. Until the `emit` write exists, the threshold alone gives a usable bloom for a glow of 1.5 or more on a saturated colour. The bloom strength and threshold stay world settings; a system never sets them.

A `light` renderer is a point lamp appended to the frame's lights, lighting every lit surface and, on WebGPU, bouncing off the ground into the indirect light. `Quality.particle_lights` (1, 4 or 8 by the Options row; default 4) caps what systems may add on top of the map's and the creatures' lamps; where the 32-entry list is full, the farthest lamp from the camera's target is dropped first. A particle light follows the lamps clock only with `night_only: true`, and it does not push the glow orb the stage adds beside every lamp today. No height pass or compute input is built for particles.

## Day and night, fog, pixelation, order and depth

`lit: false`, the default for additive, is texture times colour and nothing else, as the stage's glows are today: fire and magic shine at noon and at midnight alike. `lit: true`, the default for alpha and cutout, takes the scene's tint, the lamps, the indirect light, the focus dimming and the fog, as the cut-out billboards do, so smoke, dust and leaves darken at night and pick up lamps. Both new variants apply the fog: alpha mixes toward the fog colour, additive multiplies by what the fog leaves, so a spark fades in the distance instead of staying white. `Engine.Night` and `Engine.Hours` read the stage's clock, so an ambience can bind its spawn rate to the night.

Pixelation is a smaller render target, so particles are pixelated for free. Three rules: the vertex shader keeps a quad at least one small-target pixel wide; `pixel_style` (`"auto"`, `"smooth"`, `"dither"`) draws alpha with the existing dither pattern while pixelation is on, so edges stay crisp; `pixelated` keeps its meaning (nearest filtering). The counts and the clock never depend on the pixel size.

In the see-through pass, particles are drawn after the water and the fading meshes and before the overlays: lit alpha batches first, sorted back to front per system on the CPU, then additive batches. They test against the solid depth and never write it, like the blended sprites today, so solid things hide them and they never hide each other. Cut-out particles stay in the solid pass with the billboards and write depth. A particle under the water's surface is drawn over it; that is a known limit for diving scenes. Soft edges (`soft`, in cells; default 0 for additive, 0.3 for smoke) read the distance the solid pass already writes to the `looks` target, with no depth copy. Particles cast no shadows and particle lights compute none.

## The editor

Today the map editor has ten dock panes that float or dock, records such as abilities and FX are edited through a clone of the whole content on every change and saved by a table of save functions, undo is the map's alone and Ctrl+Z goes to it unless a widget has the keyboard, the Timeline panel previews a move on the open map under the editor's camera and time of day, and the review diff keys a list by its items' `id` and prints a changed vector as `[3 items]`. <!-- checked: 66ab016 | crates/game/src/mapedit/dock.rs, crates/game/src/mapedit/abilities.rs, crates/game/src/mapedit.rs, crates/game/src/mapedit/timeline.rs, crates/content/src/diff.rs -->

The VFX editor is an eleventh pane, **VFX**, not a window of its own, because the preview must play on the open map and Save, Auto-save, Publish and Review all hang off the map editor. Left to right: a picker of every system of both spaces (New, Duplicate, Delete with its uses listed), the canvas, the inspector, and a preview bar along the bottom. The canvas is a stack graph: one box per emitter with lanes for `spawn`, `update`, `particle_spawn`, `particle_update`, `renderers` and `on`; module nodes stand in a lane in list order and are dragged up and down to reorder; each input is a typed pin with its widget inline, or linked one hop to a Parameter, Attribute, Range or Curve node; event pins link a module that raises an event to a Handler node, whose `spawn_system` action opens the nested system with a breadcrumb back. A link of the wrong type is refused with the check's own words. Compile is a walk of the lanes and is total; decompile is its inverse; the round trip through `to_text` is byte-identical. Problems from the check are painted on the node and the pin by their path and listed in the inspector; a system with problems saves but does not play. A JSON tab shows the record as it is written, with Apply gated as the JSON panel's is.

The pane edits a draft and commits to the content when a gesture ends, on Play, on Apply and on Save, so a slider drag never clones the content sixty times a second. Undo is a snapshot stack of the draft bound to Ctrl+Z while the canvas has focus; elsewhere the keys undo the map as today. Saving, Publish and Review need five registrations and no new code path: a save function and its row, the unsaved terms, the collection in the edited list, and the pane for the review dots. Two small changes to the diff make a system's review readable: short vectors printed as they are, and node moves folded to one line.

The preview bar plays the system where the Timeline's stand-ins are: Play, Loop, a playhead that scrubs by re-simulating from snapshots taken every 30 steps, Restart, the seed with an "Another" button, sliders for the user parameters, Frame it, and two toggles the editor does not otherwise have, Pixelation and Night. Hooks (`vfx`, `vfxalive`, `vfxstep`, `vfxhash`, `vfxproblems`) and marks (`uiVfxPlay`, `uiVfxNode_<id>`, `uiVfxPin_<id>_<input>` and the rest) serve the checks.

## Budget

One Options row under Graphics' Quality, "Particles: Few, Normal, Many", sets `Quality.particles` (0.25, 0.5, 1) and `Quality.particle_lights` (1, 4, 8). Caps, checked by the content check and enforced by the runtime: 512 particles an emitter, 1024 a system, 4096 alive in a frame at Many (2048 Normal, 1024 Few), 16 live instances, a nesting depth of 3, 256 events a step. At the frame cap spawning pauses, nearest systems first; live particles are never killed to make room. Spawn counts scale by the quality and the system's `spawn_scale` and are rounded with the emitter's dice, so a half scale on a burst of 25 gives 12 or 13 deterministically. A system beyond its `scalability.max_distance` is dormant; one out of the camera's sight is stepped but not drawn. No dynamic throttling: what a player sees must not depend on the frame rate. The budget to hold, measured and not enforced: the whole simulation under 1 ms a frame on the desktop and 2 ms in the browser at the Many caps.

## Tests

- **Golden**, in CI: `crates/world/tests/vfx_golden.rs` with `fixtures/vfx_golden.json`, the three examples first, expected lines per sampled step and particle, filled by `VFX_GOLDEN_WRITE`; the same cases answered by a `vfxgolden:` page command for `tools/vfxgolden.mjs`, so native and WebAssembly must agree.
- **Determinism**, in CI: identical bytes twice; 240 steps equal four runs of 60; a 4-step stall never spirals; a nested system's seed derives from its parent's.
- **Fuzz**, in CI: `vfx_fuzz.rs` with random systems on committed seeds, invariants (caps, no NaN, lifetimes, depth, events) and checkers proven to bite by injected faults; deterministic limits in `fixtures/vfx_thresholds.json`, each with a `why`; wall time only in an ignored bench.
- **Content and review**, in CI: the examples round-trip byte for byte and pass the check; every check message has a test; a move on the canvas diffs as exactly one `layout` change, a module inserted mid-lane as one added item.
- **Editor**, headless, in CI: a system built through the marks compiles to a fixture's bytes; undo then redo is identical; a mismatched link is refused; a problem lands on its node.
- **Render**, in CI: the shader validated with its entry points; frame tests on the WebGPU, WebGL 2 limits and OpenGL test devices that a glowing system raises the bloom input, draws on WebGL 2 with no indirect light, and that 40 lamps plus 4 particle lights give 32.
- **Browser**, before a pull request: `tools/vfxcheck.mjs` (the pane, the preview, the same state hash after a reload and on `--webgl`, the file saved equal to `to_text`, screenshots by day and at night with pixelation on and off) and `tools/vfxlight.mjs` (pixels beside a glowing system on both backends).

## What the user decided, and the order of the work

Asked on 2026-12-16: battle moves first, then overworld ambience, then props; nested systems, reusable emitters and a GPU simulation in the first cut, ribbons later; the node editor in the first cut, and nothing ships before it; the opt-in converter for the old flipbooks is wanted. The research's recommendations map onto the build cards as they stand: the content crate (the record, the check, the registrations, the two diff changes), the simulation runtime (the step, the golden, the fuzz harness), the renderers (instanced sprites, the `emit` twin, the lights budget, soft edges and pixelation, the Options row), the node editor (the pane, the canvas, the preview, its tests) and the first sample systems with their documentation. One card was added for the user's GPU answer: F-259, the optional GPU path for cosmetic emitters, after the simulation and renderer cards.

## Uncertainties

- The second colour target on the blend pipelines and the `looks` read in the see-through pass were read in the code, not tried; prove both with scene tests on the three test devices first.
- The content `glow` may reach the shader divided by 4; check a particle against a terrain of the same glow with a screenshot.
- Every cost (48 bytes an instance, 192 KB a frame at the cap, under 1 ms) is arithmetic; measure with `tools/perf.mjs` once a first emitter exists and write the numbers into the research note.
- Whether `egui::Scene` is in egui 0.36.2; the fallback is an area under a transform layer, as the dock does.
- How many `fx` records and clips the author has in their local placeholders: ask before the converter is built.
