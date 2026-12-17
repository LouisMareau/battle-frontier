//! The VFX simulation: a particle system (`content::VfxSystem`) played on the CPU at a fixed
//! step of 1/60 s, the reference on every backend (desktop, WebGPU, WebGL 2), in the editor and
//! in the tests. It draws nothing and knows no platform: a renderer reads each emitter's live
//! particles (`Instance::emitters`) and draws them as the emitter's renderers say. The design is
//! docs/vfx.md (Simulation, Budget, Tests), the findings behind it
//! docs/research/vfx-niagara-mapping.md.
//!
//! Entry points: `Program::new` (or `Program::from_content`) makes a record ready to play:
//! `extends` resolved, every module's inputs read into typed bindings (`Bind`). `Instance::new`
//! spawns it with its user parameters, a seed and an `Anchor`; `Instance::advance` runs a
//! frame's steps (`run` and `step` run them as asked), and `Instance::emitters` shows what's
//! alive. `Instance::read` and `Instance::write` read and write by name, each namespace by its
//! rules (`Engine.` is the stage's, read-only). The runtime knows no map: the stage hands its
//! ground in with each step (`Instance::step_on`, `advance_on`: a `Ground`, which a closure
//! `|x, z| height` is), and without one the ground is flat, level with the anchor.
//!
//! A system plays at its anchor's point, or over an area (`placement: "area"`, `Area`): a rect
//! centred on the anchor in its frame, the system's own size unless the instance is given one
//! (`Effects::play_sized`, `Instance::set_area`). Each new particle's `initial_position` then
//! starts from a point of the rect drawn from the particle's own dice (`Area::point`), on the
//! ground there (its height measured from the ground's under the anchor), so a point system
//! draws nothing more and plays as it did; its bounds and its reach take in the rect.
//!
//! A step runs, in this order: the system's `spawn` lane (on its first step) and `update` lane;
//! then each emitter in the record's order: its `spawn` lane (as it starts, and as each loop
//! starts), its `update` lane, `particle_spawn` for each particle it spawns now (up to
//! `max_particles` alive), `particle_update` for every live particle (the new ones too), and last
//! the step's own end for each particle: one that has lived its lifetime dies, every other one
//! moves by its velocity, turns by its spin and ages a step. A lane's modules run in list order.
//! Spawning lasts the system's `duration` (0: until `Instance::stop`), over and over for a loop;
//! the live particles then finish.
//!
//! Determinism: the state after `n` steps is a pure function of the record, the user
//! parameters, the seed, the stage's inputs (`Engine`) and `n`, the same bytes natively and in
//! WebAssembly (`Instance::bytes`).
//! 1. An integer clock: steps, never seconds added up; a time in seconds is `steps / 60`.
//! 2. Every random draw comes from a `Dice` (splitmix64): one stream per emitter (`Dice::run` of
//!    the instance's seed and the emitter's place) for spawn counts and each new particle's
//!    seed, one per particle for its bindings. A module that draws nothing changes no draw.
//! 3. No call into libm in the step, only `+`, `-`, `*`, `/` and the square root (exact in IEEE
//!    on every target): directions from a table, curves piecewise linear, noise hashed, and a
//!    colour's "#rrggbb" made linear by Newton's method.
//! 4. No hash map, clock, thread or environment.
//!
//! The tests read this file (and any under `vfx_sim/`) for the calls 3 and 4 rule out.

use std::collections::BTreeMap;
use std::sync::Arc;

use content::{Content, VfxArea, VfxBind, VfxEmitter, VfxFlipbook, VfxHandler, VfxLane, VfxModule, VfxNamespace, VfxPin, VfxRenderer, VfxSystem, VfxType, VFX_MAX_NESTING, VFX_MAX_PARTICLES_EMITTER, VFX_MAX_PARTICLES_SYSTEM, VFX_TYPES};
use glam::Vec3;
use serde_json::Value;

use crate::wfc::Dice;

/// Steps a second: the fixed step is 1/60 s, the game's pace.
pub const STEPS_A_SECOND: u32 = 60;
/// One step in seconds, as a frame's time is counted against it (`Pace`).
pub const STEP_SECONDS: f64 = 1.0 / STEPS_A_SECOND as f64;
/// The most steps a frame runs: time owed past them is dropped, so a stall never spirals.
pub const MAX_STEPS_A_FRAME: u32 = 4;
/// A new particle's lifetime and size until a module says otherwise: the catalogue's defaults
/// for `initial_lifetime` and `initial_size`.
pub const DEFAULT_LIFETIME: f32 = 1.0;
pub const DEFAULT_SIZE: f32 = 0.1;
/// The events one instance's step keeps, at most: the rest are dropped and counted.
pub const MAX_EVENTS_A_STEP: usize = 256;
/// Systems playing at once in one `Effects`, at most, nested ones counted.
pub const MAX_INSTANCES: usize = 16;
/// The most points of an area's lattice along one side of its rect (`Area::point`): a spacing
/// finer than that spreads this many over the side instead, finer than any particle count shows.
pub const MAX_LATTICE: u64 = 256;

/// One step in seconds, as a particle moves by it.
const DT: f32 = 1.0 / STEPS_A_SECOND as f32;
/// The system's own stream of draws, past any emitter's place.
const SYSTEM_STREAM: u32 = u32::MAX;
/// A frame's time short of a whole step by less than this still makes the step.
const SLACK: f64 = 1e-9;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// `steps` in seconds, `steps / 60` (so 18 steps are exactly the f32 0.3, as a record writes it).
pub fn seconds(steps: u64) -> f32 {
    steps as f32 / STEPS_A_SECOND as f32
}

/// The step a time in seconds falls on, the nearest (none before 0).
pub fn steps_of(seconds: f32) -> u64 {
    let s = seconds * STEPS_A_SECOND as f32 + 0.5;
    if s > 0.0 { s as u64 } else { 0 }
}

/// The seed of a system nested by an event (`spawn_system`), from its parent's: the parent
/// instance's seed (`Instance::seed`) and a number drawn from the dice of the particle that
/// raised the event. So a nested system plays the same every time its parent does, and two
/// nested from one parent play differently.
pub fn nested_seed(parent: u64, draw: u64) -> u64 {
    Dice::new(parent.rotate_left(32) ^ draw).next_u64()
}

/// The square root by Newton's method, for the table below (worked out as the crate builds).
const fn const_sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut g = if x > 1.0 { x } else { 1.0 };
    let mut k = 0;
    while k < 64 {
        g = 0.5 * (g + x / g);
        k += 1;
    }
    g
}

/// 256 unit vectors spread evenly over the sphere (a Fibonacci sphere: heights evenly apart,
/// each turned by the golden angle from the last, the turn a product of its cosine and sine), so
/// every direction the step draws comes from here and no call into libm is needed. Worked out
/// as the crate builds, so every target has the same bits.
pub const DIRECTIONS: [Vec3; 256] = {
    // cos and sin of the golden angle, pi * (3 - sqrt 5)
    const C: f64 = -0.737_368_878_078_319_7;
    const S: f64 = 0.675_490_294_261_523_8;
    let mut out = [Vec3::ZERO; 256];
    let (mut c, mut s) = (1.0f64, 0.0f64);
    let mut i = 0;
    while i < 256 {
        let y = 1.0 - (2 * i + 1) as f64 / 256.0;
        let r = const_sqrt(1.0 - y * y);
        out[i] = Vec3::new((r * c) as f32, y as f32, (r * s) as f32);
        let turned = c * C - s * S;
        s = c * S + s * C;
        c = turned;
        i += 1;
    }
    out
};

/// How far a drawn direction strays from its table entry on each axis: about half the room
/// between two entries, so the draws cover the sphere instead of 256 rays.
const JITTER: f32 = 0.11;

/// A direction drawn from `dice`: an entry of `DIRECTIONS`, nudged within `JITTER` and made a
/// unit vector again (four draws).
pub fn direction(dice: &mut Dice) -> Vec3 {
    let d = DIRECTIONS[(dice.next_u64() >> 56) as usize];
    let nudge = Vec3::new(unit(dice) - 0.5, unit(dice) - 0.5, unit(dice) - 0.5) * (2.0 * JITTER);
    (d + nudge).normalize_or(d)
}

/// A way on the ground drawn from `dice` (x and z of a unit vector, from `direction`).
fn heading(dice: &mut Dice) -> (f32, f32) {
    let d = direction(dice);
    let l = (d.x * d.x + d.z * d.z).sqrt();
    if l > 1e-6 { (d.x / l, d.z / l) } else { (1.0, 0.0) }
}

/// The largest of `n` draws in [0, 1): its chance to be under x is x^n, so it is the distance
/// out of a ball's centre (n 3) or a disc's (n 2) for points spread evenly through it.
fn largest(dice: &mut Dice, n: u32) -> f32 {
    (0..n).fold(0.0, |m, _| m.max(unit(dice)))
}

/// The cosine of an angle in degrees, with no call into libm: folded into 0 to 90 and a Taylor
/// polynomial to the 14th power there (within 1e-8 of the true one), in f64.
pub fn cos_deg(degrees: f32) -> f32 {
    if !degrees.is_finite() {
        return 1.0;
    }
    let a = (degrees as f64).abs();
    // whole turns off by a cast, not `%` (which may call fmod)
    let mut a = a - ((a / 360.0) as u64) as f64 * 360.0;
    if a > 180.0 {
        a = 360.0 - a;
    }
    let (a, sign) = if a > 90.0 { (180.0 - a, -1.0) } else { (a, 1.0) };
    let x = a * (std::f64::consts::PI / 180.0);
    let x2 = x * x;
    // 1 - x²/2! + x⁴/4! - ... - x¹⁴/14!, by Horner
    let mut sum = 1.0;
    let mut k = 14;
    while k > 0 {
        sum = 1.0 - x2 / ((k * (k - 1)) as f64) * sum;
        k -= 2;
    }
    (sign * sum) as f32
}

/// Two unit vectors at right angles to `axis` (a unit vector) and to each other.
fn across(axis: Vec3) -> (Vec3, Vec3) {
    let other = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = other.cross(axis).normalize_or(Vec3::X);
    (u, axis.cross(u))
}

/// A direction within `angle` degrees of `axis` (a unit vector), spread evenly over that cap of
/// the sphere: the cosine away from the axis evenly from the angle's to 1 (a coordinate of a
/// direction spread evenly over the sphere is spread evenly from -1 to 1), turned around the
/// axis by the direction's heading.
fn in_cone(axis: Vec3, angle: f32, dice: &mut Dice) -> Vec3 {
    let d = direction(dice);
    let t = (d.y + 1.0) * 0.5;
    let cos = 1.0 - t * (1.0 - cos_deg(angle.clamp(0.0, 180.0)));
    let sin = (1.0 - cos * cos).max(0.0).sqrt();
    let l = (d.x * d.x + d.z * d.z).sqrt();
    let (hx, hz) = if l > 1e-6 { (d.x / l, d.z / l) } else { (1.0, 0.0) };
    let (u, v) = across(axis);
    axis * cos + (u * hx + v * hz) * sin
}

/// `n` particles scaled by `scale` (0 to 1), the part of one left over made a whole one by a
/// draw from `dice` as often as it is big: 25 at a half gives 12 or 13, each half the time. A
/// whole scale draws nothing. Some particles at any scale above 0 keep at least one: a burst
/// of 1 (a core, a halo, a light) is never scaled away, whatever the seed.
fn scaled(n: u32, scale: f32, dice: &mut Dice) -> u32 {
    if scale >= 1.0 {
        return n;
    }
    let x = n as f32 * scale.max(0.0);
    let whole = x as u32;
    let part = x - whole as f32;
    let out = whole + u32::from(part > 0.0 && unit(dice) < part);
    if n > 0 && scale > 0.0 {
        out.max(1)
    } else {
        out
    }
}

/// What spawn counts are multiplied by: the Options' particles scale (`Engine.Quality`: 0.25 Few,
/// 0.5 Normal, 1 Many) times the system's `scalability.spawn_scale` for that level, 0 to 1.
pub fn spawn_scale(program: &Program, quality: f32) -> f32 {
    if quality.is_nan() || quality <= 0.0 {
        return 0.0;
    }
    let s = &program.record.scalability.spawn_scale;
    let level = if quality <= 0.25 { s.low } else if quality <= 0.5 { s.medium } else { s.high };
    (quality * level as f32).clamp(0.0, 1.0)
}

/// A whole cell of the noise's lattice and how far into it a coordinate is (0 to 1), by casts.
fn cell(x: f32) -> (i32, f32) {
    let i = x as i32;
    let i = if (i as f32) > x { i - 1 } else { i };
    (i, x - i as f32)
}

/// The noise's ease between two lattice points (3t² - 2t³) and its slope (6t - 6t²): flat where
/// cells meet, so the flow has no kinks there.
fn fade(t: f32) -> (f32, f32) {
    (t * t * (3.0 - 2.0 * t), 6.0 * t * (1.0 - t))
}

/// Three values in [-1, 1) at a lattice point: a hash of the point and the seed (splitmix64),
/// cut in three parts of 21 bits.
fn lattice(seed: u64, x: i32, y: i32, z: i32) -> [f32; 3] {
    let key = seed ^ (x as u32 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (y as u32 as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f) ^ (z as u32 as u64).wrapping_mul(0x1656_67b1_9e37_79f9);
    let h = Dice::new(key).next_u64();
    let part = |k: u32| ((h >> (1 + 21 * k)) & 0x1f_ffff) as f32 / 1_048_576.0 - 1.0;
    [part(2), part(1), part(0)]
}

/// The flow `curl_noise` pushes along at `p`, in the noise's own units (a lattice cell is 1
/// across): the curl of three hashed value noises taken as a vector potential, worked out from
/// their slopes exactly, so the flow neither gathers nor spreads what it carries. About 1 long on
/// average and never over 3√3; none where `p` isn't finite or lies past a million cells.
pub fn curl(seed: u64, p: Vec3) -> Vec3 {
    if !p.is_finite() || p.abs().max_element() > 1e6 {
        return Vec3::ZERO;
    }
    let ((ix, fx), (iy, fy), (iz, fz)) = (cell(p.x), cell(p.y), cell(p.z));
    let ((u, du), (v, dv), (w, dw)) = (fade(fx), fade(fy), fade(fz));
    let corner = |a: i32, b: i32, c: i32| lattice(seed, ix + a, iy + b, iz + c);
    let (c000, c100, c010, c110) = (corner(0, 0, 0), corner(1, 0, 0), corner(0, 1, 0), corner(1, 1, 0));
    let (c001, c101, c011, c111) = (corner(0, 0, 1), corner(1, 0, 1), corner(0, 1, 1), corner(1, 1, 1));
    // each potential's slope along x, y and z (the trilinear blend's, times its ease's)
    let mut slope = [[0.0f32; 3]; 3];
    for n in 0..3 {
        let x = (1.0 - v) * (1.0 - w) * (c100[n] - c000[n]) + v * (1.0 - w) * (c110[n] - c010[n]) + (1.0 - v) * w * (c101[n] - c001[n]) + v * w * (c111[n] - c011[n]);
        let y = (1.0 - u) * (1.0 - w) * (c010[n] - c000[n]) + u * (1.0 - w) * (c110[n] - c100[n]) + (1.0 - u) * w * (c011[n] - c001[n]) + u * w * (c111[n] - c101[n]);
        let z = (1.0 - u) * (1.0 - v) * (c001[n] - c000[n]) + u * (1.0 - v) * (c101[n] - c100[n]) + (1.0 - u) * v * (c011[n] - c010[n]) + u * v * (c111[n] - c110[n]);
        slope[n] = [x * du, y * dv, z * dw];
    }
    // the curl of (a, b, c): (∂c/∂y - ∂b/∂z, ∂a/∂z - ∂c/∂x, ∂b/∂x - ∂a/∂y), halved to about 1
    Vec3::new(slope[2][1] - slope[1][2], slope[0][2] - slope[2][0], slope[1][0] - slope[0][1]) * 0.5
}

/// The frame of a flipbook (`VfxFlipbook`) a particle shows at an age (in steps; its normalised
/// age for "by_age"): its frames spread over its life, or played at `fps` round and round
/// ("loop"). 0 to `frames` - 1.
pub fn flipbook_frame(book: &VfxFlipbook, age: u32, normalized_age: f32) -> u32 {
    let frames = u32::from(book.frames.max(1));
    let k = if book.mode == "loop" { (f64::from(age) * book.fps / f64::from(STEPS_A_SECOND)) as u64 % u64::from(frames) } else { (normalized_age * frames as f32) as u64 };
    k.min(u64::from(frames - 1)) as u32
}

/// Shapes by name, as `initial_position` and `initial_velocity` take them.
const SPHERE: Name = Name::of("sphere");
const BOX: Name = Name::of("box");
const DISC: Name = Name::of("disc");
const CONE: Name = Name::of("cone");
const TOWARD: Name = Name::of("direction");

/// An enum's name as the step carries it: a hash of its text (64-bit FNV-1a), so names compare
/// as numbers and a module can match one against a constant (`Name::of("sphere")`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Name(pub u64);

impl Name {
    pub const fn of(text: &str) -> Name {
        let bytes = text.as_bytes();
        let mut h = FNV_OFFSET;
        let mut i = 0;
        while i < bytes.len() {
            h ^= bytes[i] as u64;
            h = h.wrapping_mul(FNV_PRIME);
            i += 1;
        }
        Name(h)
    }
}

/// A value of one of the record's types (`content::VfxType`), as a binding gives it and an
/// attribute holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Val {
    Float(f32),
    Int(i32),
    Bool(bool),
    Vec2([f32; 2]),
    Vec3(Vec3),
    /// linear RGBA, may go over 1
    Color([f32; 4]),
    Enum(Name),
}

impl Val {
    pub fn ty(self) -> VfxType {
        match self {
            Val::Float(_) => VfxType::Float,
            Val::Int(_) => VfxType::Int,
            Val::Bool(_) => VfxType::Bool,
            Val::Vec2(_) => VfxType::Vec2,
            Val::Vec3(_) => VfxType::Vec3,
            Val::Color(_) => VfxType::Color,
            Val::Enum(_) => VfxType::Enum,
        }
    }

    /// A type's nothing: 0, false, the origin, transparent black, the empty name.
    pub fn zero(ty: VfxType) -> Val {
        match ty {
            VfxType::Float => Val::Float(0.0),
            VfxType::Int => Val::Int(0),
            VfxType::Bool => Val::Bool(false),
            VfxType::Vec2 => Val::Vec2([0.0; 2]),
            VfxType::Vec3 => Val::Vec3(Vec3::ZERO),
            VfxType::Color => Val::Color([0.0; 4]),
            VfxType::Enum => Val::Enum(Name::of("")),
        }
    }

    /// It as a value of `ty`: itself if that's its type, an int widened to a float; none
    /// otherwise.
    pub fn to(self, ty: VfxType) -> Option<Val> {
        match (self, ty) {
            (Val::Int(n), VfxType::Float) => Some(Val::Float(n as f32)),
            (v, ty) if v.ty() == ty => Some(v),
            _ => None,
        }
    }

    /// As a float: a number as it is, a bool 0 or 1; else 0.
    pub fn float(self) -> f32 {
        match self {
            Val::Float(x) => x,
            Val::Int(n) => n as f32,
            Val::Bool(b) => f32::from(u8::from(b)),
            _ => 0.0,
        }
    }

    /// As an int: an int as it is, a float cut toward 0, a bool 0 or 1; else 0.
    pub fn int(self) -> i32 {
        match self {
            Val::Int(n) => n,
            Val::Float(x) => x as i32,
            Val::Bool(b) => i32::from(b),
            _ => 0,
        }
    }

    /// As a bool: a bool as it is, a number when it isn't 0; else false.
    pub fn bool(self) -> bool {
        match self {
            Val::Bool(b) => b,
            Val::Int(n) => n != 0,
            Val::Float(x) => x != 0.0,
            _ => false,
        }
    }

    /// As a vec3: a vec3 as it is, a vec2 with z 0, a colour's red, green and blue, a number
    /// on all three; else the origin.
    pub fn vec3(self) -> Vec3 {
        match self {
            Val::Vec3(v) => v,
            Val::Vec2([x, y]) => Vec3::new(x, y, 0.0),
            Val::Color([r, g, b, _]) => Vec3::new(r, g, b),
            Val::Float(_) | Val::Int(_) => Vec3::splat(self.float()),
            _ => Vec3::ZERO,
        }
    }

    /// As a colour: a colour as it is, a vec3 opaque, a number an opaque grey; else
    /// transparent black.
    pub fn color(self) -> [f32; 4] {
        match self {
            Val::Color(c) => c,
            Val::Vec3(v) => [v.x, v.y, v.z, 1.0],
            Val::Float(_) | Val::Int(_) => {
                let x = self.float();
                [x, x, x, 1.0]
            }
            _ => [0.0; 4],
        }
    }

    /// As an enum's name: its name; else the empty name.
    pub fn name(self) -> Name {
        match self {
            Val::Enum(n) => n,
            _ => Name::of(""),
        }
    }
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

/// An sRGB byte as linear light, with no call into libm: x^2.4 as x² times the fifth root of
/// x², the root by Newton's method from above in a fixed number of steps, so it lands on the
/// same bits on every target.
fn linear(byte: u8) -> f32 {
    let c = byte as f64 / 255.0;
    if c <= 0.04045 {
        return (c / 12.92) as f32;
    }
    let x = (c + 0.055) / 1.055;
    let a = x * x;
    let mut root = 1.0f64;
    for _ in 0..40 {
        root = (4.0 * root + a / (root * root * root * root)) / 5.0;
    }
    (a * root) as f32
}

/// "#rrggbb" or "#rrggbbaa" as linear RGBA: the colour's bytes made linear (sRGB, as every
/// record writes a colour), the alpha as it is.
pub fn hex(text: &str) -> Option<[f32; 4]> {
    let h = text.strip_prefix('#')?;
    if !matches!(h.len(), 6 | 8) || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0);
    let alpha = if h.len() == 8 { byte(6) as f32 / 255.0 } else { 1.0 };
    Some([linear(byte(0)), linear(byte(2)), linear(byte(4)), alpha])
}

/// A constant (bare JSON) as a value of `ty`: a number for a float, a whole number for an int,
/// a bool, two or three numbers for a vec2 or a vec3, "#rrggbb", "#rrggbbaa" or four numbers
/// (linear) for a colour, a name for an enum; none if it isn't one.
pub fn constant(v: &Value, ty: VfxType) -> Option<Val> {
    let numbers = |n: usize| -> Option<Vec<f32>> {
        let a = v.as_array().filter(|a| a.len() == n)?;
        a.iter().map(|x| x.as_f64().map(|x| x as f32)).collect()
    };
    Some(match ty {
        VfxType::Float => Val::Float(v.as_f64()? as f32),
        VfxType::Int => Val::Int(v.as_f64().filter(|x| x.fract() == 0.0)? as i32),
        VfxType::Bool => Val::Bool(v.as_bool()?),
        VfxType::Vec2 => {
            let n = numbers(2)?;
            Val::Vec2([n[0], n[1]])
        }
        VfxType::Vec3 => {
            let n = numbers(3)?;
            Val::Vec3(Vec3::new(n[0], n[1], n[2]))
        }
        VfxType::Color => match v.as_str() {
            Some(text) => Val::Color(hex(text)?),
            None => {
                let n = numbers(4)?;
                Val::Color([n[0], n[1], n[2], n[3]])
            }
        },
        VfxType::Enum => Val::Enum(Name::of(v.as_str()?)),
    })
}

/// An attribute a binding reads by name (`content::VFX_ATTRIBUTES`, in its order): the stage's
/// (`Engine.`, read-only), the system's, the emitter's and the particle's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Attr {
    EngineAge,
    EngineHours,
    EngineQuality,
    EngineNight,
    EngineOwnerPosition,
    EngineTarget,
    SystemAge,
    EmitterAge,
    EmitterAlive,
    ParticleAge,
    ParticleNormalizedAge,
    ParticleLifetime,
    ParticleSize,
    ParticlePosition,
    ParticleVelocity,
    ParticleColor,
}

impl Attr {
    pub const ALL: [Attr; 16] = [
        Attr::EngineAge,
        Attr::EngineHours,
        Attr::EngineQuality,
        Attr::EngineNight,
        Attr::EngineOwnerPosition,
        Attr::EngineTarget,
        Attr::SystemAge,
        Attr::EmitterAge,
        Attr::EmitterAlive,
        Attr::ParticleAge,
        Attr::ParticleNormalizedAge,
        Attr::ParticleLifetime,
        Attr::ParticleSize,
        Attr::ParticlePosition,
        Attr::ParticleVelocity,
        Attr::ParticleColor,
    ];

    /// As a binding names it: its namespace, a dot, its name.
    pub fn name(self) -> &'static str {
        match self {
            Attr::EngineAge => "Engine.Age",
            Attr::EngineHours => "Engine.Hours",
            Attr::EngineQuality => "Engine.Quality",
            Attr::EngineNight => "Engine.Night",
            Attr::EngineOwnerPosition => "Engine.Owner.Position",
            Attr::EngineTarget => "Engine.Target",
            Attr::SystemAge => "System.Age",
            Attr::EmitterAge => "Emitter.Age",
            Attr::EmitterAlive => "Emitter.Alive",
            Attr::ParticleAge => "Particle.Age",
            Attr::ParticleNormalizedAge => "Particle.NormalizedAge",
            Attr::ParticleLifetime => "Particle.Lifetime",
            Attr::ParticleSize => "Particle.Size",
            Attr::ParticlePosition => "Particle.Position",
            Attr::ParticleVelocity => "Particle.Velocity",
            Attr::ParticleColor => "Particle.Color",
        }
    }

    pub fn parse(name: &str) -> Option<Attr> {
        Attr::ALL.into_iter().find(|a| a.name() == name)
    }

    pub fn ty(self) -> VfxType {
        match self {
            Attr::EngineNight => VfxType::Bool,
            Attr::EmitterAlive => VfxType::Int,
            Attr::EngineOwnerPosition | Attr::EngineTarget | Attr::ParticlePosition | Attr::ParticleVelocity => VfxType::Vec3,
            Attr::ParticleColor => VfxType::Color,
            _ => VfxType::Float,
        }
    }

    pub fn namespace(self) -> VfxNamespace {
        match self {
            Attr::EngineAge | Attr::EngineHours | Attr::EngineQuality | Attr::EngineNight | Attr::EngineOwnerPosition | Attr::EngineTarget => VfxNamespace::Engine,
            Attr::SystemAge => VfxNamespace::System,
            Attr::EmitterAge | Attr::EmitterAlive => VfxNamespace::Emitter,
            _ => VfxNamespace::Particle,
        }
    }

    /// Whether it can be written: a particle's own values. A particle's age is the clock's and
    /// its normalised age is worked out from it; the system's and the emitter's are their
    /// clock's and their pool's; the stage's are the stage's (`Instance::set_engine`).
    pub fn writable(self) -> bool {
        matches!(self, Attr::ParticleLifetime | Attr::ParticleSize | Attr::ParticlePosition | Attr::ParticleVelocity | Attr::ParticleColor)
    }
}

/// A curve over a normalised age, piecewise linear between its points (`[age, value]`, ages in
/// order), flat before the first and after the last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve(pub Vec<[f32; 2]>);

impl Curve {
    fn of(points: &[[f64; 2]]) -> Curve {
        Curve(points.iter().map(|p| [p[0] as f32, p[1] as f32]).collect())
    }

    /// Its value at `t`.
    pub fn at(&self, t: f32) -> f32 {
        let p = &self.0;
        let (Some(first), Some(last)) = (p.first(), p.last()) else { return 0.0 };
        if t <= first[0] {
            return first[1];
        }
        for w in p.windows(2) {
            let (a, b) = (w[0], w[1]);
            if t <= b[0] {
                let span = b[0] - a[0];
                return if span > 0.0 { a[1] + (b[1] - a[1]) * ((t - a[0]) / span) } else { b[1] };
            }
        }
        last[1]
    }
}

/// An input as the step reads it, read once from its JSON (`content::VfxBind`) and typed by what
/// the input takes.
#[derive(Clone, Debug, PartialEq)]
pub enum Bind {
    Const(Val),
    /// a user parameter, by its place in `Program::user`
    User(usize),
    /// a number drawn from `lo` to `hi` each time it's read, with the particle's dice (outside a
    /// particle, the emitter's): a whole number, both ends in, for an int
    Range { lo: f32, hi: f32, whole: bool },
    /// over the particle's normalised age (outside a particle, the system's age, or its loop's,
    /// over its duration)
    Curve(Curve),
    Attr(Attr),
}

/// A module of the catalogue (`content::VFX_CATALOGUE`), its inputs read: each as written, else
/// the catalogue's default; `None` for an input with neither.
#[derive(Clone, Debug, PartialEq)]
pub enum Module {
    SpawnRate {
        per_second: Bind,
        /// `while`: it spawns only while this holds
        when: Bind,
    },
    SpawnBurst { count: Bind, at: Bind },
    InitialPosition { shape: Bind, radius: Bind, size: Bind, offset: Bind },
    InitialVelocity { shape: Bind, axis: Bind, angle: Bind, speed: Bind, toward: Option<Bind> },
    InitialLifetime { seconds: Bind },
    InitialSize { size: Bind, scale: Bind },
    InitialColor { color: Bind },
    InitialRotation { angle: Bind, spin: Bind },
    Gravity { accel: Bind },
    Drag { amount: Bind },
    CurlNoise { strength: Bind, frequency: Bind },
    Wind { strength: Bind },
    Attractor { at: Bind, strength: Bind, radius: Bind },
    ScaleByAge { curve: Bind },
    ColourByAge { color: Option<Bind>, alpha: Option<Bind> },
    KillBelowGround { height: Bind },
    GroundBounce { restitution: Bind },
    EmitOnDeath { event: Name },
    EmitOnCollision { event: Name },
}

impl Module {
    /// Its name in the catalogue.
    pub fn name(&self) -> &'static str {
        match self {
            Module::SpawnRate { .. } => "spawn_rate",
            Module::SpawnBurst { .. } => "spawn_burst",
            Module::InitialPosition { .. } => "initial_position",
            Module::InitialVelocity { .. } => "initial_velocity",
            Module::InitialLifetime { .. } => "initial_lifetime",
            Module::InitialSize { .. } => "initial_size",
            Module::InitialColor { .. } => "initial_color",
            Module::InitialRotation { .. } => "initial_rotation",
            Module::Gravity { .. } => "gravity",
            Module::Drag { .. } => "drag",
            Module::CurlNoise { .. } => "curl_noise",
            Module::Wind { .. } => "wind",
            Module::Attractor { .. } => "attractor",
            Module::ScaleByAge { .. } => "scale_by_age",
            Module::ColourByAge { .. } => "colour_by_age",
            Module::KillBelowGround { .. } => "kill_below_ground",
            Module::GroundBounce { .. } => "ground_bounce",
            Module::EmitOnDeath { .. } => "emit_on_death",
            Module::EmitOnCollision { .. } => "emit_on_collision",
        }
    }
}

/// One module of a lane, ready to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Op {
    /// its node's id as written ("" for none)
    pub id: String,
    pub module: Module,
}

/// A user parameter as the step has it: its name, its type, its value unless one is set, the
/// range a number keeps to and an enum's names.
#[derive(Clone, Debug, PartialEq)]
pub struct UserParam {
    pub name: String,
    pub ty: VfxType,
    pub default: Val,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub values: Vec<Name>,
}

impl UserParam {
    /// `v` as its value: of its type (an int widens to a float), a number within its min and
    /// max (and finite), an enum's name one of its values; none otherwise.
    pub fn value(&self, v: Val) -> Option<Val> {
        let (lo, hi) = (self.min.unwrap_or(f64::NEG_INFINITY), self.max.unwrap_or(f64::INFINITY));
        Some(match v.to(self.ty)? {
            Val::Float(x) if !x.is_finite() => return None,
            Val::Float(x) => Val::Float((x as f64).max(lo).min(hi) as f32),
            Val::Int(n) => Val::Int((n as f64).max(lo).min(hi) as i32),
            Val::Enum(name) if !self.values.contains(&name) => return None,
            v => v,
        })
    }

    /// A value as JSON (a clip's `params`), read as a constant of its type and kept as `value`
    /// keeps it.
    pub fn read(&self, v: &Value) -> Option<Val> {
        self.value(constant(v, self.ty)?)
    }
}

/// An emitter made ready to play.
#[derive(Clone, Debug, PartialEq)]
pub struct EmitterProgram {
    /// as it plays: what it writes over the shared emitter it extends (a lane it writes, even
    /// empty, replacing the shared one whole), `extends` cleared
    pub record: VfxEmitter,
    /// the most particles alive at once (at most `VFX_MAX_PARTICLES_EMITTER`)
    pub max_particles: u32,
    pub spawn: Vec<Op>,
    pub update: Vec<Op>,
    pub particle_spawn: Vec<Op>,
    pub particle_update: Vec<Op>,
    /// its event handlers: each event one receives drives the emitter (its spawn lane runs at
    /// the event, not as the system starts) and does the handler's actions
    pub on: Vec<Handler>,
}

/// An event handler made ready: the event it listens for, from which emitter (none: any of the
/// system's), and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Handler {
    pub id: String,
    pub event: Name,
    pub from: Option<usize>,
    pub actions: Vec<Action>,
}

/// What a handler does (`content::VFX_ACTIONS`).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// play the system `system` where the event was, nested, its user parameters set by `params`
    SpawnSystem { system: String, params: Vec<(String, Param)> },
}

/// A nested system's user parameter as its handler sets it: a constant as written (typed by the
/// nested system's own table), or a binding read in this system.
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    Json(Value),
    Bind(Bind),
}

impl EmitterProgram {
    pub fn id(&self) -> &str {
        &self.record.id
    }

    /// One of its four lanes (none for a system's).
    pub fn lane(&self, lane: VfxLane) -> &[Op] {
        match lane {
            VfxLane::Spawn => &self.spawn,
            VfxLane::Update => &self.update,
            VfxLane::ParticleSpawn => &self.particle_spawn,
            VfxLane::ParticleUpdate => &self.particle_update,
            VfxLane::SystemSpawn | VfxLane::SystemUpdate => &[],
        }
    }
}

/// A system made ready to play: its emitters as they play (`extends` resolved), every module's
/// inputs typed. Made once per record and shared by every instance playing it.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// as written (its bounds and scalability are the stage's to read)
    pub record: VfxSystem,
    /// how long it spawns, in steps (0: until it's stopped)
    pub duration: u64,
    pub looping: bool,
    pub seed: u64,
    /// how an area system spreads its particles, at its own size (none: a point system)
    pub area: Option<Area>,
    /// its user parameters, by name
    pub user: Vec<UserParam>,
    /// its own two lanes
    pub spawn: Vec<Op>,
    pub update: Vec<Op>,
    pub emitters: Vec<EmitterProgram>,
}

impl Program {
    /// Makes `system` ready to play; `shared` gives a shared emitter by id, for `extends` (one
    /// level: a lane an emitter writes, even empty, replaces the shared one whole; its `id` is
    /// its own). Refused, with the path of what's wrong first, where it can't be played: an
    /// emitter extending one there isn't, or one that itself extends another; a module not in
    /// the catalogue or in a lane it doesn't stand in; an input it doesn't have or a value it
    /// can't take; a user parameter or an attribute there isn't; an area system's distribution
    /// there isn't. The content check says all of this and more (`from_content` refuses
    /// whatever it says).
    pub fn new(system: &VfxSystem, shared: &dyn Fn(&str) -> Option<VfxEmitter>) -> Result<Program, String> {
        let area = if system.is_area() { Some(Area::of(&system.area)?) } else { None };
        let user = user_params(system)?;
        let c = Compiler { user: &user };
        let spawn = c.lane("", &system.spawn, VfxLane::SystemSpawn)?;
        let update = c.lane("", &system.update, VfxLane::SystemUpdate)?;
        let mut emitters = vec![];
        for (i, e) in system.emitters.iter().enumerate() {
            let at = format!("emitters[{}]", key(&e.id, i));
            let record = if e.is_extending() {
                let base = shared(&e.extends).ok_or_else(|| format!("{at}: extends \"{}\", no such shared emitter", e.extends))?;
                if base.is_extending() {
                    return Err(format!("{at}: extends \"{}\", which itself extends \"{}\": one level only", e.extends, base.extends));
                }
                e.resolved(&base)
            } else {
                e.clone()
            };
            emitters.push(EmitterProgram {
                max_particles: record.max_particles.unwrap_or(0).min(VFX_MAX_PARTICLES_EMITTER),
                spawn: c.lane(&at, record.lane(VfxLane::Spawn), VfxLane::Spawn)?,
                update: c.lane(&at, record.lane(VfxLane::Update), VfxLane::Update)?,
                particle_spawn: c.lane(&at, record.lane(VfxLane::ParticleSpawn), VfxLane::ParticleSpawn)?,
                particle_update: c.lane(&at, record.lane(VfxLane::ParticleUpdate), VfxLane::ParticleUpdate)?,
                on: vec![],
                record,
            });
        }
        // the handlers once every emitter is known, for the emitters they listen to
        let ids: Vec<String> = emitters.iter().map(|e| e.id().to_string()).collect();
        for (i, e) in emitters.iter_mut().enumerate() {
            let at = format!("emitters[{}]", key(&ids[i], i));
            e.on = c.handlers(&at, e.record.on.as_deref().unwrap_or(&[]), &ids)?;
        }
        let steps = system.duration * f64::from(STEPS_A_SECOND) + 0.5;
        let duration = if steps > 0.0 { steps as u64 } else { 0 };
        Ok(Program { record: system.clone(), duration, looping: system.looping, seed: system.seed, area, user, spawn, update, emitters })
    }

    /// The system `id` of `content` made ready to play, its shared emitters from there too.
    /// Refused with what the content check says of the record (`VfxSystem::problems`), if it
    /// says anything: a system with problems doesn't play. (Nesting across systems, its loops
    /// and its depth, is checked where nested systems are spawned.)
    pub fn from_content(content: &Content, id: &str) -> Result<Program, Vec<String>> {
        let system = content.vfx.get(id).ok_or_else(|| vec![format!("no system \"{id}\"")])?;
        let shared = |s: &str| content.emitters.get(s).cloned();
        let problems = system.problems(&shared, &|s| content.vfx.get(s).map(|x| x.user.clone()));
        if !problems.is_empty() {
            return Err(problems);
        }
        Program::new(system, &shared).map_err(|e| vec![e])
    }

    /// An emitter's place, by its id.
    pub fn emitter(&self, id: &str) -> Option<usize> {
        self.emitters.iter().position(|e| e.id() == id)
    }

    /// Its loop's length in steps, if it loops (a loop of no duration spawns until stopped).
    pub fn loop_steps(&self) -> Option<u64> {
        (self.looping && self.duration > 0).then_some(self.duration)
    }

    /// The step within its loop that the clock's step is (the clock's, if it doesn't loop).
    pub fn within(&self, clock: u64) -> u64 {
        self.loop_steps().map_or(clock, |l| clock % l)
    }
}

/// A list item's key in a path: its id, else its place.
fn key(id: &str, i: usize) -> String {
    if id.is_empty() { i.to_string() } else { id.to_string() }
}

fn user_params(system: &VfxSystem) -> Result<Vec<UserParam>, String> {
    let mut out = vec![];
    for (name, p) in &system.user {
        let at = format!("user.{name}");
        let ty = p.kind().ok_or_else(|| format!("{at}: type \"{}\": {}", p.ty, VFX_TYPES.join(", ")))?;
        let (min, max) = p.limits();
        let values = p.values.iter().map(|v| Name::of(v)).collect();
        let mut param = UserParam { name: name.clone(), ty, default: Val::zero(ty), min, max, values };
        param.default = param.read(&p.default).ok_or_else(|| format!("{at}: default {}: {} is needed", p.default, a_type(ty)))?;
        out.push(param);
    }
    Ok(out)
}

/// What a record's values are read against: the system's user parameters.
struct Compiler<'a> {
    user: &'a [UserParam],
}

impl Compiler<'_> {
    /// A lane's modules, the system's own (`at` empty) or an emitter's.
    fn lane(&self, at: &str, modules: &[VfxModule], lane: VfxLane) -> Result<Vec<Op>, String> {
        let path = if at.is_empty() { lane.name().to_string() } else { format!("{at}.{}", lane.name()) };
        modules.iter().enumerate().map(|(i, m)| self.module(&format!("{path}[{}]", key(&m.id, i)), m, lane)).collect()
    }

    fn module(&self, at: &str, m: &VfxModule, lane: VfxLane) -> Result<Op, String> {
        let def = m.def().ok_or_else(|| format!("{at}: module \"{}\", no such module", m.module))?;
        if !def.lanes.contains(&lane) {
            return Err(format!("{at}: module \"{}\" doesn't stand in {}", m.module, lane.name()));
        }
        if let Some(k) = m.inputs.keys().find(|k| def.input(k).is_none()) {
            return Err(format!("{at}: \"{}\" has no input \"{k}\"", m.module));
        }
        let get = |name: &str| self.input(at, m, name);
        let need = |name: &str| -> Result<Bind, String> { get(name)?.ok_or_else(|| format!("{at}: \"{}\" needs \"{name}\"", m.module)) };
        let event = || -> Result<Name, String> {
            let name = m.inputs.get("event").and_then(Value::as_str).filter(|s| !s.is_empty());
            name.map(Name::of).ok_or_else(|| format!("{at}: \"{}\" needs \"event\"", m.module))
        };
        let module = match def.name {
            "spawn_rate" => Module::SpawnRate { per_second: need("per_second")?, when: need("while")? },
            "spawn_burst" => Module::SpawnBurst { count: need("count")?, at: need("at")? },
            "initial_position" => Module::InitialPosition { shape: need("shape")?, radius: need("radius")?, size: need("size")?, offset: need("offset")? },
            "initial_velocity" => Module::InitialVelocity { shape: need("shape")?, axis: need("axis")?, angle: need("angle")?, speed: need("speed")?, toward: get("toward")? },
            "initial_lifetime" => Module::InitialLifetime { seconds: need("seconds")? },
            "initial_size" => Module::InitialSize { size: need("size")?, scale: need("scale")? },
            "initial_color" => Module::InitialColor { color: need("color")? },
            "initial_rotation" => Module::InitialRotation { angle: need("angle")?, spin: need("spin")? },
            "gravity" => Module::Gravity { accel: need("accel")? },
            "drag" => Module::Drag { amount: need("amount")? },
            "curl_noise" => Module::CurlNoise { strength: need("strength")?, frequency: need("frequency")? },
            "wind" => Module::Wind { strength: need("strength")? },
            "attractor" => Module::Attractor { at: need("at")?, strength: need("strength")?, radius: need("radius")? },
            "scale_by_age" => Module::ScaleByAge { curve: need("curve")? },
            "colour_by_age" => Module::ColourByAge { color: get("color")?, alpha: get("alpha")? },
            "kill_below_ground" => Module::KillBelowGround { height: need("height")? },
            "ground_bounce" => Module::GroundBounce { restitution: need("restitution")? },
            "emit_on_death" => Module::EmitOnDeath { event: event()? },
            "emit_on_collision" => Module::EmitOnCollision { event: event()? },
            other => return Err(format!("{at}: module \"{other}\" isn't played yet")),
        };
        Ok(Op { id: m.id.clone(), module })
    }

    /// One input of a module: as written, else the catalogue's default (none with neither),
    /// read as its pin takes it.
    fn input(&self, at: &str, m: &VfxModule, name: &str) -> Result<Option<Bind>, String> {
        let Some(def) = m.def().and_then(|d| d.input(name)) else { return Ok(None) };
        match m.inputs.get(name).cloned().or_else(|| def.default_value()) {
            Some(v) => self.bind(&format!("{at}.{name}"), &v, def.pin).map(Some),
            None => Ok(None),
        }
    }

    /// A value as an input with this pin takes it: a constant of its type (a bare curve for a
    /// curve, a name for an enum or an event, an attribute's name to aim at), or a binding.
    fn bind(&self, at: &str, v: &Value, pin: VfxPin) -> Result<Bind, String> {
        let ty = match pin {
            VfxPin::Of(ty) => ty,
            VfxPin::Choice(_) | VfxPin::Event => VfxType::Enum,
            VfxPin::Curve => VfxType::Float,
            VfxPin::Attr => VfxType::Vec3,
        };
        if let (VfxPin::Attr, Some(name)) = (pin, v.as_str()) {
            return self.attr(at, name);
        }
        match VfxBind::read(v).map_err(|e| format!("{at}: {e}"))? {
            VfxBind::Const(c) => {
                if let (VfxPin::Curve, Some(points)) = (pin, VfxBind::points(&c)) {
                    return Ok(Bind::Curve(Curve::of(&points)));
                }
                if let VfxPin::Choice(names) = pin {
                    if !c.as_str().is_some_and(|s| names.contains(&s)) {
                        return Err(format!("{at}: {c}: {}", names.join(", ")));
                    }
                }
                constant(&c, ty).map(Bind::Const).ok_or_else(|| format!("{at}: {} is needed, got {c}", a_type(ty)))
            }
            VfxBind::User(name) => self.user(at, &name),
            VfxBind::Range([lo, hi]) => Ok(Bind::Range { lo: lo as f32, hi: hi as f32, whole: ty == VfxType::Int }),
            VfxBind::Curve(points) => Ok(Bind::Curve(Curve::of(&points))),
            VfxBind::Attr(name) => self.attr(at, &name),
        }
    }

    fn attr(&self, at: &str, name: &str) -> Result<Bind, String> {
        if let Some(param) = name.strip_prefix("User.") {
            return self.user(at, param);
        }
        Attr::parse(name).map(Bind::Attr).ok_or_else(|| format!("{at}: attribute \"{name}\", no such attribute"))
    }

    fn user(&self, at: &str, name: &str) -> Result<Bind, String> {
        let k = self.user.iter().position(|p| p.name == name);
        k.map(Bind::User).ok_or_else(|| format!("{at}: user parameter \"{name}\", the system has no such parameter"))
    }

    /// An emitter's handlers: the emitter each listens to by its place among `ids`, each action
    /// one there is, a nested system's parameters each a constant or a binding read here.
    fn handlers(&self, at: &str, on: &[VfxHandler], ids: &[String]) -> Result<Vec<Handler>, String> {
        let mut out = vec![];
        for (j, h) in on.iter().enumerate() {
            let p = format!("{at}.on[{}]", key(&h.id, j));
            let from = if h.from.is_empty() { None } else { Some(ids.iter().position(|id| *id == h.from).ok_or_else(|| format!("{p}: from \"{}\", no such emitter in this system", h.from))?) };
            let mut actions = vec![];
            for (k, act) in h.actions.iter().enumerate() {
                let ap = format!("{p}.do[{k}]");
                if act.action != "spawn_system" {
                    return Err(format!("{ap}: action \"{}\": spawn_system", act.action));
                }
                if act.system.is_empty() {
                    return Err(format!("{ap}: spawn_system names no system"));
                }
                let mut params = vec![];
                for (name, v) in &act.params {
                    let param = match VfxBind::read(v).map_err(|e| format!("{ap}.params.{name}: {e}"))? {
                        VfxBind::Const(c) => Param::Json(c),
                        VfxBind::Range([lo, hi]) => Param::Bind(Bind::Range { lo: lo as f32, hi: hi as f32, whole: lo.fract() == 0.0 && hi.fract() == 0.0 }),
                        _ => Param::Bind(self.bind(&format!("{ap}.params.{name}"), v, VfxPin::Of(VfxType::Float))?),
                    };
                    params.push((name.clone(), param));
                }
                actions.push(Action::SpawnSystem { system: act.system.clone(), params });
            }
            out.push(Handler { id: h.id.clone(), event: Name::of(&h.event), from, actions });
        }
        Ok(out)
    }
}

/// What the stage tells a system each frame (`Instance::set_engine`): the read-only `Engine.`
/// attributes but its age, which is the system's own, and the world's wind, which `wind` reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Engine {
    /// the clock's hours, 0 to 24 (`Engine.Hours`)
    pub hours: f32,
    /// night by the lamps' clock (`Engine.Night`)
    pub night: bool,
    /// the Options' particles scale: 0.25, 0.5 or 1 (`Engine.Quality`)
    pub quality: f32,
    /// where its owner stands, in the anchor's frame (`Engine.Owner.Position`)
    pub owner: Vec3,
    /// what it aims at, in the anchor's frame (`Engine.Target`)
    pub target: Vec3,
    /// the air's velocity where it plays, cells a second in the anchor's frame
    /// (`Anchor::local_way` turns the world's into it)
    pub wind: Vec3,
}

impl Default for Engine {
    fn default() -> Engine {
        Engine { hours: 12.0, night: false, quality: 1.0, owner: Vec3::ZERO, target: Vec3::ZERO, wind: Vec3::ZERO }
    }
}

/// The Options' particles level (Few, Normal, Many) as the runtime takes it: the scale spawn
/// counts are multiplied by (`Engine.Quality`), and the particle lights systems may add on top
/// of the map's and the creatures' lamps (the renderer's to keep to).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    pub particles: f32,
    pub particle_lights: u8,
}

impl Quality {
    pub const FEW: Quality = Quality { particles: 0.25, particle_lights: 1 };
    pub const NORMAL: Quality = Quality { particles: 0.5, particle_lights: 4 };
    pub const MANY: Quality = Quality { particles: 1.0, particle_lights: 8 };

    /// The particles alive in a frame at most, every system's: 4096 at Many, 2048 at Normal,
    /// 1024 at Few.
    pub fn frame_cap(self) -> usize {
        let scale = if self.particles > 0.0 { self.particles.min(1.0) } else { 0.0 };
        (4096.0 * scale) as usize
    }
}

impl Default for Quality {
    fn default() -> Quality {
        Quality::NORMAL
    }
}

/// Where an instance plays: the point its positions are measured from (an actor's feet) and the
/// way it faces on the ground (its z; x is its right, y is up). Its particles are kept in this
/// frame, so they move with it; `to_world` places one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub at: Vec3,
    pub forward: Vec3,
}

impl Anchor {
    /// At a point, facing +z.
    pub fn at(at: Vec3) -> Anchor {
        Anchor { at, forward: Vec3::Z }
    }

    /// A point of its frame (x right, y up, z forward) in the world.
    pub fn to_world(&self, local: Vec3) -> Vec3 {
        Frame::of(self).world(local)
    }

    /// Its right and its forward on the ground, in the world (its up is the world's): the axes
    /// `to_world` places a point along.
    pub fn axes(&self) -> (Vec3, Vec3) {
        let f = Frame::of(self);
        (f.right, f.forward)
    }

    /// A way of the world (a direction, a velocity) in its frame.
    pub fn local_way(&self, world: Vec3) -> Vec3 {
        let f = Frame::of(self);
        Vec3::new(world.dot(f.right), world.y, world.dot(f.forward))
    }
}

impl Default for Anchor {
    fn default() -> Anchor {
        Anchor::at(Vec3::ZERO)
    }
}

/// An anchor's frame, worked out once a step: where it is, and its right and forward on the
/// ground (its up is the world's).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Frame {
    at: Vec3,
    right: Vec3,
    forward: Vec3,
}

impl Frame {
    fn of(anchor: &Anchor) -> Frame {
        let forward = Vec3::new(anchor.forward.x, 0.0, anchor.forward.z).normalize_or(Vec3::Z);
        Frame { at: anchor.at, right: Vec3::Y.cross(forward), forward }
    }

    /// A point of the frame in the world.
    fn world(&self, local: Vec3) -> Vec3 {
        self.at + self.right * local.x + Vec3::Y * local.y + self.forward * local.z
    }
}

/// The ground the particles meet (`kill_below_ground`, `ground_bounce`): its height (y) under a
/// point of the world (x, z). The stage hands the map's in with each step (`Instance::step_on`);
/// a closure `|x, z| height` is one.
pub trait Ground {
    fn height(&self, x: f32, z: f32) -> f32;
}

impl<F: Fn(f32, f32) -> f32> Ground for F {
    fn height(&self, x: f32, z: f32) -> f32 {
        self(x, z)
    }
}

/// Flat ground at one height (with no map: the anchor's own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flat(pub f32);

impl Ground for Flat {
    fn height(&self, _x: f32, _z: f32) -> f32 {
        self.0
    }
}

/// The longest side of an area's rect, and its widest spacing, in cells: past it a number is
/// cut back, so every point drawn stays a finite number.
const MAX_SIDE: f32 = 1e6;
/// The finest spacing of an area's lattice, in cells (the content check wants one over 0).
const MIN_SPACING: f32 = 1e-3;

/// How an area system (`placement: "area"`) spreads its particles: over a rect `size` cells wide
/// (its anchor's x) and deep (its z), centred on the anchor and turned with it, each new
/// particle's point of it drawn from the particle's own dice as `distribute` says
/// (`Area::point`). A program's is its record's `area`, its size the one played where no
/// instance gives one; an instance's may have a size of its own (`Instance::set_area`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub distribute: Distribute,
    /// cells between neighbouring points (grid, jittered, edge)
    pub spacing: f32,
    /// how far a point strays from its lattice's: up to half of this times the spacing either
    /// way, 0 to 1 (jittered, edge)
    pub jitter: f32,
    /// its width (x) and depth (z), cells
    pub size: [f32; 2],
}

/// Where in its rect an area puts its particles (`content::VFX_DISTRIBUTIONS`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distribute {
    /// anywhere, evenly
    Random,
    /// on a lattice of points `spacing` apart, centred on the rect
    Grid,
    /// on the lattice, each point moved by up to half of `jitter` times the spacing each way
    Jittered,
    /// on its edge, at points about `spacing` apart all the way round (as many as fit, evenly),
    /// each moved along the edge by up to half of `jitter` times their spacing
    Edge,
}

impl Area {
    /// A record's `area` as it plays: its numbers kept finite (a spacing over 0, a jitter 0 to
    /// 1, sides of 0 or more; the content check refuses any other). Refused for a distribution
    /// it doesn't know.
    pub fn of(area: &VfxArea) -> Result<Area, String> {
        let distribute = match area.distribution() {
            "random" => Distribute::Random,
            "grid" => Distribute::Grid,
            "jittered" => Distribute::Jittered,
            "edge" => Distribute::Edge,
            other => return Err(format!("area.distribute \"{other}\": random, grid, jittered or edge")),
        };
        Ok(Area { distribute, spacing: kept(area.spacing, MIN_SPACING, MAX_SIDE), jitter: kept(area.jitter, 0.0, 1.0), size: area.size.map(side) })
    }

    /// A new particle's point of the rect, on its ground: x and z in the anchor's frame, drawn
    /// from `dice` (random two draws, grid two, jittered four, edge two) and always within the
    /// rect. The lattice is centred on the rect, as many points along a side as fit `spacing`
    /// apart (at most `MAX_LATTICE`); the edge is walked from its corner at the least x and z,
    /// along x first, at points about `spacing` apart (as many as fit round it, evenly).
    pub fn point(&self, dice: &mut Dice) -> (f32, f32) {
        let ([w, d], s) = (self.size, self.spacing);
        let (x, z) = match self.distribute {
            Distribute::Random => ((unit(dice) - 0.5) * w, (unit(dice) - 0.5) * d),
            Distribute::Grid => (lattice_point(w, s, dice), lattice_point(d, s, dice)),
            Distribute::Jittered => {
                let (x, z) = (lattice_point(w, s, dice), lattice_point(d, s, dice));
                let stray = self.jitter * s;
                (x + (unit(dice) - 0.5) * stray, z + (unit(dice) - 0.5) * stray)
            }
            Distribute::Edge => {
                let round = 2.0 * (w + d);
                let n = ((round / s) as u64).clamp(1, 4 * MAX_LATTICE);
                let step = round / n as f32;
                // how far round from the corner, moved along the edge and kept to the loop (by
                // adding and taking away: `%` may call fmod)
                let mut t = dice.below(n) as f32 * step + (unit(dice) - 0.5) * self.jitter * step;
                if t < 0.0 {
                    t += round;
                } else if t >= round {
                    t -= round;
                }
                let (hw, hd) = (w * 0.5, d * 0.5);
                if t < w {
                    (t - hw, -hd)
                } else if t < w + d {
                    (hw, t - w - hd)
                } else if t < 2.0 * w + d {
                    (hw - (t - w - d), hd)
                } else {
                    (-hw, hd - (t - 2.0 * w - d))
                }
            }
        };
        let (hw, hd) = (w * 0.5, d * 0.5);
        (x.max(-hw).min(hw), z.max(-hd).min(hd))
    }
}

/// A side of an area's rect as it plays, in cells: 0 or more, and finite.
fn side(cells: f64) -> f32 {
    kept(cells, 0.0, MAX_SIDE)
}

/// A number of an area (a record's, or an instance's size) kept from `lo` to `hi` as the step
/// takes it (a NaN: `lo`), so every point drawn from it is a finite number.
fn kept(x: f64, lo: f32, hi: f32) -> f32 {
    if x.is_nan() { lo } else { (x as f32).clamp(lo, hi) }
}

/// A point of a lattice along a side `len` cells long, centred on it, its points `spacing`
/// apart (as many as fit; past `MAX_LATTICE`, that many spread over the side), drawn from
/// `dice` (one draw).
fn lattice_point(len: f32, spacing: f32, dice: &mut Dice) -> f32 {
    let fit = (len / spacing) as u64 + 1;
    let (n, step) = if fit > MAX_LATTICE { (MAX_LATTICE, len / (MAX_LATTICE - 1) as f32) } else { (fit, spacing) };
    (dice.below(n) as f32 - (n - 1) as f32 * 0.5) * step
}

/// The fixed step's pace: a frame's time in, whole steps out (`advance`), at most
/// `MAX_STEPS_A_FRAME` a frame. What's owed past them is dropped, so a long frame (a stall, a tab
/// in the background) never makes the next ones run more.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pace {
    owed: f64,
}

impl Pace {
    /// The steps a frame of `dt` seconds runs (a frame's time that's negative or not a number
    /// counts as none).
    pub fn advance(&mut self, dt: f64) -> u32 {
        if dt > 0.0 {
            self.owed += dt;
        }
        let mut steps = 0;
        while steps < MAX_STEPS_A_FRAME && self.owed + SLACK >= STEP_SECONDS {
            self.owed -= STEP_SECONDS;
            steps += 1;
        }
        if self.owed + SLACK >= STEP_SECONDS {
            self.owed = 0.0;
        }
        self.owed = self.owed.max(0.0);
        steps
    }

    /// The time owed toward the next step, in seconds.
    pub fn owed(&self) -> f64 {
        self.owed
    }
}

/// An emitter's live particles, a list per attribute (structure of arrays) in the order they
/// were spawned, at most `cap` of them; read-only outside the step.
#[derive(Clone, Debug, PartialEq)]
pub struct Particles {
    cap: usize,
    position: Vec<Vec3>,
    velocity: Vec<Vec3>,
    color: Vec<[f32; 4]>,
    size: Vec<f32>,
    /// degrees
    rotation: Vec<f32>,
    /// degrees a second
    spin: Vec<f32>,
    /// steps lived
    age: Vec<u32>,
    /// seconds
    lifetime: Vec<f32>,
    /// each one's own draws
    dice: Vec<Dice>,
    /// killed by a module this step: gone at its end
    killed: Vec<bool>,
    /// the size and the colour it was spawned with, which the modules over age start from
    base_size: Vec<f32>,
    base_color: Vec<[f32; 4]>,
    /// it met the ground in the last step
    collided: Vec<bool>,
    /// the events it raises as it dies and as it meets the ground (`emit_on_death`,
    /// `emit_on_collision`)
    on_death: Vec<Option<Name>>,
    on_collision: Vec<Option<Name>>,
}

impl Particles {
    /// An empty pool, its lists made as long as they'll ever be, so a step allocates nothing.
    fn new(cap: usize) -> Particles {
        Particles {
            cap,
            position: Vec::with_capacity(cap),
            velocity: Vec::with_capacity(cap),
            color: Vec::with_capacity(cap),
            size: Vec::with_capacity(cap),
            rotation: Vec::with_capacity(cap),
            spin: Vec::with_capacity(cap),
            age: Vec::with_capacity(cap),
            lifetime: Vec::with_capacity(cap),
            dice: Vec::with_capacity(cap),
            killed: Vec::with_capacity(cap),
            base_size: Vec::with_capacity(cap),
            base_color: Vec::with_capacity(cap),
            collided: Vec::with_capacity(cap),
            on_death: Vec::with_capacity(cap),
            on_collision: Vec::with_capacity(cap),
        }
    }

    pub fn len(&self) -> usize {
        self.age.len()
    }

    pub fn is_empty(&self) -> bool {
        self.age.is_empty()
    }

    /// The most alive at once (the emitter's `max_particles`).
    pub fn cap(&self) -> usize {
        self.cap
    }

    pub fn position(&self) -> &[Vec3] {
        &self.position
    }

    pub fn velocity(&self) -> &[Vec3] {
        &self.velocity
    }

    pub fn color(&self) -> &[[f32; 4]] {
        &self.color
    }

    pub fn size(&self) -> &[f32] {
        &self.size
    }

    /// In degrees.
    pub fn rotation(&self) -> &[f32] {
        &self.rotation
    }

    /// In degrees a second.
    pub fn spin(&self) -> &[f32] {
        &self.spin
    }

    /// In steps lived.
    pub fn age(&self) -> &[u32] {
        &self.age
    }

    /// In seconds.
    pub fn lifetime(&self) -> &[f32] {
        &self.lifetime
    }

    /// Which met the ground in the last step (`kill_below_ground`, `ground_bounce`).
    pub fn collided(&self) -> &[bool] {
        &self.collided
    }

    /// The frame of `book` particle `i` shows (`flipbook_frame`).
    pub fn frame(&self, i: usize, book: &VfxFlipbook) -> u32 {
        flipbook_frame(book, self.age[i], self.normalized_age(i))
    }

    /// Particle `i`'s age in seconds.
    pub fn age_seconds(&self, i: usize) -> f32 {
        seconds(u64::from(self.age[i]))
    }

    /// Particle `i`'s age over its lifetime, 0 to 1 (1 for a lifetime of 0).
    pub fn normalized_age(&self, i: usize) -> f32 {
        let life = self.lifetime[i];
        if life > 0.0 { (self.age_seconds(i) / life).min(1.0) } else { 1.0 }
    }

    /// One of particle `i`'s attributes (`Particle.`; one of another namespace reads as its
    /// type's nothing).
    pub fn get(&self, i: usize, attr: Attr) -> Val {
        match attr {
            Attr::ParticleAge => Val::Float(self.age_seconds(i)),
            Attr::ParticleNormalizedAge => Val::Float(self.normalized_age(i)),
            Attr::ParticleLifetime => Val::Float(self.lifetime[i]),
            Attr::ParticleSize => Val::Float(self.size[i]),
            Attr::ParticlePosition => Val::Vec3(self.position[i]),
            Attr::ParticleVelocity => Val::Vec3(self.velocity[i]),
            Attr::ParticleColor => Val::Color(self.color[i]),
            _ => Val::zero(attr.ty()),
        }
    }

    /// Writes one of particle `i`'s own attributes (`Attr::writable`; others are left alone).
    fn set(&mut self, i: usize, attr: Attr, v: Val) {
        match attr {
            Attr::ParticleLifetime => self.lifetime[i] = v.float(),
            Attr::ParticleSize => self.size[i] = v.float(),
            Attr::ParticlePosition => self.position[i] = v.vec3(),
            Attr::ParticleVelocity => self.velocity[i] = v.vec3(),
            Attr::ParticleColor => self.color[i] = v.color(),
            _ => {}
        }
    }

    /// A new particle with the values it has until a module gives it others (at the origin,
    /// still, white, `DEFAULT_SIZE`, `DEFAULT_LIFETIME`), its draws from `dice`; its place.
    fn push(&mut self, dice: Dice) -> usize {
        self.position.push(Vec3::ZERO);
        self.velocity.push(Vec3::ZERO);
        self.color.push([1.0; 4]);
        self.size.push(DEFAULT_SIZE);
        self.rotation.push(0.0);
        self.spin.push(0.0);
        self.age.push(0);
        self.lifetime.push(DEFAULT_LIFETIME);
        self.dice.push(dice);
        self.killed.push(false);
        self.base_size.push(DEFAULT_SIZE);
        self.base_color.push([1.0; 4]);
        self.collided.push(false);
        self.on_death.push(None);
        self.on_collision.push(None);
        self.len() - 1
    }

    /// Keeps the size and the colour particle `i` has as its particle spawn lane ends: what the
    /// modules over age start from.
    fn spawned(&mut self, i: usize) {
        self.base_size[i] = self.size[i];
        self.base_color[i] = self.color[i];
    }

    /// Lets every particle go (an emitter moved to or from the GPU, or the particles just handed
    /// to it).
    fn clear(&mut self) {
        self.position.clear();
        self.velocity.clear();
        self.color.clear();
        self.size.clear();
        self.rotation.clear();
        self.spin.clear();
        self.age.clear();
        self.lifetime.clear();
        self.dice.clear();
        self.killed.clear();
        self.base_size.clear();
        self.base_color.clear();
        self.collided.clear();
        self.on_death.clear();
        self.on_collision.clear();
    }

    /// The step's end: a particle that met the ground raises its collision event, one that has
    /// lived its lifetime (or a module killed, or a force pushed past what a float holds) raises
    /// its death event and dies, and every other one moves by its velocity, turns by its spin and
    /// ages a step, keeping its order. Events go to `queue`, from emitter `emitter`, where the
    /// particle is as the step ends (before it moves). How many died.
    fn end_step(&mut self, emitter: usize, queue: &mut Queue) -> usize {
        let before = self.len();
        let mut kept = 0;
        for i in 0..before {
            let mut raise = |kind, name, ps: &mut Particles| {
                let draw = ps.dice[i].next_u64();
                queue.raise(Event { kind, name, emitter, position: ps.position[i], velocity: ps.velocity[i], draw });
            };
            if let (true, Some(name)) = (self.collided[i], self.on_collision[i]) {
                raise(EventKind::Collision, name, self);
            }
            let life = self.lifetime[i];
            let moved = self.position[i] + self.velocity[i] * DT;
            if self.killed[i] || self.age_seconds(i) >= life || life.is_nan() || !moved.is_finite() || !self.velocity[i].is_finite() {
                if let Some(name) = self.on_death[i] {
                    raise(EventKind::Death, name, self);
                }
                continue;
            }
            self.position[kept] = moved;
            self.velocity[kept] = self.velocity[i];
            self.color[kept] = self.color[i];
            self.size[kept] = self.size[i];
            self.rotation[kept] = self.rotation[i] + self.spin[i] * DT;
            self.spin[kept] = self.spin[i];
            self.age[kept] = self.age[i].saturating_add(1);
            self.lifetime[kept] = life;
            self.dice[kept] = self.dice[i].clone();
            self.killed[kept] = false;
            self.base_size[kept] = self.base_size[i];
            self.base_color[kept] = self.base_color[i];
            self.collided[kept] = self.collided[i];
            self.on_death[kept] = self.on_death[i];
            self.on_collision[kept] = self.on_collision[i];
            kept += 1;
        }
        self.position.truncate(kept);
        self.velocity.truncate(kept);
        self.color.truncate(kept);
        self.size.truncate(kept);
        self.rotation.truncate(kept);
        self.spin.truncate(kept);
        self.age.truncate(kept);
        self.lifetime.truncate(kept);
        self.dice.truncate(kept);
        self.killed.truncate(kept);
        self.base_size.truncate(kept);
        self.base_color.truncate(kept);
        self.collided.truncate(kept);
        self.on_death.truncate(kept);
        self.on_collision.truncate(kept);
        before - kept
    }
}

/// One emitter of a playing system.
#[derive(Clone, Debug, PartialEq)]
struct EmitterState {
    /// spawn counts, and each new particle's seed
    dice: Dice,
    particles: Particles,
    /// the bursts its spawn lane scheduled for this loop: the step within it, and how many
    bursts: Vec<(u64, u32)>,
    /// a number each module of its update lane keeps from step to step (a rate's part of a
    /// particle owed)
    slots: Vec<f32>,
    /// what its events drive it to spawn: the step it's due, how many, and where (in the
    /// anchor's frame)
    driven: Vec<(u64, u32, Vec3)>,
    /// on the GPU (`Instance::set_gpu`): what the CPU keeps of its particles there
    gpu: Option<GpuPool>,
}

impl EmitterState {
    /// Its particles alive: on the CPU, or counted for the GPU.
    fn alive(&self) -> usize {
        self.particles.len() + self.gpu.as_ref().map_or(0, |g| g.live.len())
    }
}

/// The steps an emitter on the GPU keeps for the renderer, at most: one that falls further
/// behind starts its pool over.
pub const GPU_STEPS_KEPT: usize = 16;

/// A particle an emitter on the GPU spawned (`Instance::set_gpu`): made by its particle spawn
/// lane here, as on the CPU (so it starts exactly as it would there), then handed to the GPU in
/// `slot` of the emitter's pool, which runs its update lane, moves it, ages it and draws it. It
/// dies at age `die` (in steps: the first at which it has lived its `lifetime`, as the step's end
/// finds it), on the GPU as in the count kept here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuSpawn {
    pub slot: u32,
    pub position: Vec3,
    pub velocity: Vec3,
    pub color: [f32; 4],
    pub size: f32,
    /// degrees, and degrees a second
    pub rotation: f32,
    pub spin: f32,
    /// seconds
    pub lifetime: f32,
    pub die: u32,
}

/// One step of an emitter on the GPU, as the renderer runs it: the instance's clock as it ran,
/// and the particles it spawned (none on most steps; the GPU still updates the live ones).
#[derive(Clone, Debug, PartialEq)]
pub struct GpuStep {
    pub clock: u64,
    pub spawns: Vec<GpuSpawn>,
}

/// What the renderer reads of an emitter on the GPU (`Instance::gpu`): its pool's generation (a
/// new one each time the pool is emptied, the instance starting over), its last steps oldest
/// first (at most `GPU_STEPS_KEPT`: the renderer runs those it hasn't yet, and starts over when
/// it fell further behind), and how many of its particles are alive.
#[derive(Clone, Copy, Debug)]
pub struct GpuView<'a> {
    pub generation: u64,
    pub steps: &'a [GpuStep],
    pub alive: usize,
}

/// What the CPU keeps of an emitter on the GPU: each live particle's slot, age and death age
/// (in steps), the free slots, the steps kept for the renderer, and its generation.
#[derive(Clone, Debug, PartialEq)]
struct GpuPool {
    live: Vec<(u32, u32, u32)>,
    free: Vec<u32>,
    steps: Vec<GpuStep>,
    generation: u64,
}

impl GpuPool {
    /// Empty, `cap` slots free (the first taken first).
    fn new(cap: u32, generation: u64) -> GpuPool {
        GpuPool { live: vec![], free: (0..cap).rev().collect(), steps: vec![], generation }
    }

    /// Step `clock`'s end: the particles the spawn lane just made (in `ps`, emptied here) take
    /// free slots and are kept for the renderer, then each live one lives a step more or dies, as
    /// `Particles::end_step` would find it. How many died.
    fn step(&mut self, clock: u64, ps: &mut Particles) -> usize {
        let mut spawns = Vec::with_capacity(ps.len());
        for i in 0..ps.len() {
            // (the room it was spawned into is what's free)
            let Some(slot) = self.free.pop() else { break };
            let die = die_age(ps.lifetime[i]);
            spawns.push(GpuSpawn { slot, position: ps.position[i], velocity: ps.velocity[i], color: ps.color[i], size: ps.size[i], rotation: ps.rotation[i], spin: ps.spin[i], lifetime: ps.lifetime[i], die });
            self.live.push((slot, 0, die));
        }
        ps.clear();
        let before = self.live.len();
        let free = &mut self.free;
        self.live.retain_mut(|(slot, age, die)| {
            if *age >= *die {
                free.push(*slot);
                return false;
            }
            *age = age.saturating_add(1);
            true
        });
        self.steps.push(GpuStep { clock, spawns });
        if self.steps.len() > GPU_STEPS_KEPT {
            let extra = self.steps.len() - GPU_STEPS_KEPT;
            self.steps.drain(..extra);
        }
        before - self.live.len()
    }
}

/// The age in steps a particle of `life` seconds dies at, as the step's end finds it
/// (`Particles::end_step`): the first at which it has lived its lifetime; at once for none (or
/// one that isn't a number).
fn die_age(life: f32) -> u32 {
    if life.is_nan() || life <= 0.0 {
        return 0;
    }
    // near it by a cast, then the step's own test either side of it
    let mut a = (life * STEPS_A_SECOND as f32) as u32;
    while a > 0 && seconds(u64::from(a - 1)) >= life {
        a -= 1;
    }
    while a < u32::MAX && seconds(u64::from(a)) < life {
        a += 1;
    }
    a
}

/// What an event is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// a particle died (`emit_on_death`)
    Death,
    /// a particle met the ground (`emit_on_collision`)
    Collision,
}

/// An event a particle raised, as its step keeps it (`Instance::events`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub kind: EventKind,
    pub name: Name,
    /// the emitter it was raised in, by its place
    pub emitter: usize,
    /// where the particle was, and how fast it went, in the anchor's frame
    pub position: Vec3,
    pub velocity: Vec3,
    /// a number drawn from the particle's dice as it raised it: what a nested system's seed
    /// comes from
    pub draw: u64,
}

/// A step's events, at most `MAX_EVENTS_A_STEP`, and how many more there were.
#[derive(Clone, Debug, Default, PartialEq)]
struct Queue {
    events: Vec<Event>,
    dropped: u64,
}

impl Queue {
    fn raise(&mut self, e: Event) {
        if self.events.len() < MAX_EVENTS_A_STEP {
            self.events.push(e);
        } else {
            self.dropped += 1;
        }
    }
}

/// A nested system a handler asked for (`spawn_system`), for `Effects` to play: which, with what
/// user parameters (constants as written, and values its bindings read), where, from what seed,
/// how deep, under what stage.
#[derive(Clone, Debug, PartialEq)]
pub struct Nest {
    pub system: String,
    pub params: BTreeMap<String, Value>,
    pub set: Vec<(String, Val)>,
    pub anchor: Anchor,
    pub seed: u64,
    /// hops from the system first played (it's 0)
    pub depth: usize,
    pub engine: Engine,
}

/// One emitter of a playing system, read-only: as it plays, and its live particles.
#[derive(Clone, Copy, Debug)]
pub struct EmitterView<'a> {
    /// its place in the system
    pub index: usize,
    pub program: &'a EmitterProgram,
    pub particles: &'a Particles,
}

impl<'a> EmitterView<'a> {
    pub fn id(&self) -> &'a str {
        &self.program.record.id
    }

    /// Its renderers as it plays (inherited ones included).
    pub fn renderers(&self) -> &'a [VfxRenderer] {
        self.program.record.renderers.as_deref().unwrap_or(&[])
    }
}

/// Where a name is read or written: the system, one emitter, or one particle of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    System,
    Emitter(usize),
    Particle(usize, usize),
}

/// One lane a step ran, as the trace keeps it (`Instance::set_trace`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    pub step: u64,
    pub lane: VfxLane,
    /// the emitter's place (none: the system's own lane)
    pub emitter: Option<usize>,
    /// the particles a particle lane ran on (0 for the others)
    pub particles: usize,
}

/// A system playing: its program, its user parameters' values, its seed, where it plays (an
/// area system over a rect round there), its clock and every emitter's particles.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    program: Arc<Program>,
    /// the program's seed and the instance's, mixed: every stream starts from it
    seed: u64,
    anchor: Anchor,
    /// an area system's rect round the anchor, at the program's size or its own (none: a point
    /// system)
    area: Option<Area>,
    engine: Engine,
    /// by the program's user parameters
    user: Vec<Val>,
    /// steps run
    clock: u64,
    pace: Pace,
    stopped: bool,
    /// the system's own lanes' draws
    dice: Dice,
    emitters: Vec<EmitterState>,
    trace: Option<Vec<Stage>>,
    /// hops from the system first played (0: it is one)
    depth: usize,
    /// the last step's events
    events: Vec<Event>,
    /// the nested systems its handlers asked for and `Effects` hasn't taken yet
    nests: Vec<Nest>,
    /// events past a step's cap, and nested systems refused (past the nesting depth, or more
    /// asked for than could ever be played at once), ever
    events_dropped: u64,
    nests_cut: u64,
}

impl Instance {
    /// `program` spawned with `params` (a clip's: each a constant of its user parameter's type;
    /// one the system lacks, or a value it can't take, leaves the default), `seed` (the
    /// instance's, salting the system's, never the clock) and `anchor`; an area system over a
    /// rect of its own size (`set_area` gives another).
    pub fn new(program: Arc<Program>, params: &BTreeMap<String, Value>, seed: u64, anchor: Anchor) -> Instance {
        let seed = program.seed ^ seed;
        let user = program.user.iter().map(|p| params.get(&p.name).and_then(|v| p.read(v)).unwrap_or(p.default)).collect();
        let mut emitters: Vec<EmitterState> = program
            .emitters
            .iter()
            .enumerate()
            .map(|(i, e)| EmitterState { dice: Dice::run(seed, i as u32), particles: Particles::new(e.max_particles as usize), bursts: vec![], slots: vec![0.0; e.update.len()], driven: vec![], gpu: None })
            .collect();
        // a rate starts part of a particle in, drawn, so emitters of one rate don't spawn in step
        for (e, st) in program.emitters.iter().zip(&mut emitters) {
            for (op, slot) in e.update.iter().zip(&mut st.slots) {
                if matches!(op.module, Module::SpawnRate { .. }) {
                    *slot = unit(&mut st.dice);
                }
            }
        }
        Instance {
            dice: Dice::run(seed, SYSTEM_STREAM),
            area: program.area,
            program,
            seed,
            anchor,
            engine: Engine::default(),
            user,
            clock: 0,
            pace: Pace::default(),
            stopped: false,
            emitters,
            trace: None,
            depth: 0,
            events: vec![],
            nests: vec![],
            events_dropped: 0,
            nests_cut: 0,
        }
    }

    /// Back at its first step with nothing alive (a dormant system come back within reach): the
    /// same seed, user parameters, anchor and area, stage and depth.
    pub fn restart(&mut self) {
        // an emitter on the GPU stays there, its pool emptied (a new generation)
        let gpu: Vec<Option<u64>> = self.emitters.iter().map(|e| e.gpu.as_ref().map(|g| g.generation + 1)).collect();
        let mut fresh = Instance::new(Arc::clone(&self.program), &BTreeMap::new(), self.program.seed ^ self.seed, self.anchor);
        fresh.area = self.area;
        fresh.user = std::mem::take(&mut self.user);
        fresh.engine = self.engine;
        fresh.depth = self.depth;
        fresh.trace = self.trace.take();
        *self = fresh;
        for (st, generation) in self.emitters.iter_mut().zip(gpu) {
            if let Some(generation) = generation {
                st.gpu = Some(GpuPool::new(st.particles.cap() as u32, generation));
            }
        }
    }

    /// Steps emitter `e`'s particles on the GPU from now on (`on`), or on the CPU again; either
    /// way its particles are let go and it starts with none. On the GPU its particle spawn lane
    /// still runs here, as every emitter's, and each new particle is handed over (`gpu`): the
    /// renderer's compute pass runs its update lane and the step's end, while the count is kept
    /// here (a particle's lifetime says when it dies), so the caps, the frame's budget and
    /// `Emitter.Alive` hold as on the CPU; `bytes` has each one's slot and age, not where it is.
    /// Only for an emitter whose update lane the GPU runs (the game's to say); an emitter that
    /// isn't there is left alone.
    pub fn set_gpu(&mut self, e: usize, on: bool) {
        let Some(st) = self.emitters.get_mut(e) else { return };
        let generation = st.gpu.as_ref().map_or(0, |g| g.generation + 1);
        st.particles.clear();
        st.gpu = on.then(|| GpuPool::new(st.particles.cap() as u32, generation));
    }

    /// Emitter `e` as the GPU has it, if it's on the GPU (`set_gpu`).
    pub fn gpu(&self, e: usize) -> Option<GpuView<'_>> {
        let g = self.emitters.get(e)?.gpu.as_ref()?;
        Some(GpuView { generation: g.generation, steps: &g.steps, alive: g.live.len() })
    }

    /// Hops from the system first played: a nested system's is its parent's and one.
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// The events its last step raised, in the order they were raised (emitter by emitter,
    /// particle by particle), at most `MAX_EVENTS_A_STEP`.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Events dropped past a step's cap, ever.
    pub fn events_dropped(&self) -> u64 {
        self.events_dropped
    }

    /// Nested systems its handlers asked for and were refused, ever: deeper than
    /// `VFX_MAX_NESTING`, or more waiting than `MAX_INSTANCES`.
    pub fn nests_cut(&self) -> u64 {
        self.nests_cut
    }

    /// The nested systems its handlers asked for since last taken, oldest first (`Effects`
    /// plays them).
    pub fn take_nests(&mut self) -> Vec<Nest> {
        std::mem::take(&mut self.nests)
    }

    /// The box its record says it stays within (`bounds`) placed at its anchor, as a box of the
    /// world along its axes: its centre and half its size each way. An area system's is wider
    /// and deeper by half its rect's (its height the record's: the ground's rise and fall under
    /// the rect is the author's to leave room for).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let (b, f) = (&self.program.record.bounds, Frame::of(&self.anchor));
        let mut e = Vec3::new(b.extent[0] as f32, b.extent[1] as f32, b.extent[2] as f32);
        if let Some(a) = &self.area {
            e += Vec3::new(a.size[0] * 0.5, 0.0, a.size[1] * 0.5);
        }
        let centre = f.world(Vec3::new(b.centre[0] as f32, b.centre[1] as f32, b.centre[2] as f32));
        (centre, Vec3::new(f.right.x.abs() * e.x + f.forward.x.abs() * e.z, e.y, f.right.z.abs() * e.x + f.forward.z.abs() * e.z))
    }

    /// The box its live particles fill in the world, each a point and half its size round it:
    /// its least corner and its greatest; none with nothing alive.
    pub fn particle_bounds(&self) -> Option<(Vec3, Vec3)> {
        let f = Frame::of(&self.anchor);
        let mut out: Option<(Vec3, Vec3)> = None;
        for e in &self.emitters {
            let ps = &e.particles;
            for (p, s) in ps.position.iter().zip(&ps.size) {
                let (at, r) = (f.world(*p), Vec3::splat(s.abs() * 0.5));
                out = Some(out.map_or((at - r, at + r), |(lo, hi)| (lo.min(at - r), hi.max(at + r))));
            }
        }
        out
    }

    /// How far from the camera's target it plays, in cells (`scalability.max_distance`; 0: any
    /// way off).
    pub fn max_distance(&self) -> f32 {
        self.program.record.scalability.max_distance as f32
    }

    /// Whether it's within reach of `focus` (the camera's target): beyond its max distance it's
    /// dormant. An area system's is measured from the nearest point of its rect, so a wide one
    /// plays while the camera looks at its edge.
    pub fn in_reach(&self, focus: Vec3) -> bool {
        let d = self.max_distance();
        d <= 0.0 || self.away(focus) <= d
    }

    /// How far `focus` is from where it plays: its anchor, or the nearest point of an area's
    /// rect (along the ground, and up).
    fn away(&self, focus: Vec3) -> f32 {
        let Some(a) = &self.area else { return (self.anchor.at - focus).length() };
        let way = self.anchor.local_way(focus - self.anchor.at);
        let (hw, hd) = (a.size[0] * 0.5, a.size[1] * 0.5);
        Vec3::new(way.x - way.x.max(-hw).min(hw), way.y, way.z - way.z.max(-hd).min(hd)).length()
    }

    /// The rect an area system spreads its particles over, centred on its anchor and turned with
    /// it: its width (the anchor's x) and depth (its z), cells; none for a point system.
    pub fn area(&self) -> Option<[f32; 2]> {
        self.area.map(|a| a.size)
    }

    /// An area system's rect, `size` cells wide (x) and deep (z) round its anchor (each side 0
    /// or more), for the particles it spawns from now on; a point system takes none.
    pub fn set_area(&mut self, size: [f64; 2]) {
        if let Some(a) = &mut self.area {
            a.size = size.map(side);
        }
    }

    /// A system spawned from its record (`Program::new`).
    pub fn spawn(system: &VfxSystem, shared: &dyn Fn(&str) -> Option<VfxEmitter>, params: &BTreeMap<String, Value>, seed: u64, anchor: Anchor) -> Result<Instance, String> {
        Ok(Instance::new(Arc::new(Program::new(system, shared)?), params, seed, anchor))
    }

    pub fn program(&self) -> &Arc<Program> {
        &self.program
    }

    /// The seed every stream starts from: the system's and the instance's, mixed (a nested
    /// system's comes from it, `nested_seed`).
    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn anchor(&self) -> Anchor {
        self.anchor
    }

    /// Moves it (its particles move with it).
    pub fn set_anchor(&mut self, anchor: Anchor) {
        self.anchor = anchor;
    }

    pub fn engine(&self) -> Engine {
        self.engine
    }

    /// What the stage tells it, read from the next step on.
    pub fn set_engine(&mut self, engine: Engine) {
        self.engine = engine;
    }

    /// Steps run.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// Its age in seconds (`System.Age`, `Engine.Age`).
    pub fn age(&self) -> f32 {
        seconds(self.clock)
    }

    /// Whether it still spawns: not stopped, and within its duration (a loop, or a system of no
    /// duration, spawns until stopped).
    pub fn spawning(&self) -> bool {
        let p = &self.program;
        !self.stopped && (p.duration == 0 || p.looping || self.clock < p.duration)
    }

    /// Stops its spawning: the live particles finish.
    pub fn stop(&mut self) {
        self.stopped = true;
    }

    /// Whether it's over: spawning no more, nothing alive, nothing its events drive still due.
    pub fn done(&self) -> bool {
        !self.spawning() && self.alive() == 0 && self.emitters.iter().all(|e| e.driven.is_empty())
    }

    /// Particles alive, every emitter's (those on the GPU too).
    pub fn alive(&self) -> usize {
        self.emitters.iter().map(EmitterState::alive).sum()
    }

    /// Its emitters, in the record's order.
    pub fn emitters(&self) -> impl Iterator<Item = EmitterView<'_>> + '_ {
        self.program.emitters.iter().zip(&self.emitters).enumerate().map(|(index, (program, e))| EmitterView { index, program, particles: &e.particles })
    }

    /// An emitter by its id.
    pub fn emitter(&self, id: &str) -> Option<EmitterView<'_>> {
        self.emitters().find(|e| e.id() == id)
    }

    /// One of its user parameters' value.
    pub fn user(&self, name: &str) -> Option<Val> {
        let k = self.program.user.iter().position(|p| p.name == name)?;
        Some(self.user[k])
    }

    /// Sets one of its user parameters, as the parameter keeps it (`UserParam::value`).
    pub fn set_user(&mut self, name: &str, v: Val) -> Result<(), String> {
        let k = self.program.user.iter().position(|p| p.name == name).ok_or_else(|| format!("User.{name}: the system has no such parameter"))?;
        let p = &self.program.user[k];
        let kept = p.value(v).ok_or_else(|| match v.to(p.ty) {
            None => format!("User.{name} is {}, got {}", a_type(p.ty), a_type(v.ty())),
            Some(_) => format!("User.{name}: {v:?} isn't one of its values"),
        })?;
        self.user[k] = kept;
        Ok(())
    }

    /// What a binding `{"attr": name}` reads at `at`, as the next step would: `User.` and
    /// `Engine.` and `System.` anywhere, `Emitter.` at an emitter or a particle, `Particle.` at
    /// a particle. None for a name that's no attribute, one not readable there, or an emitter or
    /// a particle there isn't.
    pub fn read(&self, name: &str, at: At) -> Option<Val> {
        if let Some(param) = name.strip_prefix("User.") {
            return self.user(param);
        }
        let attr = Attr::parse(name)?;
        let (emitter, particle) = match at {
            At::System => (None, None),
            At::Emitter(e) => (Some(e), None),
            At::Particle(e, i) => (Some(e), Some(i)),
        };
        let state = match emitter {
            Some(e) => Some(self.emitters.get(e)?),
            None => None,
        };
        let p = match (state, particle) {
            (Some(s), Some(i)) if i < s.particles.len() => Some((&s.particles, i)),
            (_, Some(_)) => return None,
            _ => None,
        };
        let readable = match attr.namespace() {
            VfxNamespace::Emitter => state.is_some(),
            VfxNamespace::Particle => p.is_some(),
            _ => true,
        };
        if !readable {
            return None;
        }
        let flat = Flat(self.anchor.at.y);
        let mut reads = Reads::of(&self.program, &self.user, &self.engine, self.clock, self.seed, &self.anchor, &flat);
        reads.alive = state.map_or(0, |s| s.particles.len() as u32);
        Some(reads.attr(attr, p))
    }

    /// Writes a value by name at `at`, typed (an int widens to a float): a user parameter
    /// (`User.`, anywhere, as `set_user`), or a particle's own attribute (`Attr::writable`, at
    /// a particle). Refused, saying why: the stage's (`Engine.`, read-only), the ones the step
    /// works out (ages, how many are alive), a value of another type, a particle there isn't.
    pub fn write(&mut self, name: &str, at: At, v: Val) -> Result<(), String> {
        if let Some(param) = name.strip_prefix("User.") {
            return self.set_user(param, v);
        }
        let attr = Attr::parse(name).ok_or_else(|| format!("{name}: no such attribute"))?;
        if attr.namespace() == VfxNamespace::Engine {
            return Err(format!("{name} is the stage's, read-only"));
        }
        if !attr.writable() {
            return Err(format!("{name} is worked out by the step, read-only"));
        }
        let At::Particle(e, i) = at else { return Err(format!("{name} is a particle's: write it at one")) };
        let v = v.to(attr.ty()).ok_or_else(|| format!("{name} is {}, got {}", a_type(attr.ty()), a_type(v.ty())))?;
        let particles = self.emitters.get_mut(e).map(|s| &mut s.particles).filter(|ps| i < ps.len()).ok_or_else(|| format!("no particle {i} in emitter {e}"))?;
        particles.set(i, attr, v);
        Ok(())
    }

    /// Keeps the lanes each step runs from now on (`trace`), or stops keeping them.
    pub fn set_trace(&mut self, on: bool) {
        self.trace = on.then(Vec::new);
    }

    /// The lanes run since the trace was set, in order.
    pub fn trace(&self) -> &[Stage] {
        self.trace.as_deref().unwrap_or(&[])
    }

    /// Runs a frame of `dt` seconds: the whole steps it makes, at most `MAX_STEPS_A_FRAME`
    /// (`Pace`), on flat ground level with the anchor. How many ran.
    pub fn advance(&mut self, dt: f64) -> u32 {
        let flat = Flat(self.anchor.at.y);
        self.advance_on(dt, &flat)
    }

    /// `advance`, the particles meeting `ground` (the map's).
    pub fn advance_on(&mut self, dt: f64, ground: &dyn Ground) -> u32 {
        let steps = self.pace.advance(dt);
        for _ in 0..steps {
            self.step_on(ground);
        }
        steps
    }

    /// Runs `steps` steps, however many, on flat ground level with the anchor.
    pub fn run(&mut self, steps: u64) {
        for _ in 0..steps {
            self.step();
        }
    }

    /// Runs one step on flat ground level with the anchor.
    pub fn step(&mut self) {
        let flat = Flat(self.anchor.at.y);
        self.step_on(&flat);
    }

    /// Runs one step, the particles meeting `ground` (the order is in the module's notes).
    pub fn step_on(&mut self, ground: &dyn Ground) {
        let mut budget = usize::MAX;
        self.step_within(ground, &mut budget);
    }

    /// `step_on`, spawning at most `budget` particles (what's left of the frame's cap), taken
    /// from it. Each emitter spawns as far as its own cap, its system's (`VFX_MAX_PARTICLES_SYSTEM`
    /// alive in all) and the budget let it: spawning pauses at a cap, and nothing alive is
    /// killed to make room. Its spawns first (an area system's each at a point of its rect),
    /// then what its events drove, each new particle placed where its event was. The step's
    /// events are handled as it ends (`handle`).
    pub fn step_within(&mut self, ground: &dyn Ground, budget: &mut usize) {
        let program = Arc::clone(&self.program);
        let clock = self.clock;
        let within = program.within(clock);
        let starts = within == 0 && (clock == 0 || program.loop_steps().is_some());
        let spawning = self.spawning();
        let mut alive = self.alive();
        let mut queue = Queue::default();
        let mut reads = Reads::of(&program, &self.user, &self.engine, clock, self.seed, &self.anchor, ground);
        // an area's rect, its points' heights measured from the ground under the anchor
        let area = self.area.map(|a| (a, ground.height(self.anchor.at.x, self.anchor.at.z)));
        let trace = &mut self.trace;
        if clock == 0 {
            for op in &program.spawn {
                system_op(op, &reads, &mut self.dice);
            }
            note(trace, clock, VfxLane::SystemSpawn, None, 0);
        }
        for op in &program.update {
            system_op(op, &reads, &mut self.dice);
        }
        note(trace, clock, VfxLane::SystemUpdate, None, 0);
        for (e, (ep, st)) in program.emitters.iter().zip(&mut self.emitters).enumerate() {
            let here = st.alive();
            reads.alive = here as u32;
            let mut wanted = 0u32;
            if spawning {
                // an emitter with handlers runs its spawn lane at its events instead
                if starts && ep.on.is_empty() {
                    st.bursts.clear();
                    for op in &ep.spawn {
                        emitter_op(op, &reads, &mut st.dice, &mut st.bursts, &mut wanted, None);
                    }
                    note(trace, clock, VfxLane::Spawn, Some(e), 0);
                }
                for (op, slot) in ep.update.iter().zip(&mut st.slots) {
                    emitter_op(op, &reads, &mut st.dice, &mut st.bursts, &mut wanted, Some(slot));
                }
                note(trace, clock, VfxLane::Update, Some(e), 0);
                let due = st.bursts.iter().filter(|b| b.0 == within).map(|b| b.1);
                wanted = due.fold(wanted, u32::saturating_add);
            }
            let mut driven = vec![];
            st.driven.retain(|&(due, n, at)| {
                if due <= clock {
                    driven.push((n, at));
                }
                due > clock
            });
            let ps = &mut st.particles;
            let mut room = ps.cap.saturating_sub(here).min((VFX_MAX_PARTICLES_SYSTEM as usize).saturating_sub(alive)).min(*budget);
            let mut new = 0;
            for (n, origin) in std::iter::once((wanted, None)).chain(driven.into_iter().map(|(n, at)| (n, Some(at)))) {
                // what an event drove starts where the event was, at no point of the rect
                reads.area = if origin.is_none() { area } else { None };
                let n = (n as usize).min(room);
                for _ in 0..n {
                    let i = ps.push(Dice::new(st.dice.next_u64()));
                    particle_lane(&ep.particle_spawn, &reads, ps, i);
                    if let Some(at) = origin {
                        ps.position[i] += at;
                    }
                    ps.spawned(i);
                }
                room -= n;
                new += n;
            }
            *budget -= new;
            alive += new;
            if new > 0 {
                note(trace, clock, VfxLane::ParticleSpawn, Some(e), new);
            }
            // on the GPU what it spawned is handed over, and the GPU runs the rest of the step
            if let Some(gpu) = &mut st.gpu {
                alive -= gpu.step(clock, ps);
                continue;
            }
            for i in 0..ps.len() {
                ps.collided[i] = false;
                particle_lane(&ep.particle_update, &reads, ps, i);
            }
            if !ps.is_empty() {
                note(trace, clock, VfxLane::ParticleUpdate, Some(e), ps.len());
            }
            alive -= ps.end_step(e, &mut queue);
        }
        self.handle(&program, &queue.events, clock);
        self.events = queue.events;
        self.events_dropped += queue.dropped;
        self.clock += 1;
    }

    /// The answers to step `clock`'s events, in their order: each handler listening drives its
    /// emitter (its spawn lane's bursts, due from the next step on, where the event was) and asks
    /// for its nested systems (kept for `Effects`, at the event's place in the world, the seed
    /// from the event's draw; refused deeper than `VFX_MAX_NESTING`).
    fn handle(&mut self, program: &Program, events: &[Event], clock: u64) {
        if events.is_empty() {
            return;
        }
        let flat = Flat(self.anchor.at.y);
        let reads = Reads::of(program, &self.user, &self.engine, clock, self.seed, &self.anchor, &flat);
        for ev in events {
            // the nested systems this event has asked for so far, which salts their seeds
            let mut made = 0u64;
            for (ep, st) in program.emitters.iter().zip(&mut self.emitters) {
                for h in ep.on.iter().filter(|h| h.event == ev.name && h.from.is_none_or(|f| f == ev.emitter)) {
                    let (mut bursts, mut wanted) = (vec![], 0);
                    for op in &ep.spawn {
                        emitter_op(op, &reads, &mut st.dice, &mut bursts, &mut wanted, None);
                    }
                    for (at, n) in bursts {
                        if st.driven.len() < MAX_EVENTS_A_STEP {
                            st.driven.push((clock + 1 + at, n, ev.position));
                        }
                    }
                    for act in &h.actions {
                        let Action::SpawnSystem { system, params } = act;
                        if self.depth >= VFX_MAX_NESTING || self.nests.len() >= MAX_INSTANCES {
                            self.nests_cut += 1;
                            continue;
                        }
                        let salt = ev.draw ^ made.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                        let mut dice = Dice::new(salt);
                        let (mut json, mut set) = (BTreeMap::new(), vec![]);
                        for (name, p) in params {
                            match p {
                                Param::Json(v) => {
                                    json.insert(name.clone(), v.clone());
                                }
                                Param::Bind(b) => set.push((name.clone(), eval(b, &reads, None, &mut dice))),
                            }
                        }
                        let e = self.engine;
                        let anchor = Anchor { at: self.anchor.to_world(ev.position), forward: self.anchor.forward };
                        let engine = Engine { owner: e.owner - ev.position, target: e.target - ev.position, ..e };
                        self.nests.push(Nest { system: system.clone(), params: json, set, anchor, seed: nested_seed(self.seed, salt), depth: self.depth + 1, engine });
                        made += 1;
                    }
                }
            }
        }
    }

    /// Its state as bytes, little-endian, in a fixed order: the clock, whether it's stopped, the
    /// user parameters' values, each dice (as the next number it would draw, one to one with
    /// its state), and each emitter's scheduled bursts, kept numbers and particles, attribute by
    /// attribute. Two instances of one program with the same bytes play on the same.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = vec![];
        out.extend(self.clock.to_le_bytes());
        out.push(u8::from(self.stopped));
        for n in [self.depth as u64, self.events_dropped, self.nests_cut, self.events.len() as u64, self.nests.len() as u64] {
            out.extend(n.to_le_bytes());
        }
        for v in &self.user {
            value_bytes(&mut out, *v);
        }
        out.extend(self.dice.clone().next_u64().to_le_bytes());
        for st in &self.emitters {
            out.extend(st.dice.clone().next_u64().to_le_bytes());
            out.extend((st.bursts.len() as u32).to_le_bytes());
            for (at, n) in &st.bursts {
                out.extend(at.to_le_bytes());
                out.extend(n.to_le_bytes());
            }
            for x in &st.slots {
                out.extend(x.to_le_bytes());
            }
            out.extend((st.driven.len() as u32).to_le_bytes());
            for (due, n, at) in &st.driven {
                out.extend(due.to_le_bytes());
                out.extend(n.to_le_bytes());
                for x in at.to_array() {
                    out.extend(x.to_le_bytes());
                }
            }
            let ps = &st.particles;
            out.extend((ps.len() as u32).to_le_bytes());
            for i in 0..ps.len() {
                let floats = ps.position[i].to_array().into_iter().chain(ps.velocity[i].to_array()).chain(ps.color[i]).chain([ps.size[i], ps.rotation[i], ps.spin[i], ps.lifetime[i], ps.base_size[i]]).chain(ps.base_color[i]);
                for x in floats {
                    out.extend(x.to_le_bytes());
                }
                out.extend(ps.age[i].to_le_bytes());
                out.extend(ps.dice[i].clone().next_u64().to_le_bytes());
                out.push(u8::from(ps.collided[i]));
                for name in [ps.on_death[i], ps.on_collision[i]] {
                    out.extend(name.map_or(0, |n| n.0).to_le_bytes());
                }
            }
            // on the GPU: each live particle's slot, age and death age
            if let Some(g) = &st.gpu {
                out.extend((g.live.len() as u32).to_le_bytes());
                for (slot, age, die) in &g.live {
                    out.extend(slot.to_le_bytes());
                    out.extend(age.to_le_bytes());
                    out.extend(die.to_le_bytes());
                }
            }
        }
        out
    }

    /// `bytes` hashed (64-bit FNV-1a): one number to compare two runs by.
    pub fn hash(&self) -> u64 {
        self.bytes().iter().fold(FNV_OFFSET, |h, b| (h ^ u64::from(*b)).wrapping_mul(FNV_PRIME))
    }
}

fn value_bytes(out: &mut Vec<u8>, v: Val) {
    let floats: Vec<f32> = match v {
        Val::Float(x) => vec![x],
        Val::Int(n) => vec![f32::from_bits(n as u32)],
        Val::Bool(b) => vec![f32::from(u8::from(b))],
        Val::Vec2(a) => a.to_vec(),
        Val::Vec3(v) => v.to_array().to_vec(),
        Val::Color(c) => c.to_vec(),
        Val::Enum(Name(n)) => vec![f32::from_bits(n as u32), f32::from_bits((n >> 32) as u32)],
    };
    out.push(v.ty() as u8);
    for x in floats {
        out.extend(x.to_le_bytes());
    }
}

fn note(trace: &mut Option<Vec<Stage>>, step: u64, lane: VfxLane, emitter: Option<usize>, particles: usize) {
    if let Some(t) = trace {
        t.push(Stage { step, lane, emitter, particles });
    }
}

/// What a binding reads where it's read, but a particle's own attributes.
struct Reads<'a> {
    user: &'a [Val],
    engine: &'a Engine,
    /// the system's age, in seconds
    age: f32,
    /// the emitter's age (its loop's), in seconds
    emitter_age: f32,
    /// a curve's age outside a particle: the system's (its loop's) over its duration, 0 to 1
    t: f32,
    /// the emitter's particles alive as its turn began
    alive: u32,
    /// what spawn counts are multiplied by (`spawn_scale`)
    scale: f32,
    /// the instance's seed: the field `curl_noise` flows along
    seed: u64,
    /// the anchor's frame, for the ground under a particle
    frame: Frame,
    ground: &'a dyn Ground,
    /// where the particles spawning now start: at a point of an area's rect, measured from the
    /// ground's height under the anchor (none: at the anchor, or where their event was)
    area: Option<(Area, f32)>,
}

impl<'a> Reads<'a> {
    fn of(program: &Program, user: &'a [Val], engine: &'a Engine, clock: u64, seed: u64, anchor: &Anchor, ground: &'a dyn Ground) -> Reads<'a> {
        let within = program.within(clock);
        let t = if program.duration > 0 { (within as f32 / program.duration as f32).min(1.0) } else { 0.0 };
        let scale = spawn_scale(program, engine.quality);
        Reads { user, engine, age: seconds(clock), emitter_age: seconds(within), t, alive: 0, scale, seed, frame: Frame::of(anchor), ground, area: None }
    }

    /// A new particle's point of the area's rect (`Area::point`, from its dice), on the ground
    /// there: in the anchor's frame, its height the ground's there less the ground's under the
    /// anchor (`centre`), so on flat ground it's level with the anchor.
    fn on_area(&self, area: &Area, centre: f32, dice: &mut Dice) -> Vec3 {
        let (x, z) = area.point(dice);
        let w = self.frame.world(Vec3::new(x, 0.0, z));
        Vec3::new(x, self.ground.height(w.x, w.z) - centre, z)
    }

    /// Whether a particle going to `next` (in the anchor's frame) ends up under the ground, and
    /// the ground's height there in the anchor's frame.
    fn under(&self, next: Vec3) -> (bool, f32) {
        let w = self.frame.world(next);
        let ground = self.ground.height(w.x, w.z);
        (w.y < ground, ground - self.frame.at.y)
    }

    /// An attribute: a particle's own from `p` (none outside one: its type's nothing).
    fn attr(&self, attr: Attr, p: Option<(&Particles, usize)>) -> Val {
        match attr {
            Attr::EngineAge | Attr::SystemAge => Val::Float(self.age),
            Attr::EngineHours => Val::Float(self.engine.hours),
            Attr::EngineQuality => Val::Float(self.engine.quality),
            Attr::EngineNight => Val::Bool(self.engine.night),
            Attr::EngineOwnerPosition => Val::Vec3(self.engine.owner),
            Attr::EngineTarget => Val::Vec3(self.engine.target),
            Attr::EmitterAge => Val::Float(self.emitter_age),
            Attr::EmitterAlive => Val::Int(self.alive as i32),
            _ => p.map_or(Val::zero(attr.ty()), |(ps, i)| ps.get(i, attr)),
        }
    }
}

/// A number in [0, 1) from the top 24 bits of a draw (every one of them exact in an f32).
fn unit(dice: &mut Dice) -> f32 {
    (dice.next_u64() >> 40) as f32 / 16_777_216.0
}

/// What a binding gives where it's read: in a particle's lane `p` is the particle (its
/// attributes) and `dice` its own; elsewhere `dice` is the emitter's or the system's.
fn eval(b: &Bind, reads: &Reads, p: Option<(&Particles, usize)>, dice: &mut Dice) -> Val {
    match b {
        Bind::Const(v) => *v,
        Bind::User(k) => reads.user.get(*k).copied().unwrap_or(Val::Float(0.0)),
        Bind::Range { lo, hi, whole: true } => {
            let (lo, hi) = (*lo as i64, *hi as i64);
            let span = (hi - lo).max(0) as u64 + 1;
            Val::Int((lo + dice.below(span) as i64) as i32)
        }
        Bind::Range { lo, hi, whole: false } => Val::Float(lo + (hi - lo) * unit(dice)),
        Bind::Curve(c) => Val::Float(c.at(p.map_or(reads.t, |(ps, i)| ps.normalized_age(i)))),
        Bind::Attr(a) => reads.attr(*a, p),
    }
}

/// Runs one module of the system's own lanes: none of the catalogue stands there yet (the
/// content check refuses one, and so does `Program::new`).
fn system_op(_op: &Op, _reads: &Reads, _dice: &mut Dice) {}

/// Runs one module of an emitter's `spawn` or `update` lane: the particles it wants now
/// (`wanted`), or the bursts it schedules for this loop; `slot` is the number a module of the
/// update lane keeps from step to step. Every count is scaled by `Reads::scale`, a burst's as
/// it's scheduled, a rate's as it's owed.
fn emitter_op(op: &Op, reads: &Reads, dice: &mut Dice, bursts: &mut Vec<(u64, u32)>, wanted: &mut u32, slot: Option<&mut f32>) {
    match &op.module {
        Module::SpawnBurst { count, at } => {
            let n = eval(count, reads, None, dice).int().max(0) as u32;
            let at = steps_of(eval(at, reads, None, dice).float());
            bursts.push((at, scaled(n, reads.scale, dice)));
        }
        // `per_second` a second while `while` holds: the part of a particle owed is kept in the
        // slot (its start drawn, `Instance::new`), and the whole ones spawn
        Module::SpawnRate { per_second, when } => {
            let Some(slot) = slot else { return };
            if !eval(when, reads, None, dice).bool() {
                return;
            }
            let rate = eval(per_second, reads, None, dice).float() * reads.scale;
            if rate.is_nan() || rate <= 0.0 {
                return;
            }
            let owed = *slot + rate * DT;
            let n = owed as u32;
            *slot = if owed < 1e6 { owed - n as f32 } else { 0.0 };
            *wanted = wanted.saturating_add(n);
        }
        _ => {}
    }
}

/// Runs one lane of particle `i`'s, its modules in order, drawing from its own dice.
fn particle_lane(ops: &[Op], reads: &Reads, ps: &mut Particles, i: usize) {
    if ops.is_empty() {
        return;
    }
    let mut dice = ps.dice[i].clone();
    for op in ops {
        particle_op(op, reads, ps, i, &mut dice);
    }
    ps.dice[i] = dice;
}

/// Runs one module of a particle lane on particle `i`.
fn particle_op(op: &Op, reads: &Reads, ps: &mut Particles, i: usize, dice: &mut Dice) {
    let mut read = |b: &Bind| eval(b, reads, Some((&*ps, i)), dice);
    match &op.module {
        Module::InitialLifetime { seconds } => {
            let life = read(seconds).float().max(0.0);
            ps.lifetime[i] = life;
        }
        Module::InitialSize { size, scale } => {
            let size = read(size).float() * read(scale).float();
            ps.size[i] = size;
        }
        Module::InitialColor { color } => {
            let color = read(color).color();
            ps.color[i] = color;
        }
        // spread evenly through its shape, around `offset`: a sphere of `radius`; a box of
        // edges `size`; a disc of `radius` on the ground; a cone `size.y` high, its tip at the
        // offset, opening up to `radius` across. An area system's particle stands at its point
        // of the rect first (drawn before the shape), the offset and the shape round that
        Module::InitialPosition { shape, radius, size, offset } => {
            let (shape, radius, size, offset) = (read(shape).name(), read(radius).float().max(0.0), read(size).vec3(), read(offset).vec3());
            let base = reads.area.map(|(area, centre)| reads.on_area(&area, centre, dice));
            let at = match shape {
                SPHERE => direction(dice) * (radius * largest(dice, 3)),
                BOX => Vec3::new(unit(dice) - 0.5, unit(dice) - 0.5, unit(dice) - 0.5) * size,
                DISC => {
                    let (x, z) = heading(dice);
                    Vec3::new(x, 0.0, z) * (radius * largest(dice, 2))
                }
                CONE => {
                    let up = largest(dice, 3);
                    let (x, z) = heading(dice);
                    Vec3::new(x, 0.0, z) * (radius * up * largest(dice, 2)) + Vec3::Y * (size.y * up)
                }
                // a point
                _ => Vec3::ZERO,
            };
            ps.position[i] = base.map_or(offset + at, |b| b + offset + at);
        }
        // `speed` along a way by shape: within `angle` degrees of `axis` (a cone, spread evenly),
        // toward `toward` from where it is (`axis` with none, or when it's there), any way at all
        Module::InitialVelocity { shape, axis, angle, speed, toward } => {
            let (shape, axis, angle, speed) = (read(shape).name(), read(axis).vec3().normalize_or(Vec3::Y), read(angle).float(), read(speed).float());
            let aim = toward.as_ref().map(|t| read(t).vec3() - ps.position[i]);
            let way = match shape {
                CONE => in_cone(axis, angle, dice),
                TOWARD => aim.map_or(axis, |a| a.normalize_or(axis)),
                SPHERE => direction(dice),
                _ => axis,
            };
            ps.velocity[i] = way * speed;
        }
        // degrees, and degrees a second
        Module::InitialRotation { angle, spin } => {
            let (angle, spin) = (read(angle).float(), read(spin).float());
            ps.rotation[i] = angle;
            ps.spin[i] = spin;
        }
        // up `accel` cells a second squared (below 0 pulls down)
        Module::Gravity { accel } => {
            let a = read(accel).float();
            ps.velocity[i].y += a * DT;
        }
        // slowing by `amount` a second whatever the speed: the velocity over 1 + amount times the
        // step, so it never passes still and never turns back
        Module::Drag { amount } => {
            let k = read(amount).float().max(0.0) * DT;
            ps.velocity[i] /= 1.0 + k;
        }
        // pushed along a swirling flow that neither gathers nor spreads them (`curl`, the
        // instance's own field), its swirls about 1 / `frequency` cells across, `strength` cells a
        // second squared
        Module::CurlNoise { strength, frequency } => {
            let (s, f) = (read(strength).float(), read(frequency).float());
            let push = curl(reads.seed, ps.position[i] * f) * s;
            ps.velocity[i] += push * DT;
        }
        // the air moving (`Engine::wind`): the velocity across the ground drawn toward the
        // wind's, `strength` a second (1: it catches up in about a second); up and down are left
        // to the other forces
        Module::Wind { strength } => {
            let k = read(strength).float().max(0.0) * DT;
            let (w, v) = (reads.engine.wind, ps.velocity[i]);
            ps.velocity[i] = Vec3::new((v.x + w.x * k) / (1.0 + k), v.y, (v.z + w.z * k) / (1.0 + k));
        }
        // pulled toward `at` (in the anchor's frame), `strength` cells a second squared there,
        // fading to none at `radius` cells and beyond; below 0 it pushes away
        Module::Attractor { at, strength, radius } => {
            let (at, s, r) = (read(at).vec3(), read(strength).float(), read(radius).float());
            let d = at - ps.position[i];
            let dist = d.length();
            if dist > 1e-6 && dist < r {
                ps.velocity[i] += d / dist * (s * (1.0 - dist / r) * DT);
            }
        }
        // its size over its life: the size it was spawned with times `curve` at its age
        Module::ScaleByAge { curve } => {
            let k = read(curve).float();
            ps.size[i] = ps.base_size[i] * k;
        }
        // its colour over its life: from the colour it was spawned with to `color` as it ages, and
        // its alpha the spawned one's times `alpha` (a curve over age, mostly); either unwritten
        // is kept as it is. A colour over 1 glows more: emissive over life, as the renderer draws
        // a colour times its glow
        Module::ColourByAge { color, alpha } => {
            let to = color.as_ref().map(|c| read(c).color());
            let times = alpha.as_ref().map(|a| read(a).float());
            let (from, t) = (ps.base_color[i], ps.normalized_age(i));
            let c = &mut ps.color[i];
            if let Some(to) = to {
                *c = [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, from[2] + (to[2] - from[2]) * t, c[3]];
            }
            if let Some(x) = times {
                c[3] = from[3] * x;
            }
        }
        // dies as it would go under the ground this step (`height` above it): the map's, where
        // the stage hands it in (`Instance::step_on`), else level with the anchor
        Module::KillBelowGround { height } => {
            let h = read(height).float();
            let (under, _) = reads.under(ps.position[i] + ps.velocity[i] * DT + Vec3::new(0.0, -h, 0.0));
            if under {
                ps.killed[i] = true;
                ps.collided[i] = true;
            }
        }
        // bounces as it would go under the ground this step: back on it if it was under, and its
        // fall turned up, keeping `restitution` of its speed (0: it stays on the ground)
        Module::GroundBounce { restitution } => {
            let e = read(restitution).float();
            let e = if e > 0.0 { e.min(1.0) } else { 0.0 };
            let (p, v) = (ps.position[i], ps.velocity[i]);
            let (under, floor) = reads.under(p + v * DT);
            if under {
                if p.y < floor {
                    ps.position[i].y = floor;
                }
                if v.y < 0.0 {
                    ps.velocity[i].y = -v.y * e;
                }
                ps.collided[i] = true;
            }
        }
        // the event it raises as it dies, and as it meets the ground (`Particles::end_step`
        // raises them; the last module to name one wins)
        Module::EmitOnDeath { event } => ps.on_death[i] = Some(*event),
        Module::EmitOnCollision { event } => ps.on_collision[i] = Some(*event),
        // the spawning modules stand in the emitter's lanes (`emitter_op`)
        Module::SpawnRate { .. } | Module::SpawnBurst { .. } => {}
    }
}

/// Every system playing at once (a battle's clips, a map's ambiences, the systems they nest), at
/// most `MAX_INSTANCES`, stepped together at the fixed pace. The particles alive in all of them
/// are held to the frame cap of the Options' particles level (`Quality::frame_cap`): spawning
/// pauses at it, the systems nearest the camera's target (`set_focus`) spawning first, and
/// nothing alive is killed. A system beyond its `max_distance` is dormant: not stepped, and back
/// at its first step when it comes within reach. The nested systems handlers ask for are played
/// where they asked, and each system is let go once it's done.
#[derive(Clone, Debug)]
pub struct Effects {
    /// the systems it can play, by id
    library: BTreeMap<String, Arc<Program>>,
    /// those playing, each with the key it was given, oldest first
    live: Vec<(u64, Instance)>,
    next: u64,
    pace: Pace,
    quality: Quality,
    /// the camera's target, in the world
    focus: Vec3,
    /// systems refused, ever: past `MAX_INSTANCES`, or one it can't play
    refused: u64,
    /// nested systems cut at their source by the systems let go
    cut: u64,
    /// the emitters each system steps on the GPU, by its id (`set_gpu`)
    gpu: BTreeMap<String, Vec<usize>>,
}

impl Effects {
    /// Playing nothing yet, able to play `library`'s systems, at the particles level `quality`.
    pub fn new(library: impl IntoIterator<Item = Arc<Program>>, quality: Quality) -> Effects {
        let library = library.into_iter().map(|p| (p.record.id.clone(), p)).collect();
        Effects { library, live: vec![], next: 1, pace: Pace::default(), quality, focus: Vec3::ZERO, refused: 0, cut: 0, gpu: BTreeMap::new() }
    }

    /// The systems it can play.
    pub fn programs(&self) -> impl Iterator<Item = &Arc<Program>> + '_ {
        self.library.values()
    }

    /// Steps these emitters of system `id` (by their place in it) on the GPU in every instance of
    /// it played from now on, nested ones too (`Instance::set_gpu`); none, all on the CPU. The
    /// game's to choose, by each emitter's `sim` and what the device can.
    pub fn set_gpu(&mut self, id: &str, emitters: Vec<usize>) {
        if emitters.is_empty() {
            self.gpu.remove(id);
        } else {
            self.gpu.insert(id.to_string(), emitters);
        }
    }

    /// The emitters of system `id` stepped on the GPU (`set_gpu`).
    pub fn gpu_emitters(&self, id: &str) -> &[usize] {
        self.gpu.get(id).map_or(&[], Vec::as_slice)
    }

    /// An instance just made, its emitters on the GPU as `set_gpu` says.
    fn place(&self, i: &mut Instance) {
        for &e in self.gpu_emitters(&i.program.record.id) {
            i.set_gpu(e, true);
        }
    }

    /// Able to play every system of `content` that can play (`Program::from_content`), with what
    /// the content check says of the others, `vfx/<id>: ` in front of each line.
    pub fn from_content(content: &Content, quality: Quality) -> (Effects, Vec<String>) {
        let (mut programs, mut problems) = (vec![], vec![]);
        for s in content.vfx.iter() {
            match Program::from_content(content, &s.id) {
                Ok(p) => programs.push(Arc::new(p)),
                Err(lines) => problems.extend(lines.into_iter().map(|l| format!("vfx/{}: {l}", s.id))),
            }
        }
        (Effects::new(programs, quality), problems)
    }

    /// Plays system `id` with `params`, `seed` and `anchor` (as `Instance::new`, an area system
    /// at its own size): its key, or none when `MAX_INSTANCES` play already or it has no such
    /// system.
    pub fn play(&mut self, id: &str, params: &BTreeMap<String, Value>, seed: u64, anchor: Anchor) -> Option<u64> {
        self.play_sized(id, params, seed, anchor, None)
    }

    /// `play`, an area system over a rect `size` cells wide (x) and deep (z) round the anchor
    /// (`Instance::set_area`; none: its own size). A point system takes no size.
    pub fn play_sized(&mut self, id: &str, params: &BTreeMap<String, Value>, seed: u64, anchor: Anchor, size: Option<[f64; 2]>) -> Option<u64> {
        let program = self.library.get(id).cloned().filter(|_| self.live.len() < MAX_INSTANCES);
        let Some(program) = program else {
            self.refused += 1;
            return None;
        };
        let mut i = Instance::new(program, params, seed, anchor);
        if let Some(size) = size {
            i.set_area(size);
        }
        i.engine.quality = self.quality.particles;
        self.place(&mut i);
        Some(self.push(i))
    }

    fn push(&mut self, i: Instance) -> u64 {
        let key = self.next;
        self.next += 1;
        self.live.push((key, i));
        key
    }

    /// Plays a nested system as its handler asked, if there's room for it.
    fn nest(&mut self, n: Nest) {
        let program = self.library.get(&n.system).cloned().filter(|_| self.live.len() < MAX_INSTANCES);
        let Some(program) = program else {
            self.refused += 1;
            return;
        };
        let mut i = Instance::new(program, &n.params, n.seed, n.anchor);
        for (name, v) in &n.set {
            // a value its user parameter can't take leaves the default, as a clip's does
            let _ = i.set_user(name, *v);
        }
        i.engine = Engine { quality: self.quality.particles, ..n.engine };
        i.depth = n.depth;
        self.place(&mut i);
        self.push(i);
    }

    pub fn get(&self, key: u64) -> Option<&Instance> {
        self.live.iter().find(|(k, _)| *k == key).map(|(_, i)| i)
    }

    /// A system playing, to stop it, move it or tell it what the stage says.
    pub fn get_mut(&mut self, key: u64) -> Option<&mut Instance> {
        self.live.iter_mut().find(|(k, _)| *k == key).map(|(_, i)| i)
    }

    /// The systems playing, with their keys, oldest first.
    pub fn instances(&self) -> impl Iterator<Item = (u64, &Instance)> + '_ {
        self.live.iter().map(|(k, i)| (*k, i))
    }

    pub fn len(&self) -> usize {
        self.live.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    /// Particles alive, every system's.
    pub fn alive(&self) -> usize {
        self.live.iter().map(|(_, i)| i.alive()).sum()
    }

    /// Systems refused, ever: past `MAX_INSTANCES`, or one it can't play.
    pub fn refused(&self) -> u64 {
        self.refused
    }

    /// Nested systems cut at their source, ever (`Instance::nests_cut`), by the systems playing
    /// and those let go.
    pub fn nests_cut(&self) -> u64 {
        self.cut + self.live.iter().map(|(_, i)| i.nests_cut()).sum::<u64>()
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    /// The Options' particles level, from the next step on.
    pub fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    /// Where the camera looks, in the world: who spawns first at the frame cap, who's dormant.
    pub fn set_focus(&mut self, at: Vec3) {
        self.focus = at;
    }

    /// Runs a frame of `dt` seconds (`Pace`), the particles meeting `ground`. How many steps ran.
    pub fn advance(&mut self, dt: f64, ground: &dyn Ground) -> u32 {
        let steps = self.pace.advance(dt);
        for _ in 0..steps {
            self.step(ground);
        }
        steps
    }

    /// Runs `steps` steps, however many, the particles meeting `ground`.
    pub fn run(&mut self, steps: u64, ground: &dyn Ground) {
        for _ in 0..steps {
            self.step(ground);
        }
    }

    /// One step of every system playing, nearest the focus first (then the oldest; an area by
    /// its rect's nearest point), out of what's left of the frame cap; then the nested systems
    /// they asked for, and the done let go.
    pub fn step(&mut self, ground: &dyn Ground) {
        let focus = self.focus;
        let mut order: Vec<usize> = (0..self.live.len()).collect();
        let away = |i: &Instance| i.away(focus);
        order.sort_by(|&a, &b| away(&self.live[a].1).total_cmp(&away(&self.live[b].1)).then(self.live[a].0.cmp(&self.live[b].0)));
        let mut budget = self.quality.frame_cap().saturating_sub(self.alive());
        let mut nests = vec![];
        for k in order {
            let i = &mut self.live[k].1;
            if !i.in_reach(focus) {
                if i.clock > 0 {
                    i.restart();
                }
                continue;
            }
            i.engine.quality = self.quality.particles;
            i.step_within(ground, &mut budget);
            nests.extend(i.take_nests());
        }
        for n in nests {
            self.nest(n);
        }
        let mut cut = 0;
        self.live.retain(|(_, i)| {
            let done = i.done();
            if done {
                cut += i.nests_cut();
            }
            !done
        });
        self.cut += cut;
    }
}
