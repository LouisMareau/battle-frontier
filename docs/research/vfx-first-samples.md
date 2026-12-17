# VFX first samples: what to author, and what to wire

Dated 2026-12-17. Written for the card "First sample VFX systems and their documentation" (item: research and decide the sample set). No code was changed.

## Question

Which three real uses should prove the VFX system (a battle move, an overworld ambience, a glowing prop), which of the five features each proves, where the art comes from, which of the three wiring points already exist, and how each sample is accepted.

## Answer in one paragraph

Author **three systems plus one shared emitter**: `glow_dance` (Wickmoth's move Glow Dance, played by a `"vfx"` clip on its timeline; proves emitters, a user parameter, an event driving a second emitter and a nested system), `meadow_fireflies` (a looping night ambience on the map `test_meadow`; proves emitters, `Engine.Night` and an emissive material that blooms) and `well_glow` (a glowing mist and a light for the prop `stone_well`, which that map already says "hums softly" at night; proves the emissive material and the ground light, and reuses the shared emitter `glow_mote`). The move wiring exists today (clip kind `"vfx"`, `params`, the director and stage play it). **Neither spawner list exists**: `Map.ambience` is the existing list of *sounds*, so the map list needs a new name (recommended `vfx`), and `Prop` has no list at all (recommended `vfx`, beside `light` and `sound`). The art is four small PNGs drawn by a new script, `tools/make_vfx_art.py`, in the style of `tools/make_icons.py`. Two traps for the engineers: a driving event handler with no action is refused by `content check` (so every handler needs a `spawn_system` action), and the Timeline panel in the editor has no `vfx` handling at all (so "verify in the Timeline preview" cannot pass until that is added or the check is moved to the pane's preview and a test battle).

## Findings

1. **The move.** `content/data/moves/glow_dance.json` is a status move (bug, `target: "user"`, `effect: "special_attack_up"`, 20 PP) with no `timeline` field. Wickmoth learns it at level 9 (`content/data/creatures/wickmoth.json`, the learnset's `[9, "glow_dance"]`). It is one of the seventeen records in `content/data/moves/` (the seventeen starter moves). No committed move has a timeline at all, so adding one breaks nothing, and a `Move` without a timeline stays byte-identical (`timeline` is `skip_serializing_if = is_default`). <!-- checked: fdae1a0 | content/data/moves/glow_dance.json, content/data/creatures/wickmoth.json, crates/content/src/model.rs -->
2. **The move wiring exists.** `Clip` has `kind`, `who`, `at`, `seconds`, `what`, `value`, `count` and `params`; `CLIP_KINDS` includes `"vfx"`; `Timeline::problems` checks that the system exists, that each `params` key is a user parameter of the system and that its value has the parameter's type. In a battle, `director.rs` starts a move's timeline only when its clips are not empty, `Stage::start_timeline` plays each `vfx` clip as the playhead passes `at`, once, on the battler's feet, with the clip's index as seed. A test in `stage.rs` pins that a clip at 0.3 s starts then and plays the same particles twice. <!-- checked: fdae1a0 | crates/content/src/model.rs, crates/game/src/director.rs, crates/game/src/stage.rs -->
3. **The Timeline panel has no `vfx` support.** `crates/game/src/mapedit/timeline.rs` mentions `vfx` zero times; its preview draws `fx` clips only. The stage's `spawn_vfx` and the `vfx:<id>` page command work in the editor, so a sample can be seen there, but a clip dropped in the Timeline panel will not show. The item "verify in the Timeline preview" needs either a small preview addition (start `vfx` clips through `Editor::spawn_vfx` at the preview's anchor) or the acceptance wording changed to "the VFX pane's preview and a test battle". Recommendation below.
4. **The map spawner list does not exist.** `Map.ambience` (model.rs, `Vec<Ambience>`) is `{file, volume, when, area, fade}`: a looping **sound**, checked by `lib.rs` as a file under `assets/`. Reusing the name would break every map. A new optional list, skipped when empty so every map writes back byte for byte (`every_committed_map_writes_back_byte_for_byte` in `crates/content/tests/map_solver_lists.rs` pins it), is the card's to add. Suggested shape: `"vfx": [{ "system": "meadow_fireflies", "at": [20, 14], "level": 0, "when": "night", "params": { "Count": 24 } }]`, `when` taking the same four words as a sound's (`always`, `day`, `night`, `morning`) so the vocabulary stays one; but note `Engine.Night` already lets a system gate itself, so `when` may be left out of the first cut. <!-- checked: fdae1a0 | crates/content/src/model.rs, crates/content/src/lib.rs, crates/content/tests/map_solver_lists.rs -->
5. **The prop spawner list does not exist.** `Prop` has `light` (a lamp), `sound` and `model`, no effect list. Suggested field: `"vfx": [{ "system": "well_glow", "at": [0, 1.2, 0], "params": {} }]` (offset local to the prop, as `light.at` and `sound.at` are). <!-- checked: fdae1a0 | crates/content/src/model.rs -->
6. **The runtime side exists for both.** `Editor::spawn_vfx(id, at, params)` and `clear_vfx` (`crates/game/src/mapedit/vfx.rs`) play a system on the map's ground in the editor and in play mode; the page command `vfx:<id>[@x,z][&Name=value]` calls them; `Effects` keeps 16 systems, a 4096-particle frame cap and dormancy beyond `scalability.max_distance`. What is missing is only the **call at map load** (walk `map.vfx`, and each placed prop's `vfx`, and spawn them with an instance seed from the map id and the entry's index, never the clock) plus stopping them on map change. <!-- checked: fdae1a0 | crates/game/src/mapedit/vfx.rs, crates/game/src/app.rs, crates/world/src/vfx_sim.rs -->
7. **No `vfx` or `emitters` record is committed.** `content/data/vfx/` and `content/data/emitters/` do not exist, and `content/assets/` holds only creature pictures. The renderer knows built-in textures `#glow` and `#white`, so a system can play with no asset, but the card says original flipbooks, so the art item draws real PNGs. The docs' own examples name `fx/glow.png`, which is not in the repository either. <!-- checked: fdae1a0 | content/data, content/assets, docs/vfx.md -->
8. **A driving handler needs an action.** A handler `on` with `"do": []` is accepted by the runtime and refused by `content check` ("no actions"), and `docs/vfx.md` lists this as an open disagreement with no card. Every driving handler in the samples therefore carries one `spawn_system` action (as the design's `fireball` does). Also, a handler drives an emitter at *each* event it hears, and an emitter with handlers does not spawn on its own; both facts shape `glow_dance` below. <!-- checked: fdae1a0 | docs/vfx.md, crates/world/src/vfx_sim.rs -->
9. **The nesting budget bites.** 16 systems at once, nested ones counted, and each event that has a `spawn_system` action nests one system. A handler on a per-particle event (24 deaths) would try 24 nests and be cut. So the nest in `glow_dance` hangs on an event raised by **one** particle. <!-- checked: fdae1a0 | crates/world/src/vfx_sim.rs -->
10. **Existing art pattern.** `tools/make_icons.py` draws the app icons from nothing with `math` and writes PNGs (no third-party assets). `content/README.md` has no asset list to extend, only the rule that paths are relative to `content/assets/`. <!-- checked: fdae1a0 | tools/make_icons.py, content/README.md -->
11. **Day, night and pixelation already work for particles** (`lit`, `Engine.Night`, `pixel_style`, soft edges), the glow scale is the terrain's 0 to 4, and the Options row *Particles* sets the quality (0.25, 0.5, 1) and light budget (1, 4, 8). The samples need no new renderer feature. <!-- checked: fdae1a0 | docs/vfx.md -->

## The samples

### Sample 1: `glow_dance` (battle move)

- **Where:** `content/data/vfx/glow_dance.json`, played by a new `timeline` on `content/data/moves/glow_dance.json`: `{ "seconds": 1.6, "clips": [ { "kind": "motion", "who": "user", "at": 0.0, "seconds": 0.6, "what": "pulse", "value": 0.15 }, { "kind": "vfx", "who": "user", "at": 0.1, "what": "glow_dance", "params": { "Colour": "#ffe27a", "Size": 1.0 } } ] }`. The `motion` clip is optional; the `vfx` clip is the point. The timeline has no `input` clip, which is right for a status move on the user, but the engineer must confirm the director does not require one (finding 2 shows only that it needs a non-empty clip list).
- **Looks:** the moth gathers warm light. Twenty-odd soft yellow motes rise from the feet in a loose spiral and drift (curl noise), fading in and out; a single bright core mote sits at the chest for 0.8 s and, when it ends, a ring of pale sparks flares and a nested one-shot, `glow_flash`, throws a flat expanding glow ring on the ground with a short point light. Colour comes from the clip. Additive, `lit: false`, so it shines by day.
- **Structure:**
  - `motes`: `max_particles` 40, a `spawn_rate` of 30 a second (the system's `duration` 0.8 s ends the spawning, so about 24 motes), `initial_position` disc radius 0.5, upward `initial_velocity`, lifetime 0.6 to 1.2 s, `curl_noise`, `colour_by_age` alpha curve, sprite `fx/glow_dot.png`, additive, `glow` 2.0, colour `{ "user": "Colour" }`, size scaled by `{ "user": "Size" }`.
  - `core`: `max_particles` 1, one burst, lifetime 0.8 s, `emit_on_death` `"core_end"`, sprite `fx/glow_dot.png`, `glow` 3.0.
  - `flare`: `max_particles` 16, no own spawn trigger, driven by `on: [{ "event": "core_end", "from": "core", "do": [{ "action": "spawn_system", "system": "glow_flash", "params": { "Colour": { "user": "Colour" } } }] }]`; its `spawn` lane holds a `spawn_burst` of 12, sprite `fx/spark.png` flipbook (or the dot), additive, `glow` 2.5.
  - nested `glow_flash` (its own record, `duration` 0.5, `user` `Colour`): `ring` emitter of 1 flat (`facing: "ground"`) sprite or `ring` mesh with `scale_by_age` growing and `colour_by_age` fading, `glow` 2.0; `lamp` emitter of 1 with a `light` renderer (point, `Colour`, intensity curve 1.5 to 0, range 4).
- **Budget:** at most 40 + 1 + 16 = 57 particles in the parent, plus 2 in the nest: under 60 alive; one particle light, so inside Few's budget of 1. At Normal the spawn scale halves the bursts.
- **Distinct from the shared emitter:** none; it is the sample that does not use `extends`, so the three together show both ways to build a system.

### Sample 2: `meadow_fireflies` (overworld ambience)

- **Where:** `content/data/vfx/meadow_fireflies.json`, named from `test_meadow` through the new map list, centred on the open meadow (cell about 20, 14, level 0; the engineer picks it by looking at the map).
- **Looks:** by night, small yellow-green lights drift slowly over the grass at head height, fading in and out, with a few that pulse brighter. By day, nothing. They bloom; on WebGPU the nearest ones tint the grass under them.
- **Structure:** `duration` 0, `loop` true, `max_distance` 40, `user` `Count` int 24 (0 to 200), `spawn_scale` low 0.25, medium 0.6, high 1. One emitter `flies`: `spawn_rate` `{ "attr": "User.Count" }` per second, `while` `{ "attr": "Engine.Night" }` (the same pattern as the `fireflies` golden fixture in `crates/world/tests/vfx_sim.rs`), `initial_position` box 16 by 2 by 16, lifetime 3 to 6 s, size 0.08, colour `#d6ff7a`, `curl_noise` 0.4 and 0.3, `colour_by_age` alpha curve, sprite `fx/glow_dot.png` additive `glow` 3.0. A second emitter `pulses` (`max_particles` 4, a `light` renderer, `night_only` true) gives the ground light.
- **Budget:** `Count` 24 with 3 to 6 s lives gives about 100 alive at Many, 50 at Normal, 25 at Few; `max_particles` 200 per emitter (cap 512). Particle lights 4 at most (Normal), well inside the 32-lamp list.

### Sample 3: `well_glow` (glowing prop)

- **Where:** `content/data/vfx/well_glow.json`, named from `content/data/props/stone_well.json` through the new prop list. The prop is an existing decoration with a `hum.wav` sound, placed once, in `test_meadow` at (12, 6), where the event `well_hum` already says "The well hums softly." A new prop record would be cleaner for the other maps but would add content nobody asked for. Risk: `tools/postcheck.mjs` (5 mentions), `assetcheck.mjs` and `requestcheck.mjs` name `stone_well`; their screenshots or counts may shift, and the tester must run them. If that proves too noisy, add a new prop `glow_well` (copy of the well) and place it instead.
- **Looks:** a slow column of pale blue-green motes rising out of the well mouth and a soft steady glow above it, brighter at night (the prop's own light is `night`-gated). It reuses the shared emitter, which makes it the proof for `extends`.
- **Structure:** `content/data/emitters/glow_mote.json` (shared: sprite `fx/glow_dot.png`, additive, `glow` 2.0, a rising `initial_velocity`, `colour_by_age` fade, a user binding `User.Tint` that the extending system must declare, as the check demands). `well_glow` has `user.Tint` colour default `#7fe0d0`, a `motes` emitter `extends: "glow_mote"` overriding `update` (`spawn_rate` 12), `max_particles` 32 and `particle_spawn` (the same modules, with motes that rise faster and longer, 0.7 to 0.9 cells a second for 2.8 to 3.5 s, 0.14 to 0.2 across, so most clear the roof's top at 2.2 before they fade), and a `halo` emitter of 1 long-lived particle (lifetime 4 s, looping system) with a `light` renderer (point, intensity 1.2 to 2.5, range 6, `night_only` true) and a soft sprite 0.7 across at `glow` 1.0, 0.4 over the system. The prop places the system at the top of its ring (`at [0, 0.7, 0]`), so the halo's sprite (0.75 to 1.45 up) sits in the open between the ring (0.7) and the roof (1.6 up): the game's camera, from the south 58 degrees down, never sees under the roof, so the glow reads on the lit ring and grass and in the motes over the roof. (First written with the system a cell up, the halo 0.6 over it and 0.9 across, a light of 1.2 at range 5 and slow small motes: the halo's upper half was inside the roof and few motes cleared it.)
- **Budget:** about 32 + 1 particles alive at Many (the motes' cap), one particle light.

## Coverage

| Must prove | Sample that proves it | Where it shows |
|---|---|---|
| Emitters (several in one system) | `glow_dance` (`motes`, `core`, `flare`), all three | counts of emitters in the committed records; the VFX pane lists them |
| A user parameter | `glow_dance` (`Colour`, `Size` set on the clip), also `meadow_fireflies` (`Count`) and `well_glow` (`Tint`) | the clip's `params` pass the content check; changing `Colour` changes the played state hash |
| An event driving a second emitter | `glow_dance`: `core_end` from `core` drives `flare` | `vfxalive` shows `flare` particles only after 0.8 s; a runtime test reads them |
| A nested system | `glow_dance` spawns `glow_flash` from the same handler | `vfx` hook count rises by one at 0.8 s |
| An emissive material that blooms and lights the ground | `meadow_fireflies` (glow 3, `light` renderer, `night_only`) and `well_glow` (halo light); also `glow_flash`'s lamp | bloom on WebGPU and WebGL 2; ground tint on WebGPU only (the indirect light), none on WebGL 2 as the design says |
| Reusable emitter (`extends`), a bonus | `well_glow` | check passes only if `User.Tint` is declared |
| A looping system and `Engine.Night` | `meadow_fireflies` | nothing by day, flies by night |

## Original art and flipbooks

All drawn by one new script, `tools/make_vfx_art.py` (Python with Pillow, as `make_icons.py` is, writing the PNGs; it takes an optional output folder), into `content/assets/fx/`, plus a line in `content/README.md` saying they are generated by it and carry the repository's licence:

| File | What | Size |
|---|---|---|
| `fx/glow_dot.png` | soft round glow, radial falloff, white (tinted by the particle) | 32 by 32 |
| `fx/spark.png` | a four-point star with a hot core | 32 by 32 |
| `fx/ember_flip.png` | a flipbook of 6 frames: a dot growing then shrinking with a drifting tail | 6 frames of 32 by 32, `columns` 6 |
| `fx/smoke_puff.png` | a soft mottled puff, alpha only, for the later alpha-blended use | 32 by 32 |

Each is under 2 KB and keeps hard-edged alpha steps so the pixelation's 4 by 4 dither reads well. No file is copied or traced from anything; the script is the source.

## Wiring points

| Wiring point | Exists? | Card work |
|---|---|---|
| Move timeline clip `"vfx"` with `params` | **Yes**: model, check, director, stage, tests (findings 2) | add `timeline` to `glow_dance.json`; test that the clip resolves; **Timeline panel preview of `vfx` clips is missing** (finding 3) |
| Map vfx list | **No**: `Map.ambience` is sound only | new field (recommended `vfx`) in `model.rs` with check, round-trip, diff, editor panel row and the load-time spawn |
| Prop vfx list | **No** | new field `Prop.vfx` with check, round-trip, diff, and a spawn for every placed prop (and building anchors, which place props) |
| Runtime spawn on the map | **Partly**: `Editor::spawn_vfx` and `clear_vfx` exist | call them at map load and clear on map change |

## Acceptance checks per sample

- **All:** `cargo run -p engine-content --bin content -- check` clean; `cargo test --workspace`, `cargo clippy` as CI does; every committed map still writes back byte for byte; an old `fx` record and every old timeline unchanged; a test that loads the committed content (as `crates/content/tests/item_ball.rs` does) and pins the system names, the emitter counts and the user parameter tables; a golden entry in `crates/world/tests/fixtures/vfx_golden.json` for each sample at two steps, written with `VFX_GOLDEN_WRITE=<names>`.
- **`glow_dance`:** a test that the move's clip resolves and that `Timeline::problems` is empty; a stage test that at 0.1 s the system plays, at 0.9 s `flare` has particles and the nested `glow_flash` is alive, and that two plays give the same bytes; a changed `Colour` gives a different hash; in a test battle on the desktop the move shows the motes, flare and ring and the stat still rises; the browser check on WebGPU and `--webgl` through `tools/vfxeditcheck.mjs`-style spawn (`vfx:glow_dance&Colour=#ffe27a`) shows no page error.
- **`meadow_fireflies`:** on `test_meadow` at night the hook `vfxalive` is above 0 and by day 0; the system is dormant beyond 40 cells; with Particles on Few about a quarter as many; `tools/vfxlight.mjs` style screenshot shows bloom, and on WebGPU the grass under a firefly is lighter than with the system off; `--webgl` blooms with nothing beside lit and no error.
- **`well_glow`:** loading `test_meadow` spawns it once at the well (a test counts the instances after load and zero after leaving); the halo's light appears in the editor's `lights` hook count at night and not by day; the old placement of `stone_well` still loads; `postcheck.mjs`, `assetcheck.mjs`, `requestcheck.mjs` still pass.

## Uncertainties

- Whether a status move on the user plays its timeline with no `input` clip. Confirm in `crates/game/src/director.rs` around line 366 (it needs only a non-empty clip list) with a test battle.
- Whether `initial_velocity` with `shape: "cone"` and a small `angle` is enough for a spiral, or `curl_noise` alone gives the look; a matter of taste for the engineer in the VFX pane.
- The exact map cell for the fireflies and whether the prop's `at` offset should be local to its footprint centre (as `light.at` is); to read from `Prop` placement code when the field is added.
- The Timeline panel's preview: how much work "vfx clips in the preview" is. Not read in full; `timeline.rs` has no reference to `vfx`.
- Whether `postcheck.mjs` and the other scripts that name `stone_well` shift with a glow; a tester can answer by running them.

## Recommendations

1. **Art item:** write `tools/make_vfx_art.py` and the four PNGs in `content/assets/fx/`; add the generator and licence line to `content/README.md`. (1 coin)
2. **Move item:** author `emitters/glow_mote.json` (used later), `vfx/glow_flash.json` and `vfx/glow_dance.json`; add the `timeline` to `glow_dance.json`; give every driving handler a `spawn_system` action. Add the Timeline panel preview for `vfx` clips, or reword the acceptance to the VFX pane and a test battle. (2 or 3 coins)
3. **Wiring item, map:** add `Map.vfx` (name it `vfx`, not `ambience`), with check, round trip, diff, editor row and the load-time spawn; author `meadow_fireflies` and name it from `test_meadow`. (3 coins)
4. **Wiring item, prop:** add `Prop.vfx` the same way; author `well_glow` and name it from `stone_well`; or `glow_well` if the scripts that name the well shift. (2 coins)
5. **Tests:** one content test that loads the committed content and pins the three systems and the shared emitter, one golden entry each, a clip-resolves test. (1 coin)
6. **Director, small:** decide the "handler with no actions" disagreement; until then the samples carry an action on every driving handler. (open question for the director)

## Changes

2026-12-17: first version.
