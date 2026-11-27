# Underwater creature spawns, dimmed neighbours and same-level battles: design

Date: 2026-11-27. First version (nothing to update yet). Builds on `docs/research/negative-elevation.md` and `docs/research/diving.md` (diving is merged: `MapEditor::depth()`, `Walker.depth`).

## Question

While the player is underwater, creatures should spawn anywhere around them, each at an elevation. Creatures on the player's elevation draw at full opacity, those up to 2 levels above or below draw dimmed, the rest are hidden, and only a creature on the player's elevation can be battled. Encounter tables gain an underwater/elevation condition, and existing encounter JSON must stay valid. How should each of those be defined before anyone codes it?

## Answer in one paragraph

"Underwater" means `MapEditor::depth() < 0` (the diving card's depth; depth 0 is swimming on the surface and counts as the surface, so surface behaviour is untouched). `Roamer` gains `elevation: Level` (the level it swims at, always `<= 0` for underwater roamers; surface roamers keep the cell's `level_at`). Underwater spawning is a new third source next to zones and treelines, called an **open-water spawn**: it needs no zone, picks a random walkable-by-swimming cell within a radius of 12 cells of the player (not within 3), picks an elevation from `max(floor, depth-4)..=min(0, depth+4)` clamped to the cell's floor, and keeps at most 6 alive. Opacity by offset `|elevation - depth|`: 0 → 1.0, 1 → 0.55, 2 → 0.25, 3 or more → hidden (not drawn, no shadow, no light, no trample). All of it is multiplied by the existing `presence`. When the player changes level nothing is teleported or respawned: the offset is re-read every frame and the draw fades toward the new target alpha over 0.3 s (the diving ease); roamers beyond 12 + 4 cells or more than 4 levels away leave through the normal `Vanishing` phase. Battle start is gated by one pure function `can_battle(roamer, depth, underwater) -> bool` that is true only for offset 0 and `presence >= 1`; note that no roamer-to-battle code exists today (roamers are scenery, finding 6), so the gate is a rule for the contact/interaction code the battle-gating item will add. The tables: the **encounter record** (`Encounter`) gains an optional `condition` object `{ "underwater": true|false|absent, "elevation": [min, max]|absent }`; the roaming pools live in the **map's `Spawns` record**, not in encounters, so the same optional `condition` is added to a new parallel `Spawns.underwater` pool map. Everything is `#[serde(default, skip_serializing_if = ...)]`, so no existing JSON changes and no migration is needed.

## Findings

1. **Roamers have no level of their own.** `Roamer { id, creature, level: u8, pos: Vec2, zone, link, phase, presence, heading, moving, path, ... }` (`crates/world/src/spawn.rs:29`). `level` is the creature's *experience* level (from the pool tuple `(String, u8)`), not an elevation. Height is always derived: `ground_at(x, z)` = `ground_y(px, pz, map.level_at(cell), level_height)` (`crates/game/src/mapedit/zones.rs:335`). So the new field must not be called `level`; use `elevation`. <!-- checked: fc11d87 | crates/world/src/spawn.rs, crates/game/src/mapedit/zones.rs -->

2. **Spawning is zone-bound.** `Spawner::step(map, blocked, pools, dt)` makes creatures only inside zone cells (`appear_inside`) or from linked treelines (`spawn.rs:182-237`); `zone_cells` filters `map.zone[i] == zone+1 && !blocked[i]`; roaming paths use `find_path` with `ground_steps` and `wall_between`, all in 2D cells and the cell's own level. The step has no knowledge of the player. `Pools = Vec<Vec<(String, u8)>>` is indexed by zone and built each tick by `MapEditor::pools()` from `self.spawns.zones[mark][period]` (`zones.rs:66`). The spawner is created with a seed (`Spawner::new(7)`, `mapedit.rs:880`) and the same seed gives the same creatures, a property the tests rely on. <!-- checked: fc11d87 | crates/world/src/spawn.rs, crates/game/src/mapedit/zones.rs, crates/game/src/mapedit.rs -->

3. **There is no encounter table for roamers; "encounter tables" are two different things.** (a) `Encounter.pools: BTreeMap<period, Vec<(creature, level)>>` (`crates/content/src/model.rs:733`) is the pool of a *wild test battle* in the battles menu (`presets::pool`, `crates/game/src/presets.rs:39`), used by `app.rs:687`. (b) The creatures that roam a map come from `Spawns { id, zones: BTreeMap<mark, BTreeMap<period, Vec<(creature, u8)>>> }` (`model.rs:2609`), one record per map, saved to `temporary/` while it names placeholders. `content/data/` has no committed encounters or spawns record, so there is no committed data to migrate; both structs are `#[serde(default)]`. The card's "encounter tables gain a condition" must therefore land on both: the `Encounter` (so a wild battle can say "only underwater, only at -3 to -1") and the `Spawns` record (so the roamers know where they come from). <!-- checked: fc11d87 | crates/content/src/model.rs, crates/game/src/presets.rs, content/data -->

4. **The player's depth exists and is cheap to read.** `MapEditor::depth() -> Level` (`crates/game/src/mapedit/walk.rs:159`) is `walker.depth`: 0 at the surface or on land, negative while diving, never positive, never the Abyss; a dive eases over 300 ms (`Walker::sink`). A water cell's `level` is its floor and the surface is fixed at 0 (diving note, "Decisions and as built" 1). `WorldMap::ground_at` is None on the Abyss and `blocked` marks it. So "the player's level" while diving is `depth`, not the cell's `level_at`; on land it is the cell's level. <!-- checked: fc11d87 | crates/game/src/mapedit/walk.rs, docs/research/diving.md -->

5. **Roamers draw in three places, all keyed on `r.presence` and a 2D position.** `creature_billboards` (sprite creatures: a `Billboard` with `color: tint` and a shadow `Shape::Disc` with alpha `0.28 * grow`, `zones.rs:448-494`), `creature_scene` (model creatures, `prop_scene` + `placement(pos, facing, grow)` with no colour parameter, `zones.rs:499-511`), and `creature_lights` (`placed.light.intensity *= presence`, `zones.rs:435`). `trample.rs:121` and `sounds.rs:39` also iterate all roamers. Sprites have a colour (so alpha and a darkening multiply are free); model creatures have no tint and no per-instance alpha path today. The existing debug path view draws every roamer. <!-- checked: fc11d87 | crates/game/src/mapedit/zones.rs, crates/game/src/mapedit/trample.rs, crates/game/src/mapedit/sounds.rs -->

6. **No code starts a battle from a roamer.** A grep of `spawner`/`Roamer` finds only `spawn.rs`, `zones.rs`, `trample.rs`, `sounds.rs`, `mapedit.rs`; battles start from the battles menu and event actions (`app.rs:539, 677`, `mapedit/events.rs:942`). The roamers are scenery that tramples grass, carries lights and makes sounds. So "only creatures on the same elevation can be battled" has nothing to restrict yet: the battle-gating item builds the contact/interaction and the gate together. This is the biggest scope point of the card and should be confirmed with the user (question 1). <!-- checked: fc11d87 | crates/game/src/mapedit/zones.rs, crates/game/src/app.rs, crates/game/src/mapedit/events.rs -->

7. **Existing validation checks the pools.** `content/src/lib.rs:647` flags a creature in an encounter pool that does not exist; `lib.rs:836` does the same for `spawns` (not read in full; the new condition needs the same kind of rule). <!-- checked: fc11d87 | crates/content/src/lib.rs -->

## Decisions

### 1. What "underwater" means

`underwater = walker exists && walker.depth < 0`. The surface (depth 0, swimming) and land are "not underwater": the existing zone/treeline roamers behave exactly as today, and open-water spawning is off. Reasons: diving already defines depth 0 as "At the surface"; a roamer at the surface plane sits on the water cell's floor in today's rendering, and keeping the surface unchanged is an explicit requirement of the card. A helper `fn underwater(depth: Level) -> bool` lives in `crates/world/src/spawn.rs` and is the single place to change it.

### 2. The spawn: where and at which levels

- **New fourth argument, not a new struct.** `Spawner::step` gains `around: Option<Around>`, `pub struct Around { pub cell: (i32, i32), pub depth: Level }`, None on the surface and on land (so every existing call and test passes `None` and behaves identically). The game passes `Some` when `underwater(depth)`.
- **Radius.** Cells with Chebyshev distance 4 to 12 from the player's cell, so nothing appears on top of the player, and a creature never spawns out of the camera's reach. `OPEN_WATER_RADIUS = 12`, `OPEN_WATER_INNER = 4`. Candidates: cells that are on the map, not the Abyss (`ground_at` is Some), with `level_at(cell) <= 0` (a water cell's floor), and not `blocked` for a reason other than being water (a tree area, a wall). Water cells are the ones whose terrain `walk == "water"`: the `blocked` grid marks those blocked for walkers, so the open-water pick needs `swimmable[i]`, a grid computed beside `blocked` (terrain `walk == "water"`, not ABYSS, not a tree area). The editor computes it once with `blocked` (cache in the same place, invalidated together).
- **Elevation.** For the chosen cell with floor `f = level_at(cell)`: `lo = max(f, depth - 4)`, `hi = min(0, depth + 4)`, `elevation = uniform in lo..=hi` (if `lo > hi`, skip the spawn). So creatures appear on the player's level and up to 4 levels around it, never under the floor, never above the surface; offsets 3 and 4 spawn hidden so a dive reveals them as the player moves (they are in the pool, not visible yet).
- **Count and rhythm.** `OPEN_WATER_COUNT = 6` alive at once (not leaving), one new every 1.5 to 3.5 s with the spawner's rng (same seed, same creatures). They are `Phase::Appearing` (grow in 0.6 s), then `Resting`/`Roaming` inside the water around: the roam goal is a swimmable cell within 5 cells of the creature, moved along a straight swim path (no `find_path`, which needs ground steps; open water has none), clamped by `swimmable`, and the creature keeps its elevation while roaming. Stay: 12 to 25 s, then `Vanishing`.
- **Pool.** A `Pools` entry for the open water is `Pools` index `map.zones.len()` (one extra last entry), so `step` keeps one signature for pools: `Spawns.underwater[period]` filtered by the conditions of decision 6 for the current depth.
- **Depth change cleanup.** Every step, an underwater roamer with `|elevation - depth| > 4` or Chebyshev distance `> OPEN_WATER_RADIUS + 4` from the player becomes `Vanishing` (it shrinks over 0.6 s). When the player surfaces (depth 0) or leaves the water, all open-water roamers vanish the same way. Zone and treeline roamers are never touched.
- **Roamer field.** `pub elevation: Option<Level>`: `None` for the old kinds (they use their cell's level as always), `Some(l)` for open-water ones. Optional so existing constructors and tests change by one `elevation: None` line, and ground height for `Some(l)` is `l * level_height` (no ramp), the creature floating at that height. A helper `Roamer::level_in(map) -> Level` returns `elevation` or the cell's level and is what every consumer (render, battle, trample, lights, sounds) calls.

### 3. Opacity and darkening per level offset

Let `d = |roamer.level_in(map) - depth|` (underwater only; on the surface or land every roamer is drawn as today).

| offset d | target alpha | colour multiply | shadow | light | trample/sound |
|---|---|---|---|---|---|
| 0 | 1.00 | 1.00 | full | full | yes |
| 1 | 0.55 | 0.75 | 0.4 of full | 0.4 | no |
| 2 | 0.25 | 0.55 | 0.15 of full | 0.15 | no |
| 3 or more | 0 (hidden) | n/a | none | none | no |

One pure function `fn dim(offset: u8) -> (f32, f32)` (alpha, colour) in `crates/world/src/spawn.rs` returns these numbers, with a test per row. The sprite path multiplies `tint` by the colour and its alpha by the alpha and presence; the shadow disc's alpha by `0.28 * grow * shadow`. Model creatures have no tint path (finding 5): the first version fades them with their `grow` (scale) toward the same alpha only if the scene draw gets an alpha, otherwise they use the *stepped* rule (d = 0 full size, 1 and 2 drawn at 0.8 of grow, 3 hidden) and the render item decides; this is the one place the number may differ and the render item must say which it chose. Fade: the displayed alpha eases toward the target at `dt / 0.3` per frame (a field `shown: f32` on the roamer, 0..1), so a dive or rise cross-fades neighbours in 0.3 s, the same duration as `Walker::sink`. A hidden roamer keeps living, moving and being counted (it can come back into view).

### 4. When the player changes level

No teleport, no respawn: the offset is recomputed each frame from `depth`, `shown` eases, and the cleanup in decision 2 retires the ones too far. A rise to the surface ends open-water spawning and retires them; a dive starts it (the first spawn comes 1.5 s after). Zone roamers underwater: a zone over deep water keeps spawning its own (they live on the cell's floor, `elevation: None`), and they get the same dimming by their cell's level, so a diver at -3 sees a zone creature on a -5 floor dimmed 2 levels.

### 5. Battle gate

`pub fn can_battle(roamer: &Roamer, map: &WorldMap, depth: Level, underwater: bool) -> bool` in `crates/world/src/spawn.rs`: `!underwater` → true for any visible roamer as before (surface rule unchanged: presence-based, whatever the contact code decides); `underwater` → `roamer.level_in(map) == depth && roamer.presence >= 1.0 && shown >= 0.95`. The contact/interaction code (new, by the battle-gating item) must call it for *every* way a battle could start (walking into it, pressing A at it, an automatic encounter), and a roamer that fails the gate does not block movement (the walker's collision ignores roamers today: finding 6) and does not turn to face the player. Wild battle creation picks the `Encounter` whose `condition` matches (decision 6) and uses the roamer's creature and experience level as the leader.

### 6. Condition fields and JSON

A shared struct in `crates/content/src/model.rs`:

```rust
/// Where a pool applies: any field left out matches everywhere.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Condition {
    /// true: only while the player is below the surface; false: only on the surface or land; absent: both
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underwater: Option<bool>,
    /// the player's level (its depth underwater, the cell's level on land): [least, most], both included
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elevation: Option<[Level; 2]>,
}
impl Condition { pub fn matches(&self, underwater: bool, level: Level) -> bool { ... } }
```

- `Encounter` gets `#[serde(default, skip_serializing_if = "is_default")] pub condition: Condition`. Existing records have no key: `Condition::default()` matches everywhere (backward compatible, and not written back, so a re-save is byte-identical). `Encounter.pools` stays as is.
- `Spawns` gets `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub underwater: Vec<UnderwaterPool>` with `UnderwaterPool { condition: Condition, pools: BTreeMap<period, Vec<(creature, level)>> }`: several pools, each with its own condition; those whose condition matches the player's depth are merged (concatenated) into the open-water pool for the current period. `Spawns.zones` is not changed.
- JSON example:

```json
{ "id": "west_shores",
  "zones": { },
  "underwater": [
    { "condition": { "underwater": true, "elevation": [-3, -1] },
      "pools": { "day": [["finny", 6], ["bubblet", 8]], "night": [["finny", 6]] } },
    { "condition": { "underwater": true, "elevation": [-20, -4] },
      "pools": { "day": [["abyssal", 20]] } } ] }
```

- Validation (`crates/content/src/lib.rs`): `elevation[0] <= elevation[1]`, both within `min_level..=max_level`, never `ABYSS`; `underwater: true` with `elevation[0] > 0` is a problem ("underwater needs a level of 0 or below"); every creature in an underwater pool exists (like `lib.rs:647`); `underwater: false` with an elevation entirely below 0 is flagged as unreachable. The editor's encounter form adds a three-state "Underwater" selector (Any/Yes/No) and two number fields; the zones panel gets an "Underwater pools" section next to the zone pools.
- Migration: none. No committed record has the new keys; `Default` preserves behaviour; `skip_serializing_if` keeps old files unchanged on re-save. A test loads an old encounter and a spawns record and checks they re-serialise identically.

## Acceptance criteria

1. An old `Encounter` and an old `Spawns` JSON load with `Condition::default()`, and re-serialise byte-identical; an example with the new keys round-trips.
2. `Condition::matches`: `underwater: Some(true)` matches only depth < 0, `Some(false)` only depth 0 or land, `None` both; `elevation` is inclusive at both ends; one test per combination.
3. Validation flags: reversed elevation, below `min_level`, above `max_level`, the Abyss, `underwater: true` with a positive elevation, an unknown creature in an underwater pool.
4. With `around: None` (surface, land) `Spawner::step` produces the same roamers, positions and ids as before for the same seed (the existing two tests pass unchanged apart from the added `None`).
5. With `around: Some(depth -3)` over a swimmable area, within 60 s of simulated time at least one open-water roamer exists and none ever: has Chebyshev distance < 4 or > 12 at spawn, is on the Abyss, on a non-water cell, below its cell's floor, above 0, or more than 4 levels from the player at spawn; and there are never more than 6 alive.
6. Pools: only pools whose condition matches `(true, depth)` feed the spawn (a depth -5 player never spawns the `[-3, -1]` pool), and an empty merged pool spawns nobody.
7. `dim(0..=3)` returns the table's numbers (1.0, 0.55, 0.25, 0.0 for alpha). A roamer 0, 1, 2 and 3 levels away from the player is drawn at those alphas (the browser hook reports each roamer's `elevation`, `offset` and `alpha`), and hidden at 3 (no billboard, no shadow, no light).
8. Changing depth (R/L) re-targets the alpha within 0.3 s and does not remove or respawn roamers within 4 levels; a roamer more than 4 levels away vanishes, and on surfacing every open-water roamer vanishes.
9. `can_battle`: true only at offset 0 and full presence while underwater; false for offsets 1 to 3 and for a fading-in roamer; unchanged (true) on the surface. A dimmed neighbour touched by the walker starts no battle and does not block the step.
10. A battle started from a roamer uses an encounter whose `condition` matches, and the leader is the roamer's creature at its level.
11. `cargo test` passes, and a `tools/` check (modelled on `tools/divecheck.mjs`) dives on a test map, reads the roamer hooks, and checks criteria 5, 7 and 8 in the browser.

## Files to change

- `crates/content/src/model.rs`: `Condition` and `matches`, `Encounter.condition`, `Spawns.underwater`, `UnderwaterPool`; tests for criteria 1 and 2.
- `crates/content/src/lib.rs`: validation (criterion 3) next to `lib.rs:647` and `lib.rs:836`; `crates/content/src/diff.rs` only if it lists encounter fields (not opened).
- `crates/world/src/spawn.rs`: `Roamer.elevation`, `shown`, `Around`, the open-water source, `swimmable` input, cleanup, `underwater`, `dim`, `can_battle`, `Roamer::level_in`; tests for criteria 4 to 9. Existing constructors take `elevation: None`.
- `crates/game/src/mapedit/zones.rs`: `pools()` builds the extra open-water entry from `Spawns.underwater` and the player's depth; `tick` passes `around`; `ground_at` for open-water roamers uses `elevation`; `creature_billboards`, `creature_scene`, `creature_lights` apply `dim`; the hooks.
- `crates/game/src/mapedit/trample.rs`, `sounds.rs`: skip roamers with offset > 0 while underwater.
- `crates/game/src/mapedit.rs`: where `blocked` is cached, add `swimmable`; the editor's encounter form (`crates/game/src/editor.rs`, `mapedit/events.rs:942` list) for the condition fields; the zones panel's "Underwater pools" section.
- `crates/game/src/app.rs` or the battle-gating item's new contact code: calls `can_battle`; `crates/game/src/presets.rs`: `pool` picks by `Condition::matches`.
- `tools/`: a new check modelled on `tools/divecheck.mjs`.
- Docs: `README.md`, `content/README.md` (the condition fields and the dimming rule).

## Uncertainties

- Not run: no build or test was run (no shell); all from reading code at commit fc11d87.
- Finding 6 (no roamer-to-battle code) is from a grep of the names `spawner`/`Roamer`; a battle path through another name (a generic "actor" contact) was not ruled out. `mapedit/events.rs` and `app.rs` were only grepped.
- Model creatures (`creature_scene`) have no alpha or tint path; whether `world::mesh::Scene` can take one was not opened. Decision 3 gives a fallback.
- The 4/12 radius, 6 creatures, 0.55/0.25 alphas and 4-level spawn window are judgement numbers: they fit a 20x12 camera view (`cam` distance not read) and need a visual pass.
- `lib.rs:836` (spawns validation) was only seen by its start; the new rules should follow its pattern.
- No water/shader code was read: the water surface's own alpha at depth (the sibling water-shader card) will change how visible a "hidden" neighbour is.

## Open product questions

1. Should a battle start from a roamer at all in this card? Today none does (finding 6); this note assumes the battle-gating item adds contact/interaction (walk into the creature, or A facing it) for roamers. Recommendation: yes, A facing it or touching it, same elevation only.
2. Is depth 0 "the surface" (not underwater) as decided? The alternative (creatures also at depth 0 when swimming) would need the zone rules to change; recommendation: keep.
3. Opacity numbers (0.55 and 0.25): the author may prefer a darker, bluer look than transparency. Recommendation: ship the table, tune after seeing it.

## As built

Where the code differs from the decisions above (checked in the source):

- `Around` also carries a `swimmable` grid (`WorldMap::swimmable`), and `can_battle` is `Roamer::can_battle(map, level)` with no `underwater` flag: it holds on land too, so a creature on another level can't be battled from below.
- Battle start exists: touch, or A facing it (`roamer_met`, `meet_roamer`), through `Request::Wild`; the wild encounter is picked by `presets::wild_encounter` (condition and listed creature), and none means no battle. Product question 1 was not answered; the recommendation was followed.
- Validation flags an underwater pool whose lowest level is 0 or above (not only above 0), and drops the "`underwater: false` below 0 is unreachable" rule, since dry ground below 0 can be walked.
- Model creatures dim by real transparency (the see-through pass), not the stepped fallback. Alphas 1 / 0.55 / 0.25 / 0 and the 0.3 s fade are as designed.
- There is no encounter form in the editor, only the Zones panel's Underwater section.
- Docs: `README.md` (zones bullet) and `content/README.md` (Creatures underwater).

<!-- checked: fc11d87 | crates/world/src/spawn.rs, crates/game/src/presets.rs, crates/content/src/model.rs, crates/content/src/lib.rs -->

## Recommendations (each a task)

1. Content: `Condition`, `Encounter.condition`, `Spawns.underwater` with the tests of criteria 1 to 3 and an example record in `content/data` (no original creatures there yet, so use a `Spawns` example in a test fixture).
2. World: `Roamer.elevation`/`shown`, `Around`, the open-water source, `dim`, `can_battle`, cleanup, with the tests of criteria 4 to 6 and 9.
3. Game render: apply `dim` in the three draw paths, `trample` and `sounds`, hooks for the check.
4. Game gating: `can_battle` at every roamer-to-battle path, `presets::pool` by condition (criteria 9 and 10).
5. Editor: the encounter form and "Underwater pools" section.
6. Check script and docs (criteria 11).
7. Ask the user question 1 before the gating item starts.
