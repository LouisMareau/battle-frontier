# VFX content model: the types, the checks and the places they touch

Date: 2026-12-16. Card F-254 (VFX data model and validation in the content crate), research item. Builds on `docs/research/vfx-niagara-mapping.md` (the design; its decisions D1 to D18 are cited as D#) and `docs/vfx.md`. Nothing here is built; this note is what the engineers of the four implementation items (types, registration, checks, diff) build from. Code was read at the work folder's tree; its head commit could not be read from here (no shell, and the worktree's git folder is outside the allowed paths), so the stamps carry `1acad16`, the head of `main` named in the environment brief, which is the nearest known commit.

## Question

What exactly must `crates/content` hold for the VFX record format: the Rust types and their file, the module catalogue (stages and typed inputs), the numeric limits, one verbatim message per check, and every place in `lib.rs`, `diff.rs` and the neighbouring crates that a new collection touches? With the user's answers honoured: a second collection `emitters` whose emitters a system's emitter `extends` (one level, a written lane replaces the inherited one whole), the `ribbon` renderer type reserved and refused, an optional emitter `sim` ("cpu" default, "gpu" accepted), nested systems in.

## Answer in one paragraph

Put everything in one new file `crates/content/src/vfx.rs` (beside `module.rs` and `recipe.rs`, re-exported with `pub use vfx::*;`), and give every type a `Vfx` prefix, because `content::Module` and `content::Light` already exist and a bare `Module` would clash. Two records: `VfxSystem` (collection `vfx`) and `VfxEmitter` (collection `emitters`, also the type of an emitter inside a system, so one struct serves both and the lanes are `Option<Vec<_>>` so that "not written" (inherit) and "written empty" (clear) differ). A module is `{ id, module, ..inputs }` with its inputs kept as an ordered `serde_json::Map` and read through a `VfxBind` helper at check time, so unknown inputs survive a round trip and bytes stay stable. The checks are `VfxSystem::problems` and `VfxEmitter::problems` (each message begins with a path in `diff.rs`'s grammar, e.g. `emitters[sparks].particle_update[m3]`), a `nesting_problems` function for cycles and depth, the texture lines in `disk::missing_files`, and a third closure on `Timeline::problems` for `vfx` clips. The limits are 512 particles an emitter, 1024 a system, 3 nested hops, 8 emitters; the full message list is in Findings 6 to 12 and every one is a string the tests assert verbatim. `Clip.params` is a `BTreeMap<String, serde_json::Value>` skipped when empty (two `Clip { .. }` literals in other crates must then take `..Default::default()`), and `sim` is `Option<String>` where absent means "cpu", so an explicit `"cpu"` and a missing field both round-trip as written. Registration touches 10 places in `lib.rs`, the content binary's `format`, the loader-order test and, in the game crate, the browser's `rows()`; `diff.rs` needs no arm for a new collection but needs `short()` and `summary()` changes for readable layout and vector diffs.

## Findings

### A. What exists today (read, not run)

1. **A new collection touches a fixed list, now with exact lines.** In `crates/content/src/lib.rs`: `pub mod`/`pub use` lists (lines 13 to 34), `record!(Fx, "fx")` and its neighbours (line 96 to 98), `COLLECTIONS: [&str; 21]` (lines 100 to 103), the `Content` struct (line 300 for `fx`, 302 and 304 for `modules` and `recipes`), `Content::add` (match arms, lines 435 to 465), `Content::EDITED: [&str; 11]` (line 471), `records_json` (474 to 494), `take_collection` (497 to 517), `remove_file` (521 to 552), `sort` (570 to 592), `space_texts` `all!` list (line 608), `counts` (619 to 650), `validate` (the checks, from line 685; `fx` at 782 to 786, `modules` at 788, `recipes` at 803), `disk::read_space` (loops `COLLECTIONS`, line 1792, so a new name is read from disk with no edit) and `disk::missing_files` (line 1827; `fx` at 1851). Outside the file: `crates/content/src/bin/content.rs` line 51 (`each!` of the `format` command, which already lacks `recipes`, a gap that is not this card's), `crates/content/tests/loader_order.rs` line 16 to 43 (`orders` lists every collection), `crates/game/src/editor.rs` `rows()` lines 40 to 64 (the content browser's rows; it has no `fx` arm either, so an unlisted collection lists its count and no rows), `crates/game/src/keep.rs` line 43 (uses `COLLECTIONS`, no edit) and `crates/game/src/mapedit/review.rs` `pane_of` lines 418 to 428 (an unlisted collection returns `None`, which is fine until the editor card). <!-- checked: 1acad16 | crates/content/src/lib.rs, crates/content/src/bin/content.rs, crates/content/tests/loader_order.rs, crates/game/src/editor.rs, crates/game/src/keep.rs, crates/game/src/mapedit/review.rs -->

2. **The check is `Content::validate()`, a flat `Vec<String>`, with no warning channel.** It starts from `self.problems`, defines `need(ok, what)` that pushes `what` when `!ok`, and each record kind prefixes its own messages (`fx/{id}: {p}`, `modules/{id}: {p}`, `recipes/{id}: {p}`). `Fx::problems`, `Module::problems(&self, known: &dyn Fn(&str) -> bool)` and `Recipe::problems` return `Vec<String>` without the `collection/id: ` prefix and are called from `validate`; closures stand in for lookups of other collections. The `content check` tool prints `validate()` plus `disk::missing_files`, `check_chunks` and `check_stale_modules`. There is therefore no way to say "warning" in the check; a stale `layout` key (design D13/rec. 2 said "a warning") cannot be one, see Uncertainty 3. <!-- checked: 1acad16 | crates/content/src/lib.rs, crates/content/src/model.rs, crates/content/src/module.rs, crates/content/src/recipe.rs, crates/content/src/bin/content.rs -->

3. **Messages are short prose with quoted values and a rule after the colon,** for example `{} frames a second: over 0, up to 60`, `mesh {i}: shape "{}": {FX_SHAPES.join(", ")}`, `clip {i} ({kind} {what}): no such fx record`, `weight {}: 1 to {MAX} (MAX_WEIGHT)`. The new messages below copy that style: the thing, then the quoted value, then what is allowed. <!-- checked: 1acad16 | crates/content/src/model.rs, crates/content/src/module.rs -->

4. **`Clip` is built by struct literal in two other crates, and its kind list is read by the editor's menu.** `Clip { kind, who, at, seconds, what, value, count }` (`model.rs` lines 311 to 330; `#[serde(default)]`, `seconds`, `value`, `count` skipped when default via a file-private `is_default`) is written out in full at `crates/world/src/timeline.rs` line 137 (a test helper) and `crates/game/src/mapedit/timeline.rs` line 882, so adding a field breaks both until they take `..Default::default()`. `CLIP_KINDS: [&str; 6]` is read by `Timeline::problems` (line 346) and by the clip kind menu at `mapedit/timeline.rs` line 745; no test asserts the kind-list message text (searched `tests/`, `tools/`, `.github/` for "animation, motion": none). `Timeline::problems(&self, fx: &dyn Fn(&str) -> bool)` has one caller, `lib.rs` line 778. <!-- checked: 1acad16 | crates/content/src/model.rs, crates/world/src/timeline.rs, crates/game/src/mapedit/timeline.rs, crates/content/src/lib.rs -->

5. **Every record struct uses `#[serde(default)]` and none uses `deny_unknown_fields`** (design finding 4, re-confirmed by the `Clip`, `Fx`, `FxMesh` and `Light` derives read here), so an old build reads a record with extra fields and the new types may add optional fields freely. The shared name clashes in the crate are `Module` (the WFC piece, `module.rs`), `Light` (the prop light, `model.rs` line 1907) and `Recipe`; `FX_SHAPES` is `["billboard", "quad", "sphere", "dome", "ring"]`. `serde_json` has `preserve_order` workspace-wide (`Cargo.toml`), so a flattened `serde_json::Map` keeps the file's key order. `to_text` (`lib.rs` lines 196 to 265) puts a list of scalars or of pairs on one line up to 100 characters. <!-- checked: 1acad16 | Cargo.toml, crates/content/src/model.rs, crates/content/src/lib.rs -->

### B. The types (file `crates/content/src/vfx.rs`)

All derive `Clone, Debug, Default (where the default is meaningful), PartialEq, Serialize, Deserialize` and carry `#[serde(default)]`; optional fields use `skip_serializing_if` so an example record reads and writes the same bytes. Field order below is the order written. The `Vfx` prefix is mandatory (Finding 5).

6. **Records.**

```rust
pub const VFX_MAX_EMITTERS: usize = 8;            // per system
pub const VFX_MAX_PARTICLES_EMITTER: u32 = 512;   // D17
pub const VFX_MAX_PARTICLES_SYSTEM: u32 = 1024;   // D17, summed over a system's resolved emitters
pub const VFX_MAX_NESTING: usize = 3;             // spawn_system hops from a system (D1, vfx.md)
pub const VFX_MAX_SECONDS: f64 = 60.0;            // as Timeline
pub const VFX_SIM_MODES: [&str; 2] = ["cpu", "gpu"];
pub const VFX_BLENDS: [&str; 3] = ["alpha", "additive", "cutout"];
pub const VFX_FACINGS: [&str; 4] = ["camera", "upright", "velocity", "ground"];
pub const VFX_PIXEL_STYLES: [&str; 3] = ["auto", "smooth", "dither"];
pub const VFX_RENDERERS: [&str; 3] = ["sprite", "mesh", "light"];   // "ribbon" is reserved, see VFX_RESERVED
pub const VFX_RESERVED: [&str; 1] = ["ribbon"];
pub const VFX_TYPES: [&str; 7] = ["float", "int", "bool", "vec2", "vec3", "color", "enum"];

/// collection "vfx", file content/data/vfx/<id>.json
pub struct VfxSystem {
    pub id: String,
    pub name: String,
    pub duration: f64,                                  // seconds; 0 = until stopped (a loop) or the clip's own
    #[serde(rename = "loop", skip_serializing_if = "is_default")]
    pub looping: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub seed: u64,
    #[serde(skip_serializing_if = "is_default")]
    pub bounds: VfxBounds,
    pub user: BTreeMap<String, VfxParam>,               // sorted by name: stable bytes
    #[serde(skip_serializing_if = "is_default")]
    pub scalability: VfxScalability,
    pub spawn: Vec<VfxModule>,                          // the system stage
    pub update: Vec<VfxModule>,
    pub emitters: Vec<VfxEmitter>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layout: BTreeMap<String, [i32; 2]>,             // node key -> grid units, see 13
}

/// collection "emitters", file content/data/emitters/<id>.json; also an element of VfxSystem.emitters
pub struct VfxEmitter {
    pub id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extends: String,                                // "" = none; id of an `emitters` record
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_particles: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sim: Option<String>,                            // None = "cpu"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scalability: Option<VfxScalability>,
    #[serde(skip_serializing_if = "Option::is_none")] pub spawn: Option<Vec<VfxModule>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub update: Option<Vec<VfxModule>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub particle_spawn: Option<Vec<VfxModule>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub particle_update: Option<Vec<VfxModule>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub on: Option<Vec<VfxHandler>>,
    #[serde(skip_serializing_if = "Option::is_none")] pub renderers: Option<Vec<VfxRenderer>>,
}
impl VfxEmitter {
    pub fn sim(&self) -> &str;                                 // "cpu" when None
    pub fn resolved(&self, shared: &VfxEmitter) -> VfxEmitter; // see rule below; extends cleared
    pub fn is_extending(&self) -> bool;                        // !extends.is_empty()
}
```

   **The override rule, pinned** (vfx.md "The record"): `resolved` starts from the shared emitter and, for every field the system's emitter *writes* (`Some(_)`, or non-empty for `name`), takes the system's value; a written list **replaces the inherited list whole**, including `Some(vec![])` which clears it; `id` is the system's, `extends` is cleared in the result, `max_particles` and `sim` and `scalability` follow the same written-wins rule. After resolving, an emitter that is not extending resolves to itself with `None` read as empty lists, `max_particles` 0, `sim` "cpu". A `serde` round trip of a record that extends keeps `None` as absent (no `"spawn": []` is invented). The test that pins it: the `ember_sparks` / `sparks` pair of `docs/vfx.md` resolves to the shared `spawn`, `particle_spawn` and `renderers`, `max_particles` 32, and a `particle_update` of exactly three modules (gravity, drag, scale_by_age), and a second emitter with `"particle_update": []` resolves to zero update modules.

7. **Pieces of a system.**

```rust
pub struct VfxBounds { pub centre: [f64; 3], pub extent: [f64; 3] }       // default: centre 0, extent [1,1,1]
pub struct VfxScalability {
    pub max_distance: f64,                                   // cells from the camera's target; 0 = no limit
    #[serde(skip_serializing_if = "is_default")] pub spawn_scale: VfxSpawnScale,
}
pub struct VfxSpawnScale { pub low: f64, pub medium: f64, pub high: f64 } // default 1, 1, 1; each 0 to 1 (D17)

pub struct VfxParam {                                        // one user parameter
    #[serde(rename = "type")] pub ty: String,                // one of VFX_TYPES
    pub default: serde_json::Value,                          // typed by `ty`
    #[serde(skip_serializing_if = "Option::is_none")] pub min: Option<f64>,   // float, int
    #[serde(skip_serializing_if = "Option::is_none")] pub max: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]   pub values: Vec<String>, // enum
}

pub struct VfxModule {
    #[serde(skip_serializing_if = "String::is_empty")] pub id: String,   // node id; "" = not given
    pub module: String,                                                   // a VFX_CATALOGUE name
    #[serde(flatten)] pub inputs: serde_json::Map<String, serde_json::Value>,   // every other key, in file order
}

pub struct VfxHandler {
    #[serde(skip_serializing_if = "String::is_empty")] pub id: String,
    pub event: String,
    #[serde(skip_serializing_if = "String::is_empty")] pub from: String,  // emitter id; "" = any emitter of the system
    #[serde(rename = "do")] pub actions: Vec<VfxAction>,
}
pub struct VfxAction {
    pub action: String,                                       // "spawn_system" is the only one
    pub system: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,          // bindings, see VfxBind
}

pub struct VfxRenderer {
    #[serde(skip_serializing_if = "String::is_empty")] pub id: String,
    #[serde(rename = "type")] pub ty: String,                 // sprite, mesh, light; ribbon reserved
    // sprite and mesh
    pub texture: String,                                      // a PNG under assets/ (the flipbook's sheet when `flipbook` is set)
    pub flipbook: Option<VfxFlipbook>,
    pub blend: String,                                        // "" = additive for sprite/mesh lights ignore it
    pub glow: f64,                                            // 0 to 4
    pub lit: Option<bool>,                                    // None = by blend (D9)
    pub pixelated: bool,
    pub facing: String,                                       // "" = camera
    pub soft: f64,
    pub pixel_style: String,                                  // "" = "auto"
    pub shape: String,                                        // mesh only, one of FX_SHAPES
    // light (the prop Light's fields, bindable; numbers and colours may be bindings)
    pub kind: String,                                         // "point" only in the first cut
    pub color: Option<serde_json::Value>,
    pub intensity: Option<serde_json::Value>,
    pub range: Option<serde_json::Value>,
    pub night_only: bool,
    #[serde(flatten)] pub extra: serde_json::Map<String, serde_json::Value>,  // keeps a reserved ribbon's width, length, size... unread
}
pub struct VfxFlipbook { pub columns: u8, pub frames: u8, pub fps: f64, pub mode: String }  // default 4, 8, 12.0, "by_age"
```

   Every `VfxRenderer` field except `ty` is skipped when empty/default/None (the file-private `is_default`). `size` on the `fireball` example's sprite renderer is *not* a field here: it is an unknown key and rides in `extra` (the design lists no `size` field for sprites: a sprite's size comes from `initial_size`; the engineer of item 2 should raise it with the author if the example is meant literally, Uncertainty 4). `extra` also means the check never refuses an unknown renderer key, only a reserved or unknown `type`.

8. **Bindings are read, not stored.** A module's inputs and a renderer's bindable values stay `serde_json::Value` so the file's bytes survive; `VfxBind::read(&Value) -> Result<VfxBind, String>` interprets one:

```rust
pub enum VfxBind {
    Const(serde_json::Value),            // bare JSON: 0.4, [0,1,0], "#ffd59a", true, "cone"
    User(String),                        // {"user": "Colour"}
    Range([f64; 2]),                     // {"range": [a, b]}  (float or int only)
    Curve(Vec<[f64; 2]>),                // {"curve": [[age, value], ...]}
    Attr(String),                        // {"attr": "Particle.Age"}   (also "User.Count", the fireflies example)
}
```

   A one-key object is a binding; any other object, or a one-key object with another key, is `Err("a binding is one of user, range, curve or attr")`. A bare list `[[0,1],[1,0]]` for a module input whose catalogue type is `curve` (`scale_by_age.curve`, as in the examples) is a `Const` list of points, read through `VfxBind::points`. `{"attr": "User.X"}` and `{"user": "X"}` mean the same and both are checked against the user table. Because the types of a `Const` come from its JSON shape, the const rules are: `float` = any number, `int` = a number with no fraction, `bool`, `vec2` = two numbers, `vec3` = three, `color` = `"#rrggbb"` or `"#rrggbbaa"` or four numbers (linear RGBA, may exceed 1; the only way to write an HDR colour), `enum` = a string of the input's allowed names. A float pin also takes an int const (widening); nothing else coerces. A `Range` is `float` (an `int` pin takes it only when both ends are whole). A `Curve` is `float`. An `Attr`'s type is from the attribute table (Finding 10).

9. **`Clip.params` and `Timeline`.** `pub params: BTreeMap<String, serde_json::Value>` on `Clip`, last field, `#[serde(skip_serializing_if = "BTreeMap::is_empty")]`; `Clip::default` gets `params: BTreeMap::new()`; the literals at `world/src/timeline.rs` 137 and `game/src/mapedit/timeline.rs` 882 become `Clip { kind: .., ..Default::default() }`. `CLIP_KINDS` becomes `[&str; 7]` with `"vfx"` appended **last** (the editor menu keeps its order). The `Clip` doc comment gains `"vfx" (a vfx system, anchored on who; params: its user parameters)`. `Timeline::problems(&self, fx: &dyn Fn(&str) -> bool, vfx: &dyn Fn(&str) -> Option<BTreeMap<String, VfxParam>>)`: the closure returns a clone of the system's `user` table (small) or `None` when there is no such system; this keeps lifetimes out of the closure type. One caller changes (`lib.rs` line 778). Recommendation: **`params` lives on `Clip`, not on a side table**, because the clip is the only thing that plays a system in the first cut, the design (D3) already says so, and a clip with `params` and kind other than `vfx` is refused by a message below. **`sim`**: `Option<String>`, absent means `"cpu"` (the accessor `VfxEmitter::sim()`), skipped when `None`; this keeps a file with no `sim` byte-identical and a file that writes `"sim": "cpu"` byte-identical too, which a `String` defaulting to `"cpu"` and skipped when equal would not (it would silently drop the written value on the next save). The check accepts exactly `"cpu"` and `"gpu"`; `"gpu"` still plays on the CPU path until F-259 (design: the CPU step is the reference), and which emitters may take it (no events, no light) is F-259's rule, not this check's. <!-- checked: 1acad16 | crates/content/src/model.rs, crates/world/src/timeline.rs, crates/game/src/mapedit/timeline.rs -->

10. **Attributes, by namespace and type** (the table `VfxBind::Attr` and the check read; the first rows are named in `docs/vfx.md`, the rest are proposals for the engineer to confirm by tests):

| Name | Type | Readable in |
|---|---|---|
| `Engine.Age` (seconds since the system started), `Engine.Hours`, `Engine.Quality` (the Options scale 0.25/0.5/1) | float | everywhere |
| `Engine.Night` | bool | everywhere |
| `Engine.Owner.Position`, `Engine.Target` | vec3 | everywhere |
| `System.Age` | float | every stage |
| `Emitter.Age`, `Emitter.Alive` (count) | float, int | emitter lanes and below |
| `Particle.Age`, `Particle.NormalizedAge`, `Particle.Lifetime`, `Particle.Size` | float | `particle_spawn`, `particle_update` |
| `Particle.Position`, `Particle.Velocity` | vec3 | `particle_spawn`, `particle_update` |
| `Particle.Color` | color | `particle_spawn`, `particle_update` |
| `User.<Name>` | the user parameter's type | everywhere |

   `Engine.` is read-only; no module writes an attribute in the first catalogue, so there is no write check yet. A `Particle.*` read outside the two particle lanes (and in a renderer) is refused; a renderer reads `User.` and `Engine.` only (per-particle values reach a renderer through the modules, not by name).

### C. The module catalogue

11. **The first catalogue** (`pub const VFX_CATALOGUE: &[VfxModuleDef]`, one def per module: `name`, allowed lanes, `inputs: &[(&str, VfxType, default)]`). Lanes: `E.spawn`, `E.update` (emitter stage), `PS` = `particle_spawn`, `PU` = `particle_update`. The system stage (`VfxSystem.spawn` and `.update`) takes **no module in the first catalogue**; the lanes exist in the record for later, and a module in them is refused with the stage message. "ex" marks inputs and values seen in a worked example of `docs/vfx.md` or `vfx-niagara-mapping.md` D4; "prop." marks inputs the examples do not show, proposed here for the engineer to keep or trim (the catalogue names are the design's; the inputs of a prop. module are the engineer's call and each needs one test).

| Module | Lanes | Inputs (type, default) | Source |
|---|---|---|---|
| `spawn_burst` | E.spawn | `count` int (1), `at` float seconds (0) | ex |
| `spawn_rate` | E.update | `per_second` float (10), `while` bool (true) | ex |
| `initial_position` | PS | `shape` enum point, sphere, box, disc, cone (point); `radius` float (0); `size` vec3 (box edge lengths, [1,1,1]); `offset` vec3 ([0,0,0]) | ex (sphere, box, point); disc, cone, `size` default prop. |
| `initial_velocity` | PS | `shape` enum cone, direction, sphere (cone); `axis` vec3 ([0,1,0]); `angle` float degrees (30); `speed` float (1); `toward` attr name string (none, "Engine.Target" in `fireball`) | ex |
| `initial_lifetime` | PS | `seconds` float (1) | ex |
| `initial_size` | PS | `size` float (0.1); `scale` float (1) | ex |
| `initial_color` | PS | `color` color (white) | ex |
| `initial_rotation` | PS | `angle` float degrees (0); `spin` float degrees a second (0) | prop. |
| `gravity` | PU | `accel` float cells a second squared (-9.8; a negative pulls down, as the example's -4.0) | ex |
| `drag` | PU | `amount` float (0) | ex |
| `curl_noise` | PU | `strength` float (0.5); `frequency` float (0.5) | ex |
| `wind` | PU | `strength` float (1) (reads the world's wind direction) | prop. |
| `attractor` | PU | `at` vec3 ([0,0,0]); `strength` float (1); `radius` float (2) | prop. |
| `scale_by_age` | PU | `curve` curve over age (a bare list of `[age, value]`, as the example writes it; default `[[0,1],[1,1]]`) | ex |
| `colour_by_age` | PU | `color` color (none = keep); `alpha` float or `{"curve": ...}` | ex (alpha) |
| `kill_below_ground` | PU | `height` float (0) | prop. |
| `ground_bounce` | PU | `restitution` float (0.5) | prop. |
| `emit_on_death` | PS, PU | `event` string (required) | ex (in `PS`) |
| `emit_on_collision` | PS, PU | `event` string (required) | prop. |

   Notes: (a) `D13` says `spawn_rate` stands in emitter `update` and `spawn_burst` in emitter `spawn`; the examples agree, so the table does. (b) `fireball` puts `emit_on_death` in `particle_spawn`, while `D13` puts forces in `particle_update`; both lanes are allowed for the two event modules, the one place a module has two. (c) The spelling is `colour_by_age` (British) in the design and `color` (American) in input names and the renderer fields; the catalogue keeps both as written in the design, and the unknown-module message lists the names so a typo is easy to see. (d) The `curve` input of `scale_by_age` is the one case where a bare value is a list of pairs and the `{"curve": ...}` binding is the same list under a key; both are accepted for any float input, and the check reads a bare pair list only for an input whose catalogue type is `curve`. <!-- checked: 1acad16 | docs/vfx.md, docs/research/vfx-niagara-mapping.md -->

### D. The limits

12. **Numbers, and where each comes from.** Fixed by the design: `max_particles` ≤ 512 an emitter and ≤ 1024 summed over a system (D17); nesting ≤ 3 `spawn_system` hops from a system, so a chain `a → b → c → d` is allowed and `a → b → c → d → e` is refused (D1 and the card's "depth 4" test); `duration` 0 to 60 s (a `Timeline` is 0 to 60, `model.rs` line 341). Runtime-only, **not** in the check (F-255): 4096 particles a frame, 16 live instances, 256 events a step. Proposed here, so the engineers can adjust them with a reason: at most 8 emitters a system; at most 32 modules a lane; at most 16 points on a curve; at most 32 user parameters; `glow` 0 to 4 (the content scale of `Look` and `Layer`, `model.rs` lines 1310 and 1365); `soft` 0 to 4 cells; flipbook `frames` 1 to 64 and `fps` over 0 up to 60 (as `Fx::problems`); `bounds.extent` over 0 on every side; `scalability.max_distance` 0 or more (0 none); each `spawn_scale` 0 to 1.

### E. The messages (verbatim)

   `{p}` is the path, `diff.rs`'s grammar: `emitters[sparks]` (keyed by `id` when the list item has one, else `[0]` by place), then `.particle_spawn[m3]` or `.particle_spawn[1]`, then optionally `.speed` (an input). A system's own lists use `spawn[..]`, `update[..]`, `user.Colour`, `bounds`, `scalability`. Each message below is what `problems()` returns; `validate()` prefixes `vfx/{id}: ` or `emitters/{id}: `. `{names}` is the catalogue's names joined with ", ". Where a check was asked for by the card, its item says so in brackets. Messages that apply to a shared emitter (collection `emitters`) are the same strings with the path starting at the record (no `emitters[..]` segment).

13. **Per record: identity, lists and the user table** (`VfxSystem::problems`, `VfxEmitter::problems`).

| Check | Message |
|---|---|
| id not a slug | `its id must be lowercase letters, digits and _` |
| duration out of range | `duration {d} s: 0 to 60` |
| no emitter | `no emitters: a system needs at least one` |
| too many emitters | `{n} emitters: 8 at most` |
| emitter without id / twice | `emitters[{i}]: no id` / `emitters[{id}]: id twice` |
| node id used twice (modules, renderers, handlers and emitters share one namespace in a system) | `{p}: id "{id}" twice (an id names one node in a system)` |
| particle cap per emitter [card] | `{p}: max_particles {n}: 512 at most` |
| particle cap per system [card] | `max_particles add up to {n} over its emitters: 1024 at most` |
| bounds | `bounds: extent {e:?}: over 0 on every side` |
| scalability distance / scale | `scalability: max_distance {d}: 0 (no limit) or more` / `scalability: spawn_scale {level} {v}: 0 to 1` |
| user parameter name | `user.{n}: a name starts with a letter and has letters, digits and _` |
| user parameter type | `user.{n}: type "{t}": {VFX_TYPES.join(", ")}` |
| default of the wrong type | `user.{n}: default {v} is not a {type}` |
| min over max / default outside | `user.{n}: min {a} is over max {b}` / `user.{n}: default {v} is outside {a} to {b}` |
| enum without values / default not in them | `user.{n}: an enum needs values` / `user.{n}: default "{v}" is not one of {values}` |
| more than 32 user parameters | `{n} user parameters: 32 at most` |
| lane too long / curve too long | `{p}: {n} modules: 32 at most` / `{p}: curve of {n} points: 16 at most` |

14. **Per record: modules, inputs, parameters and types** (the card's "unknown module or parameter" and "type mismatch between a pin and a parameter").

| Check | Message |
|---|---|
| module not in the catalogue [card] | `{p}: module "{m}", no such module ({names})` |
| module in a lane it doesn't stand in | `{p}: module "{m}" doesn't stand in {lane} (it goes in {lanes})`, where `{lane}` is the lane's JSON name (`spawn`, `update`, `particle_spawn`, `particle_update`) and `{lanes}` is the catalogue's list joined with " or "; a system-stage lane says `(the system's lanes take no module yet)` instead |
| input not on the module | `{p}: "{m}" has no input "{k}" ({inputs})` |
| required input missing (`event` on the two `emit_on_*`) | `{p}: "{m}" needs "{k}"` |
| unknown binding object | `{p}.{k}: a binding is one of user, range, curve or attr` |
| user parameter not declared [card] | `{p}.{k}: user parameter "{name}", the system has no such parameter ({declared})` where `{declared}` is the table's names joined with ", " or the words `it has none` |
| attribute unknown | `{p}.{k}: attribute "{a}", no such attribute` |
| attribute not readable here | `{p}.{k}: "{a}" can't be read in {lane}` |
| type mismatch [card] | `{p}.{k}: a {want} is needed, got {got}` with `{got}` one of `a float`, `an int`, `a bool`, `a vec2`, `a vec3`, `a color`, `a range`, `a curve`, `an enum name`, or `User.{Name} (a {type})`, `{attr} (a {type})` |
| enum value unknown | `{p}.{k}: "{v}": {allowed}` |
| number outside a module's range | `{p}.{k}: {v}: {lo} to {hi}` |
| range inverted | `{p}.{k}: range [{a}, {b}]: the first can't be over the second` |
| curve malformed | `{p}.{k}: curve: 2 or more points, ages from 0 to 1 in order` |
| spawn_burst count over the emitter's cap | `{p}: a burst of {n}, over max_particles {m}` |

   Which `{lo} to {hi}` the module inputs carry is for the engineer to put in the catalogue table; the message form is fixed.

15. **Per record: renderers [card: ribbon refused, missing sheet is in 20].**

| Check | Message |
|---|---|
| ribbon (reserved) [card] | `{p}: type "ribbon" isn't built yet: ribbons come later (use sprite or mesh)` |
| unknown type | `{p}: type "{t}": sprite, mesh or light (ribbon isn't built yet)` |
| no texture (sprite, mesh) | `{p}: no texture` |
| blend | `{p}: blend "{b}": alpha, additive or cutout` |
| facing / pixel_style | `{p}: facing "{f}": camera, upright, velocity or ground` / `{p}: pixel_style "{s}": auto, smooth or dither` |
| glow / soft | `{p}: glow {g}: 0 to 4` / `{p}: soft {s}: 0 to 4 cells` |
| mesh shape | `{p}: shape "{s}": billboard, quad, sphere, dome, ring` (the `FX_SHAPES` list) |
| flipbook columns / frames / fps / mode | `{p}: flipbook: {n} columns: 1 or more` / `{p}: flipbook: {n} frames: 1 to 64` / `{p}: flipbook: {f} frames a second: over 0, up to 60` / `{p}: flipbook: mode "{m}": by_age or loop` |
| light kind | `{p}: kind "{k}": point (a particle light is a point light)` |
| light value of the wrong type | the type-mismatch line above, with `{k}` = `color`, `intensity` or `range` |
| light value not positive | `{p}.{k}: {v}: over 0` for `range`; `{p}.intensity: {v}: 0 or more` |

16. **Per record: events, handlers and nested systems.**

| Check | Message |
|---|---|
| event with no handler [card] | `{p}: raises event "{ev}", and no handler in this system listens for it` |
| handler for an event nothing raises | `{p}: handles event "{ev}", which no module raises` |
| handler `from` names no emitter | `{p}: from "{e}", no such emitter in this system` |
| handler with no actions / no event | `{p}: no actions` / `{p}: no event` |
| unknown action | `{p}: action "{a}": spawn_system` |
| spawn_system with no system | `{p}: spawn_system names no system` |
| nested system missing [card] | `{p}: spawns "{s}", no such system` |
| `params` key not a user parameter of the nested system | `{p}.params: "{k}": the system "{s}" has no such user parameter` |
| `params` value of the wrong type | the type-mismatch line, with `{k}` = `params.{name}` and `{want}` the nested parameter's type; `User.` bindings are looked up in the *parent's* table |

   An event is "raised" by an `emit_on_death` or `emit_on_collision` module in any lane of any resolved emitter of the system and "handled" by a handler in the `on` of any resolved emitter of the system (`from` narrows which emitter's events). Events do not cross system boundaries. `spawn_system` is the only action.

17. **Per record: extends and sim** (the user's answers).

| Check | Message |
|---|---|
| extends names no shared emitter | `{p}: extends "{x}", no such shared emitter (content/data/emitters/)` |
| extends a shared emitter that itself extends | `{p}: extends "{x}", which itself extends "{y}": one level only` |
| a shared emitter that extends something (in the `emitters` record itself) | `extends "{x}": a shared emitter doesn't extend another (one level only)` |
| an extends cycle (a shared emitter reaching itself, including itself) | `extends loops back: {a} -> {b} -> {a}` (reported on each shared emitter in the loop, starting with that one) |
| shared emitter binds `User.{Name}` and the extending system doesn't declare it | `{p}: extends "{x}", which binds User.{Name}, and this system has no such user parameter` |
| the same, declared with another type | the type-mismatch line on the resolved lane, path in the system |
| sim | `{p}: sim "{s}": cpu or gpu` |
| `sim: "gpu"` on an emitter that isn't cosmetic (added by F-259) | `{p}: module "{m}" needs the CPU ({why}): sim "gpu" is for cosmetic emitters`, `{why}` being `it raises an event`, `it meets the ground` or `the GPU doesn't run it yet`; `{p}: a {type} renderer needs the CPU (it lights the world)`, or `(the GPU doesn't draw it yet)` for a reserved type, and `{p}: a handler needs the CPU (it handles events)`, each with the same `: sim "gpu" is for cosmetic emitters` after it |

   The extends cycle check is subsumed by the one-level rule for any chain, but it gets its own message because the user asked for a cycle check and because `a extends a` and `a extends b extends a` otherwise read as a plain "one level only" error. Test order: loop first, then chain. Own-record checks of a shared emitter skip every `User.` lookup (it has no table), and `VfxSystem::problems` re-checks the *resolved* emitter's lanes against the system's table, so a shared emitter's modules are checked where they are used, in the paths of the system.

18. **Across records** (`Content::validate`, plus `disk::missing_files`).

| Check | Message (with the `validate` prefix) |
|---|---|
| nested systems loop [card] | `vfx/{a}: emitters[{e}].on[{h}].do[{i}]: nested systems loop back on themselves: {a} -> {b} -> {a}`; reported on every system of the loop, each starting with itself |
| nesting too deep [card] | `vfx/{a}: nested systems go {n} deep ({a} -> {b} -> {c} -> {d} -> {e}): 3 at most`, reported only on a system whose own longest chain is over 3 |
| a clip names no system [card] | `moves/{id}: timeline: clip {i} (vfx {what}): no such vfx system` |
| a clip's `params` key not declared | `moves/{id}: timeline: clip {i} (vfx {what}): parameter "{k}": the system has no such user parameter` |
| a clip's `params` value of the wrong type | `moves/{id}: timeline: clip {i} (vfx {what}): parameter "{k}": {v} is not a {type}` (a clip's value is a constant, no bindings) |
| `params` on another kind of clip | `moves/{id}: timeline: clip {i} ({kind} {what}): params on a {kind} clip: only a vfx clip has them` |
| a flipbook sheet or a texture file isn't there [card] | `vfx/{id} emitters[{e}] renderers[{r}]: its texture content/assets/fx/glow.png isn't there` (`disk::missing_files`, same `look` helper and wording as props and fx; `what` is `"flipbook sheet"` when the renderer has a `flipbook`, else `"texture"`); a shared emitter says `emitters/{id} renderers[{r}]: ...` |

   Existing text is untouched: `clip {i} ({kind} {what}): no such fx record` stays for `fx`; the generic "no such one" stays for the rest; the list in `kind "x": ...` gains `, vfx` at the end. The textures of an *inherited* renderer are checked on the shared emitter's own record, once, not again under each system that extends it. The three committed worked examples name `fx/glow.png`, which is **not** in `content/assets` (no `glow*` file there), so the content card's tests must build their files in a temp folder or add a test texture, never read the committed assets.

### F. Registration and the neighbours

19. **Where the two collections go (exact list for the registration item).**

   In `crates/content/src/lib.rs`: (1) `pub mod vfx;` and `pub use vfx::*;`; (2) `record!(VfxSystem, "vfx");` and `record!(VfxEmitter, "emitters");` after `recipes`; (3) `COLLECTIONS: [&str; 23]` with `"vfx", "emitters"` appended after `"recipes"` (a later tool that lists them keeps the existing order); (4) `Content` fields `pub vfx: Collection<VfxSystem>` and `pub emitters: Collection<VfxEmitter>`; (5) `Content::add` arms `"vfx" => go!(vfx)` and `"emitters" => go!(emitters)`; (6) `remove_file` the same two; (7) `sort`: `self.vfx.sort_by_key(|s| s.id.clone())`, same for emitters; (8) the `all!(...)` list in `space_texts`; (9) `counts`: `count!(vfx, "vfx")` and `count!(emitters, "emitters")`; (10) `validate`: after the `fx` loop, the `emitters` then `vfx` loops (a shared emitter's own problems, then each system with the closures: `|id| self.emitters.get(id).cloned()` and `|id| self.vfx.contains(id)`), the `nesting_problems` call, and the `Timeline` call with the new closure `|id| self.vfx.get(id).map(|s| s.user.clone())`; (11) `disk::missing_files`: a loop over `content.vfx` and `content.emitters` entries after the `fx` one. Also: (12) `EDITED` (`[&str; 13]`), `records_json` and `take_collection` get `"vfx"` and `"emitters"` **in the diff item**, not the registration item, because they exist for the review, and a collection in `EDITED` is diffed by `Review::between` with no further wiring (Finding 21); (13) `crates/content/src/bin/content.rs` line 51: add `vfx, emitters` to the `format` command's `each!` (`recipes` is missing there already; leave it, mention it to the author); (14) `crates/content/tests/loader_order.rs`: `ids(&c.vfx), ids(&c.emitters)` in `orders` (the test then proves disk and bundle load them in the same id order); (15) `crates/game/src/editor.rs` `rows()`: two arms, `"vfx" => rows_of(&content.vfx)` and `"emitters" => rows_of(&content.emitters)`; optional for this card (it is the game crate, and `fx` and `moves`' siblings are also unlisted there), but without it the browser shows the two names with a count and an empty list. `review::pane_of` stays unchanged (the editor card adds `Pane::Vfx`). `keep.rs` and `disk::read_space` and `write_bundle` need no edit: they iterate `COLLECTIONS`.
   <!-- checked: 1acad16 | crates/content/src/lib.rs, crates/content/src/bin/content.rs, crates/content/tests/loader_order.rs, crates/game/src/editor.rs, crates/game/src/keep.rs, crates/game/src/mapedit/review.rs -->

20. **Bundles and `temporary/` need no new code beyond Finding 19.** `from_bundles`/`add_bundle` call `Content::add` per file path, so a bundle with `vfx/x.json` loads once the arm exists; `disk::load` reads `temporary/` then `content/` through `read_space` over `COLLECTIONS` and the game's own record wins by id (`Collection::insert` with `Space`); `Content::sort` makes the order by id so `loader_order.rs` passes. A record with the wrong id for its file name is refused by `parse` (`lib.rs` line 417) before any new check. <!-- checked: 1acad16 | crates/content/src/lib.rs -->

21. **`diff.rs` is generic; two small changes make a system readable** (design findings 27 and 28, re-read here). `fields()` walks any JSON: objects field by field, lists whose items all have a unique non-empty `id` (else `name`) keyed by it, plain scalar lists as one change, other lists by place with `[+] n more` and `[-] n fewer`; `Place` parses `content/data/<collection>/<id>.json` for any collection (`diff.rs` line 96); `Review::between` diffs only `Content::EDITED` (line 302). Consequences for the diff item: (a) adding `"vfx"` and `"emitters"` to `EDITED`, `records_json` and `take_collection` is the whole registration; (b) `keys_of` tries `id` then `name` only, so a module list *without* ids falls back to by-place and an insert mid-lane shows as a cascade; the editor writes ids, hand-written files may not, and the diff item should add a test of each; do **not** add `module` as a key (two `gravity` modules would collide and fall back anyway); (c) `short()` prints a list as `[3 items]`, so `layout.sparks.m3: [12, 4] -> [14, 4]` would read `[2 items] -> [2 items]` and a curve change would read the same: change `short()` to print a list of at most 6 scalars inline (`[0, 0.8, 0.5]`) and keep `[n items]` for longer lists and any list that holds an object or list (a curve `[[0,1],[1,0]]` is a list of lists and prints `[2 items]` unless it is also inlined: the design's expected line `curve [1, 0] -> [1, 0.2]` shows a point is a path segment, which `walk` gives only when the list is walked by place, which it is: the curve list holds lists, not scalars, so it falls to "items by place" and a changed point prints as `curve[1]: [1, 0] -> [1, 0.2]`); (d) `Review::summary` folds the changes whose path starts `layout.` into one line, `layout: {n} node(s) moved`; (e) the tests listed in Recommendation 6. <!-- checked: 1acad16 | crates/content/src/diff.rs -->

22. **`layout` keys and the node-id namespace** (this changes wording of the design, D13: "keyed by node ids"). Emitters extending the same shared emitter inherit the *same* module ids (`m1`), so a bare node id in the system's one `layout` map would collide between two emitters. Recommendation: the key is the node's path from the system, `"<emitter id>"` for an emitter's box, `"<emitter id>.<node id>"` for a node inside it (module, renderer or handler), `"System.<node id>"` for a system-stage module and `"User.<Name>"` for a parameter node; `System` and `User` start with a capital, so they cannot meet a slug emitter id. The id *uniqueness* check stays per resolved emitter (the "id twice" line in 13 reads: within one system's own written lists, and inherited ids are only unique within their shared emitter). The diff then shows `layout.sparks.m3` and the summary fold is `layout.` as above. Cost: the F-257 editor and compile/decompile use these keys; list it in that card's note. Alternative (rejected): require system-wide unique ids, which an `extends` would break the moment two emitters extend one record. <!-- checked: 1acad16 | docs/vfx.md, docs/research/vfx-niagara-mapping.md -->

### G. Tests the items must carry

23. **Per item, so each message is proven.** Types item: round trip of the three examples in `docs/vfx.md` plus `ember_sparks` and `sparks` byte for byte through `to_text`; defaults (`VfxSystem::default()`, every optional field absent after a round trip); `sim` absent, `"cpu"` and `"gpu"` each reading and writing as written; a ribbon renderer's extra fields surviving; a module's inputs keeping file order; `VfxBind::read` on each of the five forms and on a refused object. Registration item: a `vfx` and an `emitters` file load from a temp disk space and from a bundle (`loader_order.rs` extended); the golden of an `fx`-only move: its JSON bytes before and after (write the expected JSON literal into the test, not a file read); `Clip` with empty `params` serialises as before; `Clip` with `params` round-trips. Checks item: one test per message of Findings 13 to 18 asserting the string exactly, built on the smallest record that triggers it; the cycle tests (a system spawning itself; two systems; depth 4 allowed and 5 refused; a shared emitter extending itself and extending a loop); the override-rule test of Finding 6; `Content::validate()` on the committed content returns no new problem (the committed tree has no `vfx` or `emitters` files, so this proves nothing is disturbed). Diff item: Recommendation 6.

## Uncertainties

1. **Nesting depth: hops or levels?** "Nesting deeper than 3" is read as three `spawn_system` hops from a system (four systems in a chain). If the author meant three systems in a chain, change the constant to 2 and the example. Confirm by one line in the content card's review; the depth tests use `VFX_MAX_NESTING` and a chain built from it, so they move together.
2. **Several catalogue inputs are proposals** (rows marked "prop." in Finding 11), and the numeric ranges per input are left to the engineer; none of them is in the design or the examples, so a wrong guess costs a renamed input before any record uses it. Confirm with the author when the first real move system is written (F-255 or later).
3. **A stale `layout` key cannot be a warning** (the check has only `need`, Finding 2). Recommendation: do not check it at all; the editor drops keys of nodes that no longer exist when it saves, and the diff shows any leftover. If a warning channel is wanted, that is a separate change to `validate`.
4. **The `fireball` example's sprite `size` field** (`"size": 0.5` on a sprite renderer) is not in the design's renderer field list; the engineers keep it as an unread extra key. Ask whether a sprite renderer should carry a fixed `size` (it would be a renderer field and an input of the renderer's type check).
5. **Whether the asset check should run on `temporary/`'s system textures**: `missing_files` runs on both spaces for `fx` today, so the new lines do too; a temporary system naming a texture not present locally is reported like an `fx` one is. Not tried.
6. **The worktree's head commit** could not be read (git folder outside the allowed paths, no shell), so the stamps use `1acad16`, the head of `main` in the environment brief; the lines cited were read in this work folder. Re-stamp when the first implementation item lands.
7. **None of the checks here were run;** everything is read from the code and the design, and the messages are drafts the engineers may reword **only together with their tests**.

## Recommendations

1. **Types item (st_c9969ad8):** create `crates/content/src/vfx.rs` with the records and pieces of Findings 6 to 8 (the `Vfx` prefix; `Option<Vec<_>>` lanes on `VfxEmitter`; flattened `Map` inputs; `VfxBind::read`; the constants of Finding 6), the catalogue table of Finding 11 as `VFX_CATALOGUE`, `VfxEmitter::resolved` and its override-rule test, and the round-trip, default and `sim` tests of Finding 23. No registration yet.
2. **Registration item (st_4557cdbe):** Finding 19 items 1 to 11, 13, 14 (and 15 if the game crate may be touched), `Clip.params` and `CLIP_KINDS` of Finding 9 with the two `Clip` literals fixed, and the `fx`-only golden and loader-order tests. `content check` and `cargo test -p engine-content -p engine-world` must stay green with no `vfx` or `emitters` file in `content/`.
3. **Checks item (st_85a10523):** `VfxEmitter::problems(&self) -> Vec<String>` and `VfxSystem::problems(&self, shared: &dyn Fn(&str) -> Option<VfxEmitter>, system: &dyn Fn(&str) -> Option<BTreeMap<String, VfxParam>>) -> Vec<String>` (the second closure serves the nested system's `params` check), a free function `vfx::nesting_problems(system: &dyn Fn(&str) -> Option<VfxSystem>, root: &str) -> Vec<String>` for Finding 18's two lines, the `Timeline::problems` closure, the texture lines in `disk::missing_files`, and one test per message of Findings 13 to 18.
4. **Texture fixtures:** the content card's tests build textures in a temp folder (Finding 18); no committed `content/assets/fx/glow.png` is assumed.
5. **Layout keys:** adopt Finding 22 and put it in F-257's note.
6. **Diff item (st_c0bc1d07):** add `"vfx"` and `"emitters"` to `EDITED`, `records_json` and `take_collection`; change `short()` to inline a list of up to 6 scalars; fold `layout.` changes in `Review::summary`; tests: a module inserted mid-lane with ids is exactly one `added emitters[sparks].particle_spawn[m9]`; the same without ids is a by-place diff (documented as the weaker form); a moved node is exactly `modified layout.sparks.m3 [12, 4] -> [14, 4]`; a changed user default; a reordered lane; an `extends` change; a curve point change as `emitters[sparks].particle_update[m3].curve[1]: [1, 0] -> [1, 0.2]` style (assert what `walk` really gives, per Finding 21 (c)).
7. **Docs item (st_88d4808b):** the collection lines in `content/README.md` (line 9 lists `fx`, `modules`, `recipes`) and `docs/content.md`, plus the "not built yet" lines of `docs/vfx.md`; mention `ribbon` reserved and refused and `sim`'s default.
8. **Tell the author** two small facts found on the way: `content format` skips `recipes`, and the content browser lists no rows for `fx`.

## Changes

- 2026-12-16: created (card F-254 research item st_26513d0f).
- 2026-12-17: Finding 17 gains the `sim: "gpu"` refusals built by card F-259 (item st_fb8a0947): an emitter on the GPU, as it plays, may have only the modules of `VFX_GPU_MODULES` and the renderers of `VFX_GPU_RENDERERS`, and no handler; `VfxEmitter::cpu_parts` lists what keeps one on the CPU. <!-- checked: 1a4dc4b+work | crates/content/src/vfx.rs -->
