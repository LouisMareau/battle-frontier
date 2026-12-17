//! VFX: particle systems as data, modelled on Unreal's Niagara. A system is one file under
//! `data/vfx/`, its emitters inside; an emitter shared between systems is one file under
//! `data/emitters/`, which a system's emitter `extends`. Every stage is an ordered list of
//! modules from a fixed catalogue the engine knows (`VFX_CATALOGUE`), and every input of a
//! module is a constant or a binding (`VfxBind`). Fields a record doesn't know are kept as
//! written (a later build's file still reads, and the editor's save keeps them): a module's
//! inputs and a renderer's other keys in their order, a system's, an emitter's, a handler's, an
//! action's and a user parameter's after its own fields. The design is `docs/vfx.md`; the
//! types and the checks are pinned in `docs/research/vfx-content-model.md`.

use std::collections::{btree_map::Entry, BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use crate::model::FX_SHAPES;

/// Emitters a system may have.
pub const VFX_MAX_EMITTERS: usize = 8;
/// Particles alive at once in one emitter (its `max_particles`) ...
pub const VFX_MAX_PARTICLES_EMITTER: u32 = 512;
/// ... and in one system, its emitters' added up as they play (after `extends`).
pub const VFX_MAX_PARTICLES_SYSTEM: u32 = 1024;
/// `spawn_system` hops from a system: a -> b -> c -> d goes as deep as nesting may.
pub const VFX_MAX_NESTING: usize = 3;
/// A system's `duration` at most, in seconds (as a timeline's).
pub const VFX_MAX_SECONDS: f64 = 60.0;
/// Modules in one lane, at most.
pub const VFX_MAX_MODULES: usize = 32;
/// Points on one curve, at most.
pub const VFX_MAX_CURVE_POINTS: usize = 16;
/// User parameters of one system, at most.
pub const VFX_MAX_USER: usize = 32;

/// Where an emitter is simulated (`sim`): the CPU step, the reference everywhere, or the
/// optional GPU accelerator for a cosmetic emitter (until that's built it plays on the CPU).
pub const VFX_SIM_MODES: [&str; 2] = ["cpu", "gpu"];
/// The modules an emitter on the GPU (`sim: "gpu"`) may have: its spawn counts, which the CPU's
/// schedule keeps, and what the GPU runs on its particles. The rest of the catalogue needs the
/// CPU: what raises an event, what meets the ground, and the attractor, not on the GPU yet
/// (`VfxEmitter::cpu_parts`; docs/research/vfx-gpu-simulation.md, G2).
pub const VFX_GPU_MODULES: [&str; 14] = [
    "spawn_rate", "spawn_burst", "initial_position", "initial_velocity", "initial_lifetime", "initial_size", "initial_color", "initial_rotation",
    "gravity", "drag", "curl_noise", "wind", "scale_by_age", "colour_by_age",
];
/// The renderers the GPU draws from its own particles; a light's lamps are made on the CPU.
pub const VFX_GPU_RENDERERS: [&str; 2] = ["sprite", "mesh"];
/// The kinds of renderer built so far ...
pub const VFX_RENDERERS: [&str; 3] = ["sprite", "mesh", "light"];
/// ... and those reserved in the format: they read and write, and the check refuses them until
/// they're built.
pub const VFX_RESERVED: [&str; 1] = ["ribbon"];
pub const VFX_BLENDS: [&str; 3] = ["alpha", "additive", "cutout"];
pub const VFX_FACINGS: [&str; 4] = ["camera", "upright", "velocity", "ground"];
pub const VFX_PIXEL_STYLES: [&str; 3] = ["auto", "smooth", "dither"];
pub const VFX_FLIPBOOK_MODES: [&str; 2] = ["by_age", "loop"];
/// How an instance of a system is placed (`placement`): at its anchor, or over a rect round it.
pub const VFX_PLACEMENTS: [&str; 2] = ["point", "area"];
/// How an area system spreads its particles over its rect (`area.distribute`).
pub const VFX_DISTRIBUTIONS: [&str; 4] = ["random", "grid", "jittered", "edge"];
/// A particle light is a point light.
pub const VFX_LIGHT_KINDS: [&str; 1] = ["point"];
/// What an event handler can do.
pub const VFX_ACTIONS: [&str; 1] = ["spawn_system"];
/// The types of a value, as written (`VfxType`).
pub const VFX_TYPES: [&str; 7] = ["float", "int", "bool", "vec2", "vec3", "color", "enum"];

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// A particle system, `data/vfx/<id>.json`: what a move's timeline plays (a clip of kind
/// `"vfx"`, anchored on an actor). Each step its own stage runs first, then each emitter's
/// lanes in order, and a lane's modules in list order.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxSystem {
    pub id: String,
    pub name: String,
    /// how long it spawns, in seconds (0: until it's stopped, for a loop; or as long as its clip)
    pub duration: f64,
    /// it starts over at its end (an ambience)
    #[serde(rename = "loop", skip_serializing_if = "is_default")]
    pub looping: bool,
    /// salts every random draw, with the seed of the instance playing it (never the clock)
    #[serde(skip_serializing_if = "is_default")]
    pub seed: u64,
    /// how an instance is placed: "point" (unwritten), at its anchor, or "area", its particles
    /// spread over a rect centred on the anchor as `area` says (`VFX_PLACEMENTS`)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub placement: String,
    /// how an area system spreads its particles, and its size where no instance gives one
    /// (kept as written, and inert, on a point system)
    #[serde(skip_serializing_if = "is_default")]
    pub area: VfxArea,
    /// the box it stays within: not drawn while the camera can't see it
    #[serde(skip_serializing_if = "is_default")]
    pub bounds: VfxBounds,
    /// its user parameters by name (`User.<name>`): what a clip or a system nesting it may set
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub user: BTreeMap<String, VfxParam>,
    #[serde(skip_serializing_if = "is_default")]
    pub scalability: VfxScalability,
    /// the system's own stage: `spawn` as it starts, `update` every step, before its emitters'
    /// (no module of the first catalogue stands there yet)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spawn: Vec<VfxModule>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub update: Vec<VfxModule>,
    pub emitters: Vec<VfxEmitter>,
    /// where the editor drew each node, in grid units of 8 pixels, so a graph reopens as it was
    /// drawn: by `<emitter id>` for an emitter's box, `<emitter id>.<node id>` for a module,
    /// renderer or handler in it (emitters extending one shared emitter share its node ids),
    /// `System.<node id>` for one of the system's own and `User.<name>` for a parameter
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layout: BTreeMap<String, [i32; 2]>,
    /// the comments and groups drawn on its graph (its emitters' own views keep theirs)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<VfxNote>,
    /// every other key, as written
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A note the editor drew on a graph, never read by the engine: a comment (`size` unwritten:
/// its text where it is) or a group (a box `size` grid units big, its text the title; what's
/// wholly inside moves with it). Places are grid units of 8 pixels, as `layout`'s; `color` is
/// "#rrggbb" (unwritten: the editor's own).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxNote {
    pub id: String,
    pub text: String,
    pub at: [i32; 2],
    #[serde(skip_serializing_if = "is_default")]
    pub size: [i32; 2],
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
}

impl VfxSystem {
    /// Whether an instance spreads its particles over an area (`placement: "area"`), rather
    /// than playing at its anchor's point (unwritten, "point", or a word the check refuses).
    pub fn is_area(&self) -> bool {
        self.placement == "area"
    }

    /// One of its own two lanes (none for an emitter's: those are on its emitters).
    pub fn lane(&self, lane: VfxLane) -> &[VfxModule] {
        match lane {
            VfxLane::SystemSpawn => &self.spawn,
            VfxLane::SystemUpdate => &self.update,
            _ => &[],
        }
    }

    pub fn emitter(&self, id: &str) -> Option<&VfxEmitter> {
        self.emitters.iter().find(|e| e.id == id)
    }
}

/// An emitter: a pool of up to `max_particles` particles and its lanes, run in order (`spawn`
/// as it starts and `update` every step for the emitter itself, `particle_spawn` for each new
/// particle, `particle_update` for each live one every step), its particles drawn by its
/// `renderers`. It lives in a system (`VfxSystem::emitters`, its `id` naming it there) or is
/// shared, `data/emitters/<id>.json`, for systems' emitters to extend (`resolved`). Every field
/// but `id` may go unwritten, so that an emitter that extends tells what it inherits (`None`)
/// from what it clears (`Some(vec![])`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxEmitter {
    pub id: String,
    /// the shared emitter it builds on (one level: a shared emitter extends nothing)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub extends: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// the most particles alive at once
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_particles: Option<u32>,
    /// where it's simulated (`VFX_SIM_MODES`; unwritten: "cpu", `sim()`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sim: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scalability: Option<VfxScalability>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spawn: Option<Vec<VfxModule>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update: Option<Vec<VfxModule>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub particle_spawn: Option<Vec<VfxModule>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub particle_update: Option<Vec<VfxModule>>,
    /// its event handlers
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<Vec<VfxHandler>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub renderers: Option<Vec<VfxRenderer>>,
    /// the comments and groups drawn on its view in the editor (never inherited)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<VfxNote>,
    /// every other key, as written
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl VfxEmitter {
    /// Where it's simulated: "cpu" unless it says otherwise.
    pub fn sim(&self) -> &str {
        self.sim.as_deref().unwrap_or("cpu")
    }

    /// What keeps it on the CPU whatever `sim` asks, as it plays (`resolved`, for one that
    /// extends): each module the GPU doesn't run (`VFX_GPU_MODULES`), each renderer it doesn't
    /// draw (`VFX_GPU_RENDERERS`) and each handler, by its path in the emitter, with why. Empty:
    /// it's cosmetic, and `sim: "gpu"` may put it on the GPU. A module or a renderer of a kind
    /// there isn't is left out: the check refuses it on its own.
    pub fn cpu_parts(&self) -> Vec<(String, String)> {
        let mut out = vec![];
        for lane in VfxLane::EMITTER {
            for (i, m) in self.lane(lane).iter().enumerate() {
                let Some(def) = m.def().filter(|d| !VFX_GPU_MODULES.contains(&d.name)) else { continue };
                let why = match def.name {
                    _ if def.raises() => "it raises an event",
                    "kill_below_ground" | "ground_bounce" => "it meets the ground",
                    _ => "the GPU doesn't run it yet",
                };
                out.push((format!("{}[{}]", lane.name(), key(&m.id, i)), format!("module \"{}\" needs the CPU ({why})", m.module)));
            }
        }
        for (i, r) in self.renderers.iter().flatten().enumerate() {
            let ty = r.ty.as_str();
            if VFX_GPU_RENDERERS.contains(&ty) || !(VFX_RENDERERS.contains(&ty) || VFX_RESERVED.contains(&ty)) {
                continue;
            }
            let why = if ty == "light" { "it lights the world" } else { "the GPU doesn't draw it yet" };
            out.push((format!("renderers[{}]", key(&r.id, i)), format!("a {ty} renderer needs the CPU ({why})")));
        }
        for (i, h) in self.on.iter().flatten().enumerate() {
            out.push((format!("on[{}]", key(&h.id, i)), "a handler needs the CPU (it handles events)".to_string()));
        }
        out
    }

    pub fn is_extending(&self) -> bool {
        !self.extends.is_empty()
    }

    /// The modules of one of its lanes, in order (none for a lane it doesn't write, or a
    /// system's own).
    pub fn lane(&self, lane: VfxLane) -> &[VfxModule] {
        let modules = match lane {
            VfxLane::Spawn => &self.spawn,
            VfxLane::Update => &self.update,
            VfxLane::ParticleSpawn => &self.particle_spawn,
            VfxLane::ParticleUpdate => &self.particle_update,
            VfxLane::SystemSpawn | VfxLane::SystemUpdate => return &[],
        };
        modules.as_deref().unwrap_or(&[])
    }

    /// The emitter as it plays, extending `shared` (the record its `extends` names): a field it
    /// writes wins, and a lane it writes (even empty) replaces the shared one whole, never
    /// merged module by module; `id` is its own and `extends` is cleared. One level only: what
    /// `shared` would itself extend isn't followed.
    pub fn resolved(&self, shared: &VfxEmitter) -> VfxEmitter {
        fn pick<T: Clone>(own: &Option<T>, shared: &Option<T>) -> Option<T> {
            own.as_ref().or(shared.as_ref()).cloned()
        }
        VfxEmitter {
            id: self.id.clone(),
            extends: String::new(),
            name: if self.name.is_empty() { shared.name.clone() } else { self.name.clone() },
            max_particles: self.max_particles.or(shared.max_particles),
            sim: pick(&self.sim, &shared.sim),
            scalability: pick(&self.scalability, &shared.scalability),
            spawn: pick(&self.spawn, &shared.spawn),
            update: pick(&self.update, &shared.update),
            particle_spawn: pick(&self.particle_spawn, &shared.particle_spawn),
            particle_update: pick(&self.particle_update, &shared.particle_update),
            on: pick(&self.on, &shared.on),
            renderers: pick(&self.renderers, &shared.renderers),
            notes: self.notes.clone(),
            extra: self.extra.clone(),
        }
    }
}

/// A box round a system's anchor, in cells (x right, y up, z forward): its `centre` and its
/// `extent`, half its size each way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxBounds {
    pub centre: [f64; 3],
    pub extent: [f64; 3],
}

impl Default for VfxBounds {
    fn default() -> Self {
        VfxBounds { centre: [0.0; 3], extent: [1.0; 3] }
    }
}

/// How an area system (`placement: "area"`) spreads its particles over its rect, `size` cells
/// wide (x) and deep (z) round its anchor: each new particle at a point `distribute` draws
/// ("random" unwritten; `VFX_DISTRIBUTIONS`), on a lattice `spacing` cells apart for grid,
/// jittered and edge, moved by up to `jitter` (0 to 1) of the spacing for jittered and edge.
/// `size` is the system's own, played where no instance gives one (a clip, a prop's entry,
/// `vfx:`); a map entry's `size` wins. Every field is left out when it's the default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxArea {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub distribute: String,
    #[serde(skip_serializing_if = "VfxArea::is_default_spacing")]
    pub spacing: f64,
    #[serde(skip_serializing_if = "VfxArea::is_default_jitter")]
    pub jitter: f64,
    #[serde(skip_serializing_if = "VfxArea::is_default_size")]
    pub size: [f64; 2],
}

impl Default for VfxArea {
    fn default() -> Self {
        VfxArea { distribute: String::new(), spacing: 1.0, jitter: 0.5, size: [8.0; 2] }
    }
}

impl VfxArea {
    /// The distribution it plays: "random" when unwritten.
    pub fn distribution(&self) -> &str {
        if self.distribute.is_empty() { "random" } else { &self.distribute }
    }

    fn is_default_spacing(v: &f64) -> bool {
        *v == VfxArea::default().spacing
    }

    fn is_default_jitter(v: &f64) -> bool {
        *v == VfxArea::default().jitter
    }

    fn is_default_size(v: &[f64; 2]) -> bool {
        *v == VfxArea::default().size
    }
}

/// How a system thins out: dormant farther than `max_distance` cells from the camera's target
/// (0: never), its spawn counts scaled at each particles level of the Options.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxScalability {
    #[serde(skip_serializing_if = "is_default")]
    pub max_distance: f64,
    #[serde(skip_serializing_if = "is_default")]
    pub spawn_scale: VfxSpawnScale,
}

/// Spawn counts' scale, 0 to 1, at the Options' particles levels Few, Normal and Many.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxSpawnScale {
    pub low: f64,
    pub medium: f64,
    pub high: f64,
}

impl Default for VfxSpawnScale {
    fn default() -> Self {
        VfxSpawnScale { low: 1.0, medium: 1.0, high: 1.0 }
    }
}

/// A user parameter of a system: its `type` (one of `VFX_TYPES`), its value unless a clip or a
/// system nesting it sets one, for a number the range it keeps to, for an enum its names.
/// `default`, `min` and `max` are kept as written (an int's `30` stays `30`, a float's `1.0`
/// stays `1.0`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxParam {
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub default: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<Number>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
    /// every other key, as written
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl VfxParam {
    /// Its type, if `ty` names one.
    pub fn kind(&self) -> Option<VfxType> {
        VfxType::parse(&self.ty)
    }

    /// `min` and `max` as numbers.
    pub fn limits(&self) -> (Option<f64>, Option<f64>) {
        (self.min.as_ref().and_then(Number::as_f64), self.max.as_ref().and_then(Number::as_f64))
    }
}

/// One module of a lane: a catalogue name and its inputs, each a constant or a binding
/// (`VfxBind`), kept as written (in file order, unknown ones too) so a record reads and writes
/// the same.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxModule {
    /// its node's id (the editor writes one, `m7`; a file written by hand may have none)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub module: String,
    #[serde(flatten)]
    pub inputs: Map<String, Value>,
}

impl VfxModule {
    /// Its entry in the catalogue, if `module` names one.
    pub fn def(&self) -> Option<&'static VfxModuleDef> {
        vfx_module(&self.module)
    }

    /// An input as written, else the catalogue's default (none for an input with neither).
    pub fn input(&self, name: &str) -> Option<Value> {
        self.inputs.get(name).cloned().or_else(|| self.def()?.input(name)?.default_value())
    }
}

/// An event handler, in an emitter's `on`: when `event` is raised (by an `emit_on_*` module of
/// the emitter `from`, or of any emitter of the system), it does its actions in order, where
/// the particle raising it was.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxHandler {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub event: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(rename = "do")]
    pub actions: Vec<VfxAction>,
    /// every other key, as written
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One thing a handler does (`VFX_ACTIONS`): `spawn_system` plays the system `system` there, a
/// nested system, its user parameters set by `params`, each a constant or a binding read in
/// this system (`{"user": "Colour"}` passes this system's own `Colour` down).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxAction {
    pub action: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub system: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
    /// every other key, as written
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// How an emitter's particles are drawn, by `type`: "sprite" (a quad of `texture`, or of its
/// `flipbook`), "mesh" (one of `FX_SHAPES`, textured the same) or "light" (a point lamp from a
/// small budget: `kind`, `color`, `intensity` and `range`, each a constant or a binding). A
/// reserved type ("ribbon") reads and writes, its fields kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxRenderer {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(rename = "type")]
    pub ty: String,
    /// a mesh's shape, one of `FX_SHAPES`
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shape: String,
    /// a light's kind (`VFX_LIGHT_KINDS`)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// a PNG under assets/: the picture, or the flipbook's sheet
    #[serde(skip_serializing_if = "String::is_empty")]
    pub texture: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flipbook: Option<VfxFlipbook>,
    /// "camera" (unwritten), "upright" (turning about the vertical only, as a billboard),
    /// "velocity" or "ground"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub facing: String,
    /// "alpha", "additive" (unwritten) or "cutout"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub blend: String,
    /// 0 to 4, the terrain's scale: drawn as its colour times this, and it blooms
    #[serde(skip_serializing_if = "is_default")]
    pub glow: f64,
    /// lit like the world (its tint, the lamps, the fog); unwritten: by the blend, additive
    /// full bright, alpha and cutout lit
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lit: Option<bool>,
    /// pixel-sharp (else smoothed)
    #[serde(skip_serializing_if = "is_default")]
    pub pixelated: bool,
    /// how alpha is drawn while pixelation is on: "auto" (unwritten), "smooth" or "dither"
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pixel_style: String,
    /// soft edges where it meets solid things, in cells (unwritten: by the blend)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub soft: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intensity: Option<Value>,
    /// how far a light reaches, in cells
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<Value>,
    /// a light lit at night only (on the lamps' clock); else always
    #[serde(skip_serializing_if = "is_default")]
    pub night_only: bool,
    /// every other key, as written (a reserved ribbon's `width` and `length`)
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A texture as a flipbook: `frames` pictures `columns` across (an `fx`'s sheet layout), spread
/// over each particle's life ("by_age") or played at `fps` round and round ("loop").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VfxFlipbook {
    pub columns: u8,
    pub frames: u8,
    pub fps: f64,
    pub mode: String,
}

impl Default for VfxFlipbook {
    fn default() -> Self {
        VfxFlipbook { columns: 4, frames: 8, fps: 12.0, mode: "by_age".into() }
    }
}

/// The type of a value: a user parameter's, a module input's, an attribute's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VfxType {
    Float,
    Int,
    Bool,
    Vec2,
    Vec3,
    /// linear RGBA, may go over 1
    Color,
    /// one of a list of names
    Enum,
}

impl VfxType {
    pub const ALL: [VfxType; 7] = [VfxType::Float, VfxType::Int, VfxType::Bool, VfxType::Vec2, VfxType::Vec3, VfxType::Color, VfxType::Enum];

    /// As written (`VFX_TYPES`).
    pub fn name(self) -> &'static str {
        match self {
            VfxType::Float => "float",
            VfxType::Int => "int",
            VfxType::Bool => "bool",
            VfxType::Vec2 => "vec2",
            VfxType::Vec3 => "vec3",
            VfxType::Color => "color",
            VfxType::Enum => "enum",
        }
    }

    pub fn parse(name: &str) -> Option<VfxType> {
        VfxType::ALL.into_iter().find(|t| t.name() == name)
    }

    /// Whether a constant (bare JSON) is a value of this type: a float any number, an int a
    /// whole one, a bool, a vec2 two numbers and a vec3 three, a color "#rrggbb", "#rrggbbaa" or
    /// four numbers, an enum a name (which names is the input's or the parameter's own list).
    /// A float takes an int; nothing else is widened.
    pub fn fits(self, v: &Value) -> bool {
        let numbers = |n: usize| v.as_array().is_some_and(|a| a.len() == n && a.iter().all(Value::is_number));
        match self {
            VfxType::Float => v.is_number(),
            VfxType::Int => v.as_f64().is_some_and(|x| x.fract() == 0.0),
            VfxType::Bool => v.is_boolean(),
            VfxType::Vec2 => numbers(2),
            VfxType::Vec3 => numbers(3),
            VfxType::Color => numbers(4) || v.as_str().and_then(|s| s.strip_prefix('#')).is_some_and(|h| matches!(h.len(), 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit())),
            VfxType::Enum => v.is_string(),
        }
    }
}

const BINDING: &str = "a binding is one of user, range, curve or attr";

/// What an input or a bindable value is, read from its JSON (`VfxBind::read`; the record keeps
/// the JSON, so it writes back as it was written).
#[derive(Clone, Debug, PartialEq)]
pub enum VfxBind {
    /// bare JSON: `0.4`, `[0, 1, 0]`, `"#ffd59a"`, `true`, `"cone"`
    Const(Value),
    /// a user parameter of the system, by name: `{"user": "Colour"}`
    User(String),
    /// a number drawn from a to b with the particle's dice: `{"range": [a, b]}`
    Range([f64; 2]),
    /// over the particle's normalised age, piecewise linear: `{"curve": [[age, value], ...]}`
    Curve(Vec<[f64; 2]>),
    /// an attribute by its name, namespace first: `{"attr": "Particle.Age"}` (`User.Count` is the
    /// user parameter `Count`)
    Attr(String),
}

fn pair(v: &Value) -> Option<[f64; 2]> {
    match v.as_array()?.as_slice() {
        [a, b] => Some([a.as_f64()?, b.as_f64()?]),
        _ => None,
    }
}

impl VfxBind {
    /// Reads an input's JSON: an object with one key, `user`, `range`, `curve` or `attr`, is a
    /// binding, any other object is wrong (said as the content check says it, without the
    /// path in front), and anything else is a constant.
    pub fn read(v: &Value) -> Result<VfxBind, String> {
        let Some(o) = v.as_object() else { return Ok(VfxBind::Const(v.clone())) };
        let (key, x) = match o.iter().next() {
            Some(entry) if o.len() == 1 => entry,
            _ => return Err(BINDING.into()),
        };
        let name = || x.as_str().filter(|s| !s.is_empty()).map(str::to_string);
        match key.as_str() {
            "user" => name().map(VfxBind::User).ok_or_else(|| format!("user {x}: a user parameter's name")),
            "range" => pair(x).map(VfxBind::Range).ok_or_else(|| format!("range {x}: two numbers")),
            "curve" => VfxBind::points(x).map(VfxBind::Curve).ok_or_else(|| format!("curve {x}: a list of [age, value] points")),
            "attr" => name().map(VfxBind::Attr).ok_or_else(|| format!("attr {x}: an attribute's name, as Particle.Age")),
            _ => Err(BINDING.into()),
        }
    }

    /// A curve's points as written, `[[age, value], ...]` (bare, for an input that takes a
    /// curve, or in a curve binding): none unless it's a list of two numbers each.
    pub fn points(v: &Value) -> Option<Vec<[f64; 2]>> {
        v.as_array()?.iter().map(pair).collect()
    }

    /// The user parameter it reads: `{"user": "X"}` and `{"attr": "User.X"}` both read `X`.
    pub fn user(&self) -> Option<&str> {
        match self {
            VfxBind::User(name) => Some(name),
            VfxBind::Attr(a) => a.strip_prefix("User.").filter(|n| !n.is_empty()),
            _ => None,
        }
    }
}

/// The namespaces an attribute's name starts with (`Particle.Age`), which say where it can be
/// read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VfxNamespace {
    System,
    Emitter,
    Particle,
    /// the system's user parameters
    User,
    /// read-only, set by the stage
    Engine,
}

impl VfxNamespace {
    pub const ALL: [VfxNamespace; 5] = [VfxNamespace::System, VfxNamespace::Emitter, VfxNamespace::Particle, VfxNamespace::User, VfxNamespace::Engine];

    pub fn name(self) -> &'static str {
        match self {
            VfxNamespace::System => "System",
            VfxNamespace::Emitter => "Emitter",
            VfxNamespace::Particle => "Particle",
            VfxNamespace::User => "User",
            VfxNamespace::Engine => "Engine",
        }
    }

    /// An attribute's namespace and the name after it (`Particle.Age`: Particle, `Age`).
    pub fn split(attr: &str) -> Option<(VfxNamespace, &str)> {
        let (first, rest) = attr.split_once('.')?;
        let ns = VfxNamespace::ALL.into_iter().find(|n| n.name() == first)?;
        (!rest.is_empty()).then_some((ns, rest))
    }

    /// Whether a module in this lane can read it: `Engine.`, `User.` and `System.` everywhere,
    /// `Emitter.` in an emitter's lanes, `Particle.` in the particle lanes only.
    pub fn readable_in(self, lane: VfxLane) -> bool {
        match self {
            VfxNamespace::Engine | VfxNamespace::User | VfxNamespace::System => true,
            VfxNamespace::Emitter => !lane.is_system(),
            VfxNamespace::Particle => lane.is_particle(),
        }
    }
}

/// An attribute a binding reads by name (`{"attr": "Particle.Age"}`) and its type. A `User.`
/// name is a user parameter of the system (its type is the parameter's), so none is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VfxAttr {
    pub name: &'static str,
    pub ty: VfxType,
}

const fn attr(name: &'static str, ty: VfxType) -> VfxAttr {
    VfxAttr { name, ty }
}

/// The attributes there are: the design's `Engine.` six (the system's age in seconds, the
/// clock's hours, the Options' particles scale, night, where its owner stands, its target) and
/// a first set of the others.
pub const VFX_ATTRIBUTES: &[VfxAttr] = &[
    attr("Engine.Age", VfxType::Float),
    attr("Engine.Hours", VfxType::Float),
    attr("Engine.Quality", VfxType::Float),
    attr("Engine.Night", VfxType::Bool),
    attr("Engine.Owner.Position", VfxType::Vec3),
    attr("Engine.Target", VfxType::Vec3),
    attr("System.Age", VfxType::Float),
    attr("Emitter.Age", VfxType::Float),
    attr("Emitter.Alive", VfxType::Int),
    attr("Particle.Age", VfxType::Float),
    attr("Particle.NormalizedAge", VfxType::Float),
    attr("Particle.Lifetime", VfxType::Float),
    attr("Particle.Size", VfxType::Float),
    attr("Particle.Position", VfxType::Vec3),
    attr("Particle.Velocity", VfxType::Vec3),
    attr("Particle.Color", VfxType::Color),
];

pub fn vfx_attribute(name: &str) -> Option<&'static VfxAttr> {
    VFX_ATTRIBUTES.iter().find(|a| a.name == name)
}

/// One of the module lists a step runs: a system's own two (`spawn` as it starts, `update`
/// every step) and an emitter's four (`spawn` and `update` for the emitter itself,
/// `particle_spawn` for each new particle, `particle_update` for each live one).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VfxLane {
    SystemSpawn,
    SystemUpdate,
    Spawn,
    Update,
    ParticleSpawn,
    ParticleUpdate,
}

impl VfxLane {
    pub const ALL: [VfxLane; 6] = [VfxLane::SystemSpawn, VfxLane::SystemUpdate, VfxLane::Spawn, VfxLane::Update, VfxLane::ParticleSpawn, VfxLane::ParticleUpdate];
    /// An emitter's four, in the order they run.
    pub const EMITTER: [VfxLane; 4] = [VfxLane::Spawn, VfxLane::Update, VfxLane::ParticleSpawn, VfxLane::ParticleUpdate];

    /// Its field in the file (a system's own two are its `spawn` and `update`).
    pub fn name(self) -> &'static str {
        match self {
            VfxLane::SystemSpawn | VfxLane::Spawn => "spawn",
            VfxLane::SystemUpdate | VfxLane::Update => "update",
            VfxLane::ParticleSpawn => "particle_spawn",
            VfxLane::ParticleUpdate => "particle_update",
        }
    }

    pub fn is_system(self) -> bool {
        matches!(self, VfxLane::SystemSpawn | VfxLane::SystemUpdate)
    }

    pub fn is_particle(self) -> bool {
        matches!(self, VfxLane::ParticleSpawn | VfxLane::ParticleUpdate)
    }
}

/// What a module's input takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VfxPin {
    /// a value of the type: a constant, or a binding of that type
    Of(VfxType),
    /// one of these names (an enum)
    Choice(&'static [&'static str]),
    /// a curve over the particle's normalised age: a bare list of `[age, value]` points, or a
    /// binding
    Curve,
    /// the name of the event the module raises, which handlers listen for
    Event,
    /// the name of a vec3 attribute, to aim at (`Engine.Target`)
    Attr,
}

impl VfxPin {
    /// Whether a constant (bare JSON) is a value it takes.
    pub fn fits(self, v: &Value) -> bool {
        match self {
            VfxPin::Of(t) => t.fits(v),
            VfxPin::Choice(names) => v.as_str().is_some_and(|s| names.contains(&s)),
            VfxPin::Curve => VfxBind::points(v).is_some(),
            VfxPin::Event | VfxPin::Attr => v.as_str().is_some_and(|s| !s.is_empty()),
        }
    }
}

/// One input of a module of the catalogue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VfxInputDef {
    pub name: &'static str,
    pub pin: VfxPin,
    /// what it is unwritten, as JSON; none (""): unwritten, it does nothing (but an event's
    /// name is needed)
    pub default: &'static str,
    /// the numbers it may take, where it's bounded
    pub range: Option<[f64; 2]>,
}

impl VfxInputDef {
    pub fn default_value(&self) -> Option<Value> {
        if self.default.is_empty() { None } else { serde_json::from_str(self.default).ok() }
    }

    /// Whether it must be written: the event a module raises.
    pub fn required(&self) -> bool {
        self.pin == VfxPin::Event
    }
}

/// A module of the catalogue: its name, the lanes it may stand in, its inputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VfxModuleDef {
    pub name: &'static str,
    pub lanes: &'static [VfxLane],
    pub inputs: &'static [VfxInputDef],
}

impl VfxModuleDef {
    pub fn input(&self, name: &str) -> Option<&'static VfxInputDef> {
        let inputs: &'static [VfxInputDef] = self.inputs;
        inputs.iter().find(|i| i.name == name)
    }

    /// Whether it raises an event (`emit_on_death`, `emit_on_collision`), named by its input.
    pub fn raises(&self) -> bool {
        self.inputs.iter().any(|i| i.pin == VfxPin::Event)
    }
}

pub fn vfx_module(name: &str) -> Option<&'static VfxModuleDef> {
    VFX_CATALOGUE.iter().find(|m| m.name == name)
}

const fn input(name: &'static str, pin: VfxPin, default: &'static str) -> VfxInputDef {
    VfxInputDef { name, pin, default, range: None }
}

const fn ranged(name: &'static str, pin: VfxPin, default: &'static str, range: [f64; 2]) -> VfxInputDef {
    VfxInputDef { name, pin, default, range: Some(range) }
}

const FLOAT: VfxPin = VfxPin::Of(VfxType::Float);
const INT: VfxPin = VfxPin::Of(VfxType::Int);
const BOOL: VfxPin = VfxPin::Of(VfxType::Bool);
const VEC3: VfxPin = VfxPin::Of(VfxType::Vec3);
const COLOR: VfxPin = VfxPin::Of(VfxType::Color);
const PARTICLE_SPAWN: &[VfxLane] = &[VfxLane::ParticleSpawn];
const PARTICLE_UPDATE: &[VfxLane] = &[VfxLane::ParticleUpdate];
const PARTICLE_LANES: &[VfxLane] = &[VfxLane::ParticleSpawn, VfxLane::ParticleUpdate];

/// The modules the engine knows (the design's first catalogue, in its order): the lanes each
/// may stand in and its inputs, with their defaults; units are cells, seconds and degrees. An
/// input is bounded where something else bounds it: a burst's count by an emitter's cap, a
/// time by a system's longest, a cone's angle by 180 degrees, a bounce by 1. Inputs the
/// design's examples don't show are a first proposal. No module stands in a system's own lanes
/// yet.
pub const VFX_CATALOGUE: &[VfxModuleDef] = &[
    VfxModuleDef { name: "spawn_rate", lanes: &[VfxLane::Update], inputs: &[input("per_second", FLOAT, "10.0"), input("while", BOOL, "true")] },
    VfxModuleDef {
        name: "spawn_burst",
        lanes: &[VfxLane::Spawn],
        inputs: &[ranged("count", INT, "1", [0.0, VFX_MAX_PARTICLES_EMITTER as f64]), ranged("at", FLOAT, "0.0", [0.0, VFX_MAX_SECONDS])],
    },
    VfxModuleDef {
        name: "initial_position",
        lanes: PARTICLE_SPAWN,
        inputs: &[
            input("shape", VfxPin::Choice(&["point", "sphere", "box", "disc", "cone"]), "\"point\""),
            input("radius", FLOAT, "0.0"),
            // a box's edges
            input("size", VEC3, "[1, 1, 1]"),
            input("offset", VEC3, "[0, 0, 0]"),
        ],
    },
    VfxModuleDef {
        name: "initial_velocity",
        lanes: PARTICLE_SPAWN,
        inputs: &[
            input("shape", VfxPin::Choice(&["cone", "direction", "sphere"]), "\"cone\""),
            input("axis", VEC3, "[0, 1, 0]"),
            ranged("angle", FLOAT, "30.0", [0.0, 180.0]),
            input("speed", FLOAT, "1.0"),
            input("toward", VfxPin::Attr, ""),
        ],
    },
    VfxModuleDef { name: "initial_lifetime", lanes: PARTICLE_SPAWN, inputs: &[ranged("seconds", FLOAT, "1.0", [0.0, VFX_MAX_SECONDS])] },
    VfxModuleDef { name: "initial_size", lanes: PARTICLE_SPAWN, inputs: &[input("size", FLOAT, "0.1"), input("scale", FLOAT, "1.0")] },
    VfxModuleDef { name: "initial_color", lanes: PARTICLE_SPAWN, inputs: &[input("color", COLOR, "\"#ffffff\"")] },
    // degrees, and degrees a second
    VfxModuleDef { name: "initial_rotation", lanes: PARTICLE_SPAWN, inputs: &[input("angle", FLOAT, "0.0"), input("spin", FLOAT, "0.0")] },
    // cells a second squared: below 0 pulls down
    VfxModuleDef { name: "gravity", lanes: PARTICLE_UPDATE, inputs: &[input("accel", FLOAT, "-9.8")] },
    VfxModuleDef { name: "drag", lanes: PARTICLE_UPDATE, inputs: &[input("amount", FLOAT, "0.0")] },
    VfxModuleDef { name: "curl_noise", lanes: PARTICLE_UPDATE, inputs: &[input("strength", FLOAT, "0.5"), input("frequency", FLOAT, "0.5")] },
    // the way the world's wind blows
    VfxModuleDef { name: "wind", lanes: PARTICLE_UPDATE, inputs: &[input("strength", FLOAT, "1.0")] },
    VfxModuleDef { name: "attractor", lanes: PARTICLE_UPDATE, inputs: &[input("at", VEC3, "[0, 0, 0]"), input("strength", FLOAT, "1.0"), input("radius", FLOAT, "2.0")] },
    VfxModuleDef { name: "scale_by_age", lanes: PARTICLE_UPDATE, inputs: &[input("curve", VfxPin::Curve, "[[0, 1], [1, 1]]")] },
    // unwritten, the colour and the alpha are kept
    VfxModuleDef { name: "colour_by_age", lanes: PARTICLE_UPDATE, inputs: &[input("color", COLOR, ""), input("alpha", FLOAT, "")] },
    VfxModuleDef { name: "kill_below_ground", lanes: PARTICLE_UPDATE, inputs: &[input("height", FLOAT, "0.0")] },
    VfxModuleDef { name: "ground_bounce", lanes: PARTICLE_UPDATE, inputs: &[ranged("restitution", FLOAT, "0.5", [0.0, 1.0])] },
    VfxModuleDef { name: "emit_on_death", lanes: PARTICLE_LANES, inputs: &[input("event", VfxPin::Event, "")] },
    VfxModuleDef { name: "emit_on_collision", lanes: PARTICLE_LANES, inputs: &[input("event", VfxPin::Event, "")] },
];

// The check: what the content check says of a system or a shared emitter (`Content::validate`
// puts `vfx/<id>: ` or `emitters/<id>: ` in front). Each line starts with the path of what it's
// about, as the review's diff writes one (`emitters[sparks].particle_spawn[m3].speed`: a list's
// item by its id, else by its place), so the editor can show it on its node. Every message has
// a test below; the list is in docs/research/vfx-content-model.md.

/// A list item's key in a path: its id, else its place.
fn key(id: &str, i: usize) -> String {
    if id.is_empty() { i.to_string() } else { id.to_string() }
}

/// `at.field`, or the field alone at the record itself.
fn dot(at: &str, field: &str) -> String {
    if at.is_empty() { field.to_string() } else { format!("{at}.{field}") }
}

/// `at: what`, or what alone at the record itself.
fn at_said(at: &str, what: String) -> String {
    if at.is_empty() { what } else { format!("{at}: {what}") }
}

/// Names as a sentence lists them: "a, b or c".
fn either(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn is_slug(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A type's name after its article, as a message says it: "a float", "an int".
fn a_type(ty: VfxType) -> &'static str {
    match ty {
        VfxType::Float => "a float",
        VfxType::Int => "an int",
        VfxType::Bool => "a bool",
        VfxType::Vec2 => "a vec2",
        VfxType::Vec3 => "a vec3",
        VfxType::Color => "a color",
        VfxType::Enum => "an enum",
    }
}

/// What a constant is, as a type mismatch says it ("got a float").
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "nothing",
        Value::Bool(_) => "a bool",
        Value::Number(n) if n.is_f64() => "a float",
        Value::Number(_) => "an int",
        Value::String(s) if s.is_empty() => "nothing",
        Value::String(_) if VfxType::Color.fits(v) => "a color",
        Value::String(_) => "an enum name",
        Value::Array(a) if a.iter().all(Value::is_number) => match a.len() {
            2 => "a vec2",
            3 => "a vec3",
            4 => "a color",
            _ => "a list",
        },
        Value::Array(a) if !a.is_empty() && VfxBind::points(v).is_some() => "a curve",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

/// Whether an emitter writes one of its lanes (else, extending, it inherits it).
fn writes(e: &VfxEmitter, lane: VfxLane) -> bool {
    match lane {
        VfxLane::Spawn => e.spawn.is_some(),
        VfxLane::Update => e.update.is_some(),
        VfxLane::ParticleSpawn => e.particle_spawn.is_some(),
        VfxLane::ParticleUpdate => e.particle_update.is_some(),
        VfxLane::SystemSpawn | VfxLane::SystemUpdate => false,
    }
}

/// What a value must be: a value of a type, one of some names (an enum), a curve over age (or a
/// number, a flat one), an event's name, or the name of a vec3 attribute (or a vec3 binding).
#[derive(Clone, Copy)]
enum Want<'a> {
    Type(VfxType),
    Names(&'a [&'a str]),
    Curve,
    Event,
    Attr,
}

impl Want<'_> {
    fn of(pin: VfxPin) -> Want<'static> {
        match pin {
            VfxPin::Of(t) => Want::Type(t),
            VfxPin::Choice(names) => Want::Names(names),
            VfxPin::Curve => Want::Curve,
            VfxPin::Event => Want::Event,
            VfxPin::Attr => Want::Attr,
        }
    }

    /// What it is, as a type mismatch says it ("a float is needed").
    fn name(self) -> &'static str {
        match self {
            Want::Type(t) => a_type(t),
            Want::Names(_) => "an enum name",
            Want::Curve => "a curve",
            Want::Event => "an event's name",
            Want::Attr => "the name of a vec3 attribute",
        }
    }

    /// Whether a binding of type `ty` (a user parameter, an attribute) gives what it takes: a
    /// float takes an int, a curve a number.
    fn takes(self, ty: VfxType) -> bool {
        match self {
            Want::Type(t) => ty == t || (t == VfxType::Float && ty == VfxType::Int),
            Want::Names(_) => ty == VfxType::Enum,
            Want::Curve => matches!(ty, VfxType::Float | VfxType::Int),
            Want::Event => false,
            Want::Attr => ty == VfxType::Vec3,
        }
    }
}

/// Where a value is read, which says what it may read by name: a lane's module (`Particle.` in
/// the particle lanes only, `Emitter.` in an emitter's), a renderer (`User.` and `Engine.`: what
/// a particle has reaches a renderer through the modules) or a handler's action.
#[derive(Clone, Copy)]
enum Reads {
    Lane(VfxLane),
    Renderer,
    Action,
}

impl Reads {
    fn can(self, ns: VfxNamespace) -> bool {
        match self {
            Reads::Lane(lane) => ns.readable_in(lane),
            Reads::Renderer => matches!(ns, VfxNamespace::User | VfxNamespace::Engine),
            Reads::Action => true,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Reads::Lane(lane) => lane.name(),
            Reads::Renderer => "renderers",
            Reads::Action => "on",
        }
    }
}

/// One record's check as it goes: what it says so far, and what it looks things up in.
struct Check<'a> {
    /// the system's user parameters; none for a shared emitter on its own, whose `User.`
    /// bindings are looked up in each system extending it
    user: Option<&'a BTreeMap<String, VfxParam>>,
    /// what's checked is written here; else an emitter inherits it through `extends`, it was
    /// checked on the shared emitter, and only the user parameters it binds are looked up here
    own: bool,
    out: Vec<String>,
    /// the user parameters inherited parts bind that the system doesn't declare
    unbound: Vec<String>,
}

impl<'a> Check<'a> {
    fn new(user: Option<&'a BTreeMap<String, VfxParam>>) -> Self {
        Check { user, own: true, out: vec![], unbound: vec![] }
    }

    fn say(&mut self, what: String) {
        self.out.push(what);
    }

    /// One of the system's user parameters: a name a binding can read, a type, a default of it.
    fn param(&mut self, name: &str, p: &VfxParam) {
        let at = format!("user.{name}");
        let mut chars = name.chars();
        if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            self.say(format!("{at}: a name starts with a letter and has letters, digits and _"));
        }
        let Some(ty) = p.kind() else {
            return self.say(format!("{at}: type \"{}\": {}", p.ty, VFX_TYPES.join(", ")));
        };
        if ty == VfxType::Enum && p.values.is_empty() {
            self.say(format!("{at}: an enum needs values"));
        } else if let Some(why) = p.refuses(&p.default) {
            self.say(format!("{at}: default {why}"));
        }
        let number = |n: Option<&Number>| n.map(Number::to_string).unwrap_or_default();
        let ((lo, hi), v) = (p.limits(), p.default.as_f64());
        if lo.zip(hi).is_some_and(|(lo, hi)| lo > hi) {
            self.say(format!("{at}: min {} is over max {}", number(p.min.as_ref()), number(p.max.as_ref())));
        } else {
            if v.zip(lo).is_some_and(|(v, lo)| v < lo) {
                self.say(format!("{at}: default {} is under min {}", p.default, number(p.min.as_ref())));
            }
            if v.zip(hi).is_some_and(|(v, hi)| v > hi) {
                self.say(format!("{at}: default {} is over max {}", p.default, number(p.max.as_ref())));
            }
        }
    }

    /// How a system (or an emitter) thins out.
    fn scalability(&mut self, at: &str, s: &VfxScalability) {
        if s.max_distance < 0.0 {
            self.say(format!("{at}: max_distance {}: 0 (no limit) or more", s.max_distance));
        }
        let scale = &s.spawn_scale;
        for (level, v) in [("low", scale.low), ("medium", scale.medium), ("high", scale.high)] {
            if !(0.0..=1.0).contains(&v) {
                self.say(format!("{at}: spawn_scale {level} {v}: 0 to 1"));
            }
        }
    }

    /// One lane's modules, the system's own (`at` empty) or an emitter's.
    fn lane(&mut self, at: &str, modules: &[VfxModule], lane: VfxLane) {
        let path = dot(at, lane.name());
        if self.own && modules.len() > VFX_MAX_MODULES {
            self.say(format!("{path}: {} modules: {VFX_MAX_MODULES} at most", modules.len()));
        }
        for (i, m) in modules.iter().enumerate() {
            self.module(&format!("{path}[{}]", key(&m.id, i)), m, lane);
        }
    }

    /// One module: one of the catalogue, standing in a lane it may, its inputs ones it has, each
    /// value what the input takes.
    fn module(&mut self, p: &str, m: &VfxModule, lane: VfxLane) {
        let own = self.own;
        let Some(def) = m.def() else {
            if own {
                let names: Vec<&str> = VFX_CATALOGUE.iter().map(|d| d.name).collect();
                self.say(format!("{p}: module \"{}\", no such module ({})", m.module, names.join(", ")));
            }
            return;
        };
        if own && !def.lanes.contains(&lane) {
            let lanes: Vec<&str> = def.lanes.iter().map(|l| l.name()).collect();
            let goes = if lane.is_system() { "the system's lanes take no module yet".to_string() } else { format!("it goes in {}", either(&lanes)) };
            self.say(format!("{p}: module \"{}\" doesn't stand in {} ({goes})", m.module, lane.name()));
        }
        for (k, v) in &m.inputs {
            let Some(input) = def.input(k) else {
                if own {
                    let names: Vec<&str> = def.inputs.iter().map(|i| i.name).collect();
                    self.say(format!("{p}: \"{}\" has no input \"{k}\" ({})", m.module, names.join(", ")));
                }
                continue;
            };
            let at = format!("{p}.{k}");
            self.value(&at, v, Some(Want::of(input.pin)), Reads::Lane(lane));
            // a bounded input's number, or a range's two ends
            if let (true, Some([lo, hi])) = (own, input.range) {
                let numbers = match VfxBind::read(v) {
                    Ok(VfxBind::Const(c)) => c.as_f64().into_iter().collect(),
                    Ok(VfxBind::Range(ends)) => ends.to_vec(),
                    _ => vec![],
                };
                for x in numbers.into_iter().filter(|x| !(lo..=hi).contains(x)) {
                    self.say(format!("{at}: {x}: {lo} to {hi}"));
                }
            }
        }
        if own {
            for input in def.inputs.iter().filter(|i| i.required() && !m.inputs.contains_key(i.name)) {
                self.say(format!("{p}: \"{}\" needs \"{}\"", m.module, input.name));
            }
        }
    }

    /// One value at `at`, a constant or a binding, as `want` says (none: what it must be isn't
    /// known here, so only the binding is read), read where `reads` says.
    fn value(&mut self, at: &str, v: &Value, want: Option<Want>, reads: Reads) {
        let bind = match (want, v.as_str()) {
            // an attribute's name, as `toward` takes one, reads as its binding would
            (Some(Want::Attr), Some(name)) => VfxBind::Attr(name.to_string()),
            _ => match VfxBind::read(v) {
                Ok(bind) => bind,
                Err(e) if self.own => return self.say(format!("{at}: {e}")),
                Err(_) => return,
            },
        };
        if let Some(name) = bind.user() {
            return self.user_param(at, name, want);
        }
        if !self.own {
            return;
        }
        match bind {
            VfxBind::Const(c) => {
                if let Some(want) = want {
                    self.constant(at, &c, want);
                }
            }
            VfxBind::Range([lo, hi]) => {
                if lo > hi {
                    self.say(format!("{at}: range [{lo}, {hi}]: the first can't be over the second"));
                }
                // a number drawn each time: a float, or an int when both ends are whole
                let fits = |w: Want| if let Want::Type(VfxType::Int) = w { lo.fract() == 0.0 && hi.fract() == 0.0 } else { w.takes(VfxType::Float) };
                if let Some(w) = want.filter(|&w| !fits(w)) {
                    self.say(format!("{at}: {} is needed, got a range", w.name()));
                }
            }
            VfxBind::Curve(points) => {
                self.points(at, &points);
                if let Some(w) = want.filter(|w| !matches!(w, Want::Type(VfxType::Float) | Want::Curve)) {
                    self.say(format!("{at}: {} is needed, got a curve", w.name()));
                }
            }
            VfxBind::Attr(name) => self.attr(at, &name, want, reads),
            VfxBind::User(_) => {}
        }
    }

    /// A constant: a value of the type, one of the names, a curve's points.
    fn constant(&mut self, at: &str, c: &Value, want: Want) {
        match want {
            Want::Type(t) if !t.fits(c) => self.say(format!("{at}: {} is needed, got {}", a_type(t), shape(c))),
            Want::Names(names) => match c.as_str() {
                Some(s) if names.contains(&s) => {}
                Some(s) => self.say(format!("{at}: \"{s}\": {}", names.join(", "))),
                None => self.say(format!("{at}: an enum name is needed, got {}", shape(c))),
            },
            Want::Curve => match VfxBind::points(c) {
                Some(points) => self.points(at, &points),
                None if c.is_number() => {}
                None => self.say(format!("{at}: a curve is needed, got {}", shape(c))),
            },
            Want::Event if !VfxPin::Event.fits(c) => self.say(format!("{at}: an event's name is needed, got {}", shape(c))),
            // a name was read as an attribute
            Want::Attr => self.say(format!("{at}: {} is needed, got {}", want.name(), shape(c))),
            Want::Type(_) | Want::Event => {}
        }
    }

    /// An attribute read by name: one there is, readable here, of a type that gives what's
    /// wanted.
    fn attr(&mut self, at: &str, name: &str, want: Option<Want>, reads: Reads) {
        let Some(attr) = vfx_attribute(name) else {
            return self.say(format!("{at}: attribute \"{name}\", no such attribute"));
        };
        if VfxNamespace::split(name).is_some_and(|(ns, _)| !reads.can(ns)) {
            self.say(format!("{at}: \"{name}\" can't be read in {}", reads.name()));
        }
        if let Some(w) = want.filter(|w| !w.takes(attr.ty)) {
            self.say(format!("{at}: {} is needed, got {name} ({})", w.name(), a_type(attr.ty)));
        }
    }

    /// A user parameter a binding reads: one the system declares, of a type that gives what's
    /// wanted. A name an inherited part binds and the system doesn't declare is kept for one line
    /// on its emitter; with no table (a shared emitter on its own) nothing is looked up.
    fn user_param(&mut self, at: &str, name: &str, want: Option<Want>) {
        let Some(table) = self.user else { return };
        match table.get(name) {
            None if self.own => {
                let declared = if table.is_empty() { "it has none".to_string() } else { table.keys().map(String::as_str).collect::<Vec<_>>().join(", ") };
                self.say(format!("{at}: user parameter \"{name}\", the system has no such parameter ({declared})"));
            }
            None => {
                if !self.unbound.iter().any(|n| n == name) {
                    self.unbound.push(name.to_string());
                }
            }
            Some(p) => {
                if let Some((w, ty)) = want.zip(p.kind()).filter(|&(w, ty)| !w.takes(ty)) {
                    self.say(format!("{at}: {} is needed, got User.{name} ({})", w.name(), a_type(ty)));
                }
            }
        }
    }

    /// A curve's points: 2 to 16 of them, their ages from 0 to 1 in order.
    fn points(&mut self, at: &str, points: &[[f64; 2]]) {
        if points.len() > VFX_MAX_CURVE_POINTS {
            self.say(format!("{at}: curve of {} points: {VFX_MAX_CURVE_POINTS} at most", points.len()));
        }
        if points.len() < 2 || points.iter().any(|p| !(0.0..=1.0).contains(&p[0])) || points.windows(2).any(|w| w[0][0] > w[1][0]) {
            self.say(format!("{at}: curve: 2 or more points, ages from 0 to 1 in order"));
        }
    }

    fn renderers(&mut self, at: &str, renderers: &[VfxRenderer]) {
        for (i, r) in renderers.iter().enumerate() {
            self.renderer(&format!("{}[{}]", dot(at, "renderers"), key(&r.id, i)), r);
        }
    }

    /// One renderer: of a type that's built, its fields as that type has them.
    fn renderer(&mut self, p: &str, r: &VfxRenderer) {
        let own = self.own;
        match r.ty.as_str() {
            "light" => {
                if own && !r.kind.is_empty() && !VFX_LIGHT_KINDS.contains(&r.kind.as_str()) {
                    self.say(format!("{p}: kind \"{}\": {} (a particle light is a point light)", r.kind, either(&VFX_LIGHT_KINDS)));
                }
                for (k, v, ty) in [("color", &r.color, VfxType::Color), ("intensity", &r.intensity, VfxType::Float), ("range", &r.range, VfxType::Float)] {
                    let Some(v) = v else { continue };
                    let at = format!("{p}.{k}");
                    self.value(&at, v, Some(Want::Type(ty)), Reads::Renderer);
                    match (k, v.as_f64()) {
                        ("range", Some(x)) if own && x <= 0.0 => self.say(format!("{at}: {v}: over 0")),
                        ("intensity", Some(x)) if own && x < 0.0 => self.say(format!("{at}: {v}: 0 or more")),
                        _ => {}
                    }
                }
            }
            _ if !own => {}
            "sprite" | "mesh" => self.drawn(p, r),
            t if VFX_RESERVED.contains(&t) => self.say(format!("{p}: type \"{t}\" isn't built yet: {t}s come later (use sprite or mesh)")),
            t => self.say(format!("{p}: type \"{t}\": {} ({} isn't built yet)", either(&VFX_RENDERERS), either(&VFX_RESERVED))),
        }
    }

    /// A sprite's or a mesh's own fields.
    fn drawn(&mut self, p: &str, r: &VfxRenderer) {
        if r.texture.is_empty() {
            self.say(format!("{p}: no texture"));
        }
        for (what, v, names) in [("blend", &r.blend, &VFX_BLENDS[..]), ("facing", &r.facing, &VFX_FACINGS[..]), ("pixel_style", &r.pixel_style, &VFX_PIXEL_STYLES[..])] {
            if !v.is_empty() && !names.contains(&v.as_str()) {
                self.say(format!("{p}: {what} \"{v}\": {}", either(names)));
            }
        }
        if !(0.0..=4.0).contains(&r.glow) {
            self.say(format!("{p}: glow {}: 0 to 4", r.glow));
        }
        if let Some(soft) = r.soft.filter(|s| !(0.0..=4.0).contains(s)) {
            self.say(format!("{p}: soft {soft}: 0 to 4 cells"));
        }
        if r.ty == "mesh" && !FX_SHAPES.contains(&r.shape.as_str()) {
            self.say(format!("{p}: shape \"{}\": {}", r.shape, FX_SHAPES.join(", ")));
        }
        if let Some(f) = &r.flipbook {
            if f.columns == 0 {
                self.say(format!("{p}: flipbook: {} columns: 1 or more", f.columns));
            }
            if f.frames == 0 || f.frames > 64 {
                self.say(format!("{p}: flipbook: {} frames: 1 to 64", f.frames));
            }
            if !(f.fps > 0.0 && f.fps <= 60.0) {
                self.say(format!("{p}: flipbook: {} frames a second: over 0, up to 60", f.fps));
            }
            if !VFX_FLIPBOOK_MODES.contains(&f.mode.as_str()) {
                self.say(format!("{p}: flipbook: mode \"{}\": {}", f.mode, either(&VFX_FLIPBOOK_MODES)));
            }
        }
    }

    /// An emitter's handlers: each listens for an event and does something, and a system it
    /// spawns is there, its user parameters set as that system has them (`system`: a system's
    /// user parameters by id), each value read in this system.
    fn handlers(&mut self, at: &str, on: &[VfxHandler], system: &dyn Fn(&str) -> Option<BTreeMap<String, VfxParam>>) {
        let own = self.own;
        for (i, h) in on.iter().enumerate() {
            let p = format!("{}[{}]", dot(at, "on"), key(&h.id, i));
            if own && h.event.is_empty() {
                self.say(format!("{p}: no event"));
            }
            if own && h.actions.is_empty() {
                self.say(format!("{p}: no actions"));
            }
            for (j, act) in h.actions.iter().enumerate() {
                let ap = format!("{p}.do[{j}]");
                let spawns = act.action == "spawn_system" && !act.system.is_empty();
                if own && !VFX_ACTIONS.contains(&act.action.as_str()) {
                    self.say(format!("{ap}: action \"{}\": {}", act.action, either(&VFX_ACTIONS)));
                } else if own && act.action == "spawn_system" && act.system.is_empty() {
                    self.say(format!("{ap}: spawn_system names no system"));
                }
                let nested = if spawns { system(&act.system) } else { None };
                if own && spawns && nested.is_none() {
                    self.say(format!("{ap}: spawns \"{}\", no such system", act.system));
                }
                for (k, v) in &act.params {
                    let param_at = format!("{ap}.params.{k}");
                    match nested.as_ref().map(|user| user.get(k)) {
                        Some(None) if own => self.say(format!("{ap}.params: \"{k}\": the system \"{}\" has no such user parameter", act.system)),
                        Some(None) => {}
                        Some(Some(param)) => {
                            let names: Vec<&str> = param.values.iter().map(String::as_str).collect();
                            let want = match param.kind() {
                                Some(VfxType::Enum) => Some(Want::Names(&names)),
                                ty => ty.map(Want::Type),
                            };
                            self.value(&param_at, v, want, Reads::Action);
                        }
                        None => self.value(&param_at, v, None, Reads::Action),
                    }
                }
            }
        }
    }

    /// Node ids once each among `nodes` (path, id, whether it's written here): two that are both
    /// inherited are said on the shared emitter.
    fn ids(&mut self, nodes: &[(String, &str, bool)]) {
        for (i, (path, id, own)) in nodes.iter().enumerate() {
            let first = nodes[..i].iter().find(|(_, other, _)| !id.is_empty() && other == id);
            if first.is_some_and(|(_, _, first)| *own || *first) {
                self.say(format!("{path}: id \"{id}\" twice (an id names one node in a system)"));
            }
        }
    }

    /// One emitter: `written` as its record or its system writes it, `played` as it plays (the
    /// same unless it `inherits` from a shared emitter), `at` its path (empty: a shared emitter's
    /// own record). Each lane, its renderers and its handlers are its own where it writes them,
    /// else they're the shared emitter's, whole.
    fn emitter(&mut self, at: &str, written: &VfxEmitter, played: &VfxEmitter, inherits: bool, system: &dyn Fn(&str) -> Option<BTreeMap<String, VfxParam>>) {
        if let Some(n) = written.max_particles.filter(|&n| n > VFX_MAX_PARTICLES_EMITTER) {
            self.say(at_said(at, format!("max_particles {n}: {VFX_MAX_PARTICLES_EMITTER} at most")));
        }
        if let Some(sim) = written.sim.as_deref().filter(|s| !VFX_SIM_MODES.contains(s)) {
            self.say(at_said(at, format!("sim \"{sim}\": {}", either(&VFX_SIM_MODES))));
        }
        if let Some(s) = &written.scalability {
            self.scalability(&dot(at, "scalability"), s);
        }
        let mut nodes = vec![];
        for lane in VfxLane::EMITTER {
            self.own = !inherits || writes(written, lane);
            let modules = played.lane(lane);
            self.lane(at, modules, lane);
            let path = dot(at, lane.name());
            nodes.extend(modules.iter().map(|m| (format!("{path}[{}]", m.id), m.id.as_str(), self.own)));
        }
        let renderers = played.renderers.as_deref().unwrap_or(&[]);
        self.own = !inherits || written.renderers.is_some();
        self.renderers(at, renderers);
        nodes.extend(renderers.iter().map(|r| (format!("{}[{}]", dot(at, "renderers"), r.id), r.id.as_str(), self.own)));
        let on = played.on.as_deref().unwrap_or(&[]);
        self.own = !inherits || written.on.is_some();
        self.handlers(at, on, system);
        nodes.extend(on.iter().map(|h| (format!("{}[{}]", dot(at, "on"), h.id), h.id.as_str(), self.own)));
        self.own = true;
        self.ids(&nodes);
        // a burst over its cap (unwritten: none), unless both are the shared emitter's
        if !inherits || written.spawn.is_some() || written.max_particles.is_some() {
            let cap = played.max_particles.unwrap_or(0);
            let path = dot(at, "spawn");
            for (i, m) in played.lane(VfxLane::Spawn).iter().enumerate().filter(|(_, m)| m.module == "spawn_burst") {
                let count = match m.input("count").map(|v| VfxBind::read(&v)) {
                    Some(Ok(VfxBind::Const(c))) => c.as_f64(),
                    Some(Ok(VfxBind::Range([_, most]))) => Some(most),
                    _ => None,
                };
                if let Some(n) = count.filter(|&n| n > f64::from(cap)) {
                    self.say(format!("{path}[{}]: a burst of {n}, over max_particles {cap}", key(&m.id, i)));
                }
            }
        }
        // on the GPU it must be cosmetic: what keeps it on the CPU is said where it's written, and
        // what it inherits along with a "gpu" it inherits is said on the shared emitter
        if played.sim() == "gpu" {
            let own = if inherits && written.sim.is_none() { written } else { played };
            for (path, why) in own.cpu_parts() {
                self.say(format!("{}: {why}: sim \"gpu\" is for cosmetic emitters", dot(at, &path)));
            }
        }
    }

    /// Events within a system (they don't cross into another): each one a module raises has a
    /// handler listening, and each handler's is raised (by the emitter `from` names, if it does).
    fn events(&mut self, played: &[(String, VfxEmitter)]) {
        let mut raised = vec![];
        for (at, e) in played {
            for lane in VfxLane::EMITTER {
                for (i, m) in e.lane(lane).iter().enumerate() {
                    let input = m.def().and_then(|d| d.inputs.iter().find(|input| input.pin == VfxPin::Event));
                    if let Some(event) = input.and_then(|input| m.inputs.get(input.name)).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        raised.push((format!("{}[{}]", dot(at, lane.name()), key(&m.id, i)), e.id.as_str(), event));
                    }
                }
            }
        }
        let handlers: Vec<(String, &VfxHandler)> = played.iter().flat_map(|(at, e)| e.on.iter().flatten().enumerate().map(move |(i, h)| (format!("{at}.on[{}]", key(&h.id, i)), h))).collect();
        for (path, from, event) in &raised {
            if !handlers.iter().any(|(_, h)| h.event == *event && (h.from.is_empty() || h.from == *from)) {
                self.say(format!("{path}: raises event \"{event}\", and no handler in this system listens for it"));
            }
        }
        for (path, h) in &handlers {
            if h.event.is_empty() {
                continue;
            }
            if !h.from.is_empty() && !played.iter().any(|(_, e)| e.id == h.from) {
                self.say(format!("{path}: from \"{}\", no such emitter in this system", h.from));
            } else if !raised.iter().any(|(_, from, event)| *event == h.event && (h.from.is_empty() || h.from == *from)) {
                self.say(format!("{path}: handles event \"{}\", which no module raises", h.event));
            }
        }
    }
}

impl VfxParam {
    /// Why `v` can't be its value, as the check says it ("1.5 is not an int", "\"c\" is not one
    /// of a, b"); none when it can, or when its type is one the check refuses anyway.
    pub fn refuses(&self, v: &Value) -> Option<String> {
        let ty = self.kind()?;
        if !ty.fits(v) {
            return Some(format!("{v} is not {}", a_type(ty)));
        }
        let name = v.as_str().filter(|s| ty == VfxType::Enum && !self.values.iter().any(|n| n == s))?;
        Some(format!("\"{name}\" is not one of {}", self.values.join(", ")))
    }
}

impl VfxSystem {
    /// What's wrong with it, as the content check says it (without the `vfx/<id>: ` in front):
    /// its own fields, user parameters and lanes, each emitter as it plays, and its events.
    /// `shared` gives a shared emitter by id, for `extends`: what an emitter inherits is checked
    /// on the shared emitter, but for the user parameters it binds, which are looked up here.
    /// `system` gives a system's user parameters by id, for what its handlers spawn.
    pub fn problems(&self, shared: &dyn Fn(&str) -> Option<VfxEmitter>, system: &dyn Fn(&str) -> Option<BTreeMap<String, VfxParam>>) -> Vec<String> {
        let mut c = Check::new(Some(&self.user));
        if !is_slug(&self.id) {
            c.say("its id must be lowercase letters, digits and _".to_string());
        }
        if !(0.0..=VFX_MAX_SECONDS).contains(&self.duration) {
            c.say(format!("duration {} s: 0 to {VFX_MAX_SECONDS}", self.duration));
        }
        if !self.placement.is_empty() && !VFX_PLACEMENTS.contains(&self.placement.as_str()) {
            c.say(format!("placement \"{}\": {}", self.placement, either(&VFX_PLACEMENTS)));
        }
        let area = &self.area;
        if !area.distribute.is_empty() && !VFX_DISTRIBUTIONS.contains(&area.distribute.as_str()) {
            c.say(format!("area.distribute \"{}\": {}", area.distribute, either(&VFX_DISTRIBUTIONS)));
        }
        if area.spacing <= 0.0 {
            c.say(format!("area.spacing {} cells: over 0", area.spacing));
        }
        if !(0.0..=1.0).contains(&area.jitter) {
            c.say(format!("area.jitter {}: 0 to 1", area.jitter));
        }
        if area.size.iter().any(|&e| e <= 0.0) {
            c.say(format!("area.size {:?}: over 0 on both sides", area.size));
        }
        if self.user.len() > VFX_MAX_USER {
            c.say(format!("{} user parameters: {VFX_MAX_USER} at most", self.user.len()));
        }
        for (name, p) in &self.user {
            c.param(name, p);
        }
        if self.bounds.extent.iter().any(|&e| e <= 0.0) {
            c.say(format!("bounds: extent {:?}: over 0 on every side", self.bounds.extent));
        }
        c.scalability("scalability", &self.scalability);
        let mut nodes = vec![];
        for lane in [VfxLane::SystemSpawn, VfxLane::SystemUpdate] {
            c.lane("", self.lane(lane), lane);
            nodes.extend(self.lane(lane).iter().map(|m| (format!("{}[{}]", lane.name(), m.id), m.id.as_str(), true)));
        }
        c.ids(&nodes);
        if self.emitters.is_empty() {
            c.say("no emitters: a system needs at least one".to_string());
        }
        if self.emitters.len() > VFX_MAX_EMITTERS {
            c.say(format!("{} emitters: {VFX_MAX_EMITTERS} at most", self.emitters.len()));
        }
        let mut played = vec![];
        for (i, e) in self.emitters.iter().enumerate() {
            let at = format!("emitters[{}]", key(&e.id, i));
            if e.id.is_empty() {
                c.say(format!("{at}: no id"));
            } else if self.emitters[..i].iter().any(|o| o.id == e.id) {
                c.say(format!("{at}: id twice"));
            }
            let base = if e.is_extending() { shared(&e.extends) } else { None };
            match &base {
                None if e.is_extending() => c.say(format!("{at}: extends \"{}\", no such shared emitter (content/data/emitters/)", e.extends)),
                Some(s) if s.is_extending() => c.say(format!("{at}: extends \"{}\", which itself extends \"{}\": one level only", e.extends, s.extends)),
                _ => {}
            }
            let p = base.as_ref().map_or_else(|| e.clone(), |s| e.resolved(s));
            c.emitter(&at, e, &p, base.is_some(), system);
            for name in std::mem::take(&mut c.unbound) {
                c.say(format!("{at}: extends \"{}\", which binds User.{name}, and this system has no such user parameter", e.extends));
            }
            played.push((at, p));
        }
        let total: u64 = played.iter().map(|(_, e)| u64::from(e.max_particles.unwrap_or(0))).sum();
        if total > u64::from(VFX_MAX_PARTICLES_SYSTEM) {
            c.say(format!("max_particles add up to {total} over its emitters: {VFX_MAX_PARTICLES_SYSTEM} at most"));
        }
        c.events(&played);
        c.out
    }

    /// The systems it spawns as it plays: its emitters' handlers' `spawn_system` actions
    /// (`extends` followed, `shared` giving a shared emitter by id), each with its path.
    pub fn spawns(&self, shared: &dyn Fn(&str) -> Option<VfxEmitter>) -> Vec<(String, String)> {
        let mut out = vec![];
        for (i, e) in self.emitters.iter().enumerate() {
            let base = if e.on.is_none() && e.is_extending() { shared(&e.extends) } else { None };
            let on = e.on.as_deref().or(base.as_ref().and_then(|s| s.on.as_deref())).unwrap_or(&[]);
            for (j, h) in on.iter().enumerate() {
                for (k, act) in h.actions.iter().enumerate() {
                    if act.action == "spawn_system" && !act.system.is_empty() {
                        out.push((format!("emitters[{}].on[{}].do[{k}]", key(&e.id, i), key(&h.id, j)), act.system.clone()));
                    }
                }
            }
        }
        out
    }

    /// The pictures its emitters' own renderers draw (one an emitter inherits is the shared
    /// emitter's): each sprite's or mesh's path, what the picture is to it ("texture", or
    /// "flipbook sheet") and its file under assets/.
    pub fn textures(&self) -> Vec<(String, &'static str, &str)> {
        let mut out = vec![];
        for (i, e) in self.emitters.iter().enumerate() {
            out.extend(pictures(&format!("emitters[{}]", key(&e.id, i)), e.renderers.as_deref().unwrap_or(&[])));
        }
        out
    }
}

impl VfxEmitter {
    /// What's wrong with a shared emitter (an `emitters` record) on its own, as the content check
    /// says it (without the `emitters/<id>: ` in front), its paths starting at the record.
    /// `shared` gives a shared emitter by id (one that extends is wrong, and a loop of them is
    /// said too), `system` a system's user parameters by id (for what its handlers spawn). The
    /// user parameters it binds and the events it raises are checked in each system extending it.
    pub fn problems(&self, shared: &dyn Fn(&str) -> Option<VfxEmitter>, system: &dyn Fn(&str) -> Option<BTreeMap<String, VfxParam>>) -> Vec<String> {
        let mut c = Check::new(None);
        if !is_slug(&self.id) {
            c.say("its id must be lowercase letters, digits and _".to_string());
        }
        if let Some(way) = extends_loop(self, shared) {
            c.say(format!("extends loops back: {}", way.join(" -> ")));
        }
        if self.is_extending() {
            c.say(format!("extends \"{}\": a shared emitter doesn't extend another (one level only)", self.extends));
        }
        c.emitter("", self, self, false, system);
        c.out
    }

    /// The pictures its renderers draw, as `VfxSystem::textures` says them, paths from the record.
    pub fn textures(&self) -> Vec<(String, &'static str, &str)> {
        pictures("", self.renderers.as_deref().unwrap_or(&[]))
    }
}

/// The way a shared emitter's `extends` comes back round to it, if it does: its id, each it
/// extends in turn, its id again. One that only leads into a loop isn't in it.
fn extends_loop(e: &VfxEmitter, shared: &dyn Fn(&str) -> Option<VfxEmitter>) -> Option<Vec<String>> {
    let mut way = vec![e.id.clone()];
    let mut next = e.extends.clone();
    while !next.is_empty() && !way[1..].contains(&next) {
        if next == e.id {
            way.push(next);
            return Some(way);
        }
        let after = shared(&next)?.extends;
        way.push(next);
        next = after;
    }
    None
}

/// The pictures renderers draw: each sprite's or mesh's path, what the picture is to it and its
/// file under assets/.
fn pictures<'a>(at: &str, renderers: &'a [VfxRenderer]) -> Vec<(String, &'static str, &'a str)> {
    let drawn = renderers.iter().enumerate().filter(|(_, r)| matches!(r.ty.as_str(), "sprite" | "mesh") && !r.texture.is_empty());
    drawn.map(|(i, r)| (format!("{}[{}]", dot(at, "renderers"), key(&r.id, i)), if r.flipbook.is_some() { "flipbook sheet" } else { "texture" }, r.texture.as_str())).collect()
}

/// Every system by id with the systems it spawns, each action's path and the system it names.
type Spawns = BTreeMap<String, Vec<(String, String)>>;

/// Nested systems that loop back on themselves, and nesting deeper than `VFX_MAX_NESTING` hops,
/// as the content check says it (with `vfx/<id>: ` in front). `spawns` has every system by id
/// with what it spawns (`VfxSystem::spawns`); a system it names that isn't there is said on its
/// own. A loop is said on each system in it, the shortest way round from that one; a depth on
/// each system whose own longest chain is over the limit (a way round a loop isn't counted).
pub fn vfx_nesting_problems(spawns: &BTreeMap<String, Vec<(String, String)>>) -> Vec<String> {
    let reach: BTreeMap<&str, BTreeSet<&str>> = spawns.keys().map(|a| (a.as_str(), reached(spawns, a))).collect();
    let mut memo = BTreeMap::new();
    let mut out = vec![];
    for a in spawns.keys() {
        if let Some((path, way)) = loop_back(spawns, a) {
            out.push(format!("vfx/{a}: {path}: nested systems loop back on themselves: {}", way.join(" -> ")));
        }
        let chain = deepest(spawns, a, &reach, &mut memo);
        if chain.len() > VFX_MAX_NESTING + 1 {
            out.push(format!("vfx/{a}: nested systems go {} deep ({}): {VFX_MAX_NESTING} at most", chain.len() - 1, chain.join(" -> ")));
        }
    }
    out
}

/// The systems one spawns that are there: each action's path and the system.
fn spawned<'a>(spawns: &'a Spawns, id: &str) -> Vec<(&'a str, &'a str)> {
    spawns.get(id).into_iter().flatten().filter(|(_, s)| spawns.contains_key(s)).map(|(p, s)| (p.as_str(), s.as_str())).collect()
}

/// Every system one leads to, nested in turn.
fn reached<'a>(spawns: &'a Spawns, a: &'a str) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut todo = vec![a];
    while let Some(u) = todo.pop() {
        for (_, v) in spawned(spawns, u) {
            if seen.insert(v) {
                todo.push(v);
            }
        }
    }
    seen
}

/// The shortest way from system `a` back to itself, if there's one (breadth first, its actions
/// in order): the path of `a`'s action it starts with, and the systems on the way, `a` first and
/// last.
fn loop_back<'a>(spawns: &'a Spawns, a: &'a str) -> Option<(&'a str, Vec<&'a str>)> {
    // each system reached: the one it was reached from, and the action of `a` the way began with
    let mut from: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    let mut queue = VecDeque::new();
    for (path, s) in spawned(spawns, a) {
        if s == a {
            return Some((path, vec![a, a]));
        }
        if let Entry::Vacant(e) = from.entry(s) {
            e.insert((a, path));
            queue.push_back(s);
        }
    }
    while let Some(u) = queue.pop_front() {
        let first = from[u].1;
        for (_, v) in spawned(spawns, u) {
            if v == a {
                let mut way = vec![a, u];
                let mut at = u;
                while from[at].0 != a {
                    at = from[at].0;
                    way.insert(1, at);
                }
                way.push(a);
                return Some((first, way));
            }
            if let Entry::Vacant(e) = from.entry(v) {
                e.insert((u, first));
                queue.push_back(v);
            }
        }
    }
    None
}

/// The longest chain of nested systems from `a`, `a` first. A system that comes back round to
/// the one spawning it isn't followed (that's a loop, said on its own), so every chain ends.
fn deepest<'a>(spawns: &'a Spawns, a: &'a str, reach: &BTreeMap<&'a str, BTreeSet<&'a str>>, memo: &mut BTreeMap<&'a str, Vec<&'a str>>) -> Vec<&'a str> {
    if let Some(chain) = memo.get(a) {
        return chain.clone();
    }
    let mut best = vec![a];
    for (_, b) in spawned(spawns, a) {
        if reach.get(b).is_some_and(|r| r.contains(a)) {
            continue;
        }
        let chain = deepest(spawns, b, reach, memo);
        if chain.len() >= best.len() {
            best = std::iter::once(a).chain(chain).collect();
        }
    }
    memo.insert(a, best.clone());
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use serde_json::json;

    // The design's worked examples as it writes them: `fire_burst`, `ember_sparks` and `sparks`
    // in docs/vfx.md ("The record"), `fireflies` and `fireball` in
    // docs/research/vfx-niagara-mapping.md (D4).
    const FIRE_BURST: &str = r##"{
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
}"##;

    const FIREFLIES: &str = r##"{
  "id": "fireflies",
  "name": "Fireflies",
  "duration": 0,
  "loop": true,
  "seed": 3,
  "bounds": { "centre": [0, 1, 0], "extent": [8, 3, 8] },
  "user": { "Count": { "type": "int", "default": 30, "min": 0, "max": 200 } },
  "scalability": { "max_distance": 40, "spawn_scale": { "low": 0.25, "medium": 0.6, "high": 1.0 } },
  "emitters": [
    {
      "id": "flies",
      "max_particles": 200,
      "update": [{ "module": "spawn_rate", "per_second": { "attr": "User.Count" }, "while": { "attr": "Engine.Night" } }],
      "particle_spawn": [
        { "module": "initial_position", "shape": "box", "size": [16, 2, 16], "offset": [0, 1, 0] },
        { "module": "initial_lifetime", "seconds": { "range": [3, 6] } },
        { "module": "initial_size", "size": 0.08 },
        { "module": "initial_color", "color": "#d6ff7a" }
      ],
      "particle_update": [
        { "module": "curl_noise", "strength": 0.4, "frequency": 0.3 },
        { "module": "colour_by_age", "alpha": { "curve": [[0, 0], [0.2, 1], [0.8, 1], [1, 0]] } }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 3.0 }
      ]
    }
  ]
}"##;

    const FIREBALL: &str = r##"{
  "id": "fireball",
  "name": "Fireball",
  "duration": 0.5,
  "user": { "Colour": { "type": "color", "default": "#ff8a3d" } },
  "emitters": [
    {
      "id": "head",
      "max_particles": 1,
      "spawn": [{ "module": "spawn_burst", "count": 1, "at": 0.0 }],
      "particle_spawn": [
        { "module": "initial_lifetime", "seconds": 0.5 },
        { "module": "initial_velocity", "shape": "direction", "toward": "Engine.Target", "speed": 8 },
        { "module": "emit_on_death", "event": "Landed" }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 3.0, "size": 0.5 },
        { "type": "ribbon", "texture": "fx/trail.png", "width": { "curve": [[0, 0.3], [1, 0]] }, "length": 0.4, "blend": "additive", "glow": 2.0 }
      ]
    },
    {
      "id": "impact",
      "max_particles": 0,
      "on": [{ "event": "Landed", "from": "head", "do": [{ "action": "spawn_system", "system": "fire_burst", "params": { "Colour": { "user": "Colour" } } }] }]
    }
  ]
}"##;

    const EMBER_SPARKS: &str = r##"{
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
}"##;

    const SPARKS: &str = r##"{
  "id": "sparks",
  "extends": "ember_sparks",
  "max_particles": 32,
  "particle_update": [
    { "module": "gravity", "accel": -4.0 },
    { "module": "drag", "amount": 1.2 },
    { "module": "scale_by_age", "curve": [[0, 1], [1, 0]] }
  ]
}"##;

    /// Reads `text` as a space's file is read (JSON, then the record), writes it with `to_text`
    /// and reads that back: the same record, and the writer's text the same the second time.
    /// What differs between the JSON as written and as written back comes out (`drift`).
    fn round_trip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(text: &str) -> Vec<String> {
        let value: Value = serde_json::from_str(text).unwrap();
        let record: T = serde_json::from_value(value.clone()).unwrap();
        let written = crate::to_text(&record);
        let back: Value = serde_json::from_str(&written).unwrap();
        let again: T = serde_json::from_value(back.clone()).unwrap();
        assert_eq!(again, record, "read back the same");
        assert_eq!(crate::to_text(&again), written, "written the same the second time");
        let mut out = vec![];
        drift("", &value, &back, &mut out);
        out
    }

    /// What differs between two JSON values, layout aside: an object's keys or their order, or a
    /// value (a list of scalars as one; `0` and `0.0` differ). Lists of objects go item by item,
    /// by `id` where an item has one.
    fn drift(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                let (kx, ky): (Vec<&str>, Vec<&str>) = (x.keys().map(String::as_str).collect(), y.keys().map(String::as_str).collect());
                if kx != ky {
                    out.push(format!("{path}: keys {} -> {}", kx.join(", "), ky.join(", ")));
                }
                for (k, v) in x {
                    if let Some(w) = y.get(k) {
                        drift(&if path.is_empty() { k.clone() } else { format!("{path}.{k}") }, v, w, out);
                    }
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() && x.iter().any(|v| v.is_array() || v.is_object()) => {
                for (i, (v, w)) in x.iter().zip(y).enumerate() {
                    let key = v.get("id").and_then(Value::as_str).map_or_else(|| i.to_string(), str::to_string);
                    drift(&format!("{path}[{key}]"), v, w, out);
                }
            }
            _ => {
                if a != b {
                    out.push(format!("{path}: {a} -> {b}"));
                }
            }
        }
    }

    #[test]
    fn the_worked_examples_read_and_write_back_the_same() {
        // all but what the writer spells its own way: a number of a typed field with its point,
        // and keys a renderer doesn't know (a reserved ribbon's) after those it does
        assert_eq!(
            round_trip::<VfxSystem>(FIRE_BURST),
            ["bounds.centre: [0,1,0] -> [0.0,1.0,0.0]", "bounds.extent: [2,2,2] -> [2.0,2.0,2.0]", "scalability.max_distance: 30 -> 30.0"]
        );
        assert_eq!(
            round_trip::<VfxSystem>(FIREFLIES),
            ["duration: 0 -> 0.0", "bounds.centre: [0,1,0] -> [0.0,1.0,0.0]", "bounds.extent: [8,3,8] -> [8.0,3.0,8.0]", "scalability.max_distance: 40 -> 40.0"]
        );
        assert_eq!(
            round_trip::<VfxSystem>(FIREBALL),
            ["emitters[head].renderers[1]: keys type, texture, width, length, blend, glow -> type, texture, blend, glow, width, length"]
        );
        assert_eq!(round_trip::<VfxEmitter>(EMBER_SPARKS), Vec::<String>::new());
        assert_eq!(round_trip::<VfxEmitter>(SPARKS), Vec::<String>::new());

        // read into their fields
        let burst: VfxSystem = serde_json::from_str(FIRE_BURST).unwrap();
        assert_eq!((burst.duration, burst.seed, burst.looping, burst.bounds.extent), (0.6, 7, false, [2.0; 3]));
        assert_eq!(burst.user["Size"].limits(), (Some(0.2), Some(3.0)));
        assert_eq!((burst.user["Colour"].kind(), burst.user["Colour"].default.clone()), (Some(VfxType::Color), json!("#ff8a3d")));
        let sparks = burst.emitter("sparks").unwrap();
        assert_eq!((sparks.max_particles, sparks.lane(VfxLane::ParticleSpawn).len()), (Some(64), 5));
        let sprite = &sparks.renderers.as_ref().unwrap()[0];
        assert_eq!((sprite.ty.as_str(), sprite.facing.as_str(), sprite.blend.as_str(), sprite.glow, sprite.lit), ("sprite", "camera", "additive", 2.0, Some(false)));
        let light = &burst.emitter("flash").unwrap().renderers.as_ref().unwrap()[0];
        assert_eq!((light.kind.as_str(), light.color.clone(), light.range.clone()), ("point", Some(json!({ "user": "Colour" })), Some(json!(4))));
        let flies: VfxSystem = serde_json::from_str(FIREFLIES).unwrap();
        assert!(flies.looping);
        assert_eq!(flies.scalability, VfxScalability { max_distance: 40.0, spawn_scale: VfxSpawnScale { low: 0.25, medium: 0.6, high: 1.0 } });
        assert_eq!((flies.user["Count"].kind(), flies.user["Count"].limits()), (Some(VfxType::Int), (Some(0.0), Some(200.0))));
        let ball: VfxSystem = serde_json::from_str(FIREBALL).unwrap();
        let head = ball.emitter("head").unwrap().renderers.clone().unwrap();
        assert_eq!(head[0].extra.keys().collect::<Vec<_>>(), ["size"], "not a sprite's field: kept as written");
        assert_eq!((head[1].ty.as_str(), head[1].extra.keys().map(String::as_str).collect::<Vec<_>>()), ("ribbon", vec!["width", "length"]));
        let impact = ball.emitter("impact").unwrap();
        assert_eq!(impact.max_particles, Some(0), "written 0 isn't unwritten");
        let on = &impact.on.as_ref().unwrap()[0];
        assert_eq!((on.event.as_str(), on.from.as_str(), on.actions.len()), ("Landed", "head", 1));
        assert_eq!((on.actions[0].action.as_str(), on.actions[0].system.as_str()), ("spawn_system", "fire_burst"));
        assert_eq!(on.actions[0].params["Colour"], json!({ "user": "Colour" }));
    }

    #[test]
    fn every_default() {
        // nothing written reads as the default, and writes back only what's always written
        let s: VfxSystem = serde_json::from_value(json!({})).unwrap();
        assert_eq!(s, VfxSystem::default());
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({ "id": "", "name": "", "duration": 0.0, "emitters": [] }));
        let e: VfxEmitter = serde_json::from_value(json!({})).unwrap();
        assert_eq!(e, VfxEmitter::default());
        assert_eq!(serde_json::to_value(&e).unwrap(), json!({ "id": "" }));
        assert_eq!((e.sim(), e.is_extending(), e.max_particles), ("cpu", false, None));
        assert!(VfxLane::ALL.iter().all(|&l| e.lane(l).is_empty()));
        // a default written out is left out
        let written = json!({
            "id": "quiet", "name": "", "duration": 0.0, "loop": false, "seed": 0, "bounds": { "centre": [0.0, 0.0, 0.0], "extent": [1.0, 1.0, 1.0] },
            "user": {}, "scalability": { "max_distance": 0.0, "spawn_scale": { "low": 1.0, "medium": 1.0, "high": 1.0 } }, "spawn": [], "update": [], "emitters": [], "layout": {}
        });
        let quiet: VfxSystem = serde_json::from_value(written).unwrap();
        assert_eq!(serde_json::to_value(&quiet).unwrap(), json!({ "id": "quiet", "name": "", "duration": 0.0, "emitters": [] }));

        // the pieces' own, and a piece written in part taking the rest from them
        assert_eq!(VfxBounds::default(), VfxBounds { centre: [0.0; 3], extent: [1.0; 3] });
        let b: VfxBounds = serde_json::from_value(json!({ "centre": [0, 2, 0] })).unwrap();
        assert_eq!(b, VfxBounds { centre: [0.0, 2.0, 0.0], extent: [1.0; 3] });
        assert_eq!(VfxSpawnScale::default(), VfxSpawnScale { low: 1.0, medium: 1.0, high: 1.0 });
        let sc: VfxScalability = serde_json::from_value(json!({ "spawn_scale": { "low": 0.5 } })).unwrap();
        assert_eq!(sc, VfxScalability { max_distance: 0.0, spawn_scale: VfxSpawnScale { low: 0.5, medium: 1.0, high: 1.0 } });
        assert_eq!(serde_json::to_value(&sc).unwrap(), json!({ "spawn_scale": { "low": 0.5, "medium": 1.0, "high": 1.0 } }));
        assert_eq!(VfxFlipbook::default(), VfxFlipbook { columns: 4, frames: 8, fps: 12.0, mode: "by_age".into() });
        let f: VfxFlipbook = serde_json::from_value(json!({ "frames": 16 })).unwrap();
        assert_eq!(f, VfxFlipbook { frames: 16, ..VfxFlipbook::default() });
        assert_eq!(serde_json::to_value(&f).unwrap(), json!({ "columns": 4, "frames": 16, "fps": 12.0, "mode": "by_age" }));
        let r: VfxRenderer = serde_json::from_value(json!({ "type": "sprite" })).unwrap();
        assert_eq!(r, VfxRenderer { ty: "sprite".into(), ..Default::default() });
        assert_eq!((r.lit, r.soft, r.glow, r.flipbook.clone()), (None, None, 0.0, None), "unwritten: by the blend, or none");
        let p: VfxParam = serde_json::from_value(json!({ "type": "float" })).unwrap();
        assert_eq!((p.default.clone(), p.limits(), p.values.len()), (Value::Null, (None, None), 0));
        let m: VfxModule = serde_json::from_value(json!({ "module": "drag" })).unwrap();
        assert_eq!((m.id.as_str(), m.inputs.len()), ("", 0));
        let a: VfxAction = serde_json::from_value(json!({ "action": "spawn_system" })).unwrap();
        assert_eq!((a.system.as_str(), a.params.len()), ("", 0));
        for (text, written) in [
            (json!({ "type": "sprite" }), serde_json::to_value(&r).unwrap()),
            (json!({ "type": "float" }), serde_json::to_value(&p).unwrap()),
            (json!({ "module": "drag" }), serde_json::to_value(&m).unwrap()),
            (json!({ "action": "spawn_system" }), serde_json::to_value(&a).unwrap()),
        ] {
            assert_eq!(written, text, "nothing unwritten is written");
        }
        // a handler always says what it does, even nothing
        let h: VfxHandler = serde_json::from_value(json!({ "event": "Landed" })).unwrap();
        assert_eq!(serde_json::to_value(&h).unwrap(), json!({ "event": "Landed", "do": [] }));
    }

    #[test]
    fn sim_is_cpu_unless_written_and_writes_back_as_written() {
        for (text, sim, written) in [
            (json!({ "id": "a" }), "cpu", None),
            (json!({ "id": "a", "sim": "cpu" }), "cpu", Some("cpu")),
            (json!({ "id": "a", "sim": "gpu" }), "gpu", Some("gpu")),
            // the check refuses it; the file keeps it
            (json!({ "id": "a", "sim": "fast" }), "fast", Some("fast")),
        ] {
            let e: VfxEmitter = serde_json::from_value(text.clone()).unwrap();
            assert_eq!((e.sim(), e.sim.as_deref()), (sim, written));
            assert_eq!(serde_json::to_value(&e).unwrap(), text);
        }
        // and through the file's own writer, in a shared emitter and in a system's emitters
        assert_eq!(round_trip::<VfxEmitter>(r#"{ "id": "a", "max_particles": 8, "sim": "gpu" }"#), Vec::<String>::new());
        let text = r#"{ "id": "s", "name": "S", "duration": 1.0, "emitters": [{ "id": "a", "sim": "gpu" }, { "id": "b", "sim": "cpu" }, { "id": "c" }] }"#;
        assert_eq!(round_trip::<VfxSystem>(text), Vec::<String>::new());
        let s: VfxSystem = serde_json::from_str(text).unwrap();
        assert_eq!(s.emitters.iter().map(VfxEmitter::sim).collect::<Vec<_>>(), ["gpu", "cpu", "cpu"]);
        assert!(!crate::to_text(&s.emitters[2]).contains("sim"), "unwritten stays unwritten");
    }

    #[test]
    fn an_emitter_that_extends_takes_what_it_leaves_unwritten_and_replaces_a_lane_whole() {
        let shared: VfxEmitter = serde_json::from_str(EMBER_SPARKS).unwrap();
        let own: VfxEmitter = serde_json::from_str(SPARKS).unwrap();
        assert!(own.is_extending() && !shared.is_extending());
        let e = own.resolved(&shared);
        assert_eq!((e.id.as_str(), e.extends.as_str(), e.name.as_str(), e.max_particles), ("sparks", "", "Ember sparks", Some(32)));
        assert_eq!((&e.spawn, &e.particle_spawn, &e.renderers), (&shared.spawn, &shared.particle_spawn, &shared.renderers));
        let update: Vec<&str> = e.lane(VfxLane::ParticleUpdate).iter().map(|m| m.module.as_str()).collect();
        assert_eq!(update, ["gravity", "drag", "scale_by_age"], "its own lane, not merged with the shared one");
        assert_eq!((&e.update, &e.on, e.sim()), (&None, &None, "cpu"), "what neither writes stays unwritten");
        // a lane written empty clears the inherited one
        let cleared = VfxEmitter { particle_update: Some(vec![]), ..own.clone() }.resolved(&shared);
        assert_eq!((cleared.particle_update.clone(), cleared.lane(VfxLane::ParticleUpdate).len()), (Some(vec![]), 0));
        // written fields win, and one level only: what the shared one extends isn't followed
        let mine = VfxEmitter { name: "Mine".into(), sim: Some("gpu".into()), max_particles: Some(8), ..own.clone() };
        let e = mine.resolved(&VfxEmitter { extends: "other".into(), sim: Some("cpu".into()), ..shared.clone() });
        assert_eq!((e.name.as_str(), e.sim(), e.max_particles, e.extends.as_str()), ("Mine", "gpu", Some(8), ""));
        // the extending record still writes only what it writes
        assert_eq!(serde_json::to_value(&own).unwrap(), serde_json::from_str::<Value>(SPARKS).unwrap());
        assert!(!crate::to_text(&own).contains("\"spawn\""), "no lane is made up");
    }

    #[test]
    fn unknown_fields_are_taken_in_stride() {
        // a later build's fields don't stop a record reading, and every one is kept as written: a
        // module's inputs and a renderer's other keys in their order, the rest after the fields
        // their record knows (so the editor's save drops none)
        let text = json!({
            "id": "later", "name": "Later", "duration": 1.0, "ambience": [1, 2],
            "user": { "Heat": { "type": "float", "default": 2, "unit": "K" } },
            "emitters": [{
                "id": "a", "trail": true,
                "particle_update": [{ "id": "m1", "module": "drag", "amount": 2, "falloff": "soft", "after": 0.5 }],
                "on": [{ "event": "Hit", "priority": 2, "do": [{ "action": "spawn_system", "system": "b", "delay": 1 }] }],
                "renderers": [{ "type": "ribbon", "texture": "fx/trail.png", "width": { "curve": [[0, 0.3], [1, 0]] }, "length": 0.4 }]
            }]
        });
        let s: VfxSystem = serde_json::from_value(text).unwrap();
        let m = &s.emitters[0].lane(VfxLane::ParticleUpdate)[0];
        assert_eq!((m.id.as_str(), m.module.as_str(), m.inputs.keys().map(String::as_str).collect::<Vec<_>>()), ("m1", "drag", vec!["amount", "falloff", "after"]));
        let r = &s.emitters[0].renderers.as_ref().unwrap()[0];
        assert_eq!((r.ty.as_str(), r.extra.keys().map(String::as_str).collect::<Vec<_>>()), ("ribbon", vec!["width", "length"]));
        let keys = |m: &Map<String, Value>| m.keys().cloned().collect::<Vec<_>>().join(",");
        assert_eq!((keys(&s.extra), keys(&s.emitters[0].extra), keys(&s.user["Heat"].extra)), ("ambience".into(), "trail".into(), "unit".into()));
        let h = &s.emitters[0].on.as_ref().unwrap()[0];
        assert_eq!((keys(&h.extra), keys(&h.actions[0].extra)), ("priority".into(), "delay".into()));
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({
                "id": "later", "name": "Later", "duration": 1.0, "ambience": [1, 2],
                "user": { "Heat": { "type": "float", "default": 2, "unit": "K" } },
                "emitters": [{
                    "id": "a", "trail": true,
                    "particle_update": [{ "id": "m1", "module": "drag", "amount": 2, "falloff": "soft", "after": 0.5 }],
                    "on": [{ "event": "Hit", "priority": 2, "do": [{ "action": "spawn_system", "system": "b", "delay": 1 }] }],
                    "renderers": [{ "type": "ribbon", "texture": "fx/trail.png", "width": { "curve": [[0, 0.3], [1, 0]] }, "length": 0.4 }]
                }]
            })
        );
        // written after what the record knows: a file that has them last reads and writes the same
        let last = r#"{
  "id": "later",
  "name": "Later",
  "duration": 1.0,
  "emitters": [
    {
      "id": "a",
      "on": [
        {
          "event": "Hit",
          "do": [
            { "action": "spawn_system", "system": "b", "delay": 1 }
          ],
          "priority": 2
        }
      ],
      "trail": true
    }
  ],
  "ambience": [1, 2]
}
"#;
        assert_eq!(crate::to_text(&serde_json::from_str::<VfxSystem>(last).unwrap()), last);
    }

    #[test]
    fn notes_on_a_graph_read_and_write_as_drawn() {
        // a system's comments and groups, and an emitter's own view's; none written when there
        // are none, so a file without them is written as it was
        let text = r##"{
  "id": "puff",
  "name": "Puff",
  "duration": 1.0,
  "emitters": [
    {
      "id": "smoke",
      "max_particles": 8,
      "notes": [
        { "id": "comment1", "text": "Rises slowly", "at": [2, -3] }
      ]
    }
  ],
  "notes": [
    { "id": "group1", "text": "Smoke", "at": [-2, -4], "size": [40, 20], "color": "#5a78aa" }
  ]
}
"##;
        assert_eq!(round_trip::<VfxSystem>(text), Vec::<String>::new());
        let s: VfxSystem = serde_json::from_str(text).unwrap();
        assert_eq!(crate::to_text(&s), text);
        assert_eq!((s.notes[0].size, s.emitters[0].notes[0].size), ([40, 20], [0, 0]));
        let bare = VfxSystem { notes: vec![], emitters: vec![VfxEmitter { notes: vec![], ..s.emitters[0].clone() }], ..s.clone() };
        assert!(!crate::to_text(&bare).contains("notes"));
        // an emitter's notes are its own, never the shared one's it extends
        let own = VfxEmitter { id: "mine".into(), extends: "smoke".into(), ..Default::default() };
        assert!(own.resolved(&s.emitters[0]).notes.is_empty());
    }

    #[test]
    fn nodes_carry_ids_and_the_layout_keeps_where_they_were_drawn() {
        let s = VfxSystem {
            id: "puff".into(),
            name: "Puff".into(),
            duration: 1.0,
            emitters: vec![VfxEmitter {
                id: "smoke".into(),
                max_particles: Some(8),
                particle_update: Some(vec![VfxModule { id: "m1".into(), module: "drag".into(), inputs: Map::from_iter([("amount".to_string(), json!(0.5))]) }]),
                on: Some(vec![VfxHandler { id: "h1".into(), event: "Gone".into(), ..Default::default() }]),
                renderers: Some(vec![VfxRenderer { id: "r1".into(), ty: "sprite".into(), texture: "fx/smoke.png".into(), blend: "alpha".into(), ..Default::default() }]),
                ..Default::default()
            }],
            layout: BTreeMap::from([("smoke".to_string(), [0, 0]), ("smoke.m1".to_string(), [2, 6]), ("smoke.r1".to_string(), [2, 9]), ("User.Size".to_string(), [-6, 2])]),
            ..Default::default()
        };
        let text = crate::to_text(&s);
        assert_eq!(
            text,
            r#"{
  "id": "puff",
  "name": "Puff",
  "duration": 1.0,
  "emitters": [
    {
      "id": "smoke",
      "max_particles": 8,
      "particle_update": [
        { "id": "m1", "module": "drag", "amount": 0.5 }
      ],
      "on": [
        { "id": "h1", "event": "Gone", "do": [] }
      ],
      "renderers": [
        { "id": "r1", "type": "sprite", "texture": "fx/smoke.png", "blend": "alpha" }
      ]
    }
  ],
  "layout": {
    "User.Size": [-6, 2],
    "smoke": [0, 0],
    "smoke.m1": [2, 6],
    "smoke.r1": [2, 9]
  }
}
"#
        );
        let back: VfxSystem = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
        assert_eq!((back.layout["smoke.m1"], back.layout["User.Size"]), ([2, 6], [-6, 2]));
        // without ids none is written
        let bare = VfxModule { module: "drag".into(), ..Default::default() };
        assert_eq!(crate::to_text(&bare), "{\n  \"module\": \"drag\"\n}\n");
    }

    #[test]
    fn a_module_keeps_its_inputs_as_written_and_reads_the_catalogue_for_the_rest() {
        let m: VfxModule = serde_json::from_value(json!({ "module": "initial_velocity", "speed": 8, "shape": "direction", "angle": 70.0 })).unwrap();
        assert_eq!(crate::to_text(&m), "{\n  \"module\": \"initial_velocity\",\n  \"speed\": 8,\n  \"shape\": \"direction\",\n  \"angle\": 70.0\n}\n");
        assert_eq!(m.input("speed"), Some(json!(8)));
        assert_eq!(m.input("axis"), Some(json!([0, 1, 0])), "unwritten: the catalogue's default");
        assert_eq!(m.input("toward"), None, "no default: unwritten, it does nothing");
        assert_eq!(m.input("colour"), None, "not one of its inputs");
        assert_eq!(m.def().map(|d| d.name), Some("initial_velocity"));
        let odd = VfxModule { module: "sparkle".into(), ..Default::default() };
        assert_eq!((odd.def(), odd.input("speed")), (None, None));
    }

    #[test]
    fn a_binding_is_read_by_its_shape() {
        let read = |v: Value| VfxBind::read(&v);
        for c in [json!(0.4), json!(3), json!([0, 1, 0]), json!("#ffd59a"), json!(true), json!("cone"), json!([[0, 1], [1, 0]])] {
            assert_eq!(read(c.clone()), Ok(VfxBind::Const(c)));
        }
        assert_eq!(read(json!({ "user": "Colour" })), Ok(VfxBind::User("Colour".into())));
        assert_eq!(read(json!({ "range": [1.5, 3.5] })), Ok(VfxBind::Range([1.5, 3.5])));
        assert_eq!(read(json!({ "range": [3, 6] })), Ok(VfxBind::Range([3.0, 6.0])));
        assert_eq!(read(json!({ "curve": [[0, 0], [0.2, 1], [1, 0]] })), Ok(VfxBind::Curve(vec![[0.0, 0.0], [0.2, 1.0], [1.0, 0.0]])));
        assert_eq!(read(json!({ "attr": "Particle.Age" })), Ok(VfxBind::Attr("Particle.Age".into())));
        // an object that isn't one of the four, or more than one key
        for bad in [json!({}), json!({ "speed": 1 }), json!({ "user": "Colour", "range": [0, 1] })] {
            assert_eq!(read(bad), Err("a binding is one of user, range, curve or attr".to_string()));
        }
        // one of the four, wrongly written
        for (bad, said) in [
            (json!({ "user": 3 }), "user 3: a user parameter's name"),
            (json!({ "user": "" }), "user \"\": a user parameter's name"),
            (json!({ "range": [1] }), "range [1]: two numbers"),
            (json!({ "range": [1, "2"] }), "range [1,\"2\"]: two numbers"),
            (json!({ "curve": 1 }), "curve 1: a list of [age, value] points"),
            (json!({ "curve": [[0, 1, 2]] }), "curve [[0,1,2]]: a list of [age, value] points"),
            (json!({ "attr": false }), "attr false: an attribute's name, as Particle.Age"),
        ] {
            assert_eq!(read(bad), Err(said.to_string()));
        }
        // the user parameter it reads, either way it's written
        assert_eq!(VfxBind::User("Count".into()).user(), Some("Count"));
        assert_eq!(VfxBind::Attr("User.Count".into()).user(), Some("Count"));
        assert_eq!((VfxBind::Attr("Engine.Night".into()).user(), VfxBind::Attr("User.".into()).user(), VfxBind::Range([0.0, 1.0]).user()), (None, None, None));
        // a bare list of points
        assert_eq!(VfxBind::points(&json!([[0, 1], [1, 0]])), Some(vec![[0.0, 1.0], [1.0, 0.0]]));
        assert_eq!((VfxBind::points(&json!([0, 1])), VfxBind::points(&json!([]))), (None, Some(vec![])));
    }

    #[test]
    fn a_constant_fits_a_type_by_its_shape() {
        use VfxType::*;
        let fits = |t: VfxType, v: Value| t.fits(&v);
        assert!(fits(Float, json!(1.5)) && fits(Float, json!(2)) && !fits(Float, json!("2")));
        assert!(fits(Int, json!(30)) && fits(Int, json!(-2)) && fits(Int, json!(30.0)) && !fits(Int, json!(0.5)) && !fits(Int, json!(true)));
        assert!(fits(Bool, json!(false)) && !fits(Bool, json!(0)));
        assert!(fits(Vec2, json!([1, 2.5])) && !fits(Vec2, json!([1, 2, 3])));
        assert!(fits(Vec3, json!([0, 1, 0])) && !fits(Vec3, json!([0, 1])) && !fits(Vec3, json!([0, "1", 0])));
        for c in [json!("#ff8a3d"), json!("#FF8A3D80"), json!([1, 0.5, 0, 1]), json!([4.0, 2.0, 0.5, 1.0])] {
            assert!(fits(Color, c.clone()), "{c}");
        }
        for c in [json!("#ff8a3"), json!("ff8a3d"), json!("#gg8a3d"), json!("red"), json!([1, 0, 0])] {
            assert!(!fits(Color, c.clone()), "{c}");
        }
        assert!(fits(Enum, json!("cone")) && !fits(Enum, json!(1)));
        assert_eq!(VfxType::ALL.map(VfxType::name), VFX_TYPES);
        assert!(VFX_TYPES.iter().all(|&n| VfxType::parse(n).map(VfxType::name) == Some(n)));
        assert_eq!(VfxType::parse("double"), None);
        // a pin of the catalogue
        assert!(VfxPin::Choice(&["a", "b"]).fits(&json!("b")) && !VfxPin::Choice(&["a", "b"]).fits(&json!("c")));
        assert!(VfxPin::Curve.fits(&json!([[0, 1], [1, 0]])) && !VfxPin::Curve.fits(&json!(1)));
        assert!(VfxPin::Event.fits(&json!("Landed")) && !VfxPin::Event.fits(&json!("")) && VfxPin::Attr.fits(&json!("Engine.Target")));
    }

    #[test]
    fn attributes_by_namespace_and_where_each_is_read() {
        assert_eq!(VfxNamespace::split("Particle.Age"), Some((VfxNamespace::Particle, "Age")));
        assert_eq!(VfxNamespace::split("Engine.Owner.Position"), Some((VfxNamespace::Engine, "Owner.Position")));
        for bad in ["Age", "Foo.Age", "User.", "particle.Age", ""] {
            assert_eq!(VfxNamespace::split(bad), None, "{bad}");
        }
        assert_eq!(VfxNamespace::ALL.map(VfxNamespace::name), ["System", "Emitter", "Particle", "User", "Engine"]);
        // by lane: system spawn and update, emitter spawn and update, particle spawn and update
        let reads = |n: VfxNamespace| VfxLane::ALL.map(|l| n.readable_in(l));
        for n in [VfxNamespace::Engine, VfxNamespace::User, VfxNamespace::System] {
            assert_eq!(reads(n), [true; 6], "{n:?}");
        }
        assert_eq!(reads(VfxNamespace::Emitter), [false, false, true, true, true, true]);
        assert_eq!(reads(VfxNamespace::Particle), [false, false, false, false, true, true]);
        // the table: each once, in a namespace other than User's; User ones are the system's
        assert_eq!(vfx_attribute("Particle.Age").map(|a| a.ty), Some(VfxType::Float));
        assert_eq!(vfx_attribute("Engine.Night").map(|a| a.ty), Some(VfxType::Bool));
        assert_eq!(vfx_attribute("Engine.Target").map(|a| a.ty), Some(VfxType::Vec3));
        assert_eq!(vfx_attribute("User.Count"), None);
        for (i, a) in VFX_ATTRIBUTES.iter().enumerate() {
            assert!(matches!(VfxNamespace::split(a.name), Some((n, _)) if n != VfxNamespace::User), "{}", a.name);
            assert!(VFX_ATTRIBUTES[..i].iter().all(|b| b.name != a.name), "{} twice", a.name);
        }
        for name in ["Engine.Age", "Engine.Owner.Position", "Engine.Target", "Engine.Night", "Engine.Hours", "Engine.Quality"] {
            assert!(vfx_attribute(name).is_some(), "the design's {name}");
        }
    }

    #[test]
    fn lanes_by_their_fields() {
        assert_eq!(VfxLane::ALL.map(VfxLane::name), ["spawn", "update", "spawn", "update", "particle_spawn", "particle_update"]);
        assert_eq!(VfxLane::EMITTER.map(VfxLane::name), ["spawn", "update", "particle_spawn", "particle_update"]);
        assert_eq!(VfxLane::ALL.map(VfxLane::is_system), [true, true, false, false, false, false]);
        assert_eq!(VfxLane::ALL.map(VfxLane::is_particle), [false, false, false, false, true, true]);
        // a system's own two are on the system, an emitter's four on the emitter
        let drag = || vec![VfxModule { module: "drag".into(), ..Default::default() }];
        let s = VfxSystem { update: drag(), emitters: vec![VfxEmitter { id: "a".into(), particle_spawn: Some(drag()), ..Default::default() }], ..Default::default() };
        assert_eq!(VfxLane::ALL.map(|l| s.lane(l).len()), [0, 1, 0, 0, 0, 0]);
        assert_eq!(VfxLane::ALL.map(|l| s.emitters[0].lane(l).len()), [0, 0, 0, 0, 1, 0]);
        assert_eq!((s.emitter("a").map(|e| e.id.as_str()), s.emitter("b")), (Some("a"), None));
    }

    #[test]
    fn the_catalogue() {
        // the design's list (docs/vfx.md, "The record"), in its order
        let names: Vec<&str> = VFX_CATALOGUE.iter().map(|m| m.name).collect();
        assert_eq!(
            names,
            [
                "spawn_rate", "spawn_burst", "initial_position", "initial_velocity", "initial_lifetime", "initial_size", "initial_color", "initial_rotation", "gravity",
                "drag", "curl_noise", "wind", "attractor", "scale_by_age", "colour_by_age", "kill_below_ground", "ground_bounce", "emit_on_death", "emit_on_collision",
            ]
        );
        assert_eq!(vfx_module("spawn_burst").map(|m| m.lanes), Some(&[VfxLane::Spawn][..]));
        assert_eq!(vfx_module("spawn_rate").map(|m| m.lanes), Some(&[VfxLane::Update][..]));
        assert_eq!(vfx_module("emit_on_death").map(|m| m.lanes), Some(&[VfxLane::ParticleSpawn, VfxLane::ParticleUpdate][..]));
        assert_eq!(vfx_module("sparkle"), None);
        assert_eq!(VFX_CATALOGUE.iter().filter(|m| m.raises()).map(|m| m.name).collect::<Vec<_>>(), ["emit_on_death", "emit_on_collision"]);
        for m in VFX_CATALOGUE {
            assert!(!m.lanes.is_empty() && m.lanes.iter().all(|l| !l.is_system()), "{}: nothing stands in a system's own lanes yet", m.name);
            for (i, input) in m.inputs.iter().enumerate() {
                let at = format!("{}.{}", m.name, input.name);
                assert!(m.inputs[..i].iter().all(|o| o.name != input.name), "{at} twice");
                assert_eq!(m.input(input.name), Some(input));
                // every default reads, is of its input's type and within its range
                match input.default_value() {
                    Some(v) => {
                        assert!(input.pin.fits(&v), "{at}: {v}");
                        if let (Some([lo, hi]), Some(x)) = (input.range, v.as_f64()) {
                            assert!(lo <= hi && (lo..=hi).contains(&x), "{at}: {x} out of {lo} to {hi}");
                        }
                    }
                    None => assert!(input.default.is_empty(), "{at}: default {:?} doesn't read", input.default),
                }
                assert_eq!(input.required(), input.pin == VfxPin::Event && input.default.is_empty(), "{at}");
            }
        }
        // every module the examples use stands in its lane, with inputs it has
        let shared: VfxEmitter = serde_json::from_str(EMBER_SPARKS).unwrap();
        let own: VfxEmitter = serde_json::from_str(SPARKS).unwrap();
        let mut emitters = vec![shared.clone(), own.resolved(&shared)];
        for text in [FIRE_BURST, FIREFLIES, FIREBALL] {
            emitters.extend(serde_json::from_str::<VfxSystem>(text).unwrap().emitters);
        }
        for e in &emitters {
            for lane in VfxLane::EMITTER {
                for m in e.lane(lane) {
                    let def = m.def().unwrap_or_else(|| panic!("{}: no module {}", e.id, m.module));
                    assert!(def.lanes.contains(&lane), "{}: {} in {}", e.id, m.module, lane.name());
                    for k in m.inputs.keys() {
                        assert!(def.input(k).is_some(), "{}: {} has no input {k}", e.id, m.module);
                    }
                }
            }
        }
    }

    // The check: each test builds the smallest records that say what it's about, and every line
    // is asserted word for word.

    fn system(v: Value) -> VfxSystem {
        serde_json::from_value(v).unwrap()
    }

    fn emitter(v: Value) -> VfxEmitter {
        serde_json::from_value(v).unwrap()
    }

    /// What the check says of a system, with these shared emitters and other systems about.
    fn said(s: &VfxSystem, shared: &[VfxEmitter], others: &[VfxSystem]) -> Vec<String> {
        s.problems(&|id| shared.iter().find(|e| e.id == id).cloned(), &|id| others.iter().chain([s]).find(|o| o.id == id).map(|o| o.user.clone()))
    }

    const CATALOGUE: &str = "spawn_rate, spawn_burst, initial_position, initial_velocity, initial_lifetime, initial_size, initial_color, initial_rotation, gravity, drag, curl_noise, wind, attractor, scale_by_age, colour_by_age, kill_below_ground, ground_bounce, emit_on_death, emit_on_collision";

    #[test]
    fn the_worked_examples_pass_the_check_but_the_reserved_ribbon() {
        let mut c = crate::Content::default();
        for text in [FIRE_BURST, FIREFLIES, FIREBALL] {
            c.vfx.put(serde_json::from_str(text).unwrap(), crate::Space::Content);
        }
        c.emitters.put(serde_json::from_str(EMBER_SPARKS).unwrap(), crate::Space::Content);
        let embers = VfxSystem { id: "embers".into(), name: "Embers".into(), duration: 0.6, emitters: vec![serde_json::from_str(SPARKS).unwrap()], ..Default::default() };
        c.vfx.put(embers, crate::Space::Content);
        let lines: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("vfx/") || p.starts_with("emitters/")).collect();
        assert_eq!(lines, ["vfx/fireball: emitters[head].renderers[1]: type \"ribbon\" isn't built yet: ribbons come later (use sprite or mesh)"]);
    }

    #[test]
    fn a_systems_own_fields_and_user_parameters() {
        let s = system(json!({
            "id": "Bad-id", "duration": 61, "bounds": { "extent": [1, 0, 1] },
            "scalability": { "max_distance": -1, "spawn_scale": { "low": 1.5 } },
            "user": {
                "1st": { "type": "float", "default": 0 },
                "Count": { "type": "int", "default": 2.5 },
                "Heat": { "type": "double", "default": 1 },
                "High": { "type": "int", "default": 9, "max": 5 },
                "Low": { "type": "float", "default": -1, "min": 0 },
                "Mode": { "type": "enum", "default": "a" },
                "Shape": { "type": "enum", "default": "star", "values": ["round", "square"] },
                "Size": { "type": "float", "default": 1.0, "min": 3, "max": 0.5 },
                "Tint": { "type": "color" }
            },
            "emitters": []
        }));
        assert_eq!(
            said(&s, &[], &[]),
            [
                "its id must be lowercase letters, digits and _",
                "duration 61 s: 0 to 60",
                "user.1st: a name starts with a letter and has letters, digits and _",
                "user.Count: default 2.5 is not an int",
                "user.Heat: type \"double\": float, int, bool, vec2, vec3, color, enum",
                "user.High: default 9 is over max 5",
                "user.Low: default -1 is under min 0",
                "user.Mode: an enum needs values",
                "user.Shape: default \"star\" is not one of round, square",
                "user.Size: min 3 is over max 0.5",
                "user.Tint: default null is not a color",
                "bounds: extent [1.0, 0.0, 1.0]: over 0 on every side",
                "scalability: max_distance -1: 0 (no limit) or more",
                "scalability: spawn_scale low 1.5: 0 to 1",
                "no emitters: a system needs at least one",
            ]
        );
        let user: Map<String, Value> = (0..33).map(|i| (format!("P{i}"), json!({ "type": "bool", "default": false }))).collect();
        let many = system(json!({ "id": "many", "duration": 1.0, "user": user, "emitters": [{ "id": "a" }] }));
        assert_eq!(said(&many, &[], &[]), ["33 user parameters: 32 at most"]);
    }

    /// A placed system: `placement` and its `area` block, each line on its own.
    fn placed(placement: &str, area: Value) -> Vec<String> {
        said(&system(json!({ "id": "placed", "duration": 1.0, "placement": placement, "area": area, "emitters": [{ "id": "a" }] })), &[], &[])
    }

    #[test]
    fn a_placement_is_a_point_or_an_area() {
        assert_eq!(placed("ring", json!({})), ["placement \"ring\": point or area"]);
        for ok in ["", "point", "area"] {
            assert_eq!(placed(ok, json!({})), Vec::<String>::new(), "{ok:?}");
        }
    }

    #[test]
    fn an_areas_distribution_is_one_of_four() {
        assert_eq!(placed("area", json!({ "distribute": "ring" })), ["area.distribute \"ring\": random, grid, jittered or edge"]);
        for ok in VFX_DISTRIBUTIONS {
            assert_eq!(placed("area", json!({ "distribute": ok })), Vec::<String>::new(), "{ok}");
        }
    }

    #[test]
    fn an_areas_spacing_is_over_0() {
        assert_eq!(placed("area", json!({ "spacing": 0 })), ["area.spacing 0 cells: over 0"]);
        assert_eq!(placed("area", json!({ "spacing": -2 })), ["area.spacing -2 cells: over 0"]);
        assert_eq!(placed("area", json!({ "spacing": 0.25 })), Vec::<String>::new());
    }

    #[test]
    fn an_areas_jitter_is_0_to_1() {
        assert_eq!(placed("area", json!({ "jitter": 1.5 })), ["area.jitter 1.5: 0 to 1"]);
        assert_eq!(placed("area", json!({ "jitter": -0.1 })), ["area.jitter -0.1: 0 to 1"]);
        for ok in [0.0, 1.0] {
            assert_eq!(placed("area", json!({ "jitter": ok })), Vec::<String>::new(), "{ok}");
        }
    }

    #[test]
    fn an_areas_size_is_over_0_on_both_sides() {
        assert_eq!(placed("area", json!({ "size": [0, 4] })), ["area.size [0.0, 4.0]: over 0 on both sides"]);
        assert_eq!(placed("area", json!({ "size": [4, -1] })), ["area.size [4.0, -1.0]: over 0 on both sides"]);
        // a block on a point system is inert but still checked: the author may switch it back
        assert_eq!(placed("point", json!({ "size": [0, 4] })), ["area.size [0.0, 4.0]: over 0 on both sides"]);
    }

    #[test]
    fn a_placement_and_its_area_read_and_write_back_as_written() {
        // unwritten: a point, and nothing written back
        let s = system(json!({ "id": "p", "duration": 1.0, "emitters": [] }));
        assert_eq!((s.placement.as_str(), s.is_area(), &s.area), ("", false, &VfxArea::default()));
        assert_eq!(s.area.distribution(), "random");
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({ "id": "p", "name": "", "duration": 1.0, "emitters": [] }));
        // the defaults written out are left out, but a written "point" and "random" stay
        let all = json!({ "id": "p", "name": "", "duration": 1.0, "placement": "point", "area": { "distribute": "random", "spacing": 1.0, "jitter": 0.5, "size": [8.0, 8.0] }, "emitters": [] });
        let s = system(all);
        assert!(!s.is_area());
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({ "id": "p", "name": "", "duration": 1.0, "placement": "point", "area": { "distribute": "random" }, "emitters": [] }));
        let s = system(json!({ "id": "p", "duration": 1.0, "area": { "spacing": 1.0, "jitter": 0.5, "size": [8, 8] }, "emitters": [] }));
        assert_eq!(serde_json::to_value(&s).unwrap(), json!({ "id": "p", "name": "", "duration": 1.0, "emitters": [] }), "an area block of defaults is left out whole");
        // an area, in part: the rest from the defaults, written back as read
        let s = system(json!({ "id": "a", "duration": 0.0, "loop": true, "placement": "area", "area": { "distribute": "jittered", "size": [16, 4] }, "emitters": [] }));
        assert!(s.is_area());
        assert_eq!(s.area, VfxArea { distribute: "jittered".into(), spacing: 1.0, jitter: 0.5, size: [16.0, 4.0] });
        assert_eq!(serde_json::to_value(&s).unwrap()["area"], json!({ "distribute": "jittered", "size": [16.0, 4.0] }));
    }

    #[test]
    fn emitters_their_ids_and_the_particle_caps() {
        let s = system(json!({ "id": "busy", "duration": 1.0, "emitters": [
            { "max_particles": 4 },
            {
                "id": "a", "max_particles": 600, "sim": "fast",
                "spawn": [{ "id": "m1", "module": "spawn_burst", "count": 700 }],
                "particle_update": [{ "id": "m1", "module": "drag" }],
                "renderers": [{ "id": "m1", "type": "sprite", "texture": "fx/a.png" }]
            },
            { "id": "a", "max_particles": 500, "sim": "gpu" },
            { "id": "b", "spawn": [{ "module": "spawn_burst" }] }
        ] }));
        assert_eq!(
            said(&s, &[], &[]),
            [
                "emitters[0]: no id",
                "emitters[a]: max_particles 600: 512 at most",
                "emitters[a]: sim \"fast\": cpu or gpu",
                "emitters[a].spawn[m1].count: 700: 0 to 512",
                "emitters[a].particle_update[m1]: id \"m1\" twice (an id names one node in a system)",
                "emitters[a].renderers[m1]: id \"m1\" twice (an id names one node in a system)",
                "emitters[a].spawn[m1]: a burst of 700, over max_particles 600",
                "emitters[a]: id twice",
                "emitters[b].spawn[0]: a burst of 1, over max_particles 0",
                "max_particles add up to 1104 over its emitters: 1024 at most",
            ]
        );
        let nine = system(json!({ "id": "nine", "duration": 1.0, "emitters": (0..9).map(|i| json!({ "id": format!("e{i}") })).collect::<Vec<_>>() }));
        assert_eq!(said(&nine, &[], &[]), ["9 emitters: 8 at most"]);
    }

    #[test]
    fn modules_stand_in_their_lanes_with_the_inputs_they_have() {
        let drags: Vec<Value> = (0..33).map(|_| json!({ "module": "drag" })).collect();
        let s = system(json!({
            "id": "lanes", "duration": 1.0,
            "spawn": [{ "id": "s1", "module": "drag" }],
            "update": [{ "id": "s1", "module": "gravity" }],
            "emitters": [{
                "id": "a", "max_particles": 8,
                "spawn": [{ "module": "spawn_burst", "count": 1, "size": 2 }],
                "update": [{ "module": "gravity" }],
                "particle_spawn": [{ "module": "sparkle" }, { "module": "emit_on_death" }],
                "particle_update": drags
            }]
        }));
        let sparkle = format!("emitters[a].particle_spawn[0]: module \"sparkle\", no such module ({CATALOGUE})");
        assert_eq!(
            said(&s, &[], &[]),
            [
                "spawn[s1]: module \"drag\" doesn't stand in spawn (the system's lanes take no module yet)",
                "update[s1]: module \"gravity\" doesn't stand in update (the system's lanes take no module yet)",
                "update[s1]: id \"s1\" twice (an id names one node in a system)",
                "emitters[a].spawn[0]: \"spawn_burst\" has no input \"size\" (count, at)",
                "emitters[a].update[0]: module \"gravity\" doesn't stand in update (it goes in particle_update)",
                sparkle.as_str(),
                "emitters[a].particle_spawn[1]: \"emit_on_death\" needs \"event\"",
                "emitters[a].particle_update: 33 modules: 32 at most",
            ]
        );
    }

    #[test]
    fn constants_of_the_type_an_input_takes_within_its_range() {
        let points: Vec<Value> = (0..17).map(|i| json!([f64::from(i) / 16.0, 1])).collect();
        let s = system(json!({ "id": "consts", "duration": 1.0, "emitters": [{
            "id": "a", "max_particles": 8,
            "spawn": [{ "module": "spawn_burst", "count": 2.5 }],
            "update": [{ "module": "spawn_rate", "while": 1 }],
            "particle_spawn": [
                { "module": "initial_size", "size": "big" },
                { "module": "initial_position", "shape": "star", "offset": [0, 1] },
                { "module": "initial_position", "shape": 3 },
                { "module": "initial_color", "color": [1, 0, 0] },
                { "module": "initial_velocity", "axis": "#ffffff", "angle": 200, "toward": 3 },
                { "module": "emit_on_death", "event": 3 }
            ],
            "particle_update": [
                { "module": "attractor", "at": true },
                { "module": "scale_by_age", "curve": "up" },
                { "module": "scale_by_age", "curve": [[0, 1]] },
                { "module": "scale_by_age", "curve": points }
            ]
        }] }));
        assert_eq!(
            said(&s, &[], &[]),
            [
                "emitters[a].spawn[0].count: an int is needed, got a float",
                "emitters[a].update[0].while: a bool is needed, got an int",
                "emitters[a].particle_spawn[0].size: a float is needed, got an enum name",
                "emitters[a].particle_spawn[1].shape: \"star\": point, sphere, box, disc, cone",
                "emitters[a].particle_spawn[1].offset: a vec3 is needed, got a vec2",
                "emitters[a].particle_spawn[2].shape: an enum name is needed, got an int",
                "emitters[a].particle_spawn[3].color: a color is needed, got a vec3",
                "emitters[a].particle_spawn[4].axis: a vec3 is needed, got a color",
                "emitters[a].particle_spawn[4].angle: 200: 0 to 180",
                "emitters[a].particle_spawn[4].toward: the name of a vec3 attribute is needed, got an int",
                "emitters[a].particle_spawn[5].event: an event's name is needed, got an int",
                "emitters[a].particle_update[0].at: a vec3 is needed, got a bool",
                "emitters[a].particle_update[1].curve: a curve is needed, got an enum name",
                "emitters[a].particle_update[2].curve: curve: 2 or more points, ages from 0 to 1 in order",
                "emitters[a].particle_update[3].curve: curve of 17 points: 16 at most",
            ]
        );
    }

    #[test]
    fn bindings_read_what_the_system_has_where_it_can_be_read() {
        let s = system(json!({ "id": "binds", "duration": 1.0, "user": { "Size": { "type": "float", "default": 1.0 } }, "emitters": [{
            "id": "a", "max_particles": 8,
            "spawn": [{ "module": "spawn_burst", "count": { "range": [1, 2.5] } }],
            "update": [{ "module": "spawn_rate", "per_second": { "attr": "Particle.Age" }, "while": { "range": [0, 1] } }],
            "particle_spawn": [
                { "module": "initial_velocity", "speed": { "fast": 1 }, "axis": { "attr": "Particle.Age" }, "toward": "Particle.Age" },
                { "module": "initial_lifetime", "seconds": { "range": [1] } },
                { "module": "initial_lifetime", "seconds": { "range": [1, 90] } },
                { "module": "initial_size", "size": { "range": [0.5, 0.1] }, "scale": { "user": "Scale" } },
                { "module": "initial_color", "color": { "user": "Size" } },
                { "module": "initial_rotation", "spin": { "attr": "Particle.Speed" } }
            ],
            "particle_update": [{ "module": "colour_by_age", "color": { "curve": [[0, 1], [1, 0]] }, "alpha": { "curve": [[0.5, 1], [0.2, 0]] } }]
        }] }));
        assert_eq!(
            said(&s, &[], &[]),
            [
                "emitters[a].spawn[0].count: an int is needed, got a range",
                "emitters[a].update[0].per_second: \"Particle.Age\" can't be read in update",
                "emitters[a].update[0].while: a bool is needed, got a range",
                "emitters[a].particle_spawn[0].speed: a binding is one of user, range, curve or attr",
                "emitters[a].particle_spawn[0].axis: a vec3 is needed, got Particle.Age (a float)",
                "emitters[a].particle_spawn[0].toward: the name of a vec3 attribute is needed, got Particle.Age (a float)",
                "emitters[a].particle_spawn[1].seconds: range [1]: two numbers",
                "emitters[a].particle_spawn[2].seconds: 90: 0 to 60",
                "emitters[a].particle_spawn[3].size: range [0.5, 0.1]: the first can't be over the second",
                "emitters[a].particle_spawn[3].scale: user parameter \"Scale\", the system has no such parameter (Size)",
                "emitters[a].particle_spawn[4].color: a color is needed, got User.Size (a float)",
                "emitters[a].particle_spawn[5].spin: attribute \"Particle.Speed\", no such attribute",
                "emitters[a].particle_update[0].color: a color is needed, got a curve",
                "emitters[a].particle_update[0].alpha: curve: 2 or more points, ages from 0 to 1 in order",
            ]
        );
        // a system with no user parameters says so
        let bare = system(json!({ "id": "bare", "duration": 1.0, "emitters": [{ "id": "a", "particle_spawn": [{ "module": "initial_color", "color": { "user": "Colour" } }] }] }));
        assert_eq!(said(&bare, &[], &[]), ["emitters[a].particle_spawn[0].color: user parameter \"Colour\", the system has no such parameter (it has none)"]);
    }

    #[test]
    fn renderers_of_a_type_that_is_built_with_its_fields() {
        let s = system(json!({ "id": "drawn", "duration": 1.0, "user": { "Colour": { "type": "color", "default": "#ffffff" } }, "emitters": [{ "id": "a", "renderers": [
            { "type": "ribbon", "texture": "fx/trail.png", "width": 0.2 },
            { "type": "trail" },
            { "type": "sprite", "blend": "screen", "facing": "up", "pixel_style": "crisp", "glow": 5, "soft": 6 },
            { "type": "mesh", "texture": "fx/a.png", "shape": "cube", "flipbook": { "columns": 0, "frames": 65, "fps": 0, "mode": "bounce" } },
            { "id": "lamp", "type": "light", "kind": "spot", "color": 3, "intensity": -1, "range": 0 },
            { "type": "light", "color": { "attr": "Particle.Color" }, "intensity": { "user": "Colour" }, "range": { "attr": "Engine.Age" } }
        ] }] }));
        assert_eq!(
            said(&s, &[], &[]),
            [
                "emitters[a].renderers[0]: type \"ribbon\" isn't built yet: ribbons come later (use sprite or mesh)",
                "emitters[a].renderers[1]: type \"trail\": sprite, mesh or light (ribbon isn't built yet)",
                "emitters[a].renderers[2]: no texture",
                "emitters[a].renderers[2]: blend \"screen\": alpha, additive or cutout",
                "emitters[a].renderers[2]: facing \"up\": camera, upright, velocity or ground",
                "emitters[a].renderers[2]: pixel_style \"crisp\": auto, smooth or dither",
                "emitters[a].renderers[2]: glow 5: 0 to 4",
                "emitters[a].renderers[2]: soft 6: 0 to 4 cells",
                "emitters[a].renderers[3]: shape \"cube\": billboard, quad, sphere, dome, ring",
                "emitters[a].renderers[3]: flipbook: 0 columns: 1 or more",
                "emitters[a].renderers[3]: flipbook: 65 frames: 1 to 64",
                "emitters[a].renderers[3]: flipbook: 0 frames a second: over 0, up to 60",
                "emitters[a].renderers[3]: flipbook: mode \"bounce\": by_age or loop",
                "emitters[a].renderers[lamp]: kind \"spot\": point (a particle light is a point light)",
                "emitters[a].renderers[lamp].color: a color is needed, got an int",
                "emitters[a].renderers[lamp].intensity: -1: 0 or more",
                "emitters[a].renderers[lamp].range: 0: over 0",
                "emitters[a].renderers[5].color: \"Particle.Color\" can't be read in renderers",
                "emitters[a].renderers[5].intensity: a float is needed, got User.Colour (a color)",
            ]
        );
    }

    #[test]
    fn events_are_handled_within_their_system_and_what_it_spawns_is_there() {
        let burst = system(json!({ "id": "burst", "duration": 1.0, "user": { "Colour": { "type": "color", "default": "#ffffff" }, "Size": { "type": "float", "default": 1.0 } }, "emitters": [{ "id": "a" }] }));
        let s = system(json!({ "id": "events", "duration": 1.0, "user": { "Colour": { "type": "color", "default": "#ffffff" } }, "emitters": [
            {
                "id": "shooter", "max_particles": 4, "spawn": [{ "module": "spawn_burst" }],
                "update": [{ "id": "t", "module": "emit_on_death", "event": "Tick" }],
                "particle_spawn": [{ "module": "emit_on_death", "event": "Pop" }, { "module": "emit_on_collision", "event": "Bump" }]
            },
            { "id": "catcher", "max_particles": 0, "on": [
                { "event": "Pop", "from": "shooter", "do": [{ "action": "spawn_system", "system": "burst", "params": { "Colour": { "user": "Colour" }, "Heat": 1, "Size": { "user": "Colour" } } }] },
                { "event": "Tick", "do": [{ "action": "spawn_system", "system": "burst", "params": { "Colour": 0.5 } }] },
                { "event": "Gone", "do": [{ "action": "spawn_system", "system": "burst", "params": { "Size": { "user": "Scale" } } }] },
                { "event": "Pop", "from": "ghost", "do": [{ "action": "explode" }] },
                { "do": [] },
                { "event": "Pop", "do": [{ "action": "spawn_system" }, { "action": "spawn_system", "system": "nowhere" }] }
            ] }
        ] }));
        assert_eq!(
            said(&s, &[], &[burst]),
            [
                "emitters[shooter].update[t]: module \"emit_on_death\" doesn't stand in update (it goes in particle_spawn or particle_update)",
                "emitters[catcher].on[0].do[0].params: \"Heat\": the system \"burst\" has no such user parameter",
                "emitters[catcher].on[0].do[0].params.Size: a float is needed, got User.Colour (a color)",
                "emitters[catcher].on[1].do[0].params.Colour: a color is needed, got a float",
                "emitters[catcher].on[2].do[0].params.Size: user parameter \"Scale\", the system has no such parameter (Colour)",
                "emitters[catcher].on[3].do[0]: action \"explode\": spawn_system",
                "emitters[catcher].on[4]: no event",
                "emitters[catcher].on[4]: no actions",
                "emitters[catcher].on[5].do[0]: spawn_system names no system",
                "emitters[catcher].on[5].do[1]: spawns \"nowhere\", no such system",
                "emitters[shooter].particle_spawn[1]: raises event \"Bump\", and no handler in this system listens for it",
                "emitters[catcher].on[2]: handles event \"Gone\", which no module raises",
                "emitters[catcher].on[3]: from \"ghost\", no such emitter in this system",
            ]
        );
    }

    #[test]
    fn an_emitter_that_extends_is_checked_as_it_plays_a_lane_it_writes_replacing_the_shared_one_whole() {
        let base = emitter(json!({
            "id": "base", "max_particles": 16,
            "particle_spawn": [
                { "module": "initial_size", "scale": { "user": "Size" } },
                { "module": "initial_color", "color": { "user": "Colour" } },
                { "module": "emit_on_death", "event": "Pop" }
            ],
            "particle_update": [{ "module": "sparkle" }],
            "renderers": [{ "type": "sprite", "texture": "fx/a.png" }]
        }));
        let deep = emitter(json!({ "id": "deep", "extends": "base", "max_particles": 4 }));
        let shared = [base.clone(), deep.clone()];
        // e1 plays the shared lanes, binding a parameter the system lacks and one it has as a float,
        // and raising an event; e2 writes its own particle_spawn and e3 clears it, so neither does
        let uses = system(json!({ "id": "uses", "duration": 1.0, "user": { "Colour": { "type": "float", "default": 1.0 } }, "emitters": [
            { "id": "e1", "extends": "base" },
            { "id": "e2", "extends": "base", "particle_spawn": [{ "module": "initial_size", "size": 0.1 }] },
            { "id": "e3", "extends": "base", "particle_spawn": [] },
            { "id": "e4", "extends": "nothing" },
            { "id": "e5", "extends": "deep" }
        ] }));
        assert_eq!(
            said(&uses, &shared, &[]),
            [
                "emitters[e1].particle_spawn[1].color: a color is needed, got User.Colour (a float)",
                "emitters[e1]: extends \"base\", which binds User.Size, and this system has no such user parameter",
                "emitters[e4]: extends \"nothing\", no such shared emitter (content/data/emitters/)",
                "emitters[e5]: extends \"deep\", which itself extends \"base\": one level only",
                "emitters[e1].particle_spawn[2]: raises event \"Pop\", and no handler in this system listens for it",
            ]
        );
        // what's wrong with a shared emitter itself is said on it, once, not in each system extending it
        let lookup = |id: &str| shared.iter().find(|e| e.id == id).cloned();
        let sparkle = format!("particle_update[0]: module \"sparkle\", no such module ({CATALOGUE})");
        assert_eq!(base.problems(&lookup, &|_| None), [sparkle.as_str()]);
        assert_eq!(deep.problems(&lookup, &|_| None), ["extends \"base\": a shared emitter doesn't extend another (one level only)"]);
    }

    #[test]
    fn a_shared_emitter_on_its_own() {
        // its paths start at the record; the user parameters it binds and the events it raises
        // are the systems' to check
        let e = emitter(json!({
            "id": "Sparks", "max_particles": 600, "sim": "turbo", "scalability": { "max_distance": -2 },
            "spawn": [{ "module": "spawn_burst", "count": 4 }],
            "particle_spawn": [{ "module": "initial_color", "color": { "user": "Colour" } }, { "module": "emit_on_death", "event": "Pop" }],
            "on": [{ "event": "Bang", "do": [{ "action": "spawn_system", "system": "nowhere" }] }]
        }));
        assert_eq!(
            e.problems(&|_| None, &|_| None),
            [
                "its id must be lowercase letters, digits and _",
                "max_particles 600: 512 at most",
                "sim \"turbo\": cpu or gpu",
                "scalability: max_distance -2: 0 (no limit) or more",
                "on[0].do[0]: spawns \"nowhere\", no such system",
            ]
        );
        // in the content check: one extends nothing, and a loop of them is said on each in it
        let mut c = crate::Content::default();
        for (id, extends) in [("self_loop", "self_loop"), ("ping", "pong"), ("pong", "ping"), ("lead", "ping")] {
            c.emitters.put(emitter(json!({ "id": id, "extends": extends })), crate::Space::Content);
        }
        let lines: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("emitters/")).collect();
        assert_eq!(
            lines,
            [
                "emitters/self_loop: extends loops back: self_loop -> self_loop",
                "emitters/self_loop: extends \"self_loop\": a shared emitter doesn't extend another (one level only)",
                "emitters/ping: extends loops back: ping -> pong -> ping",
                "emitters/ping: extends \"pong\": a shared emitter doesn't extend another (one level only)",
                "emitters/pong: extends loops back: pong -> ping -> pong",
                "emitters/pong: extends \"ping\": a shared emitter doesn't extend another (one level only)",
                "emitters/lead: extends \"ping\": a shared emitter doesn't extend another (one level only)",
            ]
        );
    }

    #[test]
    fn an_emitter_on_the_gpu_is_cosmetic_only() {
        // the GPU runs these and draws these; the rest of the catalogue raises events, meets the
        // ground or isn't on the GPU yet, and the design's shared sparks are cosmetic
        assert!(VFX_GPU_MODULES.iter().all(|&m| vfx_module(m).is_some()) && VFX_GPU_RENDERERS.iter().all(|r| VFX_RENDERERS.contains(r)));
        let cpu: Vec<&str> = VFX_CATALOGUE.iter().map(|m| m.name).filter(|m| !VFX_GPU_MODULES.contains(m)).collect();
        assert_eq!(cpu, ["attractor", "kill_below_ground", "ground_bounce", "emit_on_death", "emit_on_collision"]);
        assert_eq!(serde_json::from_str::<VfxEmitter>(EMBER_SPARKS).unwrap().cpu_parts(), Vec::<(String, String)>::new());

        let burst = system(json!({ "id": "burst", "duration": 1.0, "emitters": [{ "id": "a" }] }));
        let s = system(json!({ "id": "mixed", "duration": 1.0, "emitters": [
            // every module the GPU runs, reading what the stage tells it, and both renderers it draws
            {
                "id": "cosmetic", "sim": "gpu", "max_particles": 64,
                "spawn": [{ "module": "spawn_burst", "count": 24 }],
                "update": [{ "module": "spawn_rate", "per_second": { "attr": "Engine.Quality" } }],
                "particle_spawn": [
                    { "module": "initial_position", "shape": "sphere", "radius": 0.15 },
                    { "module": "initial_velocity", "shape": "direction", "toward": "Engine.Target", "speed": 4 },
                    { "module": "initial_lifetime", "seconds": { "range": [0.3, 0.6] } },
                    { "module": "initial_size", "size": 0.1 },
                    { "module": "initial_color", "color": "#ff8a3d" },
                    { "module": "initial_rotation", "spin": 90 }
                ],
                "particle_update": [
                    { "module": "gravity", "accel": -4.0 }, { "module": "drag", "amount": 1.2 }, { "module": "curl_noise" }, { "module": "wind" },
                    { "module": "scale_by_age", "curve": [[0, 1], [1, 0]] }, { "module": "colour_by_age", "alpha": { "curve": [[0, 1], [1, 0]] } }
                ],
                "renderers": [{ "type": "sprite", "texture": "fx/a.png", "blend": "additive", "glow": 2.0 }, { "type": "mesh", "shape": "ring", "texture": "fx/a.png" }]
            },
            {
                "id": "busy", "sim": "gpu", "max_particles": 8,
                "particle_spawn": [{ "id": "m1", "module": "emit_on_death", "event": "Pop" }],
                "particle_update": [
                    { "id": "m2", "module": "attractor" }, { "id": "m3", "module": "kill_below_ground" },
                    { "id": "m4", "module": "ground_bounce" }, { "id": "m5", "module": "emit_on_collision", "event": "Bump" }
                ],
                "on": [{ "id": "h1", "event": "Bump", "do": [{ "action": "spawn_system", "system": "burst" }] }],
                "renderers": [{ "id": "r1", "type": "sprite", "texture": "fx/a.png" }, { "id": "lamp", "type": "light", "kind": "point" }, { "id": "trail", "type": "ribbon", "texture": "fx/t.png" }]
            },
            // the same on the CPU says nothing
            {
                "id": "plain", "max_particles": 8,
                "particle_update": [{ "module": "attractor" }, { "module": "ground_bounce" }],
                "on": [{ "event": "Pop", "from": "busy", "do": [{ "action": "spawn_system", "system": "burst" }] }],
                "renderers": [{ "type": "light", "kind": "point" }]
            }
        ] }));
        assert_eq!(
            said(&s, &[], &[burst]),
            [
                "emitters[busy].renderers[trail]: type \"ribbon\" isn't built yet: ribbons come later (use sprite or mesh)",
                "emitters[busy].particle_spawn[m1]: module \"emit_on_death\" needs the CPU (it raises an event): sim \"gpu\" is for cosmetic emitters",
                "emitters[busy].particle_update[m2]: module \"attractor\" needs the CPU (the GPU doesn't run it yet): sim \"gpu\" is for cosmetic emitters",
                "emitters[busy].particle_update[m3]: module \"kill_below_ground\" needs the CPU (it meets the ground): sim \"gpu\" is for cosmetic emitters",
                "emitters[busy].particle_update[m4]: module \"ground_bounce\" needs the CPU (it meets the ground): sim \"gpu\" is for cosmetic emitters",
                "emitters[busy].particle_update[m5]: module \"emit_on_collision\" needs the CPU (it raises an event): sim \"gpu\" is for cosmetic emitters",
                "emitters[busy].renderers[lamp]: a light renderer needs the CPU (it lights the world): sim \"gpu\" is for cosmetic emitters",
                "emitters[busy].renderers[trail]: a ribbon renderer needs the CPU (the GPU doesn't draw it yet): sim \"gpu\" is for cosmetic emitters",
                "emitters[busy].on[h1]: a handler needs the CPU (it handles events): sim \"gpu\" is for cosmetic emitters",
            ]
        );
        // a module or a renderer of a kind there isn't is said on its own, once
        let odd = system(json!({ "id": "odd", "duration": 1.0, "emitters": [{ "id": "a", "sim": "gpu", "particle_update": [{ "module": "sparkle" }], "renderers": [{ "type": "trail" }] }] }));
        let sparkle = format!("emitters[a].particle_update[0]: module \"sparkle\", no such module ({CATALOGUE})");
        assert_eq!(said(&odd, &[], &[]), [sparkle.as_str(), "emitters[a].renderers[0]: type \"trail\": sprite, mesh or light (ribbon isn't built yet)"]);
    }

    #[test]
    fn the_gpu_asked_for_over_a_shared_emitter_is_answered_for_where_it_is_written() {
        let ground = emitter(json!({ "id": "ground", "max_particles": 8, "particle_update": [{ "module": "ground_bounce" }], "renderers": [{ "type": "sprite", "texture": "fx/a.png" }] }));
        let glowing = emitter(json!({
            "id": "glowing", "sim": "gpu", "max_particles": 8,
            "particle_spawn": [{ "module": "emit_on_death", "event": "Pop" }],
            "renderers": [{ "type": "sprite", "texture": "fx/a.png" }, { "type": "light", "kind": "point" }]
        }));
        let burst = system(json!({ "id": "burst", "duration": 1.0, "emitters": [{ "id": "a" }] }));
        let uses = system(json!({ "id": "uses", "duration": 1.0, "emitters": [
            // it asks for the GPU over a shared emitter's ground module
            { "id": "e1", "extends": "ground", "sim": "gpu" },
            // the GPU it inherits, and what's wrong with it, are the shared emitter's to say; its handler is its own
            { "id": "e2", "extends": "glowing", "on": [{ "event": "Pop", "do": [{ "action": "spawn_system", "system": "burst" }] }] },
            // a cosmetic lane of its own replaces the one raising the event
            { "id": "e3", "extends": "glowing", "particle_spawn": [{ "module": "initial_size", "size": 0.2 }] },
            // back on the CPU
            { "id": "e4", "extends": "glowing", "sim": "cpu" }
        ] }));
        let shared = [ground.clone(), glowing.clone()];
        assert_eq!(
            said(&uses, &shared, std::slice::from_ref(&burst)),
            [
                "emitters[e1].particle_update[0]: module \"ground_bounce\" needs the CPU (it meets the ground): sim \"gpu\" is for cosmetic emitters",
                "emitters[e2].on[0]: a handler needs the CPU (it handles events): sim \"gpu\" is for cosmetic emitters",
            ]
        );
        let lookup = |id: &str| shared.iter().find(|e| e.id == id).cloned();
        assert_eq!(
            glowing.problems(&lookup, &|_| None),
            [
                "particle_spawn[0]: module \"emit_on_death\" needs the CPU (it raises an event): sim \"gpu\" is for cosmetic emitters",
                "renderers[1]: a light renderer needs the CPU (it lights the world): sim \"gpu\" is for cosmetic emitters",
            ]
        );
        assert_eq!(ground.problems(&lookup, &|_| None), Vec::<String>::new(), "on the CPU, as it says");
        // as each plays, all that keeps it on the CPU is there for the runtime, inherited or not
        let played: Vec<VfxEmitter> = uses.emitters.iter().map(|e| e.resolved(&lookup(&e.extends).unwrap())).collect();
        let parts: Vec<Vec<String>> = played.iter().map(|e| e.cpu_parts().into_iter().map(|(at, _)| at).collect()).collect();
        assert_eq!(parts, [vec!["particle_update[0]"], vec!["particle_spawn[0]", "renderers[1]", "on[0]"], vec!["renderers[1]"], vec!["particle_spawn[0]", "renderers[1]"]]);
        assert_eq!(played.iter().map(VfxEmitter::sim).collect::<Vec<_>>(), ["gpu", "gpu", "gpu", "cpu"]);
        // in the content check, each where it's written
        let mut c = crate::Content::default();
        for e in shared {
            c.emitters.put(e, crate::Space::Content);
        }
        c.vfx.put(uses, crate::Space::Content);
        c.vfx.put(burst, crate::Space::Content);
        let lines: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("vfx/") || p.starts_with("emitters/")).collect();
        assert_eq!(
            lines,
            [
                "emitters/glowing: particle_spawn[0]: module \"emit_on_death\" needs the CPU (it raises an event): sim \"gpu\" is for cosmetic emitters",
                "emitters/glowing: renderers[1]: a light renderer needs the CPU (it lights the world): sim \"gpu\" is for cosmetic emitters",
                "vfx/uses: emitters[e1].particle_update[0]: module \"ground_bounce\" needs the CPU (it meets the ground): sim \"gpu\" is for cosmetic emitters",
                "vfx/uses: emitters[e2].on[0]: a handler needs the CPU (it handles events): sim \"gpu\" is for cosmetic emitters",
            ]
        );
    }

    #[test]
    fn nested_systems_that_loop_back_or_go_too_deep() {
        // a system whose one emitter spawns these systems when an event comes
        let spawner = |id: &str, to: &[&str]| {
            let actions: Vec<Value> = to.iter().map(|s| json!({ "action": "spawn_system", "system": s })).collect();
            system(json!({ "id": id, "duration": 1.0, "emitters": [{ "id": "e", "on": [{ "event": "Pop", "do": actions }] }] }))
        };
        let nesting = |systems: &[VfxSystem], shared: &[VfxEmitter]| {
            let spawns = systems.iter().map(|s| (s.id.clone(), s.spawns(&|id| shared.iter().find(|e| e.id == id).cloned()))).collect();
            vfx_nesting_problems(&spawns)
        };
        // a system spawning itself, and two spawning each other: said on each, the way round from it
        assert_eq!(nesting(&[spawner("a", &["a"])], &[]), ["vfx/a: emitters[e].on[0].do[0]: nested systems loop back on themselves: a -> a"]);
        assert_eq!(
            nesting(&[spawner("a", &["b"]), spawner("b", &["a"])], &[]),
            ["vfx/a: emitters[e].on[0].do[0]: nested systems loop back on themselves: a -> b -> a", "vfx/b: emitters[e].on[0].do[0]: nested systems loop back on themselves: b -> a -> b"]
        );
        // three hops is as deep as nesting goes; a fourth is too deep, said on the system whose own
        // chain it is
        let chain = |ids: &[&str]| -> Vec<VfxSystem> { ids.iter().enumerate().map(|(i, &id)| spawner(id, ids.get(i + 1).map(std::slice::from_ref).unwrap_or(&[]))).collect() };
        assert_eq!(nesting(&chain(&["a", "b", "c", "d"]), &[]), Vec::<String>::new());
        assert_eq!(nesting(&chain(&["a", "b", "c", "d", "e"]), &[]), ["vfx/a: nested systems go 4 deep (a -> b -> c -> d -> e): 3 at most"]);
        // one leading into a loop isn't in it, and one that isn't there isn't followed (it's said on
        // its own)
        assert_eq!(
            nesting(&[spawner("a", &["b", "ghost"]), spawner("b", &["c"]), spawner("c", &["b"])], &[]),
            ["vfx/b: emitters[e].on[0].do[0]: nested systems loop back on themselves: b -> c -> b", "vfx/c: emitters[e].on[0].do[0]: nested systems loop back on themselves: c -> b -> c"]
        );
        // the handlers an emitter inherits spawn too, at their path in the system
        let popper = emitter(json!({ "id": "popper", "on": [{ "id": "h", "event": "Pop", "do": [{ "action": "spawn_system", "system": "a" }] }] }));
        let a = system(json!({ "id": "a", "duration": 1.0, "emitters": [{ "id": "kid", "extends": "popper" }] }));
        assert_eq!(nesting(&[a], &[popper]), ["vfx/a: emitters[kid].on[h].do[0]: nested systems loop back on themselves: a -> a"]);
    }

    #[test]
    fn a_vfx_clip_plays_a_system_there_is_with_its_user_parameters() {
        let t: crate::Timeline = serde_json::from_value(json!({ "seconds": 2.0, "clips": [
            { "kind": "vfx", "who": "target", "at": 0.5, "what": "fire_burst", "params": { "Colour": "#ff7733", "Size": 1.5 } },
            { "kind": "vfx", "who": "target", "at": 0.5, "what": "missing" },
            { "kind": "vfx", "who": "target", "at": 0.5, "what": "fire_burst", "params": { "Colour": 3, "Heat": 1, "Size": "big" } },
            { "kind": "vfx", "who": "user", "at": 0.0, "what": "modes", "params": { "Mode": "c" } },
            { "kind": "sound", "who": "user", "at": 0.0, "what": "sounds/hit.wav", "params": { "Volume": 1 } },
            { "kind": "glow", "who": "user", "at": 0.0, "what": "x" }
        ] }))
        .unwrap();
        let burst: VfxSystem = serde_json::from_str(FIRE_BURST).unwrap();
        let modes = BTreeMap::from([("Mode".to_string(), VfxParam { ty: "enum".into(), default: json!("a"), values: vec!["a".into(), "b".into()], ..Default::default() })]);
        let user = |id: &str| match id {
            "fire_burst" => Some(burst.user.clone()),
            "modes" => Some(modes.clone()),
            _ => None,
        };
        assert_eq!(
            t.problems(&|_| false, &user),
            [
                "clip 1 (vfx missing): no such vfx system",
                "clip 2 (vfx fire_burst): parameter \"Colour\": 3 is not a color",
                "clip 2 (vfx fire_burst): parameter \"Heat\": the system has no such user parameter",
                "clip 2 (vfx fire_burst): parameter \"Size\": \"big\" is not a float",
                "clip 3 (vfx modes): parameter \"Mode\": \"c\" is not one of a, b",
                "clip 4 (sound sounds/hit.wav): params on a sound clip: only a vfx clip has them",
                "clip 5 (glow x): kind \"glow\": animation, motion, fx, sound, input, camera, vfx",
            ]
        );
        // in the content check, a move's clip naming a system that isn't there
        let mut c = crate::Content::default();
        let flick = json!({ "id": "flick", "timeline": { "seconds": 1.0, "clips": [{ "kind": "vfx", "who": "target", "at": 0.25, "what": "fire_burst" }] } });
        c.moves.put(serde_json::from_value(flick).unwrap(), crate::Space::Content);
        let timeline = |c: &crate::Content| c.validate().into_iter().filter(|p| p.contains(": timeline: ")).collect::<Vec<_>>();
        assert_eq!(timeline(&c), ["moves/flick: timeline: clip 0 (vfx fire_burst): no such vfx system"]);
        c.vfx.put(burst, crate::Space::Content);
        assert_eq!(timeline(&c), Vec::<String>::new());
    }

    #[test]
    fn a_missing_texture_or_flipbook_sheet_is_said_where_it_is_written() {
        let root = std::env::temp_dir().join(format!("bf-vfx-textures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("content/assets/fx")).unwrap();
        std::fs::write(root.join("content/assets/fx/glow.png"), b"png").unwrap();
        let mut c = crate::Content::default();
        let shared = json!({ "id": "shared", "renderers": [
            { "type": "sprite", "texture": "fx/glow.png" },
            { "id": "smoke", "type": "mesh", "shape": "quad", "texture": "fx/smoke.png", "flipbook": { "frames": 4 } }
        ] });
        c.emitters.put(emitter(shared), crate::Space::Content);
        // a's own renderers are looked at (a light draws no picture, a ribbon none yet); b's are
        // the shared emitter's, looked at there; c's own one is there
        c.vfx.put(
            system(json!({ "id": "burst", "duration": 1.0, "emitters": [
                { "id": "a", "renderers": [{ "type": "sprite", "texture": "fx/spark.png" }, { "type": "light", "kind": "point" }, { "type": "ribbon", "texture": "fx/trail.png" }] },
                { "id": "b", "extends": "shared" },
                { "id": "c", "extends": "shared", "renderers": [{ "type": "sprite", "texture": "fx/glow.png" }] }
            ] })),
            crate::Space::Content,
        );
        let missing = crate::disk::missing_files(&root, &c);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(
            missing,
            ["vfx/burst: emitters[a].renderers[0]: its texture content/assets/fx/spark.png isn't there", "emitters/shared: renderers[smoke]: its flipbook sheet content/assets/fx/smoke.png isn't there"]
        );
    }
}
