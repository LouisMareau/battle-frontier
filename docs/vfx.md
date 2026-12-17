# VFX: particle systems as data

A particle system is an effect written as data: the motes and the flash of a move, fireflies over a meadow at night, the glow of a well. You write a system as a JSON file of emitters, each a short list of modules from a catalogue the engine knows, and the game simulates and draws it the same way on the desktop, on WebGPU and on WebGL 2. The model is Unreal's Niagara, without its scripting. This page is for whoever writes one: the records and every field, the module library, how a move, a map or a prop plays a system and how a system is placed, at a point or over an area, a worked example copied from the committed samples, how a system is simulated and drawn, the budget, the editor, and what the check says when something is wrong.

The code is `crates/content/src/vfx.rs` (the records, the catalogue and the check), `crates/world/src/vfx_sim.rs` (the simulation), `crates/game/src/vfx_draw.rs` with `crates/render/src/scene.rs` and `shader.wgsl` (the drawing), `crates/game/src/stage.rs`, `crates/game/src/mapedit/vfx.rs` and `crates/world/src/vfx_places.rs` (where systems play), `crates/game/src/mapedit/vfx_place.rs` (the map editor's Effects tool, which puts them on a map) and `crates/game/src/mapedit/vfx_edit.rs` with its neighbours (the editor). The editor's panel is described in [editor.md](editor.md) (**Visual effects**); the samples and why they were chosen are in `docs/research/vfx-first-samples.md`. The design and its history are in `docs/research/vfx-niagara-mapping.md` (with its **As built** sections), `docs/research/vfx-content-model.md` and `docs/research/vfx-node-editor.md`, and in the vault's `VFX system design` notes.

The check, `cargo run -p engine-content --bin content -- check`, reads every system and shared emitter and says what is wrong. Everything quoted below as a message is what it prints, copied from its tests.

## From Niagara to a record

| Niagara | Here |
| --- | --- |
| System | a `vfx` record, `content/data/vfx/<id>.json` (Rust `VfxSystem`), its emitters inside |
| Emitter; emitter assets that other emitters inherit from | `emitters[]` inside the system; or a shared emitter, `content/data/emitters/<id>.json` (`VfxEmitter`), which a system's emitter `extends`, one level deep |
| System Spawn, System Update | the system's own `spawn` and `update` lanes (no module of the catalogue stands in them yet) |
| Emitter Spawn, Emitter Update | an emitter's `spawn` and `update` lanes |
| Particle Spawn, Particle Update | an emitter's `particle_spawn` and `particle_update` lanes |
| Modules in a stack, scratch pads | `{ "module": "<name>", ...inputs }` from a fixed catalogue of 19 (`VFX_CATALOGUE`), list order being run order; there is no scripting and no module you write yourself |
| Namespaces `System.`, `Emitter.`, `Particle.`, `User.`, `Engine.` | the same five, as the names a binding reads: `{"attr": "Particle.Age"}`; `Engine.` is read-only, set by the stage each frame |
| User parameters | the system's `user` table, set by a timeline clip's `params`, a map's or a prop's list entry, or the action that nests the system |
| Renderers | `renderers[]` on the emitter: `sprite`, `mesh` and `light`; `ribbon` is reserved in the format and refused by the check until it is built |
| Events and event handlers | `emit_on_death` and `emit_on_collision` raise a named event from a particle; a handler in an emitter's `on` listens for it and drives that emitter; only those two kinds of event exist |
| Nested systems | a handler's action `spawn_system`, with `params` for the nested system's user parameters |
| Bounds and scalability | `bounds`, and `scalability` (`max_distance`, `spawn_scale`) |
| Deterministic seeds | the record's `seed` plus an instance seed from the clip's place or the spawn order, never the clock |
| CPU or GPU simulation | an emitter's `sim`: `"cpu"` when unwritten, or `"gpu"` for a cosmetic emitter (**The optional GPU simulation** below) |

## A system file

`content/data/vfx/<id>.json`. The id is lowercase letters, digits and `_`, and the file name is the id. This is the committed `glow_flash.json`, the flash that Glow Dance nests: a ring that grows and fades on the ground, and a point light that dims over half a second, both in the colour the parent passes down.

```json
{
  "id": "glow_flash",
  "name": "Glow flash",
  "duration": 0.5,
  "seed": 5,
  "bounds": {
    "centre": [0.0, 0.5, 0.0],
    "extent": [2.0, 1.0, 2.0]
  },
  "user": {
    "Colour": {
      "type": "color",
      "default": "#ffe27a"
    }
  },
  "scalability": {
    "max_distance": 30.0
  },
  "emitters": [
    {
      "id": "ring",
      "max_particles": 1,
      "spawn": [
        { "module": "spawn_burst", "count": 1, "at": 0.0 }
      ],
      "particle_spawn": [
        { "module": "initial_position", "shape": "point", "offset": [0, 0.05, 0] },
        { "module": "initial_lifetime", "seconds": 0.5 },
        { "module": "initial_size", "size": 0.5 },
        {
          "module": "initial_color",
          "color": {
            "user": "Colour"
          }
        }
      ],
      "particle_update": [
        {
          "module": "scale_by_age",
          "curve": [
            [0, 1],
            [1, 4]
          ]
        },
        {
          "module": "colour_by_age",
          "alpha": {
            "curve": [
              [0, 1],
              [1, 0]
            ]
          }
        }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow_dot.png", "facing": "ground", "blend": "additive", "glow": 2.0, "lit": false }
      ]
    },
    {
      "id": "lamp",
      "max_particles": 1,
      "spawn": [
        { "module": "spawn_burst", "count": 1, "at": 0.0 }
      ],
      "particle_spawn": [
        { "module": "initial_position", "shape": "point", "offset": [0, 0.5, 0] },
        { "module": "initial_lifetime", "seconds": 0.5 }
      ],
      "renderers": [
        {
          "type": "light",
          "kind": "point",
          "color": {
            "user": "Colour"
          },
          "intensity": {
            "curve": [
              [0, 1.5],
              [1, 0]
            ]
          },
          "range": 4
        }
      ]
    }
  ]
}
```

Units everywhere are the world's: cells, seconds and degrees. A position is local to the system's anchor, x right, y up, z forward (the way the actor or the prop faces), as an `fx` mesh's is. A field with its default value is left out when the file is saved; `cargo run -p engine-content --bin content -- format` keeps the standard layout (run it on a copy: it rewrites every record that is not in that layout, not only yours).

| Field | What it says |
| --- | --- |
| `id` | the system's name; clips, lists and `spawn_system` actions refer to it |
| `name` | what the editor shows |
| `duration` | how long it spawns, in seconds, 0 to 60. 0 means until it is stopped: a loop, or as long as its clip; the live particles then finish |
| `loop` | `true` to start over at the end of each `duration` (an ambience); left out when `false`, and a file without it plays once. A system made with the editor's **New** starts as a two-second loop, so its file carries `"loop": true`; the committed one-shots `glow_flash` and `glow_dance` have no `loop` key and are untouched |
| `seed` | salts every random draw, together with the seed of the instance playing it; left out when 0 |
| `placement` | how an instance of it is placed: `"point"` (unwritten: the default), at its anchor, or `"area"`, its particles spread over a rect centred on the anchor as `area` says; left out when unwritten, a written `"point"` kept as read, any other word refused (**Placement: a point or an area** below) |
| `area` | how an area system spreads its particles over its rect, and the rect's size where nothing places it with one: `distribute`, `"random"` (unwritten), `"grid"`, `"jittered"` or `"edge"`; `spacing`, the cells between the points of a grid, a jittered grid or an edge (default 1); `jitter`, how far a jittered or edge point strays, 0 to 1 of the spacing (default 0.5); `size`, `[w, d]` in cells, its width along x and its depth along z (default `[8, 8]`). Each field is left out at its default and the block is left out when all are; on a point system it is kept as written, and inert (**Placement: a point or an area** below) |
| `bounds` | `centre` and `extent` (half its size each way), in cells round the anchor; a system whose box the camera cannot see is stepped but not drawn. Default centre `[0, 0, 0]`, extent `[1, 1, 1]`; left out when so |
| `user` | its user parameters by name, at most 32 (below); left out when empty |
| `scalability` | `max_distance` (cells from the camera's target beyond which it is dormant; 0, the default, is no limit) and `spawn_scale` (`low`, `medium`, `high`, each 0 to 1: what its spawn counts are multiplied by at the Options' Few, Normal and Many; default 1, 1, 1) |
| `spawn`, `update` | the system's own two lanes. No module of the catalogue stands in them yet, so they are written empty or left out |
| `emitters` | 1 to 8 emitters (below) |
| `layout` | where the editor drew each node, in grid units of 8 pixels, keyed by the node: `System`, `User.<name>`, an emitter's id for its box, and `<emitter>.<node id>` for what is inside it; left out when empty, and never read by the engine |
| `notes` | the comments and groups drawn on the system's graph: each an `id`, its `text`, its place `at` and, for a group, a `size` (grid units) and a `color`; left out when there are none |
| anything else | kept as written, after the fields above, so a later build's file and an editor save lose nothing |

A **user parameter** is `"<Name>": { "type": "...", "default": ..., "min": ..., "max": ..., "values": [...] }`. Its name starts with a letter and has letters, digits and `_`. `type` is one of `float`, `int`, `bool`, `vec2`, `vec3`, `color` (linear RGBA, which may go over 1) and `enum`; `default` is a value of that type (an enum's one of its `values`); `min` and `max` bound a number, and a clip's or a list's value is kept within them. `default`, `min` and `max` are kept as written (an int's `30` stays `30`, a float's `1.0` stays `1.0`).

## An emitter

An emitter is a pool of up to `max_particles` particles and the lanes that spawn and move them. It lives inside a system (`emitters[]`, its `id` naming it there) or is a shared record, `content/data/emitters/<id>.json`, with the same fields, for a system's emitter to extend.

| Field | What it says |
| --- | --- |
| `id` | names it in the system; the only field always written |
| `extends` | the id of a shared emitter it builds on (**Shared emitters** below); left out when none |
| `name` | left out when empty |
| `max_particles` | the most particles alive at once, at most 512; the emitters of one system add up to 1024 at most. A burst bigger than it is refused |
| `sim` | where it is simulated: `"cpu"` when unwritten, or `"gpu"` (**The optional GPU simulation** below); anything else is refused, and a written `"cpu"` stays written |
| `scalability` | its own, with the fields a system's has; left out when none |
| `spawn` | the lane run as the system starts and as each loop starts: `spawn_burst` modules. In an emitter with handlers, run at each event instead |
| `update` | the lane run every step while the system spawns: `spawn_rate` |
| `particle_spawn` | run once for each new particle: `initial_*` and the two event modules |
| `particle_update` | run every step for every live particle: the forces, `*_by_age`, the ground modules and the two event modules |
| `on` | its event handlers (below) |
| `renderers` | how its particles are drawn (below) |
| `notes` | the comments and groups on its own view in the editor; never inherited |

Every lane is either unwritten or written. The difference matters for an emitter that extends: an unwritten lane is inherited from the shared emitter, a written one, even `[]`, replaces the inherited one whole. An emitter that extends nothing runs an unwritten lane as empty.

## Modules, inputs and bindings

A module is `{ "id": "m3", "module": "drag", "amount": 1.2 }`: its catalogue name in `module`, then its inputs by name. `id` names the node for the editor's layout and the review's diff; the editor writes one (`m7`, `r2`, `h1`: the lane's letter and the lowest free number), a file written by hand may leave it out, and an id names one node in a system. An input left out takes the catalogue's default (**The module library** below). Modules, renderers and handlers all keep inputs and keys they do not know, in file order, so a record reads and writes back the same.

Every input is a constant or a **binding**:

| Written as | What it is |
| --- | --- |
| bare JSON: `0.4`, `[0, 1, 0]`, `"#ffd59a"`, `true`, `"cone"`, `[[0, 1], [1, 0]]` | a constant: a float takes any number, an int a whole one, a vec2 two numbers, a vec3 three, a color `"#rrggbb"`, `"#rrggbbaa"` or four numbers (the only way to write a colour over 1), an enum one of the input's names, a curve a list of `[age, value]` points; a float input also takes an int, nothing else is widened |
| `{"user": "Colour"}` | the system's user parameter `Colour`, of its type |
| `{"range": [a, b]}` | a number drawn from `a` to `b` each time it is read: with the particle's dice in a particle lane, the emitter's elsewhere; a float, or an int when both ends are whole numbers (both ends in) |
| `{"curve": [[age, value], ...]}` | piecewise linear over the particle's normalised age (outside a particle lane, over the system's age within its duration or its loop); 2 to 16 points, ages from 0 to 1 in order; a float input takes it, and a curve input takes a bare list of points as well |
| `{"attr": "Particle.Age"}` | an attribute, by its namespace and name (below); `{"attr": "User.Count"}` is the user parameter `Count` |

Any other object (another key, or two keys) is refused. `initial_velocity`'s `toward` takes an attribute's name bare, `"Engine.Target"`.

The 16 **attributes**, and where a binding may read them: `Engine.`, `User.` and `System.` names anywhere; `Emitter.` names in an emitter's lanes; `Particle.` names in `particle_spawn` and `particle_update` only. A renderer's own bound values (a light's `color`, `intensity` and `range`) may read `User.` and `Engine.` names only: what a particle has reaches a renderer through the modules. A handler's action may read any.

| Attribute | Type | What it is |
| --- | --- | --- |
| `Engine.Age` | float | the system's age in seconds |
| `Engine.Hours` | float | the clock's hours, 0 to 24 |
| `Engine.Quality` | float | the Options' Particles scale: 0.25, 0.5 or 1 |
| `Engine.Night` | bool | night, by the lamps' clock |
| `Engine.Owner.Position` | vec3 | where the system's owner stands, in the anchor's frame |
| `Engine.Target` | vec3 | what it aims at: in a battle the first target's feet, or 5 cells ahead when there is none; on a map, the camera's target |
| `System.Age` | float | the system's age |
| `Emitter.Age` | float | the emitter's age in its loop |
| `Emitter.Alive` | int | its particles alive as its turn began |
| `Particle.Age`, `Particle.NormalizedAge`, `Particle.Lifetime` | float | seconds; 0 to 1 over its life; how long it lives |
| `Particle.Size` | float | cells |
| `Particle.Position`, `Particle.Velocity` | vec3 | in the anchor's frame |
| `Particle.Color` | color | linear RGBA |

<!-- checked: afa5613+work | crates/content/src/vfx.rs, crates/world/src/vfx_sim.rs, crates/game/src/mapedit/vfx_save.rs -->

## Handlers and actions

An emitter's `on` is a list of handlers: `{ "id": "h1", "event": "core_end", "from": "core", "do": [ { "action": "spawn_system", "system": "glow_flash", "params": { "Colour": { "user": "Colour" } } } ] }`. A handler listens for `event` from the emitter `from` names (from any emitter of the system when `from` is left out), and must have at least one action; `spawn_system` is the only action, and it plays the named system, nested, where the particle that raised the event was, with its `params` each a constant or a binding read in this system (`{"user": "Colour"}` passes this system's own `Colour` down). Events stay within a system: a module that raises one needs a handler in the same system listening for it, and a handler needs a module raising its event.

**A handler drives its emitter.** An emitter with handlers does not run its `spawn` lane as the system starts: at each event it listens for, its `spawn` lane runs and its bursts come due `at` seconds after the event, placed where the event was. So the flare of Glow Dance spawns only when the core dies (**A worked example** below). An emitter may exist only to listen: with no `spawn` lane it spawns nothing of its own and only nests what its handler says.

## Renderers

An emitter's `renderers` say how its live particles are drawn: one batch per renderer per emitter. A renderer is `{ "type": "sprite", ... }`, `{ "type": "mesh", ... }` or `{ "type": "light", ... }`; `{ "type": "ribbon", ... }` is kept in the file but refused by the check until ribbons are built.

| Field | sprite, mesh | What it says |
| --- | --- | --- |
| `texture` | needed | a PNG under the space's `assets/` (`"fx/glow_dot.png"`), the particle's picture or its flipbook's sheet. A name starting with `#` is a built-in that needs no file: `#glow` (the renderer's glow orb) or `#white`; empty is the white one. Every picture is multiplied by the particle's colour and its glow, so draw it white |
| `flipbook` | optional | `{ "columns": 6, "frames": 6, "fps": 12.0, "mode": "by_age" }`: `frames` pictures `columns` across in the sheet (an `fx` sheet's layout); `"by_age"` spreads the frames over the particle's life, `"loop"` plays them at `fps` round and round. 1 to 64 frames, 1 or more columns, `fps` over 0 up to 60. Default 4, 8, 12, `by_age` |
| `shape` | mesh | one of the `fx` shapes: `quad`, `sphere`, `dome`, `ring`, a cell each way, scaled by the particle's size. `billboard` passes the check (it is an `fx` shape) but is no particle mesh: such a renderer is drawn as a sprite's quad is |
| `blend` | optional | `"additive"` (unwritten), `"alpha"` or `"cutout"` (solid, cut out where the picture's alpha is under 0.4, drawn with the billboards) |
| `glow` | optional | 0 to 4, the terrain's scale: the colour is drawn times this and the particle blooms like a terrain of the same glow; under 1 the colour is drawn as it is. Left out when 0 |
| `lit` | optional | lit like the world (the time's tint, the lamps, the fog) or full bright. Unwritten, it goes by the blend: `false` for additive, `true` for alpha and cutout. An additive batch is never lit whatever it says |
| `pixelated` | optional | pixel-sharp sampling of the picture (nearest), else smoothed |
| `pixel_style` | optional | how alpha is drawn while the game's Pixelation is on: `"auto"` (unwritten: blended batches are dithered), `"dither"` (added ones too) or `"smooth"` (none); a cut-out batch is dithered by its colour's alpha whatever the style |
| `soft` | optional | soft edges where the particle meets something solid, in cells, 0 to 4. Unwritten: 0.3 for a blended renderer, 0 for the others; always 0 for a cut-out one |
| `facing` | optional | `"camera"` (unwritten), `"upright"` (turned about the vertical only, as a billboard), `"velocity"` (its top the way it goes) or `"ground"` (flat, its top to the north) |
| `id` | optional | its node's id |

| Field | light | What it says |
| --- | --- | --- |
| `kind` | optional | `"point"`, the only kind: a point lamp per live particle, at the particle's place |
| `color`, `intensity`, `range` | optional | the lamp's, each a constant or a binding: a `range` binding is read at its middle so a light does not flicker, a `curve` at the particle's normalised age; `intensity` 0 or more, `range` over 0, in cells |
| `night_only` | optional | `true`: as lit by day as the lamps are (none); unwritten: lit whatever the time |

The particle's own colour (from `initial_color` and `colour_by_age`) is a sprite's or a mesh's tint; a light has none of it and takes its `color` from the renderer. A light renderer pushes no glow orb beside its lamp as the stage does for every map lamp: the system draws its own sprite.

<!-- checked: fdae1a0+work | crates/content/src/vfx.rs, crates/game/src/vfx_draw.rs, crates/game/src/lights.rs, crates/render/src/shader.wgsl -->

## Shared emitters and `extends`

A shared emitter is `content/data/emitters/<id>.json`, an emitter on its own with the fields above, for systems to reuse. This is the committed `glow_mote.json`, a rising mote whose colour is left to the system (`User.Tint`):

```json
{
  "id": "glow_mote",
  "name": "Glow mote",
  "max_particles": 32,
  "update": [
    { "module": "spawn_rate", "per_second": 8.0 }
  ],
  "particle_spawn": [
    { "module": "initial_position", "shape": "disc", "radius": 0.3 },
    {
      "module": "initial_velocity",
      "shape": "cone",
      "axis": [0, 1, 0],
      "angle": 15,
      "speed": {
        "range": [0.3, 0.6]
      }
    },
    {
      "module": "initial_lifetime",
      "seconds": {
        "range": [1.5, 2.5]
      }
    },
    {
      "module": "initial_size",
      "size": {
        "range": [0.06, 0.12]
      }
    },
    {
      "module": "initial_color",
      "color": {
        "user": "Tint"
      }
    }
  ],
  "particle_update": [
    { "module": "curl_noise", "strength": 0.2, "frequency": 0.5 },
    {
      "module": "colour_by_age",
      "alpha": {
        "curve": [
          [0, 0],
          [0.2, 1],
          [0.7, 1],
          [1, 0]
        ]
      }
    }
  ],
  "renderers": [
    { "type": "sprite", "texture": "fx/glow_dot.png", "facing": "camera", "blend": "additive", "glow": 2.0, "lit": false }
  ]
}
```

A system's emitter extends it by name. The committed `well_glow.json` declares `"Tint": { "type": "color", "default": "#7fe0d0" }` in its `user` table and has this emitter, which keeps the mote's `particle_update` and `renderers`, and writes its own cap, its `update` lane (a faster rate) and its `particle_spawn` lane whole (the same five modules as the shared one, with motes that rise faster and live longer, so they clear the well's roof):

```json
    {
      "id": "motes",
      "extends": "glow_mote",
      "max_particles": 32,
      "update": [
        { "module": "spawn_rate", "per_second": 12.0 }
      ],
      "particle_spawn": [
        { "module": "initial_position", "shape": "disc", "radius": 0.3 },
        {
          "module": "initial_velocity",
          "shape": "cone",
          "axis": [0, 1, 0],
          "angle": 15,
          "speed": {
            "range": [0.7, 0.9]
          }
        },
        {
          "module": "initial_lifetime",
          "seconds": {
            "range": [2.8, 3.5]
          }
        },
        {
          "module": "initial_size",
          "size": {
            "range": [0.14, 0.2]
          }
        },
        {
          "module": "initial_color",
          "color": {
            "user": "Tint"
          }
        }
      ]
    },
```

**The override rule.** As it plays, a field the system's emitter writes wins (`name`, `max_particles`, `sim`, `scalability`); a lane, the `renderers` or the `on` list it writes replaces the shared one whole, never merged module by module, and one written `[]` clears it; `id` is its own; `extends` is one level only, so a shared emitter does not itself extend another; `notes` are never inherited. A shared emitter may bind `User.` parameters, and every system that extends it must declare them with a type the binding takes. The check looks at what the shared emitter writes on the shared record, once, and at what the system's emitter writes on the system; the user parameters an inherited lane binds and the events it raises are checked in each system that extends it. The editor shows what an emitter inherits dimmed and read only until it is overridden ([editor.md](editor.md), **Visual effects**).

<!-- checked: fdae1a0+work | crates/content/src/vfx.rs, content/data/emitters/glow_mote.json, content/data/vfx/well_glow.json -->

## The module library

The 19 modules the engine knows, as the catalogue (`VFX_CATALOGUE`) declares them and the simulation plays them. Units are cells, seconds and degrees; an input left out takes the default in brackets, and a bounded one must stay in its range. The system's own two lanes take no module yet.

| Module | Lane | Inputs (default; range) | What it does |
| --- | --- | --- | --- |
| `spawn_rate` | emitter `update` | `per_second` (10), `while` (true) | Owes `per_second` times the spawn scale particles a second while `while` holds; the whole ones spawn this step and the part of one stays owed. That part starts at a value drawn from the emitter's dice, so two emitters of one rate do not spawn in step. |
| `spawn_burst` | emitter `spawn` | `count` (1; 0 to 512), `at` (0; 0 to 60) | Schedules `count` times the spawn scale particles `at` seconds into the loop; the part of one is rounded to a whole one by one draw, as often as it is big, and a burst above 0 keeps at least one particle at any scale above 0 (a burst of 1 spawns its one at Few and Normal as at Many; a burst of 3 at the Normal scale of 0.5 spawns 1 or 2, by the seed; at a whole scale no draw is spent). In a driven emitter, `at` seconds after the event. |
| `initial_position` | `particle_spawn` | `shape` (point; sphere, box, disc, cone), `radius` (0), `size` ([1, 1, 1]), `offset` ([0, 0, 0]) | Where it starts, around `offset`: a point; evenly through a ball of `radius`; evenly through a box with edges `size`; evenly over a disc of `radius` flat on the ground; evenly through a cone with its tip at `offset`, `size.y` high and `radius` out from its axis at the top. In an area system (`placement`) the particle first draws its base point of the rect, as `area.distribute` says, and `offset` and the shape are added round that point; an emitter without this module leaves its particles at the rect's centre (**Placement: a point or an area** below). |
| `initial_velocity` | `particle_spawn` | `shape` (cone; direction, sphere), `axis` ([0, 1, 0]), `angle` (30; 0 to 180), `speed` (1), `toward` (none: a vec3 attribute's name) | `speed` along a way: `cone`, within `angle` degrees of `axis`, spread evenly over that cap of the sphere (180 is every way); `direction`, toward `toward` from where the particle is (`axis` when unwritten, or when it stands there); `sphere`, any way at all. |
| `initial_lifetime` | `particle_spawn` | `seconds` (1; 0 to 60) | How long it lives. |
| `initial_size` | `particle_spawn` | `size` (0.1), `scale` (1) | Its size, `size` times `scale`. |
| `initial_color` | `particle_spawn` | `color` (#ffffff) | Its colour, linear RGBA; a `#rrggbb` is sRGB made linear; a component may exceed 1. |
| `initial_rotation` | `particle_spawn` | `angle` (0), `spin` (0) | Its angle, and how fast it turns (degrees a second); the step turns it. |
| `gravity` | `particle_update` | `accel` (-9.8) | Its upward speed changes by `accel` a second (below 0 pulls down). |
| `drag` | `particle_update` | `amount` (0) | Slows it by `amount` a second whatever its speed, as the velocity over 1 + `amount` times the step: it never stops dead or turns back; below 0 does nothing. |
| `curl_noise` | `particle_update` | `strength` (0.5), `frequency` (0.5) | Pushes it along a swirling flow that neither gathers nor spreads particles (the curl of three hashed value noises, the instance's own field by its seed), its swirls about 1 / `frequency` cells across, as a force of `strength`. |
| `wind` | `particle_update` | `strength` (1) | Draws its speed across the ground toward the air's, `strength` a second (1: it catches up in about a second); up and down are left to the other forces. Neither the battle stage nor the map editor sets the air's speed yet, so today it does nothing in the game. |
| `attractor` | `particle_update` | `at` ([0, 0, 0]), `strength` (1), `radius` (2) | Pulls it toward `at` (in the anchor's frame), `strength` at the centre fading to nothing at `radius` and beyond; below 0 pushes away; nothing exactly at the centre. |
| `scale_by_age` | `particle_update` | `curve` ([[0, 1], [1, 1]]) | Its size is the size it was spawned with times `curve` at its normalised age. |
| `colour_by_age` | `particle_update` | `color` (unwritten: kept), `alpha` (unwritten: kept) | Its colour goes from the one it was spawned with to `color` over its life, and its alpha is the spawned one's times `alpha` (a curve, mostly). A colour over 1 glows more: emissive over life. |
| `kill_below_ground` | `particle_update` | `height` (0) | Dies, and counts as meeting the ground, as it would end this step lower than `height` above the ground. |
| `ground_bounce` | `particle_update` | `restitution` (0.5; 0 to 1) | As it would end this step under the ground: put back on it if it was under, its fall turned up times `restitution` (0: it rests on the ground); counts as meeting the ground. |
| `emit_on_death` | `particle_spawn`, `particle_update` | `event` (needed) | It raises `event` as it dies. |
| `emit_on_collision` | `particle_spawn`, `particle_update` | `event` (needed) | It raises `event` as it meets the ground. |

The ground is the map's where a system plays on a map (the editor and the overworld) and flat at level 0 on the battle stage; both ground modules test where the particle would be at the step's end, so it is never drawn under the ground. The flipbook frame by age is the renderer's (`flipbook`), not a module's.

<!-- checked: afa5613+work | crates/content/src/vfx.rs, crates/world/src/vfx_sim.rs, crates/game/src/vfx_draw.rs -->

## Playing a system

Three things name a system: a move's timeline, a map and a prop. The page command `vfx:` spawns one by hand. Each puts the system's anchor somewhere; whether it plays at that point or spreads over a rect round it is the system's own `placement` (**Placement: a point or an area** below), and the map editor's **Effects** tool puts a map's entries down by hand ([editor.md](editor.md), **Effects**).

### From a move: the clip kind `"vfx"`

A move's `timeline` has clips, and a clip of kind `"vfx"` plays a system (the other kinds are in [editor.md](editor.md), **Abilities, the Timeline, the FX editor and the World view**). This is the clip of the committed `content/data/moves/glow_dance.json`, with the pulse that goes with it:

```json
  "timeline": {
    "seconds": 1.6,
    "clips": [
      { "kind": "motion", "who": "user", "at": 0.0, "seconds": 0.6, "what": "pulse", "value": 0.15 },
      {
        "kind": "vfx",
        "who": "user",
        "at": 0.1,
        "what": "glow_dance",
        "params": {
          "Colour": "#ffe27a",
          "Size": 1.0
        }
      }
    ]
  }
```

| Field | What it says |
| --- | --- |
| `kind` | `"vfx"` |
| `who` | `"user"` or `"target"`: whose feet the system is anchored on, facing the way they face; the system moves with them |
| `at` | when it starts, seconds into the timeline |
| `seconds` | over 0: the system is stopped after that much of its own age, and its live particles finish. 0 or left out: it plays until it ends of itself |
| `what` | the system's id |
| `params` | values for the system's user parameters, by name: constants of their types, kept within `min` and `max`; one left out takes the default. Left out when empty, and only a `vfx` clip has it |

In a battle the stage starts each `vfx` clip as the playhead passes its `at`, once per clip, with the clip's index as the instance seed, so the same clip plays the same particles every time. The systems are stepped at the runtime's pace on flat ground at level 0 and told `Engine.Hours`, `Engine.Night` (the lamps' clock), `Engine.Quality` (the Options' Particles), `Engine.Owner.Position` (their anchor) and `Engine.Target` (the first target's feet, or 5 cells ahead when there is none). The editor's **Timeline** panel plays `vfx` clips the same way on the stand-in user or target, by steps from the timeline's start, so a scrub back, the loop or an edited clip replays them from their seeds and a moment of the timeline always shows the same particles; its hook is `tlvfxalive`. `vfx` clips sit on the FX track in a colour of their own.

<!-- checked: fdae1a0+work | crates/content/src/model.rs, crates/game/src/stage.rs, crates/game/src/mapedit/timeline_vfx.rs, crates/game/src/mapedit/timeline.rs, content/data/moves/glow_dance.json -->

### From a map: the `vfx` list

A map plays systems of itself (fireflies over a meadow, embers over a camp): its `vfx` list, left out when empty, so every map without one writes back as before. The committed `content/data/maps/test_meadow.json` ends with:

```json
  "vfx": [
    { "system": "meadow_fireflies", "at": [18.0, 18.0] }
  ]
```

| Field | What it says |
| --- | --- |
| `system` | the system's id |
| `at` | `[x, z]` in cells; the system stands on the ground there, its forward along the map's z (south, the camera's side) |
| `lift` | cells above the ground; left out when 0 |
| `size` | `[w, d]` in cells: the rect an area system covers, centred on `at`, its width along the map's x and its depth along its z; left out when unwritten, and then the system's own `area.size` is played; a point system ignores it (**Placement: a point or an area** below) |
| `params` | values for its user parameters, as a clip's; left out when empty |

It plays as long as the map is open; one that does not loop plays once. The map editor's **Effects** tool puts an entry down (a click for a point system, a drag for an area system's rect), picks it, moves it, resizes an area, sets its `lift`, `size` and `params`, and deletes it, each change one undo step ([editor.md](editor.md), **Effects**); the list can also be written in the map's JSON (the editor's JSON panel, or the file).

### From a prop: the `vfx` list

A prop plays systems where it stands, for as long as it stands there, turned with it. The committed `content/data/props/stone_well.json` ends with:

```json
  "vfx": [
    { "system": "well_glow", "at": [0.0, 0.7, 0.0] }
  ]
```

(0.7 up is the top of the well's ring: the glow's halo sits in the open between the ring and the roof, where the editor's low views see it, and its light and motes carry it to the game's own camera, which never sees under the roof.)

| Field | What it says |
| --- | --- |
| `system` | the system's id |
| `at` | `[x, y, z]` in cells from the prop's feet (x right, y up, z forward), as a prop `light`'s `at`; left out when `[0, 0, 0]` |
| `params` | as a clip's; left out when empty |

**Where the placed systems play.** `world::vfx_places::places(map, content, level_height)` lists every system a map plays of itself: its own first, on the ground at their cell plus `lift`, then its placed props' (`map.props`, through the prop's placement, as the prop's lamp is placed), in the order they are placed. The map editor and the overworld spawn them when the map opens, again when it is loaded or streamed anew, and the editor works them out again after every change of the map, an undo and a redo too (`spawn_placed_vfx`, from each frame's `tick_vfx`; `everything_changed` marks them stale), each with a seed of its own, `1 << 32` plus its place in the list, so the same map plays the same particles. They are worked out place by place: an entry whose system, parameters and size are as they were plays on, carried to where it now stands without a restart (`set_anchor`); any other is let go and played anew with its place's seed, an area system over its rect (`PlacedVfx::size`, the entry's or the system's own); the entries past the end of a shorter list are let go. So a move leaves a loop undisturbed, a resize or a parameter change starts that one entry over, a deleted entry starts the entries after it over (their place, and so their seed, changed), a placement taken back stops playing and one redone plays, and a prop undone takes its systems with it. `vfx:off` lets them go, and they start again since they belong to the map. A `vfx` or `emitters` record edited, made or saved in the Visual effects panel (`commit_vfx`, `new_vfx`) throws every system of the map away and spawns them anew from the changed content, from their seeds (`vfx_content_changed`), and the Timeline panel's with them; a map's own `vfx` list edited in its JSON is read as the map is loaded again. The hook `vfxplaced` says how many places were given a system (a one-shot that has ended still counts; a play refused, 16 playing already or no such system, is not counted and its place keeps no key). A building's own props (its floors, outside and anchors) do not spawn their systems yet; only props placed on the map do.

<!-- checked: afa5613+work | crates/content/src/model.rs, crates/content/src/lib.rs, crates/world/src/vfx_places.rs, crates/game/src/mapedit/vfx.rs, crates/game/src/mapedit.rs, crates/game/src/mapedit/vfx_place.rs, content/data/maps/test_meadow.json, content/data/props/stone_well.json -->

### By hand: the page command and the hooks

In a battle, the editor and the overworld alike, the page command `vfx:<id>[@x,z][&Name=value...]` spawns a system by id: at that point of the ground, or where the camera looks when no point is given, with its user parameters after `&` (not `;`, which the page splits its commands on), each value read as JSON or kept as a word such as `#ff8800`. `vfx:off` clears every system playing. Each system spawned by hand is seeded by a counter of how many came before it. The hooks `vfx` and `vfxalive` say how many systems play and how many particles are alive (`data-vfx`, `data-vfxalive` in [development.md](development.md)); the map editor's `lights` hook counts the lights it draws, the particles' included.

The map editor's **Effects** tool has page commands of its own, on the map editor's screen alone, each doing what a click or a drag does and switching to the tool: `vfxplace:<id>@x,z[~w,d]` puts system `id` down at `x, z` and picks it (`~w,d` the rect of an area system; left out, an area system plays at its own size, and a point system never has one), `vfxmove:<i>@x,z` moves entry `i` (counted from 0), `vfxsize:<i>~w,d` resizes an area entry round its place, `vfxdel:<i>` deletes it and `vfxsel:<i>` picks it (nothing after the colon: nothing picked); each change is one undo step. The hook `vfxsel` is the picked entry's index, or empty (`data-vfxsel`).

<!-- checked: afa5613+work | crates/game/src/app.rs, crates/game/src/vfx_draw.rs, crates/game/src/stage.rs, crates/game/src/mapedit.rs, crates/game/src/mapedit/vfx_place.rs -->

### Placement: a point or an area

A system says in its own file how an instance of it is placed, whoever plays it. With `placement` unwritten or `"point"` it is a **point system**: it plays at its anchor, as every system did before, a clip's actor's feet, a map entry's cell, a prop's `at`. With `"area"` it is an **area system**: its particles spread over a rect centred on the anchor, `size` cells wide along the anchor's x (its right) and deep along its z (its forward), so a map entry's rect lies along the map's axes (its forward is the map's z), a prop's turns with the prop and a clip's with the actor. The rect is the instance's where one is given, a map entry's `size`; everywhere else, a clip, a prop's entry, `vfx:`, a system a handler nests and the Visual effects panel's preview, it is the system's own `area.size` (`Effects::play` plays a system at its own size, `play_sized` at the size it is given, `Instance::set_area` changes a playing one's for the particles it spawns from then on and `area()` reads it; a point system takes no size, and `restart()` keeps the rect). The committed `meadow_fireflies` stays a point system, its spread baked into its emitter's 16 by 2 by 16 `box`.

**How a particle gets its place.** For an area instance, each new particle's `initial_position` module first draws a **base point** of the rect from the particle's own dice, as `area.distribute` says, then adds its `offset` and its shape's draw round that point; a point instance draws nothing new, so every point system plays byte for byte as before and every golden fixture holds. A particle an event drove starts where the event was, with no base point, and an emitter without an `initial_position` module leaves its particles at the rect's centre. The base point stands on the map's ground: its height is the ground's under it less the ground's under the anchor, so over a step the particles follow the step while `lift` and the module's `offset` still add on top; on the battle stage, whose ground is flat, it is level with the anchor. The distributions, with `spacing` and `jitter` from the `area` block (every point is kept within the rect, and a spacing is read as 0.001 cells at least):

- `random`: anywhere in the rect, evenly (two draws of the dice).
- `grid`: a lattice of points `spacing` cells apart, centred on the rect, as many along a side as fit (one more than the side divided by the spacing, at most 256: a finer spacing spreads 256 over the side); each particle picks one of its points (two draws). With `at` on a cell's centre and a spacing of 1, the points along a side an even number of cells long are cell centres, along an odd one cell corners; the author aligns by placing.
- `jittered`: a grid point moved by up to half of `jitter` times the spacing each way (four draws).
- `edge`: a point of the rect's perimeter, at points about `spacing` apart all the way round, as many as fit evenly (at most 1024), counted from the corner at the least x and z along x first, each moved along the edge by up to half of `jitter` times their spacing (two draws).

**Bounds, reach, the GPU and density.** An area instance's `bounds()` is the record's box grown by half the rect's width and depth, turned with the anchor as before (so a turned rect still fits in it); its height stays the record's, so the author gives `bounds.extent.y` room for the ground's rise and fall under the rect, or particles over a step are culled early. Its reach (`scalability.max_distance`, `in_reach`) is measured from the nearest point of the rect, not its centre, and so is the nearest-first order in which `Effects::step` hands out the frame's room, so a wide meadow plays on while the camera looks at its edge. The GPU path is untouched: an emitter on the GPU is spawned on the CPU, base point included (`GpuSpawn` carries the position), and `the_gpu_follows_the_cpu_step_by_step_over_an_area` (`crates/game/src/vfx_draw.rs`) holds a jittered 6 by 4 area fountain to the CPU as the point one is held. Spawn counts and rates are the emitters' and do not scale with the rect: the same system over 4 by 4 cells and over 16 by 16 plays the same number of particles, so the density falls as the rect grows; raise the rate, or place several. `Instance::bytes` and `hash` do not hash the size: it shows in the particles' positions, which they do hash.

**In the files and the check.** `placement` and `area` are written after `seed` and left out at their defaults, and a map entry's `size` is left out when unwritten, so every committed system and map writes back byte for byte and an old file reads as a point system. The check refuses a `placement` or a `distribute` it does not know, a spacing of 0 or less, a jitter outside 0 to 1, a size with a side of 0 or less (on a point system too, since the block stays as written) and a map entry whose rect reaches off the map (**What the check says** below); the runtime refuses an unknown distribution with the same words as the check, `area.distribute "ring": random, grid, jittered or edge`. The golden fixture has an area system per distribution (`area_random`, `area_grid`, `area_jittered`, `area_edge`) and a case played at a size of its own; the same seed gives the same bytes over an area, and another seed or another size differs (`crates/world/tests/vfx_sim.rs`).

<!-- checked: afa5613+work | crates/content/src/vfx.rs, crates/content/src/model.rs, crates/content/src/lib.rs, crates/world/src/vfx_sim.rs, crates/world/src/vfx_places.rs, crates/game/src/mapedit/vfx.rs, crates/game/src/vfx_draw.rs, crates/world/tests/vfx_golden.rs, crates/world/tests/vfx_sim.rs -->

## A worked example: Glow Dance

Wickmoth's status move Glow Dance plays `content/data/vfx/glow_dance.json`. It shows most of the format in one file: three emitters, two user parameters set from the clip above, an event raised by one particle that drives a second emitter, a shared emitter extended, and a nested system with a light. Copied as committed:

```json
{
  "id": "glow_dance",
  "name": "Glow Dance",
  "duration": 0.8,
  "seed": 17,
  "bounds": {
    "centre": [0.0, 1.0, 0.0],
    "extent": [1.5, 1.5, 1.5]
  },
  "user": {
    "Colour": {
      "type": "color",
      "default": "#ffe27a"
    },
    "Size": {
      "type": "float",
      "default": 1.0,
      "min": 0.5,
      "max": 2.0
    }
  },
  "scalability": {
    "max_distance": 30.0
  },
  "emitters": [
    {
      "id": "motes",
      "max_particles": 40,
      "update": [
        { "module": "spawn_rate", "per_second": 30.0 }
      ],
      "particle_spawn": [
        { "module": "initial_position", "shape": "disc", "radius": 0.5, "offset": [0, 0.1, 0] },
        {
          "module": "initial_velocity",
          "shape": "cone",
          "axis": [0, 1, 0],
          "angle": 20,
          "speed": {
            "range": [0.6, 1.2]
          }
        },
        {
          "module": "initial_lifetime",
          "seconds": {
            "range": [0.6, 1.2]
          }
        },
        {
          "module": "initial_size",
          "size": {
            "range": [0.08, 0.14]
          },
          "scale": {
            "user": "Size"
          }
        },
        {
          "module": "initial_color",
          "color": {
            "user": "Colour"
          }
        }
      ],
      "particle_update": [
        { "module": "curl_noise", "strength": 0.6, "frequency": 0.8 },
        {
          "module": "colour_by_age",
          "alpha": {
            "curve": [
              [0, 0],
              [0.2, 1],
              [0.7, 1],
              [1, 0]
            ]
          }
        }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow_dot.png", "facing": "camera", "blend": "additive", "glow": 2.0, "lit": false }
      ]
    },
    {
      "id": "core",
      "max_particles": 1,
      "spawn": [
        { "module": "spawn_burst", "count": 1, "at": 0.0 }
      ],
      "particle_spawn": [
        { "module": "initial_position", "shape": "point", "offset": [0, 0.8, 0] },
        { "module": "initial_lifetime", "seconds": 0.8 },
        {
          "module": "initial_size",
          "size": 0.3,
          "scale": {
            "user": "Size"
          }
        },
        {
          "module": "initial_color",
          "color": {
            "user": "Colour"
          }
        },
        { "module": "emit_on_death", "event": "core_end" }
      ],
      "particle_update": [
        {
          "module": "scale_by_age",
          "curve": [
            [0, 0.4],
            [0.8, 1.2],
            [1, 0.6]
          ]
        }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow_dot.png", "facing": "camera", "blend": "additive", "glow": 3.0, "lit": false }
      ]
    },
    {
      "id": "flare",
      "extends": "twinkle",
      "max_particles": 8,
      "particle_spawn": [
        { "module": "initial_position", "shape": "sphere", "radius": 0.5 },
        {
          "module": "initial_lifetime",
          "seconds": {
            "range": [0.4, 0.6]
          }
        },
        {
          "module": "initial_size",
          "size": {
            "range": [0.15, 0.25]
          },
          "scale": {
            "user": "Size"
          }
        },
        { "module": "initial_color", "color": "#fff1b0" }
      ],
      "on": [
        {
          "event": "core_end",
          "from": "core",
          "do": [
            {
              "action": "spawn_system",
              "system": "glow_flash",
              "params": {
                "Colour": {
                  "user": "Colour"
                }
              }
            }
          ]
        }
      ]
    }
  ]
}
```

The `flare` extends the shared `content/data/emitters/twinkle.json`, keeping its `spawn` lane (a burst of 6) and its flipbook renderer, and writing its own `particle_spawn` and `on`:

```json
{
  "id": "twinkle",
  "name": "Twinkle",
  "max_particles": 8,
  "spawn": [
    { "module": "spawn_burst", "count": 6, "at": 0.0 }
  ],
  "particle_spawn": [
    { "module": "initial_position", "shape": "sphere", "radius": 0.6, "offset": [0, 0.8, 0] },
    {
      "module": "initial_lifetime",
      "seconds": {
        "range": [0.4, 0.6]
      }
    },
    {
      "module": "initial_size",
      "size": {
        "range": [0.15, 0.25]
      }
    },
    { "module": "initial_color", "color": "#fff1b0" }
  ],
  "renderers": [
    {
      "type": "sprite",
      "texture": "fx/twinkle.png",
      "flipbook": {
        "columns": 6,
        "frames": 6,
        "fps": 12.0,
        "mode": "by_age"
      },
      "facing": "camera",
      "blend": "additive",
      "glow": 3.0,
      "lit": false
    }
  ]
}
```

What happens when the clip starts, 0.1 s into the move, on the user's feet:

1. **The motes.** `motes` has no `spawn` lane and a `spawn_rate` of 30 a second in `update`, so while the system spawns (its `duration`, 0.8 s) it owes 30 particles a second times the spawn scale: about 24 motes at Many, 12 at Normal, 6 at Few, never more than 40 alive. Each starts on a disc half a cell across, 0.1 cells up, rising within 20 degrees of straight up at 0.6 to 1.2 cells a second, lives 0.6 to 1.2 s, is 0.08 to 0.14 cells across times the clip's `Size`, in the clip's `Colour`; the curl noise makes it wander and the alpha curve fades it in over the first fifth of its life and out over the last three tenths. Its glow dot is drawn additively at glow 2, so it blooms and, on WebGPU, lights the ground near it a little.
2. **The core.** One particle, a burst of 1 at 0 s, at chest height (0.8 cells up), 0.3 cells across times `Size`, in `Colour`, living exactly 0.8 s; `scale_by_age` grows it from 0.4 to 1.2 of its size and shrinks it to 0.6; `emit_on_death` marks it to raise `core_end` as it dies. Below Many the burst of 1 is scaled to 0.5 or 0.25, but a burst keeps at least one particle at any scale above 0, so the core is there at every Particles level, and the flare and the flash after it.
3. **The flare, driven.** `flare` has a handler, so it does not spawn as the system starts. At 0.8 s the core dies and raises `core_end`; the handler listens for it `from` `core`, so the flare's inherited `spawn` lane runs where the core was: a burst of 6 (times the spawn scale), each a sphere's throw of half a cell, 0.4 to 0.6 s long, 0.15 to 0.25 cells across times `Size`, pale yellow, drawn with the six-frame twinkle flipbook spread over its life (a dot, a plus, a star, a cross, a small plus, a fade). The check requires the handler to have an action, so this one also nests the flash.
4. **The nested flash.** The same handler's `spawn_system` plays `glow_flash` (the file at the top of this page) where the core died, facing as the dance does, one deep, with the dance's `Colour` passed down and a seed derived from the dance's seed and the event's draw. Its ring grows from 0.5 to 2 cells across flat on the ground and fades over 0.5 s at glow 2; its lamp is a point light of range 4 whose intensity falls from 1.5 to 0, within the Particles' light budget.
5. **The end.** Spawning stops at 0.8 s; the motes, the flare and the flash finish, and each system is let go once it spawns no more, has nothing alive and nothing driven still due. At most 40 + 1 + 8 particles play in the dance and 2 in the flash, with one light.

The move's timeline is 1.6 s, so the whole effect fits inside it. The art is `content/assets/fx/glow_dot.png` and `twinkle.png`, white with the shape in the alpha alone, drawn by `python tools/make_vfx_art.py` (with the ember, the spark and the smoke puff the other shared emitters use).

**The other two samples.** `content/data/vfx/meadow_fireflies.json` is a loop (`"duration": 0.0`, `"loop": true`) whose `flies` emitter binds its rate to a user parameter and to the night, so by day nothing spawns and the map plays nothing visible:

```json
      "update": [
        {
          "module": "spawn_rate",
          "per_second": {
            "attr": "User.Count"
          },
          "while": {
            "attr": "Engine.Night"
          }
        }
      ],
```

with `"Count": { "type": "int", "default": 24, "min": 0, "max": 200 }`, `"max_particles": 200`, a box 16 by 2 by 16 cells to start in, lives of 3 to 6 s and a glow of 3; its `scalability` thins it at the lower levels (`"max_distance": 40.0`, `"spawn_scale": { "low": 0.25, "medium": 0.6, "high": 1.0 }`); and a second emitter, `pulses` (4 at most, 1 a second at night), carries a sprite at glow 3.5 and a light that lights the grass under it at night only:

```json
        {
          "type": "light",
          "kind": "point",
          "color": "#d6ff7a",
          "intensity": {
            "curve": [
              [0, 0],
              [0.5, 1.2],
              [1, 0]
            ]
          },
          "range": 3,
          "night_only": true
        }
```

`content/data/vfx/well_glow.json` (the well's, above) loops every 4 s with its motes (the shared mote's lanes, its own spawn lane rising them 0.7 to 0.9 cells a second for 2.8 to 3.5 s, 0.14 to 0.2 across, 12 a second, so that most clear the well's roof at 2.2 up before they fade) and a `halo`: one long-lived particle at glow 1, 0.7 cells across, 0.4 over the system (which the well places at the top of its ring, so the sprite sits between the ring and the roof), whose alpha breathes, with a `night_only` point light of range 6 in `Tint` whose intensity breathes from 1.2 to 2.5 (the lamp post's is 2.8), lighting the ring and the grass round the well.

<!-- checked: fdae1a0+work | content/data/vfx/glow_dance.json, content/data/vfx/glow_flash.json, content/data/vfx/meadow_fireflies.json, content/data/vfx/well_glow.json, content/data/emitters/twinkle.json, content/data/moves/glow_dance.json, crates/world/src/vfx_sim.rs, tools/make_vfx_art.py -->

## Adding a system

1. **Make it in the editor** (the Visual effects panel: New, Add emitter, Add, the preview; [editor.md](editor.md)) or write the file in `content/data/vfx/`, and any shared emitter in `content/data/emitters/`. The panel saves the record as `content format` writes it.
2. **Make its pictures** under `content/assets/` (a white PNG with the shape in the alpha; the samples' come from `tools/make_vfx_art.py`), or use the built-ins `#glow` and `#white`.
3. **Run the check**, `cargo run -p engine-content --bin content -- check`, and read every line it prints about `vfx/` and `emitters/` (**What the check says** below). The editor paints the same lines on the nodes.
4. **Wire it:** a `vfx` clip on a move's timeline, an entry in a map's `vfx` list (the map editor's **Effects** tool puts one down, [editor.md](editor.md)) or in a prop's.
5. **Update the tests that pin the committed content** (**Tests that pin the committed samples** below) and run `cargo test --workspace`, then the browser checks before a pull request.

## Simulation

The simulation is `crates/world/src/vfx_sim.rs` (`world::vfx_sim`), with no dependency on the renderer, the map or the platform. It plays a record on the CPU at a fixed step of 1/60 s, with an accumulator that runs at most 4 steps a frame and drops the time owed past them, so a stall never spirals. The state after `n` steps is a pure function of the record, the user parameters, the seed, what the stage told it and `n`, the same bytes natively and in WebAssembly: an integer clock (a time in seconds is steps over 60), every random draw from the solver's `Dice` (splitmix64: one stream per emitter for spawn counts and each new particle's seed, one per particle for its own bindings, one for the system's lanes, so a module that draws nothing changes no other draw), and nothing from the maths library in the step, only `+`, `-`, `*`, `/` and the square root: directions come from a 256-entry table of unit vectors, the cosine a cone needs from a polynomial, curves are piecewise linear, the noise is hashed, a `#rrggbb` colour is made linear by Newton's method, and a test greps the module for 37 banned spellings. `Instance::bytes` and `hash` give that state. The runtime draws nothing: its output is a read-only view of each emitter's live particles and the renderers to draw them with, and the game crate's `vfx_draw.rs` turns it into the renderer's batches (**Drawing** below).

### A step, in order

The system's `spawn` lane runs on its first step and its `update` lane every step (both run nothing today). Then each emitter in the record's order: its `spawn` lane as the system starts and as each loop starts, scheduling the loop's bursts (not for an emitter with handlers, which spawns at its events instead); its `update` lane every step while the system spawns, where a rate owes particles; then the particles it spawns now, the bursts due this step and what its events drove, each new one running the `particle_spawn` lane with its own dice (and placed where the event was, if an event made it), as far as there is room (its `max_particles`, the system's 1024, the frame's budget); then `particle_update` on every live particle, the new ones too; and last the step's own end for each particle: one that met the ground raises its collision event, one that has lived its lifetime (or that a module killed, or that a force pushed past what a float holds) raises its death event and dies, and every other one moves by its velocity, turns by its spin and ages a step. The step's events are then handled and the clock ticks. Spawning lasts the system's `duration` (0: until it is stopped), over and over for a loop, and the live particles then finish. A particle with lifetime L is seen in ceil(L × 60) steps. A new particle starts at the anchor, still, white, 0.1 cells across and living 1 s, until its lane says otherwise.

### Events and nesting

`emit_on_death` and `emit_on_collision` mark a particle with an event's name (the last module to name one wins). The particle raises it as it dies, or as `kill_below_ground` or `ground_bounce` finds it meeting the ground, with where it was and how fast it went, in the anchor's frame, and a draw from its dice. A step keeps at most 256 events a system; the rest are dropped and counted (`events_dropped`). Events are handled as the step ends, in the order they were raised; for each, the emitters in order and their handlers in order. A handler drives its emitter (**Handlers and actions** above), and each of its `spawn_system` actions asks for a nested system: the system by id, placed where the event was in the world and facing as the parent does, its user parameters from the action's `params` (a constant as written, or a binding read in the parent at that moment), its seed from the parent's seed and the event's draw (the same parent seed gives the same nests, and two nests of one event differ), the parent's stage with `owner` and `target` moved to the event's place, and a depth one more than the parent's. An instance three deep nests nothing more, and one refuses a nest while 16 wait to be taken; both are counted in `nests_cut`. `Effects::step` plays the nests after the systems while fewer than 16 play (else `refused`), and lets go of a system once it spawns no more, has nothing alive and nothing driven still due. A handler on an event every particle raises (24 deaths) would ask for 24 nests at once, most of them cut: hang a nest on an event one particle raises, as Glow Dance does.

### The runtime's API

- **`Program`** is a record made ready to play, made once per record and shared by every instance playing it (`Arc<Program>`). `Program::new(&system, &shared)` resolves `extends` through `shared`, a closure giving a shared emitter by id, and reads every module's inputs into typed bindings. It refuses, with the path of what is wrong first, an emitter extending a shared emitter there isn't or one that itself extends another, a module not in the catalogue or in a lane it does not stand in, an input a module lacks or a value an input cannot take, a user parameter or an attribute there isn't, a handler whose `from` names no emitter of the system, an action other than `spawn_system` and one that names no system, and an area system's `distribute` it does not know (in the check's words). `Program::from_content(&content, id)` does the same from the content, its shared emitters included, and refuses first whatever the content check says of the record. `max_particles` is clamped to 512.
- **`Instance`** is a system playing. `Instance::new(program, &params, seed, anchor)` takes a clip's `params` (JSON by name, each read as its user parameter's type and kept within its `min` and `max`; one the system lacks or cannot take leaves the default), the instance `seed` (mixed with the record's `seed`; never the clock) and an `Anchor` (`at` and `forward`: the frame its particles live in, so they move with it). `Instance::spawn(&system, &shared, &params, seed, anchor)` does both at once. `advance(dt)` runs a frame's whole steps and says how many ran; `run(n)` and `step()` run them as asked; `advance_on(dt, &ground)` and `step_on(&ground)` do the same with the map's ground: a `Ground` is anything with `height(x, z)`, a closure `|x, z| height` is one, and without one the ground is flat and level with the anchor (`Flat`). `stop()` ends spawning and lets the live particles finish; `spawning()`, `done()`, `alive()`, `clock()`, `age()`, `seed()` and `depth()` say where it stands; `restart()` puts it back at its first step with nothing alive. `set_engine(Engine)` is what the stage tells it, read from the next step on: `hours`, `night`, `quality` (0.25, 0.5 or 1), `owner` and `target` (in the anchor's frame) and `wind` (the air's velocity in the anchor's frame; `Anchor::local_way` turns the world's into it). `set_anchor` moves it, its rect with it; `area()` is an area system's rect, its width along x and depth along z (none for a point system), and `set_area(size)` gives it another for the particles it spawns from then on (a point system takes none). `set_user(name, Val)` and `user(name)` set and read a user parameter; `read(name, At)` and `write(name, At, Val)` read and write any name by its namespace: a `User.` parameter anywhere and a particle's own `Lifetime`, `Size`, `Position`, `Velocity` and `Color` at a particle may be written; the stage's `Engine.` names, the ages and `Emitter.Alive` are worked out by the step and refused. `set_trace(true)` keeps the lanes each step runs (`trace()`), for the tests.
- **The view.** `emitters()` gives an `EmitterView` per emitter in the record's order (`emitter(id)` one by id): its `id`, its `program` (the emitter as it plays; `renderers()` are its renderers, inherited ones included) and its `particles`. `Particles` is a structure of lists in spawn order, read-only outside the step: `position()` and `velocity()` in the anchor's frame (`Anchor::to_world` places one), `color()` (linear RGBA), `size()`, `rotation()` (degrees) and `spin()` (degrees a second), `age()` in steps (`age_seconds(i)`, `normalized_age(i)`), `lifetime()` in seconds, `collided()`, `len()`, `cap()`, `get(i, attr)`, and `frame(i, &flipbook)` for the frame a flipbook renderer shows.
- **For culling.** `bounds()` is the record's `bounds` box placed at the anchor and turned with it, grown by half an area's rect, as a centre and half-extents along the world's axes; `particle_bounds()` the box the live particles fill, or none with nothing alive; `max_distance()` the record's `scalability.max_distance` (0: no limit) and `in_reach(focus)` whether the anchor, or the nearest point of an area's rect, is within it of the camera's target.
- **For events and nesting.** `events()` are the last step's events (`Event`: `kind` Death or Collision, `name`, the `emitter` it came from, the particle's `position` and `velocity`, and a `draw` from its dice), `events_dropped()`, `take_nests()` the nested systems its handlers asked for since last taken (`Nest`), and `nests_cut()`.
- **`Effects`** plays every system at once (a battle's clips, a map's and its props' systems, those spawned by hand, the systems they nest), at most 16. `Effects::new(programs, quality)`, or `Effects::from_content(&content, quality)`, which also returns what the check says of the systems it cannot play, `vfx/<id>: ` in front of each line. `play(id, &params, seed, anchor)` gives a key, or none when 16 play already or there is no such system (counted in `refused()`); `play_sized(id, &params, seed, anchor, size)` is the same with an area system's rect, `Some([w, d])` in cells, or `None` for its own size (`play` is `play_sized` with none); `get(key)` and `get_mut(key)` reach the instance; `instances()` lists them oldest first with their keys; `alive()` and `len()` count. `set_focus(at)` is the camera's target: who spawns first at the frame cap and who is dormant. `set_quality(Quality)` is the Options' level from the next step on. `step(&ground)`, `run(n, &ground)` and `advance(dt, &ground)` step every system together at the fixed pace, nearest the focus first (an area system by the nearest point of its rect), then play the nested systems asked for and let go of the systems that are done.
- **`Quality`**: `FEW`, `NORMAL` and `MANY` carry `particles` (0.25, 0.5, 1) and `particle_lights` (1, 4, 8), and `frame_cap()` is 1024, 2048 and 4096 particles alive in all. The Options row sets the renderer's `Quality`, and the stage and the map editor map that onto this one each frame (**Budget** below).
- **Values and names.** `Val` is a value of one of the record's types (`Float`, `Int`, `Bool`, `Vec2`, `Vec3`, `Color`, `Enum(Name)`; a `Name` is the 64-bit hash of an enum's text), `Attr` one of the 16 attributes, `Curve` a piecewise-linear curve (`at(t)`), `Bind` an input as the step reads it, `Module` a module of the catalogue with its inputs, `Op` one module of a lane with its node `id`. `constant`, `hex`, `seconds(steps)`, `steps_of(seconds)`, `nested_seed`, `spawn_scale(program, quality)`, `direction(dice)` with `DIRECTIONS`, `cos_deg`, `curl(seed, p)` and `flipbook_frame` are public for the renderer, the editor and the tests. Constants: `STEPS_A_SECOND` 60, `MAX_STEPS_A_FRAME` 4, `MAX_EVENTS_A_STEP` 256, `MAX_INSTANCES` 16, `DEFAULT_LIFETIME` 1 s and `DEFAULT_SIZE` 0.1 cells.

<!-- checked: afa5613+work | crates/world/src/vfx_sim.rs, crates/world/tests/vfx_sim.rs -->

## Drawing

The game crate's `crates/game/src/vfx_draw.rs` is the bridge from the runtime's view to the renderer: one batch of `Frame.particles` per sprite or mesh renderer per emitter, with the renderer's texture key, `blend`, `lit`, `glow`, `soft`, `facing`, `pixelated`, `pixel_style` and mesh name, and one instance per live particle (its position in the world, width and height, rotation, velocity, linear HDR colour with alpha as coverage, and the part of the texture it shows: the flipbook's frame by age or looping); a point light per live particle of a `light` renderer, with the renderer's bound values evaluated per particle; and the pictures to load, in the space the record is in (`texture_key`). It fills an unwritten `lit` and `soft` by the blend, registers the four `fx` shapes as the particle meshes once, draws only the systems whose `bounds` the camera may see, and hands every emitter the GPU simulates over as a `Frame.gpu_particles` entry instead of a batch (**The optional GPU simulation** below). <!-- checked: c7faa68+work | crates/game/src/vfx_draw.rs, crates/game/src/mapedit/vfx.rs -->

The renderer draws the instances as the grass and the blades are drawn, one unit quad (or the mesh) and one per-particle instance buffer, grown and reused, so WebGL 2 draws them as WebGPU does; a particle is 84 bytes in that buffer. The quad is expanded in the vertex shader by the batch's `facing`, turned in its own plane by the rotation, and never drawn under one of the scene's pixels across, so a spark far off does not flicker away as it moves. A mesh particle is a copy of its mesh turned as the quad would be, except flat on the ground, where it stands as modelled and turns about the vertical, so a ring lies flat and a dome stands on its rim; it is scaled by the particle's width every way. <!-- checked: 3186cd7+work | crates/render/src/scene.rs, crates/render/src/shader.wgsl -->

**Glow and bloom.** A particle's colour is its texture's times its own times its `glow` (0 to 4, the content scale: a particle of glow 2 is as bright in the scene's colour as a terrain of glow 2 in the same colour), and under 1 the colour as it is, so a renderer that writes no `glow` draws an ordinary colour rather than black. A renderer with `glow > 0` also writes `rgb * glow` times the particle's coverage, clamped to 4 a channel, into the `emit` target the bloom reads, so it blooms like a terrain of the same glow whatever the world's `threshold`: a cut-out batch writes it straight from the solid pass, and the blended and added batches are drawn a second time in a pass of their own after the see-through pass (`fs_particle_emit`), so the water's and the other see-through pipelines stay as they were. That pass adds colour on and takes the alpha down by the particle's coverage; the indirect light's screen term counts a pixel's shine times one minus its alpha, so where a spark covers the ground it counts the spark's glow, and the ground's own glow under a glowing particle is counted twice there (accepted: it happens under glowing particles over glowing ground alone). The bloom's first pass and the screen term read `emit` clamped to 4 a channel, since the additive blend cannot bound a heap of particles. On WebGPU a glowing particle within about 2 cells over the ground lights it through that term, tinted its colour, and the ground goes dark with the indirect light off; on WebGL 2, which has no indirect light, the same frame draws and blooms with nothing beside it lit. A `glow: 0` batch writes nothing to `emit`. The bloom strength and threshold stay world settings; a system never sets them. <!-- checked: 3186cd7+work | crates/render/src/scene.rs, crates/render/src/shader.wgsl, crates/render/src/gi.wgsl, tools/vfxlight.mjs -->

**Lights.** A `light` renderer makes a point lamp per live particle (a spot light whose inner cone is its outer less a hair, as a lamp of kind `point` is), at the particle's place, its colour, intensity and range from the renderer's bound values as they are this frame, lighting every lit surface and lit particle and, on WebGPU, bouncing off the ground into the indirect light like a lamp. The Particles level's `particle_lights` (1, 4 or 8) caps what the systems may add on top of the map's, the props' and the creatures' lamps: `lights::merge` keeps the particle lights nearest the camera's target up to that budget, then as many lamps as fit beside them in the 32-entry list, nearest first, so the farthest lamps go and never a nearer one nor a kept particle light. A particle light follows the lamps' clock only with `night_only: true`: as dim as they are at dusk, and by day no light at all (none made, so it takes no slot of the budget and the `lights` hook does not count it). Particles cast no shadows and particle lights compute none. <!-- checked: fdae1a0+work | crates/game/src/lights.rs, crates/game/src/vfx_draw.rs -->

**Day and night, fog.** An added batch is never lit whatever `lit` says: texture times colour times glow and nothing else, so fire and magic shine at noon and at midnight alike. A lit particle is lit as a cut-out billboard is: its colour times the sum of the pictures' tint at this time of day (the same number the billboards' colour is tinted by, so a white lit particle is as bright as a white billboard), the lamps as it faces them, the indirect light and its own `glow`, then the editor's focus dimming and the fog. So smoke, dust and leaves darken at night and pick up lamps. Both see-through variants take the fog: a blended particle mixes toward the fog's colour, an added one is multiplied by what the fog leaves, so a spark fades in the distance instead of staying white. `Engine.Night` and `Engine.Hours` read the stage's clock, so an ambience can bind its spawn rate to the night, as the fireflies do. <!-- checked: 3186cd7+work | crates/render/src/shader.wgsl, crates/render/src/scene.rs, crates/game/src/stage.rs, crates/game/src/vfx_draw.rs -->

**Pixelation.** The game's Pixelation is a smaller render target, so particles are pixelated for free; the vertex shader keeps a quad, and a mesh, at least one of the scene's pixels across (the big pixels counted), `pixel_style` draws a batch's alpha by the 4 by 4 dither while the pixelation is on so its edges stay crisp in the big pixels, and the shining pass dithers as the colour pass does. The counts and the clock never depend on the pixel size. The Options' pixelation is drawn in the game's screens alone, never an editor's; the Visual effects panel's preview has a Pixelation toggle of its own. <!-- checked: 3186cd7+work | crates/render/src/shader.wgsl, crates/render/src/scene.rs -->

**Order, depth and soft edges.** In the see-through pass, particles are drawn after the water, the fading meshes and the old blended and added sprites, and before the overlays: the blended batches first, each sorted back to front by its particles' distance to the camera, then the added ones. They test against the solid depth and never write it, so solid things hide them and they never hide each other. Cut-out particles are drawn in the solid pass right after the billboards and write depth. A particle under the water's surface is drawn over it (a known limit for diving scenes). Soft edges read the distance the solid pass writes to the `looks` target and fade the particle's coverage over `soft` cells in front of what is solid behind it. A batch whose texture is not loaded, or whose mesh is not kept, is not drawn. <!-- checked: 3186cd7+work | crates/render/src/scene.rs, crates/render/src/shader.wgsl -->

## The optional GPU simulation (`sim`)

The CPU step above is the reference and the fallback on every backend, and on WebGL 2 the only way. An emitter may ask to have its particles moved on the GPU instead, with `"sim": "gpu"`: unwritten, `sim` is `"cpu"`, and any other word is refused (`sim "fast": cpu or gpu`). No committed record writes it, and the speed gain has not been measured yet: the Many budget is held on the CPU already (**Budget** below), so ask for the GPU only for a cosmetic emitter whose count the CPU step would not afford.

**Who may ask for it.** The check refuses `"gpu"` on an emitter that is not cosmetic. What keeps an emitter on the CPU whatever `sim` asks (`VfxEmitter::cpu_parts`): a module outside `VFX_GPU_MODULES` (the GPU runs `spawn_rate`, `spawn_burst`, the six `initial_*` modules, `gravity`, `drag`, `curl_noise`, `wind`, `scale_by_age` and `colour_by_age`; not `emit_on_death` and `emit_on_collision`, which raise events, not `kill_below_ground` and `ground_bounce`, which meet the ground, and not `attractor`, which the GPU does not run yet), a renderer outside `VFX_GPU_RENDERERS` (`sprite` and `mesh`: not `light`, which lights the world, nor a reserved `ribbon`), and every handler. Each such part is said on its node, `<path>: <why>: sim "gpu" is for cosmetic emitters`; the messages are in **What the check says** below. For an emitter that writes `"gpu"` itself every part is said, inherited ones included; for one that inherits the `"gpu"` from a shared emitter only what it writes itself is said on the system, and the shared emitter's own record says the rest, once; one that writes `"sim": "cpu"` over an inherited `"gpu"` is back on the CPU.

**Whether the device can.** `render::particles_gpu::can_compute(device)` says whether a device simulates particles on the GPU: compute shaders (compute workgroups, a workgroup of at least 64 across) and at least three storage buffers a shader stage, the same test as the blades' and the grass's; yes on the desktop and on WebGPU, no on WebGL 2, where the renderer makes no compute pass at all (`particles_on_gpu()` is false). A `Resolver` is the one place the choice is made for an emitter (`backend(sim, can_compute)`): the GPU when the emitter asks for it and the device can, else the CPU, and it says so once per emitter when one that asked falls back: `vfx: emitter <system>/<emitter> wants the GPU, no compute here: simulating on the CPU`. The app tells the battle stage and the map editor each frame whether the renderer can (`particles_gpu`); in the tests the resolver is made with `Resolver::new(false)`, so the golden runs stay on the CPU.

**Placing an emitter.** `vfx_draw::place_on_gpu` runs when the battle stage makes its `Effects` and when the map editor makes any of its own (`new_effects`: for the systems the map and its props play, for those spawned by hand and for the Timeline panel's). For each emitter of each system that asks for the GPU where the device can, `gpu_ready` checks what the shader can run even on a cosmetic emitter, and keeps the rest on the CPU with one line, `vfx: emitter <system>/<emitter> wants the GPU, which can't run it (<why>): simulating on the CPU`: anything in `cpu_parts`; a module of the update lane the GPU does not run; an input bound to a `range` (drawn each step) or to an `attr` (a constant, a user parameter or a curve over age are what the GPU takes); a `colour_by_age` colour that is not a constant or a user parameter; more than 32 modules in the update lane, 32 curves among them or 8 sprite and mesh renderers (`GPU_OPS`, `GPU_CURVES`, `GPU_DRAWS`). What passes is set on the `Effects` (`Effects::set_gpu`) for every instance of that system played from then on, nested ones too.

**How the work splits.** The CPU keeps the schedule and the counts. An emitter on the GPU (`Instance::set_gpu`) still runs its `spawn` and `update` lanes and its `particle_spawn` lane here, as every emitter does, so a particle starts exactly as it would on the CPU; each new one is handed to a free slot of the emitter's pool as a `GpuSpawn` (its position, velocity, colour, size, rotation and spin, its lifetime and the age in steps it dies at), and the CPU keeps only its slot and age, so `max_particles`, the system's cap, the frame's budget, `Emitter.Alive` and `done()` hold as on the CPU. The emitter keeps its last steps for the renderer, 16 at most (`GPU_STEPS_KEPT`), with a generation that moves on when the instance starts over. The renderer's compute pass (`ParticleSim`, `crates/render/src/particles_gpu.wgsl`) keeps a pool per emitter from frame to frame and runs, before any pass, the steps it has not run yet: `spawn_particles` puts a step's new particles in their slots, then `update_particles` runs the update lane (gravity, drag, curl noise, wind, scale and colour by age, by the CPU step's formulas, the curl noise's hash on pairs of 32-bit words) and the step's end on every slot, and writes the 84-byte instances the particle draws read, a copy per renderer, a slot with nothing alive written at no size so it draws nothing. There is no random draw on the GPU, and the particle draws read the pool's instances as they read the CPU's buffer. A pool that fell more than 16 steps behind, or whose generation moved on, starts over (a visible pop); one no frame names any more is let go. Out of the camera's sight an emitter on the GPU is stepped and not drawn, as on the CPU.

**What differs from the CPU.** A GPU particle's place is not in `Instance::bytes` or `hash` (only its slot and age are), so the state hash of a system with such emitters no longer pins where its particles are; the pool's instances are drawn as they lie in its slots, so blended GPU particles are not sorted back to front as the CPU's batches are; a GPU particle that goes non-finite is freed only when its lifetime ends, where the CPU drops it at once. The parity test `the_gpu_follows_the_cpu_step_by_step` (`crates/game/src/vfx_draw.rs`) plays a fountain on both for 180 steps and holds every drawn value within 1e-3 of the CPU's (about 1.6e-6 measured), and `the_gpu_follows_the_cpu_step_by_step_over_an_area` does the same with a jittered 6 by 4 area fountain; `without_compute_the_gpu_emitter_plays_exactly_as_on_the_cpu` keeps the hash bit-identical and the batches the same when compute is off; `a_gpu_emitter_keeps_to_the_frame_cap` holds the budget; the world tests `an_emitter_on_the_gpu_spawns_as_on_the_cpu_and_keeps_its_count` and `an_emitter_on_the_gpu_starts_over_keeps_its_last_steps_and_comes_back` pin the hand-over; the render tests `gpu_particles_step_by_the_cpu_formulas`, `gpu_particles_draw_from_their_pool_where_compute_runs` and `the_particles_compute_probe_says_yes_on_webgpu_and_no_on_webgl_2` run on the WebGPU and WebGL 2 limits test devices; the golden, fuzz and bench tests never touch `set_gpu`. The map editor's hook `vfxgpu` counts the emitters its systems run on the GPU, and `node tools/vfxgpucheck.mjs [--webgl]` spawns the same fountain asking for the GPU and for the CPU on a made-up map: on WebGPU one runs on the GPU and one on the CPU, both playing and drawing alike; with `--webgl` both run on the CPU, with no error.

<!-- checked: afa5613+work | crates/content/src/vfx.rs, crates/render/src/particles_gpu.rs, crates/render/src/particles_gpu.wgsl, crates/render/src/scene.rs, crates/game/src/vfx_draw.rs, crates/game/src/stage.rs, crates/game/src/mapedit/vfx.rs, crates/game/src/mapedit/timeline_vfx.rs, crates/game/src/app.rs, crates/world/src/vfx_sim.rs, tools/vfxgpucheck.mjs -->

## Budget

One Options row under Graphics' Quality, **Particles** (Few, Normal, Many; Normal by default, kept between runs with the other options; the page command `particles:few|normal|many`; the mark `uiParticles`), sets the renderer's `Quality.particles` (0.25, 0.5, 1) and `Quality.particle_lights` (1, 4, 8), which the app hands to the stage and the map editor each frame and they map onto the runtime's `Quality` (`frame_cap` 1024, 2048 and 4096 particles alive in all). The caps, checked by the content check and held by the runtime: 512 particles an emitter, 1024 a system, the frame cap across every system an `Effects` plays, 16 systems playing at once (nested ones counted), a nesting depth of 3, 256 events a step. Each step `Effects` hands the systems the room left under the frame cap, nearest the camera's target first (ties to the older), and an emitter spawns as far as the least of its own cap, its system's and that room lets it; a spawn that finds no room is dropped, not delayed (a burst due at a full step is lost, a rate keeps only the part of a particle it owes), and live particles are never killed to make room. Spawn counts are multiplied by `Engine.Quality` times the system's `spawn_scale` for the level (0.25 or under is `low`, 0.5 or under `medium`, else `high`; 1 where unwritten), kept within 0 and 1: a burst as it is scheduled, the part of a particle left over rounded by one draw of the emitter's dice (so a half scale on a burst of 25 gives 12 or 13 deterministically), a burst above 0 keeping at least one particle at any scale above 0 (a burst of 1, a core or a halo with its light, is never scaled away), a rate as it is owed; at a whole scale no draw is spent, so a system at Many plays the same as if there were no scale. A system beyond its `scalability.max_distance` from the focus (0: no limit) is dormant: `Effects` does not step it, puts it back at its first step with nothing alive, and it plays from there when it is back in reach; one out of the camera's sight is stepped but not drawn. No dynamic throttling: what a player sees must not depend on the frame rate. <!-- checked: c7faa68+work | crates/world/src/vfx_sim.rs, crates/game/src/app.rs, crates/game/src/title.rs, crates/game/src/stage.rs, crates/game/src/mapedit/vfx.rs -->

The budget to hold, measured and not enforced: the whole simulation under 1 ms a frame on the desktop and 2 ms in the browser at the Many caps. Measured on 2026-12-17, the simulation alone with nothing drawn, on `crates/world/tests/fixtures/vfx_bench.json` (eight systems at the Many cap: about 3800 particles alive and 40 events a step): about 0.27 ms a step natively in release and about 0.38 ms in WebAssembly under Node's V8, both well inside the targets; the deterministic counts are pinned in `fixtures/vfx_thresholds.json`. The renderer's share, measured the same day with `tools/perf.mjs vfx=2000 only=maps` (two systems of 1000 added glow 2 sparks, about 1960 alive): about 0.09 ms more a frame on WebGPU; on WebGL 2 the frame times swung too much between rounds to read a difference. The committed samples are small: Glow Dance at most 49 particles in the dance and 2 in its flash, with 1 light; the fireflies about 100 alive at Many by night, with 4 lights at most; the well at most 33, with 1 light. <!-- checked: 3186cd7+work | crates/world/tests/vfx_bench.rs, crates/world/tests/fixtures/vfx_bench.json, crates/world/tests/fixtures/vfx_thresholds.json, tools/perf.mjs -->

## The editor

The map editor's **Visual effects** panel (a toggle at the top bar's right end; the dock pane `vfx`, mark `uiVfx`) edits a system or a shared emitter as a node graph, with no JSON typed, and plays it on the open map. [editor.md](editor.md) (**Visual effects**) describes it in full; in short: a picker of every system and shared emitter and **New** (a system in `content/`: a two-second loop at a point, no emitter yet); the **Graph** tab with a system's view (its node, a node per user parameter, a box per emitter with the events its modules raise and its handlers, a node per system a handler spawns, **Add emitter**) and an emitter's view (its four lanes in the order they run, then its renderers and its handlers, each a stack in list order; **Add** puts a module in a lane it may stand in, a renderer or a handler; a drag reorders a stack or moves a module to another lane the catalogue allows; a user parameter linked into an input binds it; what an emitter inherits is dimmed and read only until **Inherited** overrides it); the **Parameters** panel and the picked node's fields over its rows (a constant within its bounds, or its "bind" menu: a user parameter, an attribute its lane can read, a range, a curve); the system's own node's `duration`, `loop`, `seed` and `placement`, and under an area system's its `distribute`, `spacing`, `jitter` (for jittered and edge) and default `size`, each edit one Undo step (back to point the rows go and the block stays as written); **Comment** and **Group** (the record's `notes`); the panel's own **Undo** and **Redo** on every change; the **JSON** tab, which shows the record as Save writes it and whose **Apply** (Ctrl+Enter) reads edited text back as one Undo step and refuses another id or a new problem; and the **Preview** panel (**Play on the view** at the camera's target, as the game draws it: glow, bloom, the lights, an area system over its own size round the target with no outline of its rect yet; **Pause**, **Restart**, a time slider that scrubs by playing again from the seed, the seed, the user parameters as sliders, **Pixelation**, **Simulation only**). What the content check says of the record is painted live on its node and listed under the canvas; a record with problems still saves but does not play. A change goes into the content at once, so the change marks, Auto-save and Publish see it; Save writes `<space>/data/vfx/<id>.json` or `<space>/data/emitters/<id>.json` (kept or downloaded in the browser), Publish lists the files under "Visual effects", and Review shows a changed record field by field (emitters by id, modules by their `id`, parameters by name; the nodes moved on the canvas as one `layout` line). A record cannot be deleted from the editor yet, there is no "Convert to system" for the old `fx` flipbooks yet, and a prop's `vfx` list has no row of its own; a map's is edited with the map editor's **Effects** tool (**From a map: the `vfx` list** above; [editor.md](editor.md), **Effects**). `node tools/vfxeditcheck.mjs` builds a system through the panel in the browser and saves it.

<!-- checked: afa5613+work | crates/game/src/mapedit/vfx_edit.rs, crates/game/src/mapedit/vfx_view.rs, crates/game/src/mapedit/vfx_fields.rs, crates/game/src/mapedit/vfx_preview.rs, crates/game/src/mapedit/vfx_save.rs, crates/game/src/mapedit/vfx_place.rs, crates/game/src/mapedit/dock.rs, crates/game/src/mapedit/publish.rs, crates/game/src/mapedit/review.rs, crates/content/src/diff.rs, docs/editor.md -->

## What the check says

Each message is printed with `vfx/<id>: ` in front for a system and `emitters/<id>: ` for a shared emitter, then the path of what it is about, as the review's diff writes one: a list's item by its `id`, else by its place (`emitters[sparks].particle_spawn[m3].speed`, `emitters[a].renderers[0]`, `user.Count`). The editor shows the line on that node. The lists in a message (the catalogue, the input names, the declared parameters) are the record's own, so they are shortened to `...` below where the test spells them out.

**A system's own fields and its user parameters:**

| The check says | What to do |
| --- | --- |
| `its id must be lowercase letters, digits and _` | rename the file and its `id` |
| `duration 61 s: 0 to 60` | a duration from 0 to 60 s |
| `placement "ring": point or area` | `"point"` or `"area"`, or leave it out |
| `area.distribute "ring": random, grid, jittered or edge` | one of the four, or leave it out |
| `area.spacing 0 cells: over 0` | a spacing over 0 |
| `area.jitter 1.5: 0 to 1` | 0 to 1 |
| `area.size [0.0, 4.0]: over 0 on both sides` | a rect with room on both sides (said on a point system too: its block stays as written) |
| `33 user parameters: 32 at most` | fewer parameters |
| `user.1st: a name starts with a letter and has letters, digits and _` | rename it |
| `user.Heat: type "double": float, int, bool, vec2, vec3, color, enum` | one of the seven types |
| `user.Mode: an enum needs values` | give it `values` |
| `user.Count: default 2.5 is not an int` | a default of its type |
| `user.Shape: default "star" is not one of round, square` | one of its `values` |
| `user.Tint: default null is not a color` | write a `default` |
| `user.Size: min 3 is over max 0.5` | swap or fix the bounds |
| `user.High: default 9 is over max 5` / `user.Low: default -1 is under min 0` | a default within them |
| `bounds: extent [1.0, 0.0, 1.0]: over 0 on every side` | a box with room on every side |
| `scalability: max_distance -1: 0 (no limit) or more` | 0 or more |
| `scalability: spawn_scale low 1.5: 0 to 1` | each level 0 to 1 |
| `no emitters: a system needs at least one` | add an emitter |
| `9 emitters: 8 at most` | fewer emitters |

**Emitters, their ids and the particle caps:**

| The check says | What to do |
| --- | --- |
| `emitters[0]: no id` / `emitters[a]: id twice` | give each emitter an id of its own |
| `emitters[a]: max_particles 600: 512 at most` | at most 512 |
| `max_particles add up to 1104 over its emitters: 1024 at most` | at most 1024 over the system |
| `emitters[a]: sim "fast": cpu or gpu` | `"cpu"` or `"gpu"`, or leave it out |
| `emitters[a].spawn[m1]: a burst of 700, over max_particles 600` / `emitters[b].spawn[0]: a burst of 1, over max_particles 0` | a burst no bigger than the emitter's cap; write `max_particles` |
| `emitters[a].particle_update[m1]: id "m1" twice (an id names one node in a system)` | node ids are unique across the system's modules, renderers and handlers |

**Modules in their lanes, with the inputs they have:**

| The check says | What to do |
| --- | --- |
| `emitters[a].particle_spawn[0]: module "sparkle", no such module (spawn_rate, spawn_burst, ...)` | one of the 19 names above |
| `emitters[a].update[0]: module "gravity" doesn't stand in update (it goes in particle_update)` | move it to a lane it stands in |
| `spawn[s1]: module "drag" doesn't stand in spawn (the system's lanes take no module yet)` | no module goes in the system's own lanes |
| `emitters[a].spawn[0]: "spawn_burst" has no input "size" (count, at)` | one of the module's inputs |
| `emitters[a].particle_spawn[1]: "emit_on_death" needs "event"` | name the event |
| `emitters[a].particle_update: 33 modules: 32 at most` | fewer modules in a lane |

**Constants, of the input's type and within its range:**

| The check says | What to do |
| --- | --- |
| `emitters[a].spawn[0].count: an int is needed, got a float` (and `a bool is needed, got an int`, `a float is needed, got an enum name`, `a vec3 is needed, got a vec2`, `a color is needed, got a vec3`, `a vec3 is needed, got a color`, `an enum name is needed, got an int`, `a curve is needed, got an enum name`, `an event's name is needed, got an int`, `the name of a vec3 attribute is needed, got an int`) | a value of the type the input takes |
| `emitters[a].particle_spawn[1].shape: "star": point, sphere, box, disc, cone` | one of the input's names |
| `emitters[a].particle_spawn[4].angle: 200: 0 to 180` (and `count: 700: 0 to 512`, `seconds: 90: 0 to 60`) | a number within the input's range, both ends of a range binding too |
| `emitters[a].particle_update[2].curve: curve: 2 or more points, ages from 0 to 1 in order` | a well-formed curve |
| `emitters[a].particle_update[3].curve: curve of 17 points: 16 at most` | fewer points |

**Bindings, reading what the system has where it can be read:**

| The check says | What to do |
| --- | --- |
| `emitters[a].particle_spawn[0].speed: a binding is one of user, range, curve or attr` | an object with one of those four keys |
| `emitters[a].particle_spawn[1].seconds: range [1]: two numbers` (and `user 3: a user parameter's name`, `curve 1: a list of [age, value] points`, `attr false: an attribute's name, as Particle.Age`) | write the binding as the table above shows |
| `emitters[a].particle_spawn[3].size: range [0.5, 0.1]: the first can't be over the second` | the lower end first |
| `emitters[a].spawn[0].count: an int is needed, got a range` / `emitters[a].update[0].while: a bool is needed, got a range` / `emitters[a].particle_update[0].color: a color is needed, got a curve` | a range gives a float (an int when both ends are whole); a curve gives a float |
| `emitters[a].particle_spawn[3].scale: user parameter "Scale", the system has no such parameter (Size)` (or `(it has none)`) | declare it in `user`, or fix the name |
| `emitters[a].particle_spawn[4].color: a color is needed, got User.Size (a float)` | a parameter of the type the input takes |
| `emitters[a].particle_spawn[5].spin: attribute "Particle.Speed", no such attribute` | one of the 16 attributes |
| `emitters[a].update[0].per_second: "Particle.Age" can't be read in update` | `Particle.` names only in the particle lanes, `Emitter.` only in an emitter's |
| `emitters[a].particle_spawn[0].axis: a vec3 is needed, got Particle.Age (a float)` | an attribute of the type the input takes |

**Renderers:**

| The check says | What to do |
| --- | --- |
| `emitters[a].renderers[0]: type "ribbon" isn't built yet: ribbons come later (use sprite or mesh)` | a sprite or a mesh |
| `emitters[a].renderers[1]: type "trail": sprite, mesh or light (ribbon isn't built yet)` | one of the three types |
| `emitters[a].renderers[2]: no texture` | name a picture, or `#glow` or `#white` |
| `emitters[a].renderers[2]: blend "screen": alpha, additive or cutout` | one of the three |
| `emitters[a].renderers[2]: facing "up": camera, upright, velocity or ground` | one of the four |
| `emitters[a].renderers[2]: pixel_style "crisp": auto, smooth or dither` | one of the three |
| `emitters[a].renderers[2]: glow 5: 0 to 4` / `emitters[a].renderers[2]: soft 6: 0 to 4 cells` | within the range |
| `emitters[a].renderers[3]: shape "cube": billboard, quad, sphere, dome, ring` | one of the `fx` shapes |
| `emitters[a].renderers[3]: flipbook: 0 columns: 1 or more` / `flipbook: 65 frames: 1 to 64` / `flipbook: 0 frames a second: over 0, up to 60` / `flipbook: mode "bounce": by_age or loop` | fix the flipbook |
| `emitters[a].renderers[lamp]: kind "spot": point (a particle light is a point light)` | `"point"` |
| `emitters[a].renderers[lamp].color: a color is needed, got an int` | a colour |
| `emitters[a].renderers[lamp].intensity: -1: 0 or more` / `emitters[a].renderers[lamp].range: 0: over 0` | fix the numbers |
| `emitters[a].renderers[5].color: "Particle.Color" can't be read in renderers` | a renderer reads `User.` and `Engine.` names only |
| `emitters[a].renderers[5].intensity: a float is needed, got User.Colour (a color)` | a parameter of the right type |

**Events, handlers and nested systems:**

| The check says | What to do |
| --- | --- |
| `emitters[shooter].particle_spawn[1]: raises event "Bump", and no handler in this system listens for it` | add a handler, or drop the module |
| `emitters[catcher].on[2]: handles event "Gone", which no module raises` | an `emit_on_*` module must raise it |
| `emitters[catcher].on[3]: from "ghost", no such emitter in this system` | an emitter of this system, or leave `from` out |
| `emitters[catcher].on[4]: no event` / `emitters[catcher].on[4]: no actions` | every handler names an event and does something |
| `emitters[catcher].on[3].do[0]: action "explode": spawn_system` | the only action |
| `emitters[catcher].on[5].do[0]: spawn_system names no system` / `emitters[catcher].on[5].do[1]: spawns "nowhere", no such system` | a system that exists |
| `emitters[catcher].on[0].do[0].params: "Heat": the system "burst" has no such user parameter` | one of the nested system's parameters |
| `emitters[catcher].on[1].do[0].params.Colour: a color is needed, got a float` / `emitters[catcher].on[0].do[0].params.Size: a float is needed, got User.Colour (a color)` / `emitters[catcher].on[2].do[0].params.Size: user parameter "Scale", the system has no such parameter (Colour)` | a value of the nested parameter's type; a `User.` binding is this system's |
| `vfx/a: emitters[e].on[0].do[0]: nested systems loop back on themselves: a -> b -> a` | said on every system of the loop: break it |
| `vfx/a: nested systems go 4 deep (a -> b -> c -> d -> e): 3 at most` | said on the system whose chain it is: at most three hops |

**Shared emitters and `extends`:**

| The check says | What to do |
| --- | --- |
| `emitters[e4]: extends "nothing", no such shared emitter (content/data/emitters/)` | a shared emitter's id |
| `emitters[e5]: extends "deep", which itself extends "base": one level only` | extend the base emitter |
| `emitters[e1]: extends "base", which binds User.Size, and this system has no such user parameter` | declare the parameter the shared emitter binds |
| `emitters[e1].particle_spawn[1].color: a color is needed, got User.Colour (a float)` | the inherited lane is checked against this system's parameters: declare it with the type the binding takes |
| on the shared record: `emitters/deep: extends "base": a shared emitter doesn't extend another (one level only)` | a shared emitter extends nothing |
| on the shared record: `emitters/ping: extends loops back: ping -> pong -> ping` (said on each in the loop) | break the loop |
| on the shared record: `emitters/sparks: particle_update[0]: module "sparkle", no such module (...)`, `max_particles 600: 512 at most`, `sim "turbo": cpu or gpu`, `scalability: max_distance -2: 0 (no limit) or more`, `on[0].do[0]: spawns "nowhere", no such system` | what is wrong with a shared emitter itself is said on it, once, with the paths starting at the record |

**Where a system is played:**

| The check says | What to do |
| --- | --- |
| `moves/flick: timeline: clip 0 (vfx fire_burst): no such vfx system` | a system that exists |
| `moves/<id>: timeline: clip 2 (vfx fire_burst): parameter "Colour": 3 is not a color` / `parameter "Size": "big" is not a float` / `clip 3 (vfx modes): parameter "Mode": "c" is not one of a, b` | a clip's values are constants of the parameter's type |
| `moves/<id>: timeline: clip 2 (vfx fire_burst): parameter "Heat": the system has no such user parameter` | one the system declares |
| `moves/<id>: timeline: clip 4 (sound sounds/hit.wav): params on a sound clip: only a vfx clip has them` | `params` only on a `vfx` clip |
| `moves/<id>: timeline: clip 5 (glow x): kind "glow": animation, motion, fx, sound, input, camera, vfx` | one of the seven kinds |
| `maps/test_meadow: vfx 1 (meadow_fireflies): parameter "Count": "many" is not an int` / `props/stone_well: vfx 2 (well_glow): parameter "Colour": the system has no such user parameter` / `props/stone_well: vfx 1 (well_glows): no such vfx system` | a map's or a prop's entry, as a clip's |
| `maps/test_meadow: vfx 1 (meadow_fireflies): at [41.0, 3.0], off the map` | `at` within the map's width and height |
| `maps/field: vfx 0 (motes): size [0.0, 4.0]: over 0 on both sides` | a map entry's `size`, when written, over 0 on both sides |
| `maps/field: vfx 0 (motes): its area at [13.0, 6.0], size [16.0, 8.0], reaches off the map` | an area system's rect (the entry's size, else the system's own) within the map's width and height; an entry whose `at` is off the map gets the line above alone |
| `vfx/burst: emitters[a].renderers[0]: its texture content/assets/fx/spark.png isn't there` / `emitters/shared: renderers[smoke]: its flipbook sheet content/assets/fx/smoke.png isn't there` | the file under the space's `assets/`; an inherited renderer's picture is checked on the shared emitter |

**An emitter asking for the GPU that is not cosmetic** (`sim: "gpu"`; **The optional GPU simulation** above), one line per part that keeps it on the CPU:

| The check says | What to do |
| --- | --- |
| `emitters[busy].particle_spawn[m1]: module "emit_on_death" needs the CPU (it raises an event): sim "gpu" is for cosmetic emitters` (and `emit_on_collision`) | an emitter that raises events stays on the CPU: drop the module, or the `"gpu"` |
| `emitters[busy].particle_update[m3]: module "kill_below_ground" needs the CPU (it meets the ground): sim "gpu" is for cosmetic emitters` (and `ground_bounce`) | the ground modules stay on the CPU |
| `emitters[busy].particle_update[m2]: module "attractor" needs the CPU (the GPU doesn't run it yet): sim "gpu" is for cosmetic emitters` | the GPU does not run the attractor |
| `emitters[busy].renderers[lamp]: a light renderer needs the CPU (it lights the world): sim "gpu" is for cosmetic emitters` | a light's lamps are made on the CPU |
| `emitters[busy].renderers[trail]: a ribbon renderer needs the CPU (the GPU doesn't draw it yet): sim "gpu" is for cosmetic emitters` | said beside the ribbon's own refusal |
| `emitters[busy].on[h1]: a handler needs the CPU (it handles events): sim "gpu" is for cosmetic emitters` | an emitter with handlers stays on the CPU |
| on the shared record: `emitters/glowing: particle_spawn[0]: module "emit_on_death" needs the CPU (it raises an event): sim "gpu" is for cosmetic emitters` | what a shared emitter with `"gpu"` hands down is said on it, once; a system's emitter that inherits the `"gpu"` is said only for what it writes itself (`vfx/uses: emitters[e2].on[0]: a handler needs the CPU (it handles events): sim "gpu" is for cosmetic emitters`) |

<!-- checked: afa5613+work | crates/content/src/vfx.rs, crates/content/src/model.rs, crates/content/src/lib.rs, crates/content/tests/vfx_samples.rs, crates/content/tests/vfx_records.rs -->

## Tests that pin the committed samples

The committed systems and emitters are pinned by tests, so a new one, a renamed one or a changed sample makes them fail. That is expected: update them in the same pull request, and say so in its description.

| Test | What it pins | Fails when | How to update it |
| --- | --- | --- | --- |
| `the_committed_systems_and_emitters_are_pinned` (`crates/content/tests/vfx_samples.rs`) | the ids of the systems (`glow_dance`, `glow_flash`, `meadow_fireflies`, `well_glow`) and of the shared emitters (`ember_drift`, `glow_mote`, `smoke_puff`, `spark_burst`, `twinkle`), the counts (4 and 5), Glow Dance's emitters, parameters, handler and nest, that the check says nothing of them, that every picture they name is there, and that each record, the move, the prop and the map write back byte for byte | a record is added, renamed or not in `content format` layout, or a picture is missing | add the id to the lists and the counts; run `content format` on a copy and copy your file back |
| `the_map_and_the_prop_play_their_glowing_systems` (same file) | the fireflies' and the well's structure, `test_meadow`'s and `stone_well`'s `vfx` lists, the review diff of a list, and the four messages for a wrong entry | the samples or the lists change | by hand |
| `the_glow_dance_clip_resolves` (same file) | the move's clip, its `params` and the messages for a wrong parameter and a missing system | the move's timeline changes | by hand |
| `glow_dance_drives_its_flare_at_the_cores_end_and_nests_the_flash`, `test_meadow_places_its_fireflies_and_its_wells_glow`, `the_fireflies_wait_for_the_night_and_the_well_glows`, `the_wells_halo_holds_in_every_loop_below_many` (`crates/world/tests/vfx_samples.rs`) | the samples as they play from disk: at Many the motes, no flare before the core's end, the flare and `glow_flash` one deep after it, the same particles for the same seed, the colour reaching the nest; where the map's systems stand; nothing by day, fireflies by night, the well day and night; at Normal and at Few the well's halo (a burst of 1) in each of 8 loops for the seed the editor gives it | the records' numbers change | by hand, from what the failure shows |
| `the_committed_glow_dance_plays_in_a_battle`, `..._at_normal`, `..._at_few` (`crates/game/src/stage.rs`) | the move's own timeline on the battle stage at Many, Normal and Few: the glow dot, then the twinkle and the nested flash with its light, then let go | the move or its systems change | by hand |
| `a_vfx_clip_plays_as_the_playhead_passes_it`, `a_clip_with_seconds_stops_and_none_plays_without_one` (`crates/game/src/mapedit/timeline_vfx.rs`) | the Timeline panel's preview, on a fixture of its own | the panel changes | not by content |
| `the_catalogue` (`crates/content/src/vfx.rs`) | the 19 module names in order, their lanes and defaults | a module is added to the catalogue | the names list in the test, and this page's table |
| `vfx_golden.rs`, `vfx_fuzz.rs`, `vfx_bench.rs` (`crates/world/tests/`) | the runtime on fixtures of their own (the design's examples, random systems, the budget scenario, and an area system for each distribution, `area_random`, `area_grid`, `area_jittered` and `area_edge`, one case played at a size of its own), not on the committed records | the runtime changes | `VFX_GOLDEN_WRITE=<names>` rewrites named golden cases; the thresholds files carry a `why` per limit |

Before a pull request, the browser checks on the built site (`trunk build --release` first; see [development.md](development.md)): `node tools/vfxcheck.mjs [--webgl]` plays the committed samples on `test_meadow` and in a battle, by day and by night, with Pixelation off and on and at Few and Many (the fireflies and the well against a copy of the map without them, the well's glow and its light on the ground, from the editor's low view, from the game's own camera, from straight above and in the overworld, Glow Dance in the Timeline panel and picked in a battle); `node tools/vfxeditcheck.mjs` builds a system through the panel; `node tools/vfxlight.mjs [--webgl]` reads the glow, the bloom, the ground light and the lights' budget round two systems of its own; `node tools/vfxgpucheck.mjs [--webgl]` checks the GPU path and its fallback (**The optional GPU simulation** above); `node tools/vfxplacecheck.mjs [--webgl]` puts a point and an area system of its own on a made-up map, each distribution in turn (the area's particles inside its rect and none in a band outside it, the point one at its cell), drives the Effects tool through its page commands (put down, moved, resized, deleted and back with Undo, saved and there after a reload) and sees New make a loop. On WebGL 2 the samples draw and bloom with nothing beside them lit by their glow; their lights still light the ground.

<!-- checked: afa5613+work | crates/content/tests/vfx_samples.rs, crates/world/tests/vfx_samples.rs, crates/world/tests/vfx_golden.rs, crates/game/src/stage.rs, crates/game/src/mapedit/timeline_vfx.rs, crates/content/src/vfx.rs, tools/vfxcheck.mjs, tools/vfxeditcheck.mjs -->

## The old `fx` flipbooks

An `fx` record is a hand-drawn flipbook on a few meshes anchored on an actor, played by a timeline clip of kind `"fx"` ([editor.md](editor.md), **Abilities, the Timeline, the FX editor and the World view**). Its record, check, editor and clip kind are unchanged by the particle systems: a move whose timeline has only `fx` clips is written byte for byte as before `Clip` had `params` (the test `an_fx_only_move_is_written_byte_for_byte_as_before`), and a move may carry both kinds of clip. The game's own content has no `fx` record; the author's local placeholders do. Nothing is converted: the opt-in "Convert to system" the design asks for (a new `vfx` record written from an `fx`, one emitter of one particle per mesh with a cut-out sprite or a mesh renderer, the `fx` left alone) is not built, and the battle effects written in code (`Effect::Orb`, `Burst`, `Gather`, `Wave`, `Pocket` in `stage.rs`) stay until a system matches each.

<!-- checked: fdae1a0+work | crates/content/src/model.rs, crates/content/tests/vfx_records.rs, crates/game/src/stage.rs, crates/game/src/mapedit -->
