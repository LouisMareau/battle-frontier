# Diving and surfacing: moving between underwater levels

Date: 2026-11-27. First version; "Decisions and as built" added after the build. The findings below describe the code before the card.

## Question

The card "Diving and surfacing: moving between underwater levels" lets the player dive from the water surface (level 0) to -1, go deeper or rise one level at a time, collide with the ocean floor, never enter the Abyss, and surface back to 0, provided an ally has a dive ability. Where do the player's position, level, collision, camera and the party's abilities live today, and what should the controls, effect key and acceptance criteria be?

## Answer in one paragraph

There is no separate "player" type: the walkable character is `Walker` inside the map editor's play mode (`crates/game/src/mapedit/walk.rs`), which holds only a 2D grid cell plus a 3D interpolation (`from`/`to`); its level is never stored, it is re-read from `map.level_at(cell)` every time a position is needed, and `ground_y` turns that into height. So diving needs one new field, a depth `Level` (0 or negative) on `Walker`, and the walker's Y while diving is `ground_y`-style height of that depth, not of the cell's floor. Abilities are plain records with a free-text `effect` key (`Ability.effect`, `crates/content/src/model.rs:438`), looked up by `Dex::ability_effect(id)` (`crates/core/src/dex.rs:271`) and compared with string literals in battle code (`"status_defense"`, `"resist_fire_ice"`, `"no_confusion"`); nothing validates keys, there is no registry. The party is `App.party: Vec<MonSpec>` (`crates/game/src/app.rs:295`), each with `species` and `ability: Option<String>` that is `None` when the creature simply has its kind's pick, so "can the party dive" needs the dex to resolve the real ability (`create_mon`, `crates/core/src/mon.rs:134`) rather than read the spec. Recommended: effect key `dive`, a core function `party_can_dive(dex, &[MonSpec]) -> bool`, depth state on `Walker`, controls on the existing `L` and `R` buttons (R dives one level, L rises one level, rising from -1 reaches 0 and that is the surface), and the criteria below. The Abyss and the sea floor need no new collision code: `WorldMap::blocked` already marks the Abyss and `ground_at` is `None` there.

## Findings

1. **The player is the editor's `Walker`.** `pub(super) struct Walker { cell: (i32,i32), from: Vec3, to: Vec3, t0, dur, hop, upstairs, facing, inside, route, free_moving }` (`crates/game/src/mapedit/walk.rs:74`). `Walker::pos(now)` lerps `from` to `to` and adds a hop arc. It is owned as `MapEditor.walker: Option<Walker>`; `stand(cell, facing)` builds it (`walk.rs:129`), `start_walk` picks the free cell nearest the view's middle (`walk.rs:257`). The game proper uses the same editor in "playing" mode (`ed.playing()` in `app.rs:550`), so "crates/game" player state means `Walker` and `MapEditor`. <!-- checked: f435b16 | crates/game/src/mapedit/walk.rs, crates/game/src/app.rs -->

2. **Level is derived, never stored.** `cell_pos` does `level = map.level_at(c).unwrap_or(0)` then `ground_y(x, z, level, level_height)` (`walk.rs:123-127`); `move_freely` does the same per frame (`walk.rs:576-577`). `ground_y(px, pz, level: Level, level_height)` is `level * level_height` plus a ramp's slope (`crates/world/src/lib.rs:510`), and handles negatives (tests at `lib.rs:691, 733`: level -2 gives -4.0, -20 gives -40.0 at height 2). Floors inside buildings use `floor_pos` with the building's own level (`walk.rs:141`). <!-- checked: f435b16 | crates/world/src/lib.rs, crates/game/src/mapedit/walk.rs -->

3. **Movement step.** `MapEditor::walk` (`walk.rs:318`) reads `Button::Up/Down/Left/Right` through `crate::input::held` and `pressed_now`, snaps the camera-relative direction to a grid step (`snap`), and moves one cell per `STEP_MS` (or `RUN_MS` with B held). Whether a step is allowed goes through `map.can_step(blocked, here, there)` (the `free_cell` helper, `walk.rs:592`) plus actors and building stairs; ledge drops use `ledge_below` (`walk.rs:606`, exactly one level down, via `ground_at` so never into the Abyss) and `jump_landing`. A character with `free_move` slides off-grid (`move_freely`). All of these assume the walker stands on `ground_at(cell)`. <!-- checked: f435b16 | crates/game/src/mapedit/walk.rs -->

4. **Collision data from the elevation card.** `WorldMap::blocked(content)` marks a cell blocked when it is a tree area, when its terrain's `walk != "walk"` (`"water"` is "needs surfing", `model.rs:1007`; `"block"`), or `level == ABYSS` (`lib.rs:455`). `ground_at(x, z)` is `None` off the map and on the Abyss; `level_at` returns the raw level (`ABYSS` = `i8::MIN` = -128). `Level = i8`, `Settings.min_level` default -20, `max_level` 9 (`docs/research/negative-elevation.md`, "As built"). So today a water cell is never walkable on foot, and a water cell at level 0 next to a floor at -1 is just a cell with a lower neighbour. <!-- checked: f435b16 | crates/world/src/lib.rs, crates/content/src/model.rs, docs/research/negative-elevation.md -->

5. **What "water" and "the floor under it" mean in the data (the important modelling question).** A cell has one `level` and one terrain. Water is a terrain (`Terrain.walk == "water"`, `water_kind()` "inland" or "oceanic", `model.rs:1017-1432`); there is no separate sea-surface height. The negative-elevation note says the sea surface drawing for a floor at -20 "belongs to the sibling cards" (its Uncertainties). So the working reading is: a water cell's `level` is its **floor** (the ocean bed), and the surface is the level-0 plane above it (the shore rule compares level bytes for equality, `crates/render/src/shore.rs`). On that reading: the player floats at depth `d` (0 to -1 ... down to the floor) over a cell whose floor is `level_at(cell)`; the cell is passable at depth `d` when `d >= level_at(cell)` and the cell is not the Abyss. Floor collision is then just `d >= floor`, and moving to a neighbouring cell with a higher floor than `d` is blocked (a wall of rock) unless the walker is at 0 and the cell is not water. This must be confirmed with the water card's owner (open question 1). <!-- checked: f435b16 | crates/content/src/model.rs, crates/render/src/shore.rs -->

6. **Camera.** In play the camera follows the walker: `self.cam.target = w.pos(self.now)` (`mapedit.rs:977`), so it already follows Y smoothly through `pos`; outside play it uses `self.level as f32 * level_height` (`mapedit.rs:1054, 1069`). Diving therefore needs only the walker's `from`/`to` Y to ease between depths (use `go(from, to, now, dur, 0)` as stairs do), not new camera code; the card's third item is presentation (ease, HUD depth, water tint). <!-- checked: f435b16 | crates/game/src/mapedit.rs -->

7. **Where an ability is read.** `Ability { id, name, number, effect: String, description }` (`model.rs:431-440`), record files in `content/data/abilities/<id>.json` (the folder has no committed record yet; the author's placeholders are in `temporary/`). The dex copies each into `AbilityData { name, effect }` (`dex.rs:219`) and exposes `ability_effect(id) -> &str` ("" when none, `dex.rs:271`). Battle code compares to literals (`battle.rs:1716, 1726, 1729`, `ai.rs:104`). Nothing lists the valid keys: the content validator (`crates/content/src/lib.rs`) has no effect-key check (its only "effect" hit is a comment about FX at line 291), and `tools/abilitycheck.mjs` does not list keys. So "validated like other effects" in the card has no existing pattern to copy: the engineer item must add a small known-keys list (`ABILITY_EFFECTS`) and a validator rule, or accept unknown keys as today and only document `dive`. <!-- checked: f435b16 | crates/content/src/model.rs, crates/core/src/dex.rs, crates/core/src/battle.rs, crates/content/src/lib.rs, tools/abilitycheck.mjs -->

8. **How the party's abilities can be queried.** The party is `App.party: Vec<MonSpec>` (`app.rs:295`; filled from the story at `app.rs:481`). `MonSpec.ability: Option<String>`; when `None`, `create_mon` picks one from the creature's `abilities` list, using the rng if given (`mon.rs:134`). So the spec alone does not say which ability the ally has when it is `None`; only a built `Mon` (`Mon.ability: String`, `mon.rs:38`) does. A query that must be stable (a dive should not depend on a random pick) has two options: (a) `party_can_dive` returns true when any member's explicit `ability` has effect `dive`, or, if `None`, when its species' `abilities` list contains a dive ability (any one possible), or (b) require the player to hold the explicit one. Option (a) is simplest but lets a creature that could have it count as having it; option (b) is exact. See open question 3. A knocked-out or lost member (`TeamLog::is_lost`, `team.rs:130`) should probably not count. The editor does not hold `party`: `App` does, so the dive permission is passed in to `MapEditor` once per frame, like `hud_busy`. <!-- checked: f435b16 | crates/core/src/mon.rs, crates/game/src/app.rs, crates/game/src/team.rs -->

9. **Input.** `Button` has eight values: `A, B, Up, Down, Left, Right, L, R` (`input.rs:17`); `L`/`R` are "Previous/Next" and used only in menus and the bag (`bag_ui.rs:127`, `menu.rs:173`), never in the overworld walk, so they are free there. Defaults: L is `Q`/`PageUp`/left bumper, R is `E`/`PageDown`/right bumper (`input.rs:450-485`). A is "talk" in the overworld, B is run. Adding a ninth button would touch the bindings file format, the pad screen and the controls help, so avoid it. <!-- checked: f435b16 | crates/game/src/input.rs, crates/game/src/bag_ui.rs -->

## Proposal

**Effect key:** `dive` (lowercase, mechanic not tied to an id, like `status_defense`). One original ability record, e.g. id `deepbreath`, name "Deep Breath", effect `dive`; the name is the author's call.

**State:** `Walker.depth: Level` (0 at the surface; never positive, never `ABYSS`). `MapEditor` exposes `depth()` for the next card (underwater creatures) and the HUD. Standing on land or a non-water cell forces depth 0.

**Rules (pure functions in `crates/world`, so they are unit-testable without egui):** `fn dive_to(map, content, cell, depth, target) -> Result<Level, DiveRefusal>` with refusals `NoDiver`, `NotWater`, `Floor` (target below the floor), `Abyss`, `Surface` (already at 0 for a rise), `Limit` (below `min_level`).

**Controls and wording:**
- **R (Next): "Dive"** one level down (default `E` / right bumper). At 0 it needs the party's diver and a water cell under the player.
- **L (Previous): "Rise"** one level up. At -1, rising lands at 0 and the HUD says "Surface".
- Holding nothing else, no new button; the controls screen's `about()` text for the overworld stays as is, and a single hint line is added to the walk hint (`title.rs:496`, `walk_hint`): "R dive, L rise" shown only when the party can dive and the player is on water.
- Refusal messages through `status`, in plain words: "No ally can dive" / "Too shallow: the floor is here" / "Nothing below: the Abyss" / "You are already at the surface".
- *Alternative considered:* Up/Down for depth. Rejected: they are the walk directions.
- *Alternative considered:* A on water to dive. Rejected: A is talk, and a dive prompt per A press would clash with talking to actors on shore.

**Movement while diving:** same grid steps; each step needs the target cell's floor `<= depth`, not the Abyss, not an actor, not a blocking prop at that level (`blocked` currently ignores depth: props blocking on a lower level are compared `level[i] == p.level`, `lib.rs:476`, which already fits). Terrain with `walk == "block"` still blocks; `walk == "water"` is allowed at depth. A step to a land cell (floor 0, terrain `walk`) from depth 0 is a normal walk; from depth below 0 it is refused until surfaced. Ledges and jumps are off while diving.

## Acceptance criteria

1. With an ally whose ability effect is `dive`, R on a water cell at depth 0 sets depth -1; a second R sets -2; each press changes depth by exactly one.
2. With no such ally (none in the party, or none that can be proved to have it), R at depth 0 does nothing and says "No ally can dive"; depth stays 0.
3. R is refused when the next depth would be below the cell's floor (`level_at`), when the cell is the Abyss, and below `min_level`; the depth is unchanged and a message shows.
4. L raises the depth by one; from -1 it returns to 0; at 0 it is refused.
5. Walking underwater into a neighbour whose floor is above the current depth is blocked (floor collision); into a neighbour whose floor is at or below the depth is allowed; into an Abyss cell is never allowed at any depth.
6. Surfacing (depth to 0) leaves the walker at the same cell; leaving the water (a step onto land) is only possible at depth 0, and standing on land forces depth 0.
7. Depth is visible through a `depth()` accessor (for the underwater-creatures card) and in the `data-*` hooks the checks read (like `battleparty`).
8. Old maps and the party without the ability behave exactly as before (no depth field effect, tests unchanged).
9. `cargo test` covers the pure rules (each refusal and each success); the effect key `dive` is documented and an unknown-key rule, if added, accepts it.

## Uncertainties

- Not run: no build or test was run (no shell); everything is from reading code at commit f435b16.
- Finding 5 is an inference: whether a water cell's `level` is its floor and the surface is fixed at 0 is not stated anywhere I read; the shader and `shore.rs` were not re-opened for this note.
- Whether `App` passes anything about the party to `MapEditor` today beyond `team` (`ed.team`); I did not read how `app.rs` hands state to the editor each frame.
- Whether `walk != "walk"` terrains should let a diver in at depth 0 after diving from the shore; the proposal says the first dive happens over water the player is already on, which today cannot happen on foot (water blocks). **So how does the player reach the water surface at all?** That depends on a "surf" mechanic that does not exist yet (`walk == "water"` says "needs surfing").

## Open product questions

1. Is a water cell's `level` its floor (sea bed) with the surface fixed at 0? Needed by the water card owner and by this card.
2. How does the player get onto the water to dive from? A separate surf/swim ability, or does the dive ability also let the player enter water cells at depth 0 (a "swim" state)? Without this the dive can only start from a cell the player cannot stand on. Recommendation: `dive` also allows stepping onto water at depth 0 (swimming), and diving is then R on that cell.
3. Which creatures count: the explicit `MonSpec.ability`, or any creature of a species that could have it? Recommendation: the explicit or resolved ability (build the `Mon` once when the team changes), not the species list.
4. Does a knocked-out or lost ally still carry the player down? Recommendation: no, only members that can still fight.
5. Should the depth be limited (a breath meter or the ability's strength, e.g. only to -3)? Recommendation: no limit now beyond `min_level`; leave it for a later card.
6. Wording: "Dive" / "Rise" / "Surface" is proposed; the author may prefer "Descend" / "Ascend".
7. Surfacing from depth in one press (a "surface" shortcut) is not proposed because the card says one level at a time; confirm.

## Decisions and as built

What the build settled. The questions above were never put to the user: the engineers took the recommended answers, and each lives in one place so it is easy to change. Player and map-maker text: `README.md` ("Diving") and `content/README.md`.

1. **Water level (question 1):** a water cell's level is its floor, the surface is fixed at 0. Rules in `crates/world/src/dive.rs`.
2. **Getting onto the water (question 2):** the `dive` ability also lets the player swim onto water from level-0 ground (`swim_step`). Without a diver, water blocks as before.
3. **Which creatures count (question 3), changed from the recommendation:** an ally's own `ability` counts; with `ability: None`, it counts if any ability its kind can have dives, since `create_mon` picks one at random each battle and an unset ability has no fixed value. An unknown creature can't dive. `rules::mon::can_dive` and `party_can_dive` in `crates/core/src/mon.rs`.
4. **Lost allies (question 4):** they don't count. `TeamLog::can_dive` passes only members still with the team to `party_can_dive`; the game sets `MapEditor.can_dive` each overworld frame.
5. **Effect key:** `dive`, as `content::DIVE`. The known-keys list `ABILITY_EFFECTS` (46 keys) and a validator rule now exist: an unknown key on a record in `content/` is flagged; temporary placeholders aren't checked. First record: `deep_lungs` ("Deep Lungs").
6. **Controls and wording (questions 6 and 7):** R dives, L rises, one level per press, no surface shortcut; no new button. Refusals say: "No ally can dive", "There's no water to dive into here", "Too shallow: the floor is here", "Nothing below: the Abyss", "Already at the surface", "No deeper than this". The "R dive, L rise" hint line in the walk hint was not added.
7. **Depth limit (question 5):** none beyond the world's `min_level`.
8. **Presentation:** a dive or rise eases over 300 ms (`Walker::sink`); the camera needed no change. The HUD shows "Depth N" / "At the surface" beside the map's name; `MapEditor::depth()` exposes the level for the underwater-creatures card.
9. **Checks:** `tools/divecheck.mjs` (22 steps) covers the browser side; the rules have unit tests in `crates/world`, `crates/core`, `crates/content` and the walker.

Not done: the depth isn't saved (a reload stands at the surface); no underwater tint or surface effect; in the map editor's own walk mode there is no party, so diving is off there unless the test hook `diver:on` sets it.

<!-- checked: f435b16 | crates/world/src/dive.rs, crates/core/src/mon.rs, crates/content/src/model.rs, crates/game/src/mapedit/walk.rs, crates/game/src/team.rs -->

## Recommendations (each a task)

1. Content: add known ability effect keys (a `pub const ABILITY_EFFECTS` or documented list in `model.rs`), the `dive` key, a validator warning for unknown keys (tests: known passes, unknown flagged), one ability record `content/data/abilities/<id>.json` using `dive`.
2. Core: `Dex::ability_can_dive(id)` and `party_can_dive(dex, &[MonSpec])` with the chosen rule for `None` abilities (open question 3), plus tests (explicit, none, lost member).
3. World: the pure `dive_to` rules and floor-collision test for a step at depth in `crates/world`, with tests for each refusal.
4. Game: `Walker.depth`, R and L handling in `MapEditor::walk` (before the direction handling, gated on `!frozen`), depth-aware `cell_pos`/`move_freely`, `depth()` accessor, the `status` messages and a `data-depth` hook.
5. Presentation: ease the Y between depths with `Walker::go`, HUD depth readout, then the browser check `tools/divecheck.mjs` modelled on `tools/jumpcheck.mjs`.
6. Docs: README "Diving" section and `content/README.md` (the `dive` key); update this note with decisions.
7. Product: settle open questions 1 and 2 before item 4 starts (a `question_ask` to the user).
