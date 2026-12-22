//! The GPU side: pipelines, textures, the map's meshes, and each frame's sprites and
//! effects. The scene is drawn into its own colour + depth target (linear light past white;
//! with the sun's shadow map first, and the indirect light's height pass and cascades, `gi`):
//! what's solid first, writing its look too (toon or not, how far, which way it faces) to a
//! second target and what shines of it to a third, then what's see-through; the bloom of what
//! shines blurred from the third; then blitted into whatever pass the host gives (egui's, in
//! the game), the bloom added, exposed and tone mapped, with the toon look's ink lines found
//! in the looks, and the pixelation and an old handheld's LCD colours if the game asks; a
//! small blurred copy of the picture besides, for frosted glass over it (`frost_view`). The
//! grass grown through tall ground is drawn as copies of its models, culled each frame
//! (`grass`); the meadows' blades and flowers are made on the GPU as they're drawn (`blades`).

use std::collections::{BTreeMap, HashMap};

use glam::{Mat4, Vec2, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::blades::{BladeInstance, BladeKind, BladePipelines, Blades};
use crate::gi::{Gi, Region};
use crate::grass::{Grass, GrassCopy, GrassModel};
use crate::particles_gpu::{GpuEmitter, ParticleSim, GPU_DRAWS};
use crate::map::{build_meshes, MapScene, MapVertex, Spot};

/// The scene's colour: linear, past 1 where a glow or a lamp's hot spot is (the blit
/// exposes and tone maps it to the screen's range).
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// What solid things write as shining (rgb, lit by nothing; a: the ground's), for the bloom
/// and the indirect light; the bloom's chain is of the same.
const EMIT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The bloom's chain: this many levels from half the picture's size, each half the last, at most.
const BLOOM_MIPS: u32 = 5;
/// What solid things write next to their colour, for the ink lines: toon or not, how far,
/// which way they face (see `look` in the shader).
const LOOK: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Uint;
/// The frosted glass's blurred copy of the picture: what egui reads (its values the screen's).
const FROST: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// ... a texel of it for this many pixels of the screen, each way.
const FROST_DIV: u32 = 6;
/// The sun's shadow map, texels a side, unless `Quality` says otherwise.
pub const SHADOW_SIZE: u32 = 2048;
/// World meshes are cut into squares this many cells a side, each drawn only when the
/// camera (or, for the shadow, the sun) can see it.
const CHUNK: f32 = 16.0;
/// Bytes between two world maps' placements in their uniform buffer: a dynamic offset's
/// alignment.
const PLACE_STRIDE: u64 = 256;

/// Where a world map's own space sits in the scene: moved by `offset` (cells; the map the
/// camera is on sits at none), its north-west corner on the world's grid at `grid` (so the
/// ground's patterns run on from one map into the next), dimmed by `dim` (0: not at all).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    pub offset: Vec3,
    pub grid: [f32; 2],
    pub dim: f32,
}

/// A placement as the shader reads it (`Place` there).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct PlaceUniform {
    offset: [f32; 4],
    grid: [f32; 4],
}

/// How much the GPU draws: the scene's resolution against the screen's, and the sun's
/// shadow map's size (0: no shadows). For machines that can't keep up at full quality.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// 0.25 to 1
    pub scale: f32,
    pub shadow_size: u32,
    /// the indirect light of what glows (the radiance cascades, each frame; WebGPU only)
    pub indirect: bool,
    /// how many particles the effects spawn, of all they ask for (the Options' Particles:
    /// 0.25 few, 0.5 normal, 1 many), and how many lights of theirs are drawn at most, on top
    /// of the lamps (1, 4, 8)
    pub particles: f32,
    pub particle_lights: u8,
}

impl Default for Quality {
    fn default() -> Self {
        Quality { scale: 1.0, shadow_size: SHADOW_SIZE, indirect: true, particles: 0.5, particle_lights: 4 }
    }
}

/// The picture's light (the world settings' `light`): how it's exposed and tone mapped to
/// the screen, the bloom of what shines, and the indirect light of what glows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radiance {
    /// the colours times this before the tone map (1: as they are)
    pub exposure: f32,
    /// a filmic tone map (an ACES fit) over the whole range; else a soft shoulder that
    /// keeps the colours as they are up to 0.8
    pub filmic: bool,
    /// how much of the blurred glow is added (0: no bloom)
    pub bloom: f32,
    /// what else blooms: the colour's brightness past this (linear)
    pub threshold: f32,
    /// the indirect light's strength (0: none) and how far it's worked out round the
    /// camera's target (cells; a square twice that wide)
    pub gi: f32,
    pub gi_range: f32,
    /// the height the camera's target stands at: the indirect light's square lies round
    /// where the camera's middle ray meets it (a tower's top is far from the ground's zero)
    pub gi_ground: f32,
}

impl Default for Radiance {
    fn default() -> Self {
        Radiance { exposure: 1.0, filmic: false, bloom: 0.35, threshold: 1.0, gi: 1.0, gi_range: 32.0, gi_ground: 0.0 }
    }
}

/// The post-processing over the game's picture: the pixelation (the scene drawn with fewer
/// pixels, each a square of the screen's, its colours in 15 bits: as dense as asked, growing
/// and shrinking with the camera's zoom) and an old handheld's LCD colours (with the thin
/// gaps between the pixels, where those are big).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Retro {
    /// the pixelation, how dense its pixels are: 0 the fewest (about as many as an old
    /// handheld's screen had), 1 the screen's own (none). None: off.
    pub pixelation: Option<f32>,
    /// how close the camera is against its usual distance (1; half as far: 2): the
    /// pixelation's pixels grow with it, so what's further off keeps its shape
    pub zoom: f32,
    /// whose LCD colours (none: the colours as they are)
    pub lcd: Option<Handheld>,
}

impl Default for Retro {
    fn default() -> Self {
        Retro { pixelation: None, zoom: 1.0, lcd: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handheld {
    /// the GBA: 240 by 160, a reflective screen that muted its colours
    Gba,
    /// the GBC: 160 by 144, its channels mixed by its screen
    Gbc,
}

impl Handheld {
    /// How dark the gaps between its LCD's pixels are.
    fn grid(self) -> f32 {
        match self {
            Handheld::Gba => 0.22,
            Handheld::Gbc => 0.32,
        }
    }

    /// Its LCD's colours, as the shader numbers them.
    fn code(self) -> f32 {
        match self {
            Handheld::Gba => 1.0,
            Handheld::Gbc => 2.0,
        }
    }
}

/// The fewest pixels the pixelation leaves the picture, at its lowest density: about as many
/// as the GBC's screen had (160 by 144).
const FEWEST: f32 = 160.0 * 144.0;

/// How many of the screen's pixels a side the pixelation's pixels are on a `screen`: at
/// `density` 0 the picture has about `FEWEST`, at 1 the screen's own (1: none), and in between
/// evenly in their ratio; times the camera's `zoom` (further out, smaller, so what's far keeps
/// its shape; closer, bigger, but never bigger than the fewest's). A whole number, so they're
/// all the same size.
pub fn pixel_size(screen: [u32; 2], density: f32, zoom: f32) -> u32 {
    let density = density.clamp(0.0, 1.0);
    if density >= 1.0 {
        return 1;
    }
    let fewest = (screen[0] as f32 * screen[1] as f32 / FEWEST).sqrt().max(1.0);
    let k = fewest.powf(1.0 - density) * zoom.max(0.0);
    (k.min(fewest).round() as u32).max(1)
}

/// What the last frame had drawn: draw calls and triangles, in the scene and in the shadow.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawStats {
    pub draws: u32,
    pub triangles: u32,
    pub shadow_draws: u32,
    pub shadow_triangles: u32,
    /// world chunks left out because they were out of sight (scene + shadow)
    pub culled: u32,
    /// how big the pixelation's pixels were, in the screen's a side (1: none)
    pub pixel: u32,
    /// grass copies drawn (as last known: culled on the GPU, they're read back a few frames
    /// late), their vertices at the levels they're drawn at, and whether they're culled on the
    /// GPU (else on the CPU)
    pub grass: u32,
    pub grass_vertices: u64,
    pub grass_on_gpu: bool,
    /// the grass copies drawn at each level (0 the finest: up close)
    pub grass_levels: [u32; crate::grass::MOST_LEVELS],
    /// the meadows' blades drawn (as the grass's copies are known), their vertices, how many
    /// with each template (a blade's finest, middle and simplest, then a flower's), and
    /// whether they're culled on the GPU
    pub blades: u32,
    pub blade_vertices: u64,
    pub blade_templates: [u32; 6],
    pub blades_on_gpu: bool,
}

/// A view's six planes (from its view-projection; depth 0 to 1, as wgpu has it).
pub(crate) struct Frustum([Vec4; 6]);

impl Frustum {
    pub(crate) fn new(m: &Mat4) -> Frustum {
        let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
        Frustum([r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2])
    }

    /// Can any of the box be in it?
    pub(crate) fn sees(&self, lo: Vec3, hi: Vec3) -> bool {
        self.0.iter().all(|p| {
            let far = Vec3::new(if p.x >= 0.0 { hi.x } else { lo.x }, if p.y >= 0.0 { hi.y } else { lo.y }, if p.z >= 0.0 { hi.z } else { lo.z });
            p.x * far.x + p.y * far.y + p.z * far.z + p.w >= 0.0
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    ambient: [f32; 4],
    hemi_sky: [f32; 4],
    hemi_ground: [f32; 4],
    fog_color: [f32; 4],
    params: [f32; 4],
    camera: [f32; 4],
    world: [f32; 4],
    editor: [f32; 4],
    shadow: [f32; 4],
    focus: [f32; 4],
    /// x: how many lights
    light_count: [f32; 4],
    /// the pictures' tint (`Lighting::tint`): what lights a lit particle besides the lamps
    tint: [f32; 4],
    /// the toon look (see the shader)
    toon_a: [f32; 4],
    toon_b: [f32; 4],
    toon_c: [f32; 4],
    toon_d: [f32; 4],
    toon_e: [f32; 4],
    /// the screen back to the world (the post-process finds where a pixel is)
    inv_view_proj: [[f32; 4]; 4],
    /// the clouds' shadows: x how dark (by the sun's strength; 0: none), y 1 / a cloud's
    /// width, z how much of the sky, w how soft their edges; and b: xy their drift (cells
    /// a second), z how high they are
    clouds_a: [f32; 4],
    clouds_b: [f32; 4],
    /// the old handhelds' screens: x their pixel's size in the screen's pixels (0: none), y
    /// the LCD's colours (0 none, 1 GBA, 2 GBC), z how dark its gaps, w a channel's steps (31:
    /// 15-bit colour, 0: all); and b: xy the screen's size in pixels, zw the scene's as it's
    /// drawn (the pixelation's few big pixels, or the quality's resolution)
    retro_a: [f32; 4],
    retro_b: [f32; 4],
    /// the wind: xy the way it blows (x, z), z how strong, w how gusty; b: xy how far its gusts
    /// have gone (cells), z the sway's phase, w the flutter's (radians); c: x the ripples'
    /// phase (turns), z how far it has blown (cells, whichever way)
    wind: [f32; 4],
    wind_b: [f32; 4],
    wind_c: [f32; 4],
    /// what's kept in sight through the trees and props in front of it: xyz where, w the
    /// see-through cone's radius there (0: none)
    see_through: [f32; 4],
    /// the ground cut away over a walker under it (`Frame::ceiling`): xyz where they're seen,
    /// w the cylinder's radius; b: x their room's ceiling, y their feet, z how much (0: none),
    /// w the tube's radius
    cut: [f32; 4],
    cut_b: [f32; 4],
    /// the picture's light: exposure, bloom, the tone map (0 soft, 1 filmic), what else
    /// blooms (the colour's brightness past this)
    tone: [f32; 4],
    /// the indirect light: x how strong (0: none), y 1 / the region's width, z its width, w
    /// the probes' spacing; b: xy the region's corner, z the lamps' bounce, w the screen's
    /// glow's share
    gi: [f32; 4],
    gi_b: [f32; 4],
    /// who tramples the grass, and ghosts of them where they've just been: x how many; each
    /// xyz where they stand, w how wide they push; `pushed`: x how much each bends it
    push: [f32; 4],
    pushers: [[f32; 4]; MAX_PUSHERS],
    pushed: [[f32; 4]; MAX_PUSHERS],
    /// per light: position + range, direction + cos of the outer angle, colour + cos of
    /// the inner angle
    lights: [[f32; 4]; MAX_LIGHTS * 3],
}

/// How many lights a frame can hold: the nearest ones.
pub const MAX_LIGHTS: usize = 32;

/// The most who trample the grass in a frame, with the ghosts of where they've just been (the
/// walker, the actors, the creatures roaming; the nearest the camera's target).
pub const MAX_PUSHERS: usize = 48;

/// Someone trampling the grass, or a ghost of them where they've just been: where (their
/// feet), how wide they push (cells), and how much they bend it (1 standing there; less the
/// longer gone, as the grass springs back).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pusher {
    pub at: Vec3,
    pub reach: f32,
    pub strength: f32,
}

/// The way the clouds drift (cells, a unit long): east, and a little south.
const CLOUD_WIND: glam::Vec2 = glam::Vec2::new(0.928, 0.371);

/// What moves with the wind at the wind's speed, added up frame by frame: where its gusts and
/// the clouds have got to, how far it has blown whichever way (the gusts' fronts, drawn along
/// its way, go that far), the phases of the sway, the flutter and the ripples, how
/// far the clouds have morphed. A change of the wind's way or strength turns them or speeds
/// them up from where they are; were they its speed times the time, they'd jump.
#[derive(Clone, Copy, Debug, Default)]
struct WindClock {
    last: Option<f32>,
    gusts: Vec2,
    blown: f64,
    clouds: Vec2,
    sway: f64,
    flutter: f64,
    ripple: f64,
    morph: f64,
}

impl WindClock {
    /// On to `time` (the frame's seconds) with this wind and these clouds.
    fn step(&mut self, time: f32, wind: Wind, cloud_speed: f32) {
        let dt = match self.last {
            Some(l) if time >= l => (time - l).min(0.25),
            _ => 0.0,
        };
        self.last = Some(time);
        let way = wind.way.normalize_or(CLOUD_WIND);
        let s = wind.strength.clamp(0.0, 1.0);
        self.gusts += way * (4.2 + 10.0 * s) * dt;
        self.clouds += way * cloud_speed.max(0.0) * dt;
        let dt = dt as f64;
        let s = s as f64;
        self.blown += (4.2 + 10.0 * s) * dt;
        self.sway = (self.sway + (1.1 + 1.6 * s) * dt) % std::f64::consts::TAU;
        self.flutter = (self.flutter + (7.0 + 9.0 * s) * dt) % std::f64::consts::TAU;
        self.ripple = (self.ripple + (0.7 + 1.6 * s) * dt) % 1.0;
        // the clouds change their shapes slowly, a little faster in a stronger wind
        self.morph += (0.018 + 0.02 * s) * dt;
    }
}

/// A spot light: a cone of light from `pos` along `dir`, `range` long.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotLight {
    pub pos: Vec3,
    pub dir: Vec3,
    /// linear colour, times the intensity
    pub color: Vec3,
    pub range: f32,
    /// the cone's half angles, in radians: full light within `inner`, none past `outer`
    pub inner: f32,
    pub outer: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SpriteVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    /// 1: drawn with the toon look (ink lines round it)
    pub toon: f32,
}

impl SpriteVertex {
    fn plain(pos: [f32; 3], uv: [f32; 2], color: [f32; 4]) -> SpriteVertex {
        SpriteVertex { pos, uv, color, toon: 0.0 }
    }
}

/// The light of a frame, in linear colours.
#[derive(Clone, Debug)]
pub struct Lighting {
    /// towards the sun
    pub sun_dir: Vec3,
    pub sun: Vec3,
    pub ambient: Vec3,
    pub hemi_sky: Vec3,
    pub hemi_ground: Vec3,
    pub sky: Vec3,
    pub fog_near: f32,
    pub fog_far: f32,
    pub light_view_proj: Mat4,
    /// the lamps lit this frame (the first MAX_LIGHTS count)
    pub lights: Vec<SpotLight>,
    /// the pictures' tint at this time of day: what the game tints the billboards' colour by
    /// (`Billboard::color`), and what lights a lit particle besides the lamps and the indirect
    /// light, so a white one is as bright as a billboard
    pub tint: Vec3,
}

/// An upright picture: a creature, a person. Turns with the camera around the vertical axis.
#[derive(Clone, Debug)]
pub struct Billboard {
    pub texture: String,
    /// its feet, in the world
    pub pos: Vec3,
    /// width and height in world units
    pub size: Vec2,
    /// x: sideways shift (in the picture's plane), y: lift off the ground
    pub offset: Vec2,
    /// u0, v0, u1, v1
    pub uv: [f32; 4],
    /// multiplies the texture; over 1 flashes it white
    pub color: [f32; 4],
    pub casts_shadow: bool,
    /// drawn with the toon look: ink lines round it
    pub toon: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum ShapeKind {
    /// a soft disc on the ground (r, squash along z)
    Disc { radius: f32, squash: f32 },
    /// a flat ring on the ground
    Ring { inner: f32, outer: f32 },
    /// a flat rectangle (x by z), centred
    Rect { width: f32, depth: f32 },
    /// any four corners, from `center` (two of them the same for a triangle)
    Quad { corners: [Vec3; 4] },
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub kind: ShapeKind,
    pub center: Vec3,
    pub color: [f32; 4],
    pub additive: bool,
}

/// A glowing orb facing the camera (projectiles, particles), drawn additively.
#[derive(Clone, Copy, Debug)]
pub struct Glow {
    pub pos: Vec3,
    pub size: f32,
    pub color: [f32; 4],
}

/// How a batch of particles is drawn over what's behind it: blended (as see-through as their
/// alpha says), added on (what shines: sparks, fire, magic), or cut out of their texture and
/// solid (drawn with the billboards, hiding what's behind them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleBlend {
    Alpha,
    Additive,
    Cutout,
}

/// Which way a particle's quad faces: the eye, fully; upright, turning about the vertical alone
/// (as the billboards do); along its velocity (its top the way it goes), as wide as it's seen
/// across it; or flat on the ground (its top to the north).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleFacing {
    Camera,
    Upright,
    Velocity,
    Ground,
}

/// How a batch's alpha is drawn while the pixelation is on (with it off, smooth): `Auto`
/// dithered for an alpha batch (its edges crisp in the big pixels), smooth for the others;
/// `Smooth` and `Dither` whatever the batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelStyle {
    Auto,
    Smooth,
    Dither,
}

/// A particle as it's drawn, one instance of its batch's quad: where its middle is, how big
/// (width and height, cells), turned in its own plane (radians, anticlockwise as it faces you),
/// which way it goes (cells a second: what the `Velocity` facing follows), its colour (linear,
/// past 1 for what shines; its alpha how much of what's behind it covers) and the part of the
/// texture it shows (u0, v0, u1, v1: a flipbook's frame; all of it by default).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ParticleInstance {
    pub pos: [f32; 3],
    pub size: [f32; 2],
    pub rotation: f32,
    pub velocity: [f32; 3],
    pub color: [f32; 4],
    pub uv: [f32; 4],
}

impl Default for ParticleInstance {
    /// A white particle a cell wide at the origin, still, showing the whole texture.
    fn default() -> ParticleInstance {
        ParticleInstance { pos: [0.0; 3], size: [1.0; 2], rotation: 0.0, velocity: [0.0; 3], color: [1.0; 4], uv: [0.0, 0.0, 1.0, 1.0] }
    }
}

/// One renderer's particles this frame (an emitter's): drawn with `texture` (a key added with
/// `add_texture`, a built-in such as `GLOW` or `WHITE` too; a batch whose texture isn't there
/// isn't drawn), over what's behind them as `blend` says, their colour times `glow` (the
/// content's 0 to 4, a terrain's scale: `particle_shine` in the shader), facing as `facing`
/// says. `lit`: lit as a billboard is, by the pictures' tint (`Lighting::tint`), the lamps and
/// the indirect light, then dimmed outside an editor's focus (an added batch never is; else
/// as drawn); `soft`: faded over that many cells in front of what's solid behind them (not a
/// cut-out batch: it's solid); `pixelated`: their texture was added pixel-sharp (its sampler
/// draws it so); `pixel_style`: their alpha under the pixelation. `mesh`: none, a quad each;
/// else a copy each of the mesh kept for particles under that key (`set_particle_mesh`; a
/// batch naming none kept isn't drawn), turned as the quad would be (its x the quad's right, y
/// its up, z toward the eye), but on the ground standing as it's modelled (its y up, its z
/// south), turned about the vertical; as big every way as the particle is wide.
#[derive(Clone, Debug)]
pub struct ParticleBatch {
    pub texture: String,
    pub blend: ParticleBlend,
    pub lit: bool,
    pub glow: f32,
    pub soft: f32,
    pub facing: ParticleFacing,
    pub pixelated: bool,
    pub pixel_style: PixelStyle,
    pub mesh: Option<String>,
    pub instances: Vec<ParticleInstance>,
}

/// A particle as the instance buffer has it: its own, then how its batch draws it (`batch`: x
/// which way it faces, 0 to 3 in `ParticleFacing`'s order; y its glow, 0 to 4; z what else,
/// the sum of the `PARTICLE_*` bits; w how soft its edges are, cells).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ParticleGpu {
    particle: ParticleInstance,
    batch: [f32; 4],
}

/// A particle's batch is added on (the shader's `particle_flag`, by these bits)...
const PARTICLE_ADDED: u32 = 1;
/// ... lit (never an added one) ...
const PARTICLE_LIT: u32 = 2;
/// ... and dithered while the pixelation is on (its pixels whole or not at all)
const PARTICLE_DITHERED: u32 = 4;

/// What a batch's particles carry of it (`ParticleGpu::batch`).
pub(crate) fn gpu_batch(b: &ParticleBatch) -> [f32; 4] {
    let added = b.blend == ParticleBlend::Additive;
    let dithered = match b.pixel_style {
        PixelStyle::Auto => b.blend == ParticleBlend::Alpha,
        PixelStyle::Smooth => false,
        // (a cut-out one is dithered by its colour's alpha whatever the style)
        PixelStyle::Dither => b.blend != ParticleBlend::Cutout,
    };
    let flags = if added { PARTICLE_ADDED } else { 0 } | if b.lit && !added { PARTICLE_LIT } else { 0 } | if dithered { PARTICLE_DITHERED } else { 0 };
    let soft = if b.blend == ParticleBlend::Cutout { 0.0 } else { b.soft.max(0.0) };
    [b.facing as u32 as f32, b.glow.clamp(0.0, 4.0), flags as f32, soft]
}

/// A run of this frame's particles drawn at once: copies of the quad (`mesh` none) or of a mesh
/// kept for particles, with a texture; `first` and `count` in the instance buffer, the CPU's
/// (`source` none) or a GPU emitter's pool (by its key).
struct ParticleDraw {
    texture: String,
    mesh: Option<String>,
    first: u32,
    count: u32,
    source: Option<u64>,
}

/// A particle draw's pipelines: the quad's and a mesh's.
struct ParticlePipelines {
    quad: wgpu::RenderPipeline,
    mesh: wgpu::RenderPipeline,
}

/// A particle's bytes in the instance buffer.
const PARTICLE_BYTES: u64 = std::mem::size_of::<ParticleGpu>() as u64;

/// The unit quad every particle is a copy of: its two triangles' corners, -0.5 to 0.5 each way.
const PARTICLE_QUAD: [[f32; 2]; 6] = [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]];

/// A vertex of a model that moves with a rig: like a map's, with the joints that place
/// it and their weights.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SkinnedVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
    /// 1: drawn with the toon look
    pub toon: f32,
    /// how it moves in the wind (as `MapVertex::wind`)
    pub wind: [u8; 4],
}

/// A skinned model drawn this frame: which (`set_skinned`), where, and its joints' matrices
/// (the pose, see `world::anim::pose`).
#[derive(Clone, Debug)]
pub struct Animated {
    pub key: String,
    pub model: Mat4,
    pub joints: Vec<Mat4>,
}

/// Everything the game wants drawn this frame.
#[derive(Clone, Debug)]
pub struct Frame {
    pub view_proj: Mat4,
    pub camera_pos: Vec3,
    pub light: Lighting,
    pub shadows: bool,
    pub billboards: Vec<Billboard>,
    pub shapes: Vec<Shape>,
    pub glows: Vec<Glow>,
    /// the particles' batches (the cut-out ones with the billboards; the blended ones, then the
    /// added ones, over what's see-through, before the overlays)
    pub particles: Vec<ParticleBatch>,
    /// the emitters whose particles the GPU simulates (`particles_gpu`): their steps run before
    /// the frame's passes, their renderers drawn with the batches above; ignored where the device
    /// can't (`SceneRenderer::particles_on_gpu`: the game keeps them on the CPU there)
    pub gpu_particles: Vec<GpuEmitter>,
    /// skinned models in their poses
    pub animated: Vec<Animated>,
    /// rain streaks: (top, bottom) points
    pub streaks: Vec<(Vec3, Vec3)>,
    /// seconds, for things that move by themselves (water)
    pub time: f32,
    /// grid lines on the world's ground (the map editor)
    pub grid: bool,
    /// an editor's focus: the world's cells outside it are darkened (the cells texture's
    /// blue channel says which are in), and what stands outside this box (x0, z0, x1, z1)
    pub focus: Option<[f32; 4]>,
    /// how dark the outside of the focus goes, 0 (not at all) to 1
    pub dim: f32,
    /// shapes drawn over everything (an editor's cursors), whatever is in front of them
    pub overlays: Vec<Shape>,
    /// the shapes (not the additive ones) are an editor's marks: seen through the water's
    /// surface, on the floor under it, and hidden by the rest as before
    pub marks_through_water: bool,
    /// how much of the water is drawn: 1 as the game shows it, 0 not at all (an editor's, to
    /// see and work on its floor); between, it's see-through by that much, the water on the
    /// ground's shore not painted
    pub water_opacity: f32,
    /// how what's toon looks (vertices and billboards say what is)
    pub toon: Toon,
    /// the old handhelds' pixels and colours (the game's screens ask for them, never an
    /// editor's)
    pub retro: Retro,
    /// a blurred copy of the picture for frosted glass over it (`frost_view`)
    pub frost: bool,
    /// the wind: what's painted for it sways, the water ripples and rolls, the clouds drift
    pub wind: Wind,
    /// what's kept in sight through the trees and props in front of it (the walker): where,
    /// and how wide the see-through cone is round it (cells); none: nothing is
    pub see_through: Option<(Vec3, f32)>,
    /// the ground cut away over a walker under it (in a tunnel, a cavern), so their room is
    /// seen; none: nothing is (the surface)
    pub ceiling: Option<Ceiling>,
    /// who tramples the grass, and ghosts of them where they've just been: each where it is
    /// (their feet), how wide it pushes (cells) and how much; the meadows' blades and what's
    /// painted for the wind give way round them, the most to whichever bends them most (the
    /// first `MAX_PUSHERS` count)
    pub pushers: Vec<Pusher>,
    /// the picture's light: its exposure and tone map, the bloom, the indirect light
    pub radiance: Radiance,
}

/// `Frame::water_opacity` from here up is the water as the game draws it (`shader.wgsl`'s
/// `water_thinned` takes the same line)
const WATER_FULL: f32 = 0.999;
/// and from here down none of it is drawn
const WATER_NONE: f32 = 0.001;

/// `Frame::water_opacity` as it's drawn: 0 to 1, and right at either end near it (so the game's
/// 1 is the water as it always was, nothing thinned)
fn water_opacity(asked: f32) -> f32 {
    if asked.is_nan() || asked >= WATER_FULL {
        1.0
    } else if asked <= WATER_NONE {
        0.0
    } else {
        asked
    }
}

/// What's cut away of the ground and what stands on it over a walker under it: in a cylinder
/// round the line from the eye to them, all above their room's ceiling (the roof, the
/// mountain over it, what stands on it); in a narrower tube round that line, all in front of
/// them above their feet (the walls on the camera's side). The rims are soft (dithered).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ceiling {
    /// where they're seen: their chest
    pub at: Vec3,
    /// their feet's height and their room's ceiling's (world units)
    pub feet: f32,
    pub top: f32,
    /// the cylinder's radius and the tube's (cells)
    pub radius: f32,
    pub tube: f32,
    /// how much is cut: 0 (nothing, as on the surface) to 1, eased in and out
    pub amount: f32,
}

/// The wind as the frame has it: the way it blows on the ground (x, z, a unit long), how
/// strong (0 calm to 1 a gale) and how much of it comes in gusts (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind {
    pub way: Vec2,
    pub strength: f32,
    pub gusts: f32,
}

impl Default for Wind {
    /// No wind; the clouds drift east, and a little south.
    fn default() -> Wind {
        Wind { way: CLOUD_WIND, strength: 0.0, gusts: 0.0 }
    }
}

impl Wind {
    /// The wind as the shader has it for the sea's waves (`g.wind`'s xyz; `shore::swell`'s):
    /// its way a unit long (the clouds' with none), how strong.
    pub fn sea(&self) -> [f32; 3] {
        let way = self.way.normalize_or(CLOUD_WIND);
        [way.x, way.y, self.strength.clamp(0.0, 1.0)]
    }
}

/// The toon look, for what's flagged toon (vertices, billboards): the sun's and the lamps'
/// light in steps, the shade tinted, a rim of light round the edge and a glint where the
/// sun catches; and ink lines, drawn over the finished picture, round it where it stands
/// in front of what's behind (outside it) and where its surface folds sharply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Toon {
    /// steps of light from dark to lit, 1 to 5
    pub bands: u32,
    /// how soft a step's edge is, 0 (hard) to 1
    pub softness: f32,
    /// the colour the shade turns towards (linear), and how far, 0 to 1
    pub shadow_color: Vec3,
    pub shadow: f32,
    /// the rim of light: how bright (0: none) and how wide, 0 to 1
    pub rim: f32,
    pub rim_width: f32,
    /// the glint: how bright (0: none) and how big, 0 to 1
    pub glint: f32,
    pub glint_size: f32,
    pub ink: bool,
    /// linear
    pub ink_color: Vec3,
    /// how wide the outline is, in pixels of the screen
    pub ink_width: f32,
    pub ink_opacity: f32,
    /// how far behind what's around it must be for a line, as a share of its distance
    pub depth_step: f32,
    /// a fold sharper than this many degrees gets a line (0: none)
    pub crease: f32,
    /// the whole picture's light in this many steps (0: smooth), and how soft their edges
    /// are (0 to 1): the world's colour steps, whatever is toon
    pub color_steps: u32,
    pub color_softness: f32,
    /// clouds' shadows over the world (0: none, to 1), a cloud's width (cells), their drift
    /// (cells a second), how much of the sky they cover (0 to 1)
    pub cloud_shadow: f32,
    pub cloud_size: f32,
    pub cloud_speed: f32,
    pub cloud_cover: f32,
}

impl Default for Toon {
    fn default() -> Toon {
        Toon {
            bands: 2,
            softness: 0.12,
            shadow_color: Vec3::new(0.18, 0.13, 0.32),
            shadow: 0.35,
            rim: 0.35,
            rim_width: 0.3,
            glint: 0.3,
            glint_size: 0.2,
            ink: true,
            ink_color: Vec3::new(0.025, 0.02, 0.035),
            ink_width: 2.5,
            ink_opacity: 0.9,
            depth_step: 0.04,
            crease: 50.0,
            color_steps: 0,
            color_softness: 0.15,
            cloud_shadow: 0.45,
            cloud_size: 26.0,
            cloud_speed: 0.8,
            cloud_cover: 0.45,
        }
    }
}

/// A world map's ground: the cells' texture and the terrains' palette (the meshes come
/// square by square, `set_chunk`).
pub struct WorldGround<'a> {
    /// (width + 2) x (height + 2) texels, a ring of the cells around the map first: terrain
    /// index, level, in the editor's focus (255) or not, 255
    pub cells: &'a [u8],
    /// the texture's size, the ring included
    pub size: [u32; 2],
    /// terrains x 4 rows, see the shader
    pub palette: &'a [u8],
    pub palette_width: u32,
    pub level_height: f32,
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    /// its bounds, in the world
    lo: Vec3,
    hi: Vec3,
    /// some of it is toon
    toon: bool,
}

impl GpuMesh {
    fn new(device: &wgpu::Device, vertices: &[MapVertex], indices: &[u32]) -> Option<GpuMesh> {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        let mut toon = false;
        for v in vertices {
            let p = Vec3::from(v.pos);
            lo = lo.min(p);
            hi = hi.max(p);
            toon |= v.toon > 0.5;
        }
        GpuMesh::raw(device, bytemuck::cast_slice(vertices), indices, lo, hi, toon)
    }

    /// From vertices of any layout.
    fn raw(device: &wgpu::Device, vertices: &[u8], indices: &[u32], lo: Vec3, hi: Vec3, toon: bool) -> Option<GpuMesh> {
        if indices.is_empty() {
            return None;
        }
        Some(GpuMesh {
            lo,
            hi,
            toon,
            vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("world vertices"),
                contents: vertices,
                usage: wgpu::BufferUsages::VERTEX,
            }),
            indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("world indices"),
                contents: bytemuck::cast_slice(indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            count: indices.len() as u32,
        })
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.count, 0, 0..1);
    }

    /// A world mesh cut into CHUNK squares (each triangle goes where its middle is), so
    /// what's out of sight can be left out.
    fn chunked(device: &wgpu::Device, vertices: &[MapVertex], indices: &[u32]) -> Vec<GpuMesh> {
        let mut squares: BTreeMap<(i32, i32), Vec<u32>> = BTreeMap::new();
        for tri in indices.as_chunks::<3>().0 {
            let mid = tri.iter().fold(Vec3::ZERO, |m, &i| m + Vec3::from(vertices[i as usize].pos)) / 3.0;
            squares.entry(((mid.x / CHUNK).floor() as i32, (mid.z / CHUNK).floor() as i32)).or_default().extend_from_slice(tri);
        }
        if squares.len() <= 1 {
            return GpuMesh::new(device, vertices, indices).into_iter().collect();
        }
        // each square's own vertices: `slot` maps the mesh's to the square's (stamped with
        // the square's number, so it's never cleared)
        let mut slot = vec![(usize::MAX, 0u32); vertices.len()];
        squares
            .into_values()
            .enumerate()
            .filter_map(|(n, tris)| {
                let mut own = vec![];
                let idx: Vec<u32> = tris
                    .iter()
                    .map(|&i| {
                        let s = &mut slot[i as usize];
                        if s.0 != n {
                            *s = (n, own.len() as u32);
                            own.push(vertices[i as usize]);
                        }
                        s.1
                    })
                    .collect();
                GpuMesh::new(device, &own, &idx)
            })
            .collect()
    }
}

/// A square's pieces, by texture (WHITE for the vertex-coloured ones; a texture's pieces one
/// after the other), with the box round them all and whether any is toon: what's out of
/// sight is left out a square at a time, and a frame doesn't look at every piece for toon.
struct Square {
    lo: Vec3,
    hi: Vec3,
    toon: bool,
    pieces: Vec<(String, GpuMesh)>,
}

impl Square {
    fn new(pieces: Vec<(String, GpuMesh)>) -> Square {
        let lo = pieces.iter().fold(Vec3::splat(f32::MAX), |a, (_, m)| a.min(m.lo));
        let hi = pieces.iter().fold(Vec3::splat(f32::MIN), |a, (_, m)| a.max(m.hi));
        Square { lo, hi, toon: pieces.iter().any(|(_, m)| m.toon), pieces }
    }
}

/// One layer's squares.
type Squares = BTreeMap<(i32, i32), Square>;

/// A world map on the GPU, square by square (whatever size the editor cuts it in; each
/// square's meshes are cut again into CHUNK squares for the culling), in its own space,
/// placed in the scene's by `place`.
struct WorldGpu {
    /// the cell tops (the terrain shader), by square
    tops: Squares,
    /// the water's surface (`WATER`), by square: never in the sun's shadow map
    water_surface: Squares,
    /// everything else by layer ("cliffs", "props", "trees", "buildings"...) and square:
    /// by texture (WHITE for the vertex-coloured ones), a texture's pieces one after the
    /// other
    layers: BTreeMap<String, Squares>,
    cells: wgpu::Texture,
    /// how far each cell is from the shore (`shore::shore_texels`), and each terrain's
    /// water (the palette's columns: 0 none, 1 inland, 2 oceanic)
    shore: wgpu::Texture,
    /// how much of the sea each cell's water is where inland water meets it
    /// (`shore::sea_share_texels`)
    share: wgpu::Texture,
    water: Vec<u8>,
    /// the cells the shore's field was last worked out from (`shore::shore_window` finds what
    /// changed)
    shore_cells: Vec<u8>,
    size: [u32; 2],
    bind: wgpu::BindGroup,
    level_height: f32,
    place: Place,
}

struct Texture {
    bind: wgpu::BindGroup,
    size: (u32, u32),
}

struct Mesh {
    sheet: String,
    cutout: bool,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

/// The frosted glass: the picture small and blurred, in two textures (blurred across from the
/// first into the second, then down back into the first, which egui reads), each bound as
/// the next pass reads it.
struct Frost {
    size: [u32; 2],
    views: [wgpu::TextureView; 2],
    binds: [wgpu::BindGroup; 2],
}

struct Target {
    size: [u32; 2],
    color_view: wgpu::TextureView,
    look_view: wgpu::TextureView,
    emit_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    /// the colour, the looks and the bloom, for the blit; the colour and what shines, for
    /// the bloom's first pass
    post_bind: wgpu::BindGroup,
    bloom_first_bind: wgpu::BindGroup,
    /// the bloom's chain, level by level (half the picture's size, then halved again), each
    /// drawn into, and bound for the next to read
    bloom_views: Vec<wgpu::TextureView>,
    bloom_binds: Vec<wgpu::BindGroup>,
    /// the indirect light's field passes, reading what this target last showed shining
    gi_bind: Option<wgpu::BindGroup>,
    /// the looks, for the particles drawn over what's solid (how far it is: their soft edges)
    particle_looks: wgpu::BindGroup,
}

struct DrawCall {
    texture: String,
    first: u32,
    count: u32,
}

/// The joints' matrices of this frame's skinned models, one buffer, each model's at an
/// offset the draw binds. The binding is a window of `window` bytes from that offset (the
/// same for every model: it's the bind group's), so the buffer runs at least a window past
/// the last model's offset. Read from storage where vertex shaders can (WebGPU); where they
/// can't (WebGL 2), from a uniform buffer, its window BONES_WINDOW matrices (16 KB, the most
/// a uniform block holds there), a model's joints past them left out.
struct Bones {
    buffer: wgpu::Buffer,
    bind: wgpu::BindGroup,
    cap: u64,
    window: u64,
    /// in storage, not a uniform buffer
    stored: bool,
}

/// Matrices per skinned model are padded to this many: a dynamic offset's alignment.
const BONES_ALIGN: usize = 4;
/// The matrices a skinned model's binding holds, at least (a model with more joints widens it).
const BONES_WINDOW: usize = 256;
const MAT4_BYTES: u64 = 64;

/// The bones' buffer and window a frame needs: its models' matrices packed (`packed`
/// bytes, each model's padded to BONES_ALIGN), the widest model `most` joints; never less
/// than what's there (`cap`, `window`), so it's made again only to grow.
fn bones_needed(packed: u64, most: usize, cap: u64, window: u64) -> (u64, u64) {
    let window = ((most.max(BONES_WINDOW).next_multiple_of(BONES_ALIGN)) as u64 * MAT4_BYTES).max(window);
    // the last model starts before `packed`: its window ends before packed + window
    let cap = (packed + window).next_power_of_two().max(cap);
    (cap, window)
}

pub struct SceneRenderer {
    globals: wgpu::Buffer,
    globals_layout: wgpu::BindGroupLayout,
    /// the globals and the world maps' placements (a dynamic offset picks one: 0 is the
    /// scene's own space)
    globals_bind: wgpu::BindGroup,
    places: wgpu::Buffer,
    /// how many placements `places` holds
    places_cap: u64,
    texture_layout: wgpu::BindGroupLayout,
    /// the blit's: the scene's colour, a sampler, the looks, the bloom
    post_layout: wgpu::BindGroupLayout,
    /// the bloom's first pass's: the colour, a smooth sampler, what shines
    bloom_layout: wgpu::BindGroupLayout,
    bones_layout: wgpu::BindGroupLayout,
    bones: Bones,
    /// a stand-in for the shadow map's slot in the shadow pass (which draws into it)
    empty_bind: wgpu::BindGroup,
    skinned_pipeline: wgpu::RenderPipeline,
    skinned_shadow_pipeline: wgpu::RenderPipeline,
    /// a fading mesh: its depth first, then its colour blended
    fade_depth_pipeline: wgpu::RenderPipeline,
    fade_pipeline: wgpu::RenderPipeline,
    /// skinned models by key: their parts by texture
    skinned: HashMap<String, Vec<(String, GpuMesh)>>,
    nearest: wgpu::Sampler,
    linear: wgpu::Sampler,
    shadow_view: wgpu::TextureView,
    /// the light's: the sun's shadow map and the indirect light's probes
    shadow_bind: wgpu::BindGroup,
    shadow_layout: wgpu::BindGroupLayout,
    shadow_sampler: wgpu::Sampler,
    /// the indirect light's cascades, where the device runs compute shaders
    gi: Option<Gi>,
    /// the globals as the indirect light's height pass has them (its view from above), and
    /// their bind group with the placements
    gi_globals: wgpu::Buffer,
    gi_globals_bind: wgpu::BindGroup,
    /// blank probes, bound where there are no cascades
    blank_gi: (wgpu::TextureView, wgpu::TextureView),
    /// the shadow map's size now
    shadow_size: u32,
    quality: Quality,
    stats: DrawStats,
    map_pipeline: wgpu::RenderPipeline,
    opaque_pipeline: wgpu::RenderPipeline,
    /// the same for trees and props, with the walker kept in sight through them
    through_pipeline: wgpu::RenderPipeline,
    opaque_through_pipeline: wgpu::RenderPipeline,
    map_shadow_pipeline: wgpu::RenderPipeline,
    /// the indirect light's height pass
    height_pipeline: wgpu::RenderPipeline,
    sprite_pipeline: wgpu::RenderPipeline,
    sprite_shadow_pipeline: wgpu::RenderPipeline,
    blend_pipeline: wgpu::RenderPipeline,
    add_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    /// the bloom: what shines at half size, halved down the chain, doubled back up and added
    bloom_first_pipeline: wgpu::RenderPipeline,
    bloom_down_pipeline: wgpu::RenderPipeline,
    bloom_up_pipeline: wgpu::RenderPipeline,
    /// the frosted glass: the picture small (into the first texture), blurred across, down
    frost_pipeline: wgpu::RenderPipeline,
    frost_x_pipeline: wgpu::RenderPipeline,
    frost_y_pipeline: wgpu::RenderPipeline,
    /// a texture and a sampler (the frosted glass's blurs read one)
    frost_layout: wgpu::BindGroupLayout,
    frost: Option<Frost>,
    /// bumped each time the frosted glass's textures are made again (the host's handle on
    /// them is then out of date)
    frost_generation: u64,
    wind_clock: WindClock,
    /// the sea's waves: 4 as 3 with the surface moved by them (`vs_water`); 3 as 2 with the
    /// water's grain (`water_grain`); 2 summed, mirroring the
    /// sky and the sun's streak, foaming where they squeeze the water (`shader.wgsl`'s `waves`,
    /// `mirrored`, `fold_foam`); 1 summed alone, the sun's glint as it was; 0 painted on its
    /// phase alone as they were (the `waves:0`, `waves:1` and `waves:2` hooks, to compare)
    pub waves: u8,
    /// this frame's `Frame::water_opacity`, as `water_opacity` takes it
    water_opacity: f32,
    ground_pipeline: wgpu::RenderPipeline,
    /// the same with what's over a walker under the ground cut away (`Frame::ceiling`)
    ground_cut_pipeline: wgpu::RenderPipeline,
    /// the water's surface (`WATER`), and the same with the cut: never in the sun's shadow map
    water_pipeline: wgpu::RenderPipeline,
    water_cut_pipeline: wgpu::RenderPipeline,
    /// the water over a floor deeper than its surface, in the see-through pass: what it lets
    /// through multiplied in, then its own light added on; each with the cut too
    water_absorb_pipeline: wgpu::RenderPipeline,
    water_add_pipeline: wgpu::RenderPipeline,
    water_absorb_cut_pipeline: wgpu::RenderPipeline,
    water_add_cut_pipeline: wgpu::RenderPipeline,
    /// its depth alone, first, once its waves move it (`waves:4`): where it hides itself (a
    /// crest in front of the slope behind it, seen low) only its nearest is let through and lit,
    /// not each of its layers; with the cut too
    water_depth_pipeline: wgpu::RenderPipeline,
    water_depth_cut_pipeline: wgpu::RenderPipeline,
    /// something is cut this frame (`Frame::ceiling`): the ground's drawn with the cut
    cutting: bool,
    ground_layout: wgpu::BindGroupLayout,
    /// the world maps shown, by id: the one the camera is on and the ones around it
    worlds: BTreeMap<String, WorldGpu>,
    /// things that move on the world (the walker, people): small, replaced often, in the
    /// scene's own space
    extra: Vec<(String, GpuMesh)>,
    /// things fading (a building's upper floors): drawn see-through, by their vertex alpha
    fade: Vec<(String, GpuMesh)>,
    /// the grass grown through tall ground: copies of its models
    grass: Grass,
    /// the meadows' blades and flowers, made on the GPU
    blades: Blades,
    textures: HashMap<String, Texture>,
    meshes: Vec<Mesh>,
    pub map_name: Option<String>,
    pub spot: Option<Spot>,
    target: Option<Target>,
    sprite_buffer: Option<(wgpu::Buffer, u64)>,
    sprite_draws: Vec<DrawCall>,
    blend_draws: Vec<DrawCall>,
    add_draws: Vec<DrawCall>,
    overlay_draws: Vec<DrawCall>,
    overlay_pipeline: wgpu::RenderPipeline,
    /// an editor's marks (`Frame::marks_through_water`): blended as the other shapes, but
    /// before the see-through water, so they're seen through it on the floor they mark
    mark_draws: Vec<DrawCall>,
    /// the particles: the unit quad they're copies of (or one of `particle_meshes`, by key),
    /// and this frame's (`ParticleGpu`, grown as needed and kept), drawn by batch (`first` and
    /// `count` in particles): the cut-out ones in the solid pass after the billboards, the
    /// blended (each batch back to front) and the added ones in the see-through pass; the
    /// glowing ones of those two again, into what shines, in a pass of their own after it
    /// (`particle_emit*`). Those three read the looks the solid pass wrote (their soft edges),
    /// bound alone in a group of their own (`Target::particle_looks`)
    particle_quad: wgpu::Buffer,
    particle_meshes: HashMap<String, GpuMesh>,
    particle_buffer: Option<(wgpu::Buffer, u64)>,
    particle_cutout_draws: Vec<ParticleDraw>,
    particle_alpha_draws: Vec<ParticleDraw>,
    particle_add_draws: Vec<ParticleDraw>,
    particle_emit_draws: Vec<ParticleDraw>,
    particle_cutout: ParticlePipelines,
    particle_alpha: ParticlePipelines,
    particle_add: ParticlePipelines,
    particle_emit: ParticlePipelines,
    particle_looks_layout: wgpu::BindGroupLayout,
    /// the compute pass for the particles the GPU simulates (`Frame::gpu_particles`), where the
    /// device can (`particles_gpu::can_compute`): none on WebGL 2
    particle_sim: Option<ParticleSim>,
    sky: [f32; 3],
    output_srgb: bool,
}

pub const WHITE: &str = "#white";
/// A see-through preview drawn on the white texture, as `WHITE`, in the fade pass: it casts no
/// shadow (the editor's ghost of what a click will build).
pub const GHOST: &str = "#ghost";

/// The key a see-through preview's textured part goes under: `GHOST` and its texture's key, so
/// it casts no shadow and is drawn with that texture.
pub fn ghost_key(texture: &str) -> String {
    format!("{GHOST}{texture}")
}

/// The texture a fade batch's key draws with: a preview's own (`ghost_key`), else the key.
fn fade_texture(key: &str) -> &str {
    key.strip_prefix(GHOST).filter(|k| !k.is_empty()).unwrap_or(key)
}

/// The scene's shaders: its own, and the meadows' blades' (what they are and how fine, then how
/// they're made and drawn). The indirect light's compute shaders are a module of their own
/// (`gi.rs`): a storage texture anywhere in a module keeps WebGL 2 from reading any of it.
const SHADER: &str = concat!(include_str!("shader.wgsl"), include_str!("blade_lod.wgsl"), include_str!("blades_draw.wgsl"));
/// The world layer of cliff faces: drawn by the terrain shader (as rock), like the tops.
pub const CLIFFS: &str = "cliffs";
/// The world layer of the water's surface (`world::mesh::Grown::water`): its own, held apart
/// from the others, never drawn into the sun's shadow map.
pub const WATER: &str = "water";
pub const GLOW: &str = "#glow";

impl SceneRenderer {
    /// `output` is the format of the pass the scene is blitted into.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, output: wgpu::TextureFormat) -> SceneRenderer {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("scene"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let make_globals = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<Globals>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let globals = make_globals("globals");
        let gi_globals = make_globals("globals from above");
        // the indirect light's compute shaders read the globals and the ground where there
        // are compute shaders (WebGPU); the layouts say so only then, WebGL 2 knowing no
        // compute stage
        let compute = Gi::can_compute(device);
        let stages = if compute { wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE } else { wgpu::ShaderStages::VERTEX_FRAGMENT };
        let fragment_stages = if compute { wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE } else { wgpu::ShaderStages::FRAGMENT };
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: stages,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: stages,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<PlaceUniform>() as u64),
                    },
                    count: None,
                },
            ],
        });
        let (places, places_cap, globals_bind, gi_globals_bind) = Self::make_places(device, &globals_layout, &globals, &gi_globals, 16);
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let post_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                // the bloom, and its smooth sampler
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // the light's: the sun's shadow map, and the indirect light's probes
        let probes = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                probes(2),
                probes(3),
            ],
        });
        let nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let blank_gi = Gi::blank_views(device);

        // (the water's vertices read the cells and the shore's field too: `vs_water`)
        let data_texture = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: fragment_stages | wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let ground_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground"),
            entries: &[data_texture(2), data_texture(3), data_texture(4), data_texture(5)],
        });
        let ground_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ground"),
            bind_group_layouts: &[Some(&globals_layout), Some(&ground_layout), Some(&shadow_layout)],
            immediate_size: 0,
        });
        let main_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout), Some(&shadow_layout)],
            immediate_size: 0,
        });
        let shadow_pass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow pass"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let post_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&globals_layout), Some(&post_layout)],
            immediate_size: 0,
        });
        // the bloom's first pass: the colour, a smooth sampler, what shines
        let smooth_texture = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let bloom_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom first"),
            entries: &[smooth_texture(0), wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None }, smooth_texture(5)],
        });
        let bloom_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bloom first"),
            bind_group_layouts: &[Some(&globals_layout), Some(&bloom_layout)],
            immediate_size: 0,
        });
        let frost_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frost"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let frost_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("frost"),
            bind_group_layouts: &[Some(&globals_layout), Some(&frost_layout)],
            immediate_size: 0,
        });
        // skinned models: their joints' matrices in a storage buffer, each model's at an
        // offset (group 3; in the shadow pass group 2 stands empty, the shadow map being
        // drawn into); where vertex shaders read no storage (WebGL 2), in a uniform buffer
        // the same way, its own binding read by its own entry points
        let stored = device.limits().max_storage_buffers_per_shader_stage > 0;
        let (binding, ty, min_binding_size) = if stored {
            (0, wgpu::BufferBindingType::Storage { read_only: true }, None)
        } else {
            (1, wgpu::BufferBindingType::Uniform, wgpu::BufferSize::new(BONES_WINDOW as u64 * MAT4_BYTES))
        };
        let bones_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bones"),
            entries: &[wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: true, min_binding_size }, count: None }],
        });
        let empty_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("empty"), entries: &[] });
        let empty_bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("empty"), layout: &empty_layout, entries: &[] });
        let skinned_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skinned"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout), Some(&shadow_layout), Some(&bones_layout)],
            immediate_size: 0,
        });
        let skinned_shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("skinned shadow"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout), Some(&empty_layout), Some(&bones_layout)],
            immediate_size: 0,
        });
        let (cap, window) = bones_needed(0, 0, 0, 0);
        let bones = Self::make_bones(device, &bones_layout, cap, window, stored);
        let map_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Float32, 5 => Unorm8x4];
        let sprite_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4, 3 => Float32];
        let skinned_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Uint32x4, 5 => Float32x4, 6 => Float32, 7 => Unorm8x4];
        let map_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MapVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &map_attrs,
        })];
        let skinned_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkinnedVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &skinned_attrs,
        })];
        let sprite_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SpriteVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &sprite_attrs,
        })];
        let depth = |write: bool| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        };
        let shadow_depth = wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        };
        let primitive = wgpu::PrimitiveState { cull_mode: None, ..Default::default() };
        // the targets: the solid pass's (colour, looks and what shines, all written or
        // none), the see-through pass's (colour), the shadow's (none), the screen's
        let solid = |write: bool| {
            let mask = if write { wgpu::ColorWrites::ALL } else { wgpu::ColorWrites::empty() };
            vec![
                Some(wgpu::ColorTargetState { format: COLOR, blend: None, write_mask: mask }),
                Some(wgpu::ColorTargetState { format: LOOK, blend: None, write_mask: mask }),
                Some(wgpu::ColorTargetState { format: EMIT, blend: None, write_mask: mask }),
            ]
        };
        let clear = |blend: Option<wgpu::BlendState>, write: bool| {
            vec![Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask: if write { wgpu::ColorWrites::ALL } else { wgpu::ColorWrites::empty() } })]
        };
        let pipeline = |label: &str,
                        layout: &wgpu::PipelineLayout,
                        vs: &str,
                        fs: &str,
                        buffers: &[Option<wgpu::VertexBufferLayout>],
                        targets: Vec<Option<wgpu::ColorTargetState>>,
                        depth_state: Option<wgpu::DepthStencilState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), buffers, compilation_options: Default::default() },
                fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), targets: &targets, compilation_options: Default::default() }),
                primitive,
                depth_stencil: depth_state,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let alpha = Some(wgpu::BlendState::ALPHA_BLENDING);
        let map_pipeline = pipeline("map", &main_layout, "vs_map", "fs_map", &map_buffers, solid(true), Some(depth(true)));
        let opaque_pipeline = pipeline("opaque", &main_layout, "vs_map", "fs_map_opaque", &map_buffers, solid(true), Some(depth(true)));
        let through_pipeline = pipeline("see-through", &main_layout, "vs_map", "fs_map_through", &map_buffers, solid(true), Some(depth(true)));
        let opaque_through_pipeline = pipeline("opaque see-through", &main_layout, "vs_map", "fs_map_opaque_through", &map_buffers, solid(true), Some(depth(true)));
        let map_shadow_pipeline = pipeline("map shadow", &shadow_pass_layout, "vs_map_shadow", "fs_map_shadow", &map_buffers, vec![], Some(shadow_depth.clone()));
        // the grass's copies: a model's vertices, and a copy an instance
        let copy_attrs = wgpu::vertex_attr_array![6 => Float32x3, 7 => Float32, 8 => Float32, 9 => Float32];
        let grass_buffers = [
            map_buffers[0].clone(),
            Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<GrassCopy>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &copy_attrs }),
        ];
        let grass = Grass::new(
            device,
            pipeline("grass", &main_layout, "vs_grass", "fs_map_opaque", &grass_buffers, solid(true), Some(depth(true))),
            pipeline("grass cut-out", &main_layout, "vs_grass", "fs_map", &grass_buffers, solid(true), Some(depth(true))),
            pipeline("grass shadow", &shadow_pass_layout, "vs_grass_shadow", "fs_map_shadow", &grass_buffers, vec![], Some(shadow_depth.clone())),
        );
        // the meadows' blades: a blade an instance (each square's, the drawing culling them), or
        // with compute shaders from the culling's lists (the blades and a list read from storage)
        let (blade_kinds_layout, blade_store_layout) = Blades::layouts(device);
        let layout = |label: &str, groups: &[Option<&wgpu::BindGroupLayout>]| device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: groups, immediate_size: 0 });
        let blade_layout = layout("blades", &[Some(&globals_layout), Some(&blade_kinds_layout), Some(&shadow_layout)]);
        let blade_shadow_layout = layout("blades shadow", &[Some(&globals_layout), Some(&blade_kinds_layout)]);
        let blade_attrs = wgpu::vertex_attr_array![6 => Float32x3, 7 => Float32, 8 => Float32, 9 => Float32, 10 => Uint32, 11 => Uint32];
        let blade_buffers = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<BladeInstance>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &blade_attrs })];
        let listed = blade_store_layout.as_ref().map(|store| {
            let main = layout("blades listed", &[Some(&globals_layout), Some(&blade_kinds_layout), Some(&shadow_layout), Some(store)]);
            let sun = layout("blades listed shadow", &[Some(&globals_layout), Some(&blade_kinds_layout), Some(&empty_layout), Some(store)]);
            (
                pipeline("blades listed", &main, "vs_blade_listed", "fs_blade", &[], solid(true), Some(depth(true))),
                pipeline("blades listed shadow", &sun, "vs_blade_listed_shadow", "fs_blade_shadow", &[], vec![], Some(shadow_depth.clone())),
            )
        });
        let blades = Blades::new(
            device,
            BladePipelines {
                main: pipeline("blades", &blade_layout, "vs_blade", "fs_blade", &blade_buffers, solid(true), Some(depth(true))),
                shadow: pipeline("blades shadow", &blade_shadow_layout, "vs_blade_shadow", "fs_blade_shadow", &blade_buffers, vec![], Some(shadow_depth.clone())),
                listed,
            },
            &blade_kinds_layout,
            blade_store_layout,
        );
        let (skinned_vs, skinned_shadow_vs) = if stored { ("vs_skinned", "vs_skinned_shadow") } else { ("vs_skinned_uniform", "vs_skinned_uniform_shadow") };
        let skinned_pipeline = pipeline("skinned", &skinned_layout, skinned_vs, "fs_map", &skinned_buffers, solid(true), Some(depth(true)));
        let skinned_shadow_pipeline = pipeline("skinned shadow", &skinned_shadow_layout, skinned_shadow_vs, "fs_map_shadow", &skinned_buffers, vec![], Some(shadow_depth.clone()));
        // depth only, in the see-through pass: a colour target it never writes to
        let fade_depth_pipeline = pipeline("fade depth", &main_layout, "vs_map", "fs_map_depth", &map_buffers, clear(None, false), Some(depth(true)));
        let fade_pipeline = pipeline("fade", &main_layout, "vs_map", "fs_map_fade", &map_buffers, clear(alpha, true), Some(depth(false)));
        let sprite_pipeline = pipeline("sprites", &main_layout, "vs_sprite", "fs_sprite_cutout", &sprite_buffers, solid(true), Some(depth(true)));
        // the indirect light's height pass: the height of what the sun's pass draws, from above
        let heights = vec![Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::R32Float, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let height_pipeline = pipeline("gi heights", &shadow_pass_layout, "vs_map_shadow", "fs_height", &map_buffers, heights, Some(shadow_depth.clone()));
        let sprite_shadow_pipeline = pipeline("sprite shadow", &shadow_pass_layout, "vs_sprite_shadow", "fs_sprite_shadow", &sprite_buffers, vec![], Some(shadow_depth));
        let blend_pipeline = pipeline("blend", &main_layout, "vs_sprite", "fs_sprite_blend", &sprite_buffers, clear(alpha, true), Some(depth(false)));
        let on_top = wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::Always), stencil: Default::default(), bias: Default::default() };
        let overlay_pipeline = pipeline("overlay", &main_layout, "vs_sprite", "fs_sprite_blend", &sprite_buffers, clear(alpha, true), Some(on_top));
        let add_pipeline = pipeline("additive", &main_layout, "vs_sprite", "fs_sprite_blend", &sprite_buffers, clear(Some(additive), true), Some(depth(false)));
        // the particles: the unit quad's corners (or a mesh's vertices, at locations of their
        // own: a map's position, normal, uv and colour), and a particle an instance
        // (`ParticleGpu`); the cut-out ones solid as the billboards, the others over what's
        // solid as the shapes, reading the looks the solid pass wrote (group 3, its own: their
        // soft edges)
        let quad_attrs = wgpu::vertex_attr_array![0 => Float32x2];
        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 8 => Float32x3, 9 => Float32x2, 10 => Float32x4];
        let particle_attrs = wgpu::vertex_attr_array![1 => Float32x3, 2 => Float32x2, 3 => Float32, 4 => Float32x3, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
        let instances = wgpu::VertexBufferLayout { array_stride: PARTICLE_BYTES, step_mode: wgpu::VertexStepMode::Instance, attributes: &particle_attrs };
        let quad_buffers = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<[f32; 2]>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &quad_attrs }), Some(instances.clone())];
        let mesh_buffers = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<MapVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &mesh_attrs }), Some(instances)];
        let particle_looks_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle looks"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Uint, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            }],
        });
        let over_layout = layout("particles", &[Some(&globals_layout), Some(&texture_layout), Some(&shadow_layout), Some(&particle_looks_layout)]);
        let particles = |label: &str, layout: &wgpu::PipelineLayout, fs: &str, targets: Vec<Option<wgpu::ColorTargetState>>, depth_state: wgpu::DepthStencilState| ParticlePipelines {
            quad: pipeline(label, layout, "vs_particle", fs, &quad_buffers, targets.clone(), Some(depth_state.clone())),
            mesh: pipeline(label, layout, "vs_particle_mesh", fs, &mesh_buffers, targets, Some(depth_state)),
        };
        let particle_cutout = particles("particles cut-out", &main_layout, "fs_particle_cutout", solid(true), depth(true));
        let particle_alpha = particles("particles blended", &over_layout, "fs_particle", clear(alpha, true), depth(false));
        let particle_add = particles("particles added", &over_layout, "fs_particle", clear(Some(additive), true), depth(false));
        // what glows of them into what shines, added on; its alpha (the ground's 1: "the field
        // knows this one") taken down by as much as the particle covers, so the indirect light's
        // screen term counts the particle's glow there (`fs_particle_emit`)
        let shines = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add },
        };
        let particle_emit = particles("particles shining", &over_layout, "fs_particle_emit", vec![Some(wgpu::ColorTargetState { format: EMIT, blend: Some(shines), write_mask: wgpu::ColorWrites::ALL })], depth(false));
        let particle_quad = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("particle quad"), contents: bytemuck::cast_slice(&PARTICLE_QUAD), usage: wgpu::BufferUsages::VERTEX });
        let blit_pipeline = pipeline("blit", &post_pipeline_layout, "vs_blit", "fs_blit", &[], vec![Some(wgpu::ColorTargetState { format: output, blend: None, write_mask: wgpu::ColorWrites::ALL })], None);
        let frosted = || vec![Some(wgpu::ColorTargetState { format: FROST, blend: None, write_mask: wgpu::ColorWrites::ALL })];
        let frost_pipeline = pipeline("frost", &post_pipeline_layout, "vs_blit", "fs_frost", &[], frosted(), None);
        let frost_x_pipeline = pipeline("frost across", &frost_pipeline_layout, "vs_blit", "fs_frost_x", &[], frosted(), None);
        let frost_y_pipeline = pipeline("frost down", &frost_pipeline_layout, "vs_blit", "fs_frost_y", &[], frosted(), None);
        // the bloom's chain: halved (the first from what shines and the colour), doubled and added
        let bloomed = |blend: Option<wgpu::BlendState>| vec![Some(wgpu::ColorTargetState { format: EMIT, blend, write_mask: wgpu::ColorWrites::ALL })];
        let add_up = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent::REPLACE };
        let bloom_first_pipeline = pipeline("bloom first", &bloom_pipeline_layout, "vs_blit", "fs_bloom_first", &[], bloomed(None), None);
        let bloom_down_pipeline = pipeline("bloom down", &frost_pipeline_layout, "vs_blit", "fs_bloom_down", &[], bloomed(None), None);
        let bloom_up_pipeline = pipeline("bloom up", &frost_pipeline_layout, "vs_blit", "fs_bloom_up", &[], bloomed(Some(add_up)), None);
        let ground_pipeline = pipeline("ground", &ground_pipeline_layout, "vs_map", "fs_ground", &map_buffers, solid(true), Some(depth(true)));
        let ground_cut_pipeline = pipeline("ground cut", &ground_pipeline_layout, "vs_map", "fs_ground_cut", &map_buffers, solid(true), Some(depth(true)));
        let water_pipeline = pipeline("water", &ground_pipeline_layout, "vs_water", "fs_water", &map_buffers, solid(true), Some(depth(true)));
        let water_cut_pipeline = pipeline("water cut", &ground_pipeline_layout, "vs_water", "fs_water_cut", &map_buffers, solid(true), Some(depth(true)));
        // the see-through water: what's there times what it lets through (each channel), then
        // its own light added on (and its depth kept, over what's under it)
        let multiplied = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::Src, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let added = wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        };
        let water_absorb_pipeline = pipeline("water absorb", &ground_pipeline_layout, "vs_water", "fs_water_absorb", &map_buffers, clear(Some(multiplied), true), Some(depth(false)));
        let water_add_pipeline = pipeline("water add", &ground_pipeline_layout, "vs_water", "fs_water_add", &map_buffers, clear(Some(added), true), Some(depth(true)));
        let water_absorb_cut_pipeline = pipeline("water absorb cut", &ground_pipeline_layout, "vs_water", "fs_water_absorb_cut", &map_buffers, clear(Some(multiplied), true), Some(depth(false)));
        let water_add_cut_pipeline = pipeline("water add cut", &ground_pipeline_layout, "vs_water", "fs_water_add_cut", &map_buffers, clear(Some(added), true), Some(depth(true)));
        let water_depth_pipeline = pipeline("water depth", &ground_pipeline_layout, "vs_water", "fs_water_depth", &map_buffers, clear(None, false), Some(depth(true)));
        let water_depth_cut_pipeline = pipeline("water depth cut", &ground_pipeline_layout, "vs_water", "fs_water_depth_cut", &map_buffers, clear(None, false), Some(depth(true)));
        let gi = compute.then(|| Gi::new(device, &globals_layout, &ground_layout, &empty_layout));
        let (shadow_view, shadow_bind) = Self::make_light(device, &shadow_layout, &shadow_sampler, SHADOW_SIZE, gi.as_ref().map_or((&blank_gi.0, &blank_gi.1), Gi::views));

        let mut r = SceneRenderer {
            globals, globals_layout, globals_bind, places, places_cap, texture_layout, post_layout, bloom_layout, bones_layout, bones, empty_bind, skinned_pipeline, skinned_shadow_pipeline, fade_depth_pipeline, fade_pipeline, skinned: HashMap::new(),
            nearest, linear, shadow_view, shadow_bind, shadow_layout, shadow_sampler, gi, gi_globals, gi_globals_bind, blank_gi,
            shadow_size: SHADOW_SIZE, quality: Quality::default(), stats: DrawStats::default(),
            map_pipeline, opaque_pipeline, through_pipeline, opaque_through_pipeline, map_shadow_pipeline, height_pipeline, sprite_pipeline, sprite_shadow_pipeline, blend_pipeline, add_pipeline, blit_pipeline,
            bloom_first_pipeline, bloom_down_pipeline, bloom_up_pipeline,
            frost_pipeline, frost_x_pipeline, frost_y_pipeline, frost_layout, frost: None, frost_generation: 0, wind_clock: WindClock::default(), waves: 4, water_opacity: 1.0,
            ground_pipeline, ground_cut_pipeline, water_pipeline, water_cut_pipeline, water_absorb_pipeline, water_add_pipeline, water_absorb_cut_pipeline, water_add_cut_pipeline, water_depth_pipeline, water_depth_cut_pipeline, cutting: false, ground_layout, worlds: BTreeMap::new(), extra: vec![], fade: vec![], grass, blades,
            textures: HashMap::new(), meshes: vec![], map_name: None, spot: None, target: None, sprite_buffer: None,
            sprite_draws: vec![], blend_draws: vec![], add_draws: vec![], overlay_draws: vec![], overlay_pipeline,
            mark_draws: vec![], particle_quad, particle_meshes: HashMap::new(), particle_buffer: None, particle_cutout_draws: vec![], particle_alpha_draws: vec![], particle_add_draws: vec![], particle_emit_draws: vec![], particle_cutout, particle_alpha, particle_add, particle_emit, particle_looks_layout, particle_sim: crate::particles_gpu::can_compute(device).then(|| ParticleSim::new(device)), sky: [0.1, 0.1, 0.1],
            output_srgb: output.is_srgb(),
        };
        r.add_texture(device, queue, WHITE, &[255, 255, 255, 255], 1, 1, false);
        let mut glow = vec![0u8; 64 * 64 * 4];
        for y in 0..64 {
            for x in 0..64 {
                let d = (((x as f32 - 31.5).powi(2) + (y as f32 - 31.5).powi(2)).sqrt() / 32.0).min(1.0);
                // white, opaque in the middle, gone at the edge
                let a = if d < 0.35 { 1.0 - d / 0.35 * 0.2 } else { 0.8 * (1.0 - (d - 0.35) / 0.65) };
                let i = (y * 64 + x) * 4;
                glow[i..i + 4].copy_from_slice(&[255, 255, 255, (a.clamp(0.0, 1.0) * 255.0) as u8]);
            }
        }
        r.add_texture(device, queue, GLOW, &glow, 64, 64, true);
        r.warm_up(device, queue);
        r
    }

    /// The world maps' placements: a buffer of `cap` of them (the first the scene's own
    /// space), and the globals' bind groups reading it: the frame's, and the indirect
    /// light's height pass's (`gi_globals`).
    fn make_places(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, gi_globals: &wgpu::Buffer, cap: u64) -> (wgpu::Buffer, u64, wgpu::BindGroup, wgpu::BindGroup) {
        let places = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("places"),
            size: cap * PLACE_STRIDE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = |globals: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("globals"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &places, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<PlaceUniform>() as u64) }),
                    },
                ],
            })
        };
        let (own, above) = (bind(globals), bind(gi_globals));
        (places, cap, own, above)
    }

    /// Draws a degenerate triangle with every pipeline once, offscreen, so that browsers
    /// which compile shaders on first use do it now and not in the middle of a battle.
    fn warm_up(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let target = self.make_target(device, [4, 4]);
        let ground = self.data_bind(device, queue, &WorldGround { cells: &[0, 0, 0, 255], size: [1, 1], palette: &[255; 16], palette_width: 1, level_height: 1.0 }, &[[0.0; 4]], &[[0.0; 4]]);
        let zeros = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("warm-up"),
            contents: &[0u8; 3 * 96],
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            pass.set_vertex_buffer(0, zeros.slice(..));
            for p in [&self.map_shadow_pipeline, &self.sprite_shadow_pipeline] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
            pass.set_vertex_buffer(1, zeros.slice(..));
            self.grass.warm_up(&mut pass, true);
            pass.set_bind_group(2, &self.empty_bind, &[]);
            self.blades.warm_up(&mut pass, true, &zeros);
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            pass.set_bind_group(3, &self.bones.bind, &[0]);
            pass.set_pipeline(&self.skinned_shadow_pipeline);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = self.solid_pass(&mut encoder, &target, wgpu::Color::BLACK);
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            pass.set_bind_group(2, &self.shadow_bind, &[]);
            pass.set_vertex_buffer(0, zeros.slice(..));
            for p in [&self.map_pipeline, &self.opaque_pipeline, &self.sprite_pipeline] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
            pass.set_vertex_buffer(1, zeros.slice(..));
            self.grass.warm_up(&mut pass, false);
            self.blades.warm_up(&mut pass, false, &zeros);
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            pass.set_bind_group(3, &self.bones.bind, &[0]);
            pass.set_pipeline(&self.skinned_pipeline);
            pass.draw(0..3, 0..1);
            for p in [&self.particle_cutout.quad, &self.particle_cutout.mesh] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
            pass.set_bind_group(1, &ground.3, &[]);
            pass.set_pipeline(&self.ground_pipeline);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&self.ground_cut_pipeline);
            pass.draw(0..3, 0..1);
            for p in [&self.water_pipeline, &self.water_cut_pipeline] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
        }
        {
            let mut pass = Self::clear_pass(&mut encoder, &target, true);
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            pass.set_bind_group(2, &self.shadow_bind, &[]);
            pass.set_vertex_buffer(0, zeros.slice(..));
            for p in [&self.fade_depth_pipeline, &self.fade_pipeline, &self.blend_pipeline, &self.add_pipeline, &self.overlay_pipeline] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
            pass.set_vertex_buffer(1, zeros.slice(..));
            pass.set_bind_group(3, &target.particle_looks, &[]);
            for p in [&self.particle_alpha.quad, &self.particle_alpha.mesh, &self.particle_add.quad, &self.particle_add.mesh] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
            pass.set_bind_group(1, &ground.3, &[]);
            for p in [&self.water_depth_pipeline, &self.water_depth_cut_pipeline, &self.water_absorb_pipeline, &self.water_add_pipeline, &self.water_absorb_cut_pipeline, &self.water_add_cut_pipeline] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
        }
        {
            let mut pass = Self::emit_pass(&mut encoder, &target);
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            pass.set_bind_group(2, &self.shadow_bind, &[]);
            pass.set_bind_group(3, &target.particle_looks, &[]);
            pass.set_vertex_buffer(0, zeros.slice(..));
            pass.set_vertex_buffer(1, zeros.slice(..));
            for p in [&self.particle_emit.quad, &self.particle_emit.mesh] {
                pass.set_pipeline(p);
                pass.draw(0..3, 0..1);
            }
        }
        // the frosted glass's three passes, and the bloom's three
        let frost = self.make_frost(device, [2, 2]);
        let bloom = &target.bloom_views;
        for (pipeline, bind, into) in [
            (&self.frost_pipeline, &target.post_bind, &frost.views[0]),
            (&self.frost_x_pipeline, &frost.binds[0], &frost.views[1]),
            (&self.frost_y_pipeline, &frost.binds[1], &frost.views[0]),
            (&self.bloom_first_pipeline, &target.bloom_first_bind, &bloom[0]),
            (&self.bloom_down_pipeline, &target.bloom_binds[0], &bloom[1]),
            (&self.bloom_up_pipeline, &target.bloom_binds[1], &bloom[0]),
        ] {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("warm-up frost"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: into, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            pass.set_bind_group(1, bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }

    /// The bones' buffer, `cap` bytes, bound a `window` of bytes at a time: in storage
    /// (`stored`), or a uniform buffer.
    fn make_bones(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, cap: u64, window: u64, stored: bool) -> Bones {
        let (usage, binding) = if stored { (wgpu::BufferUsages::STORAGE, 0) } else { (wgpu::BufferUsages::UNIFORM, 1) };
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("bones"),
            size: cap,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bones"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset: 0, size: wgpu::BufferSize::new(window) }),
            }],
        });
        Bones { buffer, bind, cap, window, stored }
    }

    /// A skinned model's parts, by texture, kept under `key` for `Frame::animated` to draw.
    pub fn set_skinned(&mut self, device: &wgpu::Device, key: &str, parts: &[(String, Vec<SkinnedVertex>, Vec<u32>)]) {
        let meshes = parts
            .iter()
            .filter_map(|(texture, vertices, indices)| {
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for v in vertices {
                    lo = lo.min(Vec3::from(v.pos));
                    hi = hi.max(Vec3::from(v.pos));
                }
                let toon = vertices.iter().any(|v| v.toon > 0.5);
                GpuMesh::raw(device, bytemuck::cast_slice(vertices), indices, lo, hi, toon).map(|m| (texture.clone(), m))
            })
            .collect();
        self.skinned.insert(key.to_string(), meshes);
    }

    pub fn has_skinned(&self, key: &str) -> bool {
        self.skinned.contains_key(key)
    }

    /// A mesh kept under `key` for particles to be drawn as (`ParticleBatch::mesh`): a copy a
    /// particle, as big every way as the particle is wide (a mesh a cell across stays one at
    /// width 1), its colour times the particle's, its uv (0 to 1) over the particle's part of
    /// the texture. Replaces what `key` held; with no triangles, or an index past its vertices,
    /// what it held goes.
    pub fn set_particle_mesh(&mut self, device: &wgpu::Device, key: &str, vertices: &[MapVertex], indices: &[u32]) {
        let mesh = if indices.iter().all(|&i| (i as usize) < vertices.len()) { GpuMesh::new(device, vertices, indices) } else { None };
        match mesh {
            Some(m) => self.particle_meshes.insert(key.to_string(), m),
            None => self.particle_meshes.remove(key),
        };
    }

    pub fn has_particle_mesh(&self, key: &str) -> bool {
        self.particle_meshes.contains_key(key)
    }

    /// Whether this device simulates particles on the GPU (`Frame::gpu_particles`): compute
    /// shaders and storage buffers (`particles_gpu::can_compute`); never on WebGL 2, where every
    /// emitter steps on the CPU.
    pub fn particles_on_gpu(&self) -> bool {
        self.particle_sim.is_some()
    }

    /// The sun's shadow map, `size` texels a side, bound with the indirect light's probes.
    fn make_light(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, size: u32, probes: (&wgpu::TextureView, &wgpu::TextureView)) -> (wgpu::TextureView, wgpu::BindGroup) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(probes.0) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(probes.1) },
            ],
        });
        (view, bind)
    }

    /// Sets the resolution, the shadows and the indirect light (taking effect on the next
    /// frame).
    pub fn set_quality(&mut self, device: &wgpu::Device, q: Quality) {
        let q = Quality { scale: q.scale.clamp(0.25, 1.0), shadow_size: q.shadow_size.min(device.limits().max_texture_dimension_2d), ..q };
        if q.shadow_size > 0 && q.shadow_size != self.shadow_size {
            (self.shadow_view, self.shadow_bind) = Self::make_light(device, &self.shadow_layout, &self.shadow_sampler, q.shadow_size, self.gi.as_ref().map_or((&self.blank_gi.0, &self.blank_gi.1), Gi::views));
            self.shadow_size = q.shadow_size;
        }
        if q.scale != self.quality.scale {
            self.target = None;
        }
        self.quality = q;
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    /// Whether the device runs the indirect light's cascades (compute shaders: WebGPU).
    pub fn indirect_on_gpu(&self) -> bool {
        self.gi.is_some()
    }

    /// What the last frame had drawn.
    pub fn stats(&self) -> DrawStats {
        self.stats
    }

    /// The frosted glass of the last frame that asked for it (`Frame::frost`): the picture
    /// small and blurred (Rgba8Unorm, the screen's values, as egui takes a texture), and its
    /// generation: a new one means the texture was made again (the host registers it again).
    pub fn frost_view(&self) -> Option<(&wgpu::TextureView, u64)> {
        self.frost.as_ref().map(|f| (&f.views[0], self.frost_generation))
    }

    /// The frosted glass's textures, `size` texels.
    fn make_frost(&self, device: &wgpu::Device, size: [u32; 2]) -> Frost {
        let view = |label: &str| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: FROST,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let views = [view("frost"), view("frost across")];
        let bind = |v: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("frost"),
                layout: &self.frost_layout,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.linear) }],
            })
        };
        let binds = [bind(&views[0]), bind(&views[1])];
        Frost { size, views, binds }
    }

    pub fn has_texture(&self, key: &str) -> bool {
        self.textures.contains_key(key)
    }

    pub fn texture_size(&self, key: &str) -> Option<(u32, u32)> {
        self.textures.get(key).map(|t| t.size)
    }

    /// RGBA8 pixels, sRGB. `smooth`: linear filtering (else nearest, for pixel art).
    #[allow(clippy::too_many_arguments)]
    pub fn add_texture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: &str, rgba: &[u8], width: u32, height: u32, smooth: bool) {
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(key),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba,
        );
        let view = texture.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(key),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(if smooth { &self.linear } else { &self.nearest }) },
            ],
        });
        self.textures.insert(key.to_string(), Texture { bind, size: (width, height) });
    }

    fn data_texture(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, rgba: &[u8], size: [u32; 2]) -> wgpu::Texture {
        device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba,
        )
    }

    /// The cells' and the palette's textures, and the shore's and the sea's share's fields,
    /// bound for the ground shader.
    fn data_bind(&self, device: &wgpu::Device, queue: &wgpu::Queue, g: &WorldGround, shore: &[[f32; 4]], share: &[[f32; 4]]) -> (wgpu::Texture, wgpu::Texture, wgpu::Texture, wgpu::BindGroup) {
        let cells = Self::data_texture(device, queue, "cells", g.cells, g.size);
        // (as many rows as it has: a terrain's own, then its look's)
        let width = g.palette_width.max(1);
        let palette = Self::data_texture(device, queue, "palette", g.palette, [width, (g.palette.len() as u32 / (4 * width)).max(1)]);
        let shore = Self::field_texture(device, queue, "shore", shore, g.size);
        let share = Self::field_texture(device, queue, "sea share", share, g.size);
        let (cv, pv, sv, hv) = (cells.create_view(&Default::default()), palette.create_view(&Default::default()), shore.create_view(&Default::default()), share.create_view(&Default::default()));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground"),
            layout: &self.ground_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&cv) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&pv) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&sv) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&hv) },
            ],
        });
        (cells, shore, share, bind)
    }

    /// A field of four floats a texel as a texture the shaders load from.
    fn field_texture(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, field: &[[f32; 4]], size: [u32; 2]) -> wgpu::Texture {
        let size = [size[0].max(1), size[1].max(1)];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        Self::write_field(queue, &texture, field, size);
        texture
    }

    fn write_field(queue: &wgpu::Queue, texture: &wgpu::Texture, field: &[[f32; 4]], size: [u32; 2]) {
        if field.len() as u32 != size[0] * size[1] {
            return;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            bytemuck::cast_slice(field),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size[0] * 16), rows_per_image: Some(size[1]) },
            wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
        );
    }

    /// Each of the palette's terrains' water (its third row's blue: see the shader).
    fn waters(palette: &[u8], width: u32) -> Vec<u8> {
        let w = width as usize;
        (0..w).map(|t| palette.get((2 * w + t) * 4 + 2).copied().unwrap_or(0)).collect()
    }

    /// How far each of the cells is from the shore, which way the land is, which water it is
    /// or is near (`shore::shore_texels`).
    fn shore_of(cells: &[u8], size: [u32; 2], water: &[u8]) -> Vec<[f32; 4]> {
        crate::shore::shore_texels(cells, size[0] as usize, size[1] as usize, water)
    }

    /// Shows a world map's ground: its cells' texture and palette (the ones it had before
    /// go; its squares stay when it's the same size, else they go too). Battle maps
    /// (`load_map`) and the world draw together; clear the one you don't want.
    pub fn set_world_ground(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, map: &str, g: &WorldGround) {
        let water = Self::waters(g.palette, g.palette_width);
        let shore = Self::shore_of(g.cells, g.size, &water);
        let share = crate::shore::sea_share_texels(g.cells, g.size[0] as usize, g.size[1] as usize, &water);
        let (cells, shore, share, bind) = self.data_bind(device, queue, g, &shore, &share);
        let (tops, water_surface, layers, place) = match self.worlds.remove(map) {
            Some(w) if w.size == g.size => (w.tops, w.water_surface, w.layers, w.place),
            Some(w) => {
                self.grass.drop_map(map);
                self.blades.drop_map(map);
                (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), w.place)
            }
            None => (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), Place::default()),
        };
        self.worlds.insert(map.to_string(), WorldGpu { tops, water_surface, layers, cells, shore, share, water, shore_cells: g.cells.to_vec(), size: g.size, bind, level_height: g.level_height, place });
    }

    /// Repaints a world map's cells only (the same size): what painting terrain changes; the
    /// shore's field with them round where the water or the levels changed. Only the texels
    /// in `rect` (x0, z0, x1, z1, out) changed: those are sent and looked at.
    pub fn set_world_cells(&mut self, queue: &wgpu::Queue, map: &str, cells: &[u8], rect: [u32; 4]) {
        let Some(w) = self.worlds.get_mut(map) else { return };
        let [x0, z0, x1, z1] = [rect[0].min(w.size[0]), rect[1].min(w.size[1]), rect[2].min(w.size[0]), rect[3].min(w.size[1])];
        if cells.len() as u32 != w.size[0] * w.size[1] * 4 || x1 <= x0 || z1 <= z0 {
            return;
        }
        let row = w.size[0] as usize * 4;
        let (from, to) = (z0 as usize * row + x0 as usize * 4, (z1 as usize - 1) * row + x1 as usize * 4);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &w.cells, mip_level: 0, origin: wgpu::Origin3d { x: x0, y: z0, z: 0 }, aspect: wgpu::TextureAspect::All },
            &cells[from..to],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w.size[0] * 4), rows_per_image: Some(z1 - z0) },
            wgpu::Extent3d { width: x1 - x0, height: z1 - z0, depth_or_array_layers: 1 },
        );
        let look = [x0 as usize, z0 as usize, x1 as usize, z1 as usize];
        if let Some((r, texels)) = crate::shore::shore_window(&w.shore_cells, cells, w.size[0] as usize, w.size[1] as usize, &w.water, look) {
            let (width, height) = ((r[2] - r[0]) as u32, (r[3] - r[1]) as u32);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &w.shore, mip_level: 0, origin: wgpu::Origin3d { x: r[0] as u32, y: r[1] as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&texels),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 16), rows_per_image: Some(height) },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
            // the sea's share there too (it reaches less far than the field)
            let share = crate::shore::sea_share_window(cells, w.size[0] as usize, w.size[1] as usize, &w.water, r);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &w.share, mip_level: 0, origin: wgpu::Origin3d { x: r[0] as u32, y: r[1] as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
                bytemuck::cast_slice(&share),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 16), rows_per_image: Some(height) },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
        }
        if w.shore_cells.len() == cells.len() {
            for z in z0 as usize..z1 as usize {
                let (a, b) = (z * row + x0 as usize * 4, z * row + x1 as usize * 4);
                w.shore_cells[a..b].copy_from_slice(&cells[a..b]);
            }
        } else {
            w.shore_cells.clear();
            w.shore_cells.extend_from_slice(cells);
        }
    }

    /// Where a world map sits in the scene (after `set_world_ground`).
    pub fn set_world_place(&mut self, map: &str, place: Place) {
        if let Some(w) = self.worlds.get_mut(map) {
            w.place = place;
        }
        self.grass.place(map, place.offset, place.dim);
        self.blades.place(map, place.offset, place.dim);
    }

    /// A grass model to draw copies of (`set_grass`), by its key (a grass prop's id), with
    /// what it was made from (`version`: sent again when that changes): its levels, the
    /// first as made, each next thinner (`world::grass::thin`), drawn at the finest a copy's
    /// cells look big enough for.
    pub fn set_grass_model(&mut self, device: &wgpu::Device, key: &str, version: u64, model: &GrassModel) {
        self.grass.set_model(device, key, version, model);
    }

    /// What a grass model held was made from (`set_grass_model`).
    pub fn grass_model_version(&self, key: &str) -> Option<u64> {
        self.grass.version(key)
    }

    /// One square's grass copies on a world map (after `set_world_ground`), by model, in the
    /// map's own space, replacing what that square held (none: they go).
    pub fn set_grass(&mut self, map: &str, square: (i32, i32), copies: Vec<(String, Vec<GrassCopy>)>) {
        self.grass.set_copies(map, square, copies);
    }

    /// Whether the grass's copies are culled on the GPU (else on the CPU: no compute shaders).
    pub fn grass_on_gpu(&self) -> bool {
        self.grass.culled_on_gpu()
    }

    /// Every meadow's kinds of blade and flower (`world::meadow::Kinds`, in its order: a
    /// blade's `kind` is its place in it).
    pub fn set_blade_kinds(&mut self, kinds: &[BladeKind]) {
        self.blades.set_kinds(kinds);
    }

    /// One square's meadows' blades on a world map (after `set_world_ground`), in the map's own
    /// space, replacing what that square held (none: they go).
    pub fn set_blades(&mut self, map: &str, square: (i32, i32), blades: Vec<BladeInstance>) {
        self.blades.set_blades(map, square, blades);
    }

    /// Whether the meadows' blades are culled on the GPU (else on the CPU: no compute shaders).
    pub fn blades_on_gpu(&self) -> bool {
        self.blades.culled_on_gpu()
    }

    /// One square of one layer of a world map (after `set_world_ground`), replacing what
    /// that square held: "tops" is the ground's cell tops and CLIFFS its cliff faces (the
    /// terrain shader), WATER the water's surface over them; any other name ("grass", "props", "trees", "buildings") draws like
    /// props. No batches: the square goes. Batches by texture key (`WHITE` for vertex
    /// colours alone); a texture that isn't loaded draws white.
    pub fn set_chunk(&mut self, device: &wgpu::Device, map: &str, layer: &str, square: (i32, i32), batches: &[(String, Vec<MapVertex>, Vec<u32>)]) {
        let Some(w) = self.worlds.get_mut(map) else { return };
        let mut meshes: Vec<(String, GpuMesh)> = batches.iter().flat_map(|(k, v, i)| GpuMesh::chunked(device, v, i).into_iter().map(|m| (k.clone(), m))).collect();
        // (the water's surface moves up and down with its waves, `vs_water`: its boxes as far)
        if layer == WATER {
            for (_, m) in &mut meshes {
                m.lo.y -= crate::shore::WATER_RISE;
                m.hi.y += crate::shore::WATER_RISE;
            }
        }
        let squares = match layer {
            "tops" => &mut w.tops,
            WATER => &mut w.water_surface,
            _ => w.layers.entry(layer.to_string()).or_default(),
        };
        if meshes.is_empty() {
            squares.remove(&square);
        } else {
            squares.insert(square, Square::new(meshes));
        }
    }

    /// Drops a world map's squares that `keep` doesn't want, in every layer.
    pub fn keep_chunks(&mut self, map: &str, keep: &dyn Fn((i32, i32)) -> bool) {
        self.grass.keep(map, keep);
        self.blades.keep(map, keep);
        let Some(w) = self.worlds.get_mut(map) else { return };
        w.tops.retain(|s, _| keep(*s));
        w.water_surface.retain(|s, _| keep(*s));
        for squares in w.layers.values_mut() {
            squares.retain(|s, _| keep(*s));
        }
    }

    /// Forgets the world maps `keep` doesn't name.
    pub fn keep_worlds(&mut self, keep: &dyn Fn(&str) -> bool) {
        self.worlds.retain(|id, _| keep(id));
        self.grass.keep_maps(keep);
        self.blades.keep_maps(keep);
    }

    /// The world maps on the GPU.
    pub fn world_ids(&self) -> Vec<String> {
        self.worlds.keys().cloned().collect()
    }

    /// What moves on the world, in the scene's own space; empty clears it.
    pub fn set_world_extra(&mut self, device: &wgpu::Device, batches: &[(String, Vec<MapVertex>, Vec<u32>)]) {
        self.extra = batches.iter().filter_map(|(k, v, i)| GpuMesh::new(device, v, i).map(|m| (k.clone(), m))).collect();
    }

    /// What fades this frame: drawn after everything opaque, as see-through as its
    /// vertices' alpha, each pixel once (its nearest surface).
    pub fn set_world_fade(&mut self, device: &wgpu::Device, batches: &[(String, Vec<MapVertex>, Vec<u32>)]) {
        self.fade = batches.iter().filter_map(|(k, v, i)| GpuMesh::new(device, v, i).map(|m| (k.clone(), m))).collect();
    }

    pub fn clear_world(&mut self) {
        self.worlds.clear();
        self.extra.clear();
        self.fade.clear();
        self.grass.clear();
        self.blades.clear();
    }

    /// Forgets the battle map.
    pub fn clear_map(&mut self) {
        self.meshes.clear();
        self.map_name = None;
        self.spot = None;
    }

    /// The map's sheets must already be textures, named "<map>/<sheet>".
    pub fn load_map(&mut self, device: &wgpu::Device, scene: &MapScene, spot: Spot) {
        let sizes: HashMap<String, (u32, u32)> = scene
            .sheets
            .keys()
            .filter_map(|k| self.texture_size(&format!("{}/{}", scene.map, k)).map(|s| (k.clone(), s)))
            .collect();
        self.meshes = build_meshes(scene, &sizes, spot)
            .into_iter()
            .filter(|m| !m.indices.is_empty())
            .map(|m| Mesh {
                sheet: format!("{}/{}", scene.map, m.sheet),
                cutout: m.cutout,
                vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("map vertices"),
                    contents: bytemuck::cast_slice(&m.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("map indices"),
                    contents: bytemuck::cast_slice(&m.indices),
                    usage: wgpu::BufferUsages::INDEX,
                }),
                count: m.indices.len() as u32,
            })
            .collect();
        self.map_name = Some(scene.map.clone());
        self.spot = Some(spot);
    }

    /// Uploads the frame and records the shadow and scene passes into `encoder`.
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, frame: &Frame, size: [u32; 2]) {
        let screen = [size[0].max(1), size[1].max(1)];
        // the pixelation: the scene with fewer pixels, each a square of the screen's (as dense
        // as asked, as big as the camera's zoom makes them); else as much of the screen's
        // resolution as the quality says
        let pixel = frame.retro.pixelation.map(|d| pixel_size(screen, d, frame.retro.zoom)).filter(|&k| k > 1);
        let (size, scale) = match pixel {
            Some(k) => ([screen[0].div_ceil(k), screen[1].div_ceil(k)], 1.0 / k as f32),
            None => {
                let s = self.quality.scale;
                ([((screen[0] as f32 * s).round() as u32).max(1), ((screen[1] as f32 * s).round() as u32).max(1)], s)
            }
        };
        if self.target.as_ref().map(|t| t.size != size).unwrap_or(true) {
            self.target = Some(self.make_target(device, size));
        }
        let frost_size = [screen[0].div_ceil(FROST_DIV), screen[1].div_ceil(FROST_DIV)];
        if frame.frost && self.frost.as_ref().map(|f| f.size != frost_size).unwrap_or(true) {
            self.frost = Some(self.make_frost(device, frost_size));
            self.frost_generation += 1;
        }
        let l = &frame.light;
        let t = &frame.toon;
        self.wind_clock.step(frame.time, frame.wind, t.cloud_speed);
        let clock = self.wind_clock;
        // the ink lines cost a look at every pixel's neighbours: only when something toon
        // is drawn
        let toon_seen = frame.billboards.iter().any(|b| b.toon) || frame.animated.iter().any(|a| self.skinned.get(&a.key).map(|p| p.iter().any(|(_, m)| m.toon)).unwrap_or(false)) || self.worlds.values().flat_map(|w| w.layers.values()).flat_map(|l| l.values()).any(|s| s.toon) || self.extra.iter().chain(&self.fade).any(|(_, m)| m.toon) || self.grass.toon();
        self.sky = l.sky.to_array();
        let shadows = frame.shadows && self.quality.shadow_size > 0;
        let light_view_proj = on_texels(&l.light_view_proj, self.shadow_size);
        // the indirect light: the region round the camera's target, when there are cascades
        // to run and world maps to light
        let gi_region = match &self.gi {
            Some(_) if self.quality.indirect && frame.radiance.gi > 0.0 && !self.worlds.is_empty() => Some(Region::around(&frame.view_proj, frame.camera_pos, 2.0 * frame.radiance.gi_range, frame.radiance.gi_ground)),
            _ => None,
        };
        // the clouds' shadows are the sun's: as strong as it is (a day's full, the moon's weak)
        let sun_strength = (l.sun.dot(Vec3::new(0.2126, 0.7152, 0.0722)) / 0.78).clamp(0.2, 1.0);
        self.cutting = frame.ceiling.is_some_and(|c| c.amount > 0.0);
        self.water_opacity = water_opacity(frame.water_opacity);
        let globals = Globals {
            view_proj: frame.view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            sun_dir: l.sun_dir.normalize().extend(0.0).to_array(),
            sun_color: l.sun.extend(0.0).to_array(),
            ambient: l.ambient.extend(0.0).to_array(),
            hemi_sky: l.hemi_sky.extend(0.0).to_array(),
            hemi_ground: l.hemi_ground.extend(0.0).to_array(),
            fog_color: [l.sky.x, l.sky.y, l.sky.z, l.fog_near],
            params: [l.fog_far, shadows as u32 as f32, (!self.output_srgb) as u32 as f32, 0.0],
            camera: frame.camera_pos.extend(1.0).to_array(),
            world: [0.0, 0.0, self.worlds.values().next().map(|w| w.level_height).unwrap_or(2.0), frame.time],
            editor: [frame.grid as u32 as f32, if frame.focus.is_some() { frame.dim.clamp(0.0, 1.0) } else { 0.0 }, self.water_opacity, 0.0],
            shadow: shadow_params(&light_view_proj, self.shadow_size),
            focus: frame.focus.unwrap_or([0.0; 4]),
            light_count: [l.lights.len().min(MAX_LIGHTS) as f32, 0.0, 0.0, 0.0],
            tint: l.tint.extend(0.0).to_array(),
            toon_a: [t.bands.clamp(1, 5) as f32, t.softness.clamp(0.0, 1.0), t.shadow.clamp(0.0, 1.0), t.rim.max(0.0)],
            toon_b: [t.shadow_color.x, t.shadow_color.y, t.shadow_color.z, t.rim_width.clamp(0.0, 1.0)],
            toon_c: [t.glint.max(0.0), t.glint_size.clamp(0.0, 1.0), (t.ink_width * scale).max(1.0), t.ink_opacity.clamp(0.0, 1.0)],
            toon_d: [t.ink_color.x, t.ink_color.y, t.ink_color.z, t.depth_step.max(0.0)],
            toon_e: [if t.crease > 0.0 { t.crease.clamp(1.0, 179.0).to_radians().cos() } else { 2.0 }, (t.ink && toon_seen) as u32 as f32, t.color_steps.min(32) as f32, t.color_softness.clamp(0.0, 1.0)],
            inv_view_proj: frame.view_proj.inverse().to_cols_array_2d(),
            clouds_a: [t.cloud_shadow.clamp(0.0, 1.0) * sun_strength, 1.0 / t.cloud_size.max(1.0), t.cloud_cover.clamp(0.0, 1.0), 0.1],
            // the clouds drift with the wind (how far they have), morphing as they go
            clouds_b: [clock.clouds.x, clock.clouds.y, 28.0, clock.morph as f32],
            retro_a: [
                pixel.unwrap_or(0) as f32,
                frame.retro.lcd.map_or(0.0, Handheld::code),
                match (pixel, frame.retro.lcd) {
                    (Some(_), Some(h)) => h.grid(),
                    _ => 0.0,
                },
                // in 15-bit colours while it's on, however big its pixels just now
                if frame.retro.pixelation.is_some_and(|d| d < 1.0) { 31.0 } else { 0.0 },
            ],
            retro_b: [screen[0] as f32, screen[1] as f32, size[0] as f32, size[1] as f32],
            wind: {
                let [x, z, strength] = frame.wind.sea();
                [x, z, strength, frame.wind.gusts.clamp(0.0, 1.0)]
            },
            wind_b: [clock.gusts.x, clock.gusts.y, clock.sway as f32, clock.flutter as f32],
            wind_c: [clock.ripple as f32, 0.0, clock.blown as f32, f32::from(self.waves.min(4))],
            see_through: frame.see_through.map_or([0.0; 4], |(p, r)| [p.x, p.y, p.z, r.max(0.0)]),
            cut: frame.ceiling.map_or([0.0; 4], |c| [c.at.x, c.at.y, c.at.z, c.radius.max(0.0)]),
            cut_b: frame.ceiling.map_or([0.0; 4], |c| [c.top, c.feet, c.amount.clamp(0.0, 1.0), c.tube.max(0.0)]),
            tone: [frame.radiance.exposure.max(0.0), frame.radiance.bloom.max(0.0), frame.radiance.filmic as u32 as f32, frame.radiance.threshold.max(0.0)],
            gi: gi_region.map_or([0.0; 4], |r| [frame.radiance.gi.max(0.0), 1.0 / r.width, r.width, r.spacing()]),
            gi_b: gi_region.map_or([0.0; 4], |r| [r.origin.x, r.origin.y, crate::gi::BOUNCE, crate::gi::SCREEN]),
            push: [frame.pushers.len().min(MAX_PUSHERS) as f32, 0.0, 0.0, 0.0],
            pushers: {
                let mut out = [[0.0f32; 4]; MAX_PUSHERS];
                for (k, p) in frame.pushers.iter().take(MAX_PUSHERS).enumerate() {
                    out[k] = [p.at.x, p.at.y, p.at.z, p.reach.max(0.01)];
                }
                out
            },
            pushed: {
                let mut out = [[0.0f32; 4]; MAX_PUSHERS];
                for (k, p) in frame.pushers.iter().take(MAX_PUSHERS).enumerate() {
                    out[k] = [p.strength.clamp(0.0, 1.0), 0.0, 0.0, 0.0];
                }
                out
            },
            lights: {
                let mut out = [[0.0f32; 4]; MAX_LIGHTS * 3];
                for (k, s) in l.lights.iter().take(MAX_LIGHTS).enumerate() {
                    let d = s.dir.normalize_or(Vec3::NEG_Y);
                    out[k * 3] = [s.pos.x, s.pos.y, s.pos.z, s.range.max(0.01)];
                    out[k * 3 + 1] = [d.x, d.y, d.z, s.outer.cos()];
                    out[k * 3 + 2] = [s.color.x, s.color.y, s.color.z, s.inner.cos()];
                }
                out
            },
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
        // the world maps' placements: the scene's own space first, then each map's
        let need = self.worlds.len() as u64 + 1;
        if need > self.places_cap {
            (self.places, self.places_cap, self.globals_bind, self.gi_globals_bind) = Self::make_places(device, &self.globals_layout, &self.globals, &self.gi_globals, need.next_power_of_two());
        }
        let mut places = vec![0u8; (need * PLACE_STRIDE) as usize];
        for (k, w) in self.worlds.values().enumerate() {
            let u = PlaceUniform { offset: w.place.offset.extend(0.0).to_array(), grid: [w.place.grid[0], w.place.grid[1], w.place.dim, 0.0] };
            let at = (k as u64 + 1) * PLACE_STRIDE;
            places[at as usize..at as usize + std::mem::size_of::<PlaceUniform>()].copy_from_slice(bytemuck::bytes_of(&u));
        }
        queue.write_buffer(&self.places, 0, &places);
        // each map's placement, by its slot's offset
        let slot = |k: usize| ((k as u64 + 1) * PLACE_STRIDE) as u32;

        // the indirect light: the height pass from straight above the region (the ground,
        // its cliffs, the buildings and the props, through the shadow pipelines), then the
        // field and the cascades, reading what the target last showed shining
        if let (Some(gi), Some(region), Some(target)) = (&self.gi, gi_region, &self.target) {
            let top = region.top_view_proj();
            let mut above = globals;
            above.light_view_proj = top.to_cols_array_2d();
            queue.write_buffer(&self.gi_globals, 0, bytemuck::bytes_of(&above));
            gi.prepare(queue, &region);
            let seen = Frustum::new(&top);
            let nothing = wgpu::Color { r: crate::gi::NOTHING, g: 0.0, b: 0.0, a: 1.0 };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("gi heights"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &gi.height_view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(nothing), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &gi.height_depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.height_pipeline);
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            let mut bound = WHITE;
            for (k, w) in self.worlds.values().enumerate() {
                pass.set_bind_group(0, &self.gi_globals_bind, &[slot(k)]);
                let off = w.place.offset;
                let blocking = w.layers.iter().filter(|(name, _)| matches!(name.as_str(), CLIFFS | "buildings" | "props")).flat_map(|(_, l)| l.values());
                for sq in w.tops.values().chain(blocking) {
                    if !seen.sees(sq.lo + off, sq.hi + off) {
                        continue;
                    }
                    for (key, m) in &sq.pieces {
                        if !seen.sees(m.lo + off, m.hi + off) {
                            continue;
                        }
                        if key.as_str() != bound {
                            pass.set_bind_group(1, &self.textures.get(key).unwrap_or(&self.textures[WHITE]).bind, &[]);
                            bound = key.as_str();
                        }
                        m.draw(&mut pass);
                    }
                }
            }
            drop(pass);
            let grounds: Vec<(u32, &wgpu::BindGroup)> = self.worlds.values().enumerate().map(|(k, w)| (slot(k), &w.bind)).collect();
            if let Some(bind) = &target.gi_bind {
                gi.record(encoder, &self.globals_bind, &self.empty_bind, bind, &grounds);
            }
        }

        // this frame's sprites, shapes and glows: one vertex buffer, drawn by texture
        let mut vertices: Vec<SpriteVertex> = vec![];
        self.sprite_draws.clear();
        self.blend_draws.clear();
        self.add_draws.clear();
        self.overlay_draws.clear();
        self.mark_draws.clear();
        let cam = frame.camera_pos;
        let mut sorted: Vec<&Billboard> = frame.billboards.iter().filter(|b| self.textures.contains_key(&b.texture)).collect();
        sorted.sort_by(|a, b| a.texture.cmp(&b.texture));
        for b in sorted {
            let first = vertices.len() as u32;
            let to_cam = Vec3::new(cam.x - b.pos.x, 0.0, cam.z - b.pos.z).normalize_or(Vec3::Z);
            let right = Vec3::Y.cross(to_cam).normalize();
            let x0 = b.offset.x - b.size.x / 2.0;
            let x1 = b.offset.x + b.size.x / 2.0;
            let y0 = b.offset.y;
            let y1 = b.offset.y + b.size.y;
            let p = |x: f32, y: f32| (b.pos + right * x + Vec3::Y * y).to_array();
            let [u0, v0, u1, v1] = b.uv;
            let c = b.color;
            let toon = b.toon as u32 as f32;
            let v = |pos: [f32; 3], uv: [f32; 2]| SpriteVertex { pos, uv, color: c, toon };
            let quad = [v(p(x0, y1), [u0, v0]), v(p(x0, y0), [u0, v1]), v(p(x1, y0), [u1, v1]), v(p(x0, y1), [u0, v0]), v(p(x1, y0), [u1, v1]), v(p(x1, y1), [u1, v0])];
            vertices.extend_from_slice(&quad);
            push_draw(&mut self.sprite_draws, &b.texture, first, 6);
        }
        let shapes = frame.shapes.iter().map(|s| (s, false)).chain(frame.overlays.iter().map(|s| (s, true)));
        for (s, over) in shapes {
            let first = vertices.len() as u32;
            let c = s.color;
            let n = 40;
            let at = |r: f32, a: f32, squash: f32| (s.center + Vec3::new(r * a.cos(), 0.0, r * a.sin() * squash)).to_array();
            for k in 0..n {
                let (a0, a1) = (k as f32 / n as f32 * std::f32::consts::TAU, (k + 1) as f32 / n as f32 * std::f32::consts::TAU);
                match s.kind {
                    ShapeKind::Disc { radius, squash } => {
                        vertices.push(SpriteVertex::plain(s.center.to_array(), [0.5, 0.5], c));
                        vertices.push(SpriteVertex::plain(at(radius, a0, squash), [0.5, 0.5], c));
                        vertices.push(SpriteVertex::plain(at(radius, a1, squash), [0.5, 0.5], c));
                    }
                    ShapeKind::Ring { inner, outer } => {
                        let v = |r: f32, a: f32| SpriteVertex::plain(at(r, a, 1.0), [0.5, 0.5], c);
                        vertices.extend_from_slice(&[v(inner, a0), v(outer, a0), v(outer, a1), v(inner, a0), v(outer, a1), v(inner, a1)]);
                    }
                    ShapeKind::Quad { corners } => {
                        if k == 0 {
                            let v = |p: Vec3| SpriteVertex::plain((s.center + p).to_array(), [0.5, 0.5], c);
                            vertices.extend_from_slice(&[v(corners[0]), v(corners[1]), v(corners[2]), v(corners[0]), v(corners[2]), v(corners[3])]);
                        }
                    }
                    ShapeKind::Rect { width, depth } => {
                        if k == 0 {
                            let (w, d) = (width / 2.0, depth / 2.0);
                            let v = |x: f32, z: f32| SpriteVertex::plain((s.center + Vec3::new(x, 0.0, z)).to_array(), [0.5, 0.5], c);
                            vertices.extend_from_slice(&[v(-w, -d), v(-w, d), v(w, d), v(-w, -d), v(w, d), v(w, -d)]);
                        }
                    }
                }
            }
            let count = vertices.len() as u32 - first;
            let list = if over {
                &mut self.overlay_draws
            } else if s.additive {
                &mut self.add_draws
            } else if frame.marks_through_water {
                &mut self.mark_draws
            } else {
                &mut self.blend_draws
            };
            push_draw(list, WHITE, first, count);
        }
        // glows face the camera fully
        let view = frame.view_proj;
        let inv = view.inverse();
        let cam_right = (inv * glam::Vec4::new(1.0, 0.0, 0.0, 0.0)).truncate().normalize_or(Vec3::X);
        let cam_up = (inv * glam::Vec4::new(0.0, 1.0, 0.0, 0.0)).truncate().normalize_or(Vec3::Y);
        for gl in &frame.glows {
            let first = vertices.len() as u32;
            let (r, u) = (cam_right * gl.size / 2.0, cam_up * gl.size / 2.0);
            let c = gl.color;
            let v = |p: Vec3, uv: [f32; 2]| SpriteVertex::plain(p.to_array(), uv, c);
            vertices.extend_from_slice(&[
                v(gl.pos - r + u, [0.0, 0.0]),
                v(gl.pos - r - u, [0.0, 1.0]),
                v(gl.pos + r - u, [1.0, 1.0]),
                v(gl.pos - r + u, [0.0, 0.0]),
                v(gl.pos + r - u, [1.0, 1.0]),
                v(gl.pos + r + u, [1.0, 0.0]),
            ]);
            push_draw(&mut self.add_draws, GLOW, first, 6);
        }
        for (top, bottom) in &frame.streaks {
            let first = vertices.len() as u32;
            let w = cam_right * 0.012;
            let c = [0.55, 0.65, 0.9, 0.55];
            let v = |p: Vec3| SpriteVertex::plain(p.to_array(), [0.5, 0.5], c);
            vertices.extend_from_slice(&[v(*top - w), v(*bottom - w), v(*bottom + w), v(*top - w), v(*bottom + w), v(*top + w)]);
            push_draw(&mut self.blend_draws, WHITE, first, 6);
        }
        let bytes: &[u8] = bytemuck::cast_slice(&vertices);
        let needed = (bytes.len() as u64).max(64);
        if self.sprite_buffer.as_ref().map(|(_, cap)| *cap < needed).unwrap_or(true) {
            let cap = needed.next_power_of_two();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sprites"),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.sprite_buffer = Some((buffer, cap));
        }
        let (sprite_buffer, _) = self.sprite_buffer.as_ref().unwrap();
        if !bytes.is_empty() {
            queue.write_buffer(sprite_buffer, 0, bytes);
        }
        // this frame's particles: one instance buffer, a draw a batch (whose texture is there,
        // and its mesh if it names one; batches alike one after the other, one draw: each
        // particle carries how its batch draws it), a blended batch's back to front
        self.particle_cutout_draws.clear();
        self.particle_alpha_draws.clear();
        self.particle_add_draws.clear();
        self.particle_emit_draws.clear();
        let mut particles: Vec<ParticleGpu> = vec![];
        let mut order: Vec<(f32, usize)> = vec![];
        for b in frame.particles.iter().filter(|b| !b.instances.is_empty() && self.textures.contains_key(&b.texture) && b.mesh.as_ref().is_none_or(|m| self.particle_meshes.contains_key(m))) {
            let first = particles.len() as u32;
            let batch = gpu_batch(b);
            if b.blend == ParticleBlend::Alpha {
                // the furthest first: each blended over what's behind it
                order.clear();
                order.extend(b.instances.iter().enumerate().map(|(k, p)| (Vec3::from(p.pos).distance_squared(cam), k)));
                order.sort_by(|x, y| y.0.total_cmp(&x.0));
                particles.extend(order.iter().map(|&(_, k)| ParticleGpu { particle: b.instances[k], batch }));
            } else {
                particles.extend(b.instances.iter().map(|&particle| ParticleGpu { particle, batch }));
            }
            let draws = match b.blend {
                ParticleBlend::Alpha => &mut self.particle_alpha_draws,
                ParticleBlend::Additive => &mut self.particle_add_draws,
                ParticleBlend::Cutout => &mut self.particle_cutout_draws,
            };
            let mesh = b.mesh.as_deref();
            push_particles(draws, &b.texture, mesh, first, particles.len() as u32 - first, None);
            // what glows of the see-through ones, again into what shines (the cut-out ones
            // write theirs as they're drawn)
            if b.glow > 0.0 && b.blend != ParticleBlend::Cutout {
                push_particles(&mut self.particle_emit_draws, &b.texture, mesh, first, particles.len() as u32 - first, None);
            }
        }
        // the GPU's particles: this frame's steps run into the encoder (before every pass),
        // then a draw a renderer of each emitter in sight, every slot of its copy in its pool
        // (one with nothing alive draws nothing), in the order the slots are
        if let Some(sim) = &mut self.particle_sim {
            sim.prepare(device, queue, encoder, &frame.gpu_particles, &gpu_batch);
            for e in frame.gpu_particles.iter().filter(|e| e.drawn) {
                let cap = e.cap.max(1);
                for (r, (b, _)) in e.renderers.iter().enumerate().take(GPU_DRAWS) {
                    if !self.textures.contains_key(&b.texture) || b.mesh.as_ref().is_some_and(|m| !self.particle_meshes.contains_key(m)) {
                        continue;
                    }
                    let draws = match b.blend {
                        ParticleBlend::Alpha => &mut self.particle_alpha_draws,
                        ParticleBlend::Additive => &mut self.particle_add_draws,
                        ParticleBlend::Cutout => &mut self.particle_cutout_draws,
                    };
                    let mesh = b.mesh.as_deref();
                    push_particles(draws, &b.texture, mesh, r as u32 * cap, cap, Some(e.key));
                    if b.glow > 0.0 && b.blend != ParticleBlend::Cutout {
                        push_particles(&mut self.particle_emit_draws, &b.texture, mesh, r as u32 * cap, cap, Some(e.key));
                    }
                }
            }
        }
        if !particles.is_empty() {
            let bytes: &[u8] = bytemuck::cast_slice(&particles);
            let needed = bytes.len() as u64;
            if self.particle_buffer.as_ref().map(|(_, cap)| *cap < needed).unwrap_or(true) {
                let cap = needed.next_power_of_two();
                let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some("particles"), size: cap, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                self.particle_buffer = Some((buffer, cap));
            }
            if let Some((buffer, _)) = &self.particle_buffer {
                queue.write_buffer(buffer, 0, bytes);
            }
        }
        // the skinned models' joints, each model's placed in the world, in one buffer (a
        // uniform one: a model's first BONES_WINDOW, all its window holds)
        let room = if self.bones.stored { usize::MAX } else { BONES_WINDOW };
        let mut bone_data: Vec<[[f32; 4]; 4]> = vec![];
        let mut animated: Vec<(&str, u32)> = vec![];
        for a in frame.animated.iter().filter(|a| self.skinned.contains_key(&a.key) && !a.joints.is_empty()) {
            animated.push((a.key.as_str(), (bone_data.len() * 64) as u32));
            bone_data.extend(a.joints.iter().take(room).map(|j| (a.model * *j).to_cols_array_2d()));
            while !bone_data.len().is_multiple_of(BONES_ALIGN) {
                bone_data.push(Mat4::IDENTITY.to_cols_array_2d());
            }
        }
        let bone_bytes: &[u8] = bytemuck::cast_slice(&bone_data);
        let most = frame.animated.iter().filter(|a| self.skinned.contains_key(&a.key)).map(|a| a.joints.len().min(room)).max().unwrap_or(0);
        let (cap, window) = bones_needed(bone_bytes.len() as u64, most, self.bones.cap, self.bones.window);
        if (cap, window) != (self.bones.cap, self.bones.window) {
            self.bones = Self::make_bones(device, &self.bones_layout, cap, window, self.bones.stored);
        }
        if !bone_bytes.is_empty() {
            queue.write_buffer(&self.bones.buffer, 0, bone_bytes);
        }

        // the grass's copies culled, each its level picked (on the GPU, a pass before these),
        // by the picture as it is before its pixelation: that only changes how it's drawn, not
        // how fine the grass is (picked by the pixelation's few big pixels, it went sparse)
        let unpixelated = [((screen[0] as f32 * self.quality.scale).round() as u32).max(1), ((screen[1] as f32 * self.quality.scale).round() as u32).max(1)];
        self.grass.prepare(device, queue, encoder, &frame.view_proj, unpixelated);
        self.blades.prepare(device, queue, encoder, &frame.view_proj, unpixelated);
        let (grass, grass_vertices, grass_levels) = self.grass.drawn();
        let (blades, blade_vertices, blade_templates) = self.blades.drawn();
        let mut stats = DrawStats {
            pixel: pixel.unwrap_or(1),
            grass,
            grass_vertices,
            grass_on_gpu: self.grass.culled_on_gpu(),
            grass_levels,
            blades,
            blade_vertices,
            blade_templates,
            blades_on_gpu: self.blades.culled_on_gpu(),
            ..Default::default()
        };
        let eye = Frustum::new(&frame.view_proj);
        let sun = Frustum::new(&light_view_proj);

        // the sun's shadow map
        if shadows {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            pass.set_pipeline(&self.map_shadow_pipeline);
            for m in &self.meshes {
                let Some(t) = self.textures.get(&m.sheet) else { continue };
                pass.set_bind_group(1, &t.bind, &[]);
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.count, 0, 0..1);
            }
            pass.set_bind_group(1, &self.textures[WHITE].bind, &[]);
            let mut bound = WHITE;
            // the pieces of each map's squares the sun sees (out of its sight, a square's
            // pieces all left out at once), then the scene's own
            let mut objects = vec![];
            for (k, w) in self.worlds.values().enumerate() {
                let off = w.place.offset;
                for sq in w.layers.values().flat_map(|l| l.values()) {
                    if sun.sees(sq.lo + off, sq.hi + off) {
                        objects.extend(sq.pieces.iter().map(|(key, m)| (slot(k), off, key.as_str(), m)));
                    } else {
                        stats.culled += sq.pieces.len() as u32;
                    }
                }
            }
            let own = self.extra.iter().chain(&self.fade).filter(|(key, _)| !key.starts_with(GHOST)).map(|(key, m)| (0, Vec3::ZERO, key.as_str(), m));
            let mut placed = None;
            for (at, off, key, m) in objects.into_iter().chain(own) {
                if !sun.sees(m.lo + off, m.hi + off) {
                    stats.culled += 1;
                    continue;
                }
                if placed != Some(at) {
                    pass.set_bind_group(0, &self.globals_bind, &[at]);
                    placed = Some(at);
                }
                if key != bound {
                    pass.set_bind_group(1, &self.textures.get(key).unwrap_or(&self.textures[WHITE]).bind, &[]);
                    bound = key;
                }
                m.draw(&mut pass);
                stats.shadow_draws += 1;
                stats.shadow_triangles += m.count / 3;
            }
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            self.grass.draw(&mut pass, true, &|k| &self.textures.get(k).unwrap_or(&self.textures[WHITE]).bind, &mut stats);
            pass.set_bind_group(2, &self.empty_bind, &[]);
            self.blades.draw(&mut pass, true, &mut stats);
            pass.set_pipeline(&self.sprite_shadow_pipeline);
            pass.set_vertex_buffer(0, sprite_buffer.slice(..));
            for d in &self.sprite_draws {
                pass.set_bind_group(1, &self.textures[&d.texture].bind, &[]);
                pass.draw(d.first..d.first + d.count, 0..1);
            }
            if !animated.is_empty() {
                pass.set_pipeline(&self.skinned_shadow_pipeline);
                pass.set_bind_group(2, &self.empty_bind, &[]);
                for &(key, offset) in &animated {
                    pass.set_bind_group(3, &self.bones.bind, &[offset]);
                    for (texture, m) in &self.skinned[key] {
                        pass.set_bind_group(1, &self.textures.get(texture).unwrap_or(&self.textures[WHITE]).bind, &[]);
                        m.draw(&mut pass);
                        stats.shadow_draws += 1;
                        stats.shadow_triangles += m.count / 3;
                    }
                }
            }
        }

        // the scene: what's solid, writing its look too
        let target = self.target.as_ref().unwrap();
        let sky = l.sky;
        let mut pass = self.solid_pass(encoder, target, wgpu::Color { r: sky.x as f64, g: sky.y as f64, b: sky.z as f64, a: 1.0 });
        pass.set_bind_group(0, &self.globals_bind, &[0]);
        pass.set_bind_group(2, &self.shadow_bind, &[]);
        pass.set_pipeline(&self.map_pipeline);
        for m in &self.meshes {
            let Some(t) = self.textures.get(&m.sheet) else { continue };
            let _ = m.cutout;
            pass.set_bind_group(1, &t.bind, &[]);
            pass.set_vertex_buffer(0, m.vertices.slice(..));
            pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..m.count, 0, 0..1);
        }
        if !self.worlds.is_empty() || !self.extra.is_empty() {
            // what's in sight, nearest first: what's behind is then hidden before it's shaded
            let mut seen: Vec<(f32, u32, &str, &GpuMesh, bool)> = vec![];
            let through = frame.see_through.is_some();
            // (a square out of sight: its pieces all left out at once)
            let mut items = vec![];
            for (k, w) in self.worlds.values().enumerate() {
                let (at, off) = (slot(k), w.place.offset);
                for (name, l) in w.layers.iter().filter(|(name, _)| name.as_str() != CLIFFS) {
                    let clear = through && matches!(name.as_str(), "trees" | "props");
                    for sq in l.values() {
                        if eye.sees(sq.lo + off, sq.hi + off) {
                            items.extend(sq.pieces.iter().map(|(key, m)| (at, off, key.as_str(), m, clear)));
                        } else {
                            stats.culled += sq.pieces.len() as u32;
                        }
                    }
                }
            }
            let own = self.extra.iter().map(|(key, m)| (0u32, Vec3::ZERO, key.as_str(), m, false));
            for (at, off, key, m, clear) in items.into_iter().chain(own) {
                if eye.sees(m.lo + off, m.hi + off) {
                    seen.push((((m.lo + m.hi) * 0.5 + off).distance_squared(frame.camera_pos), at, key, m, clear));
                } else {
                    stats.culled += 1;
                }
            }
            seen.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut bound: Option<&str> = None;
            let mut cutout: Option<(bool, bool)> = None;
            let mut placed: Option<u32> = None;
            for (_, at, key, m, clear) in seen {
                let cuts = key != WHITE;
                if cutout != Some((cuts, clear)) {
                    pass.set_pipeline(match (cuts, clear) {
                        (true, false) => &self.map_pipeline,
                        (false, false) => &self.opaque_pipeline,
                        (true, true) => &self.through_pipeline,
                        (false, true) => &self.opaque_through_pipeline,
                    });
                    cutout = Some((cuts, clear));
                }
                if placed != Some(at) {
                    pass.set_bind_group(0, &self.globals_bind, &[at]);
                    placed = Some(at);
                }
                if bound != Some(key) {
                    pass.set_bind_group(1, &self.textures.get(key).unwrap_or(&self.textures[WHITE]).bind, &[]);
                    bound = Some(key);
                }
                m.draw(&mut pass);
                stats.draws += 1;
                stats.triangles += m.count / 3;
            }
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            // the skinned models, in their poses
            if !animated.is_empty() {
                pass.set_pipeline(&self.skinned_pipeline);
                for &(key, offset) in &animated {
                    pass.set_bind_group(3, &self.bones.bind, &[offset]);
                    for (texture, m) in &self.skinned[key] {
                        pass.set_bind_group(1, &self.textures.get(texture).unwrap_or(&self.textures[WHITE]).bind, &[]);
                        m.draw(&mut pass);
                        stats.draws += 1;
                        stats.triangles += m.count / 3;
                    }
                }
            }
            // the grass's copies and the meadows' blades (in the scene's space: its own
            // placement), over the ground
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            self.grass.draw(&mut pass, false, &|k| &self.textures.get(k).unwrap_or(&self.textures[WHITE]).bind, &mut stats);
            self.blades.draw(&mut pass, false, &mut stats);
            // the water's surface where it's solid (a water cell right at it), before the
            // ground: what's under it goes unshaded. Over a deeper floor it's see-through:
            // drawn over it in the see-through pass
            // (none while an editor thins it: see-through all over, `at_surface`)
            if self.water_opacity >= WATER_FULL {
                pass.set_pipeline(if self.cutting { &self.water_cut_pipeline } else { &self.water_pipeline });
                self.draw_water(&mut pass, &eye, &slot, &mut stats);
            }
            // the ground last, its cliffs too: what stands on it hides most of it, and its
            // shader is the costliest (cut over a walker under it only when there is one)
            pass.set_pipeline(if self.cutting { &self.ground_cut_pipeline } else { &self.ground_pipeline });
            for (k, w) in self.worlds.values().enumerate() {
                pass.set_bind_group(0, &self.globals_bind, &[slot(k)]);
                pass.set_bind_group(1, &w.bind, &[]);
                let off = w.place.offset;
                let cliffs = w.layers.get(CLIFFS).into_iter().flat_map(|l| l.values());
                for sq in w.tops.values().chain(cliffs) {
                    if !eye.sees(sq.lo + off, sq.hi + off) {
                        stats.culled += sq.pieces.len() as u32;
                        continue;
                    }
                    for (_, m) in &sq.pieces {
                        if !eye.sees(m.lo + off, m.hi + off) {
                            stats.culled += 1;
                            continue;
                        }
                        m.draw(&mut pass);
                        stats.draws += 1;
                        stats.triangles += m.count / 3;
                    }
                }
            }
            pass.set_bind_group(0, &self.globals_bind, &[0]);
        }
        if !self.sprite_draws.is_empty() {
            pass.set_vertex_buffer(0, sprite_buffer.slice(..));
            pass.set_pipeline(&self.sprite_pipeline);
            for d in &self.sprite_draws {
                pass.set_bind_group(1, &self.textures[&d.texture].bind, &[]);
                pass.draw(d.first..d.first + d.count, 0..1);
                stats.draws += 1;
                stats.triangles += d.count / 3;
            }
        }
        // the cut-out particles, solid as the billboards
        self.draw_particles(&mut pass, &self.particle_cutout, &self.particle_cutout_draws, &mut stats);
        drop(pass);
        // then what's see-through, over it (the particles reading the looks just written)
        let shining = !self.particle_emit_draws.is_empty();
        let mut pass = Self::clear_pass(encoder, target, shining);
        pass.set_bind_group(0, &self.globals_bind, &[0]);
        pass.set_bind_group(2, &self.shadow_bind, &[]);
        pass.set_bind_group(3, &target.particle_looks, &[]);
        // an editor's marks, before the water: hidden by what's solid in front of them (the
        // water over a deeper floor isn't, yet), then seen through the water as its floor is
        if !self.mark_draws.is_empty() {
            pass.set_vertex_buffer(0, sprite_buffer.slice(..));
            pass.set_pipeline(&self.blend_pipeline);
            for d in &self.mark_draws {
                pass.set_bind_group(1, &self.textures[&d.texture].bind, &[]);
                pass.draw(d.first..d.first + d.count, 0..1);
                stats.draws += 1;
                stats.triangles += d.count / 3;
            }
        }
        // the water over a floor deeper than its surface, see-through: what it lets through of
        // what's under it (multiplied in), then its own light (added on); none at all while an
        // editor hides it
        if !self.worlds.is_empty() && self.water_opacity > WATER_NONE {
            let (through, light) = if self.cutting { (&self.water_absorb_cut_pipeline, &self.water_add_cut_pipeline) } else { (&self.water_absorb_pipeline, &self.water_add_pipeline) };
            // (moved by its waves: its nearest surface's depth first)
            if self.waves >= 4 {
                pass.set_pipeline(if self.cutting { &self.water_depth_cut_pipeline } else { &self.water_depth_pipeline });
                self.draw_water(&mut pass, &eye, &slot, &mut stats);
            }
            for pipeline in [through, light] {
                pass.set_pipeline(pipeline);
                self.draw_water(&mut pass, &eye, &slot, &mut stats);
            }
            pass.set_bind_group(0, &self.globals_bind, &[0]);
        }
        // what fades: its nearest surfaces' depth first, then each pixel blended once
        if !self.fade.is_empty() {
            for (blend, pipeline) in [(false, &self.fade_depth_pipeline), (true, &self.fade_pipeline)] {
                pass.set_pipeline(pipeline);
                for (key, m) in &self.fade {
                    pass.set_bind_group(1, &self.textures.get(fade_texture(key)).unwrap_or(&self.textures[WHITE]).bind, &[]);
                    m.draw(&mut pass);
                    if blend {
                        stats.draws += 1;
                        stats.triangles += m.count / 3;
                    }
                }
            }
        }
        let sprites = |pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline, draws: &[DrawCall], stats: &mut DrawStats| {
            if draws.is_empty() {
                return;
            }
            pass.set_vertex_buffer(0, sprite_buffer.slice(..));
            pass.set_pipeline(pipeline);
            for d in draws {
                pass.set_bind_group(1, &self.textures[&d.texture].bind, &[]);
                pass.draw(d.first..d.first + d.count, 0..1);
                stats.draws += 1;
                stats.triangles += d.count / 3;
            }
        };
        sprites(&mut pass, &self.blend_pipeline, &self.blend_draws, &mut stats);
        sprites(&mut pass, &self.add_pipeline, &self.add_draws, &mut stats);
        // the particles over them: the blended batches (each back to front), then the added ones
        self.draw_particles(&mut pass, &self.particle_alpha, &self.particle_alpha_draws, &mut stats);
        self.draw_particles(&mut pass, &self.particle_add, &self.particle_add_draws, &mut stats);
        // what's over everything last
        sprites(&mut pass, &self.overlay_pipeline, &self.overlay_draws, &mut stats);
        drop(pass);
        // what glows of the see-through particles, added into what shines: the bloom blooms
        // it whatever the threshold, and the indirect light's screen term reads it next frame.
        // A pass of its own (both attachments loaded) rather than a second target on every
        // pipeline of the see-through pass, which then wouldn't change at all
        if shining {
            let mut pass = Self::emit_pass(encoder, target);
            pass.set_bind_group(0, &self.globals_bind, &[0]);
            pass.set_bind_group(2, &self.shadow_bind, &[]);
            pass.set_bind_group(3, &target.particle_looks, &[]);
            self.draw_particles(&mut pass, &self.particle_emit, &self.particle_emit_draws, &mut stats);
        }
        // the bloom: what shines (and what's too bright) at half size, halved down the
        // chain, then doubled back up, each level added onto the finer one
        if frame.radiance.bloom > 0.0 {
            let n = target.bloom_views.len();
            let draw = |encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, bind: &wgpu::BindGroup, into: &wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>| {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("bloom"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: into, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load, store: wgpu::StoreOp::Store } })],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.globals_bind, &[0]);
                pass.set_bind_group(1, bind, &[]);
                pass.draw(0..3, 0..1);
            };
            let clear = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
            draw(encoder, &self.bloom_first_pipeline, &target.bloom_first_bind, &target.bloom_views[0], clear);
            for k in 1..n {
                draw(encoder, &self.bloom_down_pipeline, &target.bloom_binds[k - 1], &target.bloom_views[k], clear);
            }
            for k in (0..n - 1).rev() {
                draw(encoder, &self.bloom_up_pipeline, &target.bloom_binds[k + 1], &target.bloom_views[k], wgpu::LoadOp::Load);
            }
        }
        // the frosted glass: the finished picture small, blurred across, then down
        if let (true, Some(frost)) = (frame.frost, &self.frost) {
            let draw = |encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, bind: &wgpu::BindGroup, into: &wgpu::TextureView| {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("frost"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: into, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &self.globals_bind, &[0]);
                pass.set_bind_group(1, bind, &[]);
                pass.draw(0..3, 0..1);
            };
            draw(encoder, &self.frost_pipeline, &target.post_bind, &frost.views[0]);
            draw(encoder, &self.frost_x_pipeline, &frost.binds[0], &frost.views[1]);
            draw(encoder, &self.frost_y_pipeline, &frost.binds[1], &frost.views[0]);
        }
        self.stats = stats;
    }

    /// Draws the scene (prepared by `prepare`) into the host's pass, with the ink lines.
    pub fn paint(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(target) = &self.target else { return };
        pass.set_pipeline(&self.blit_pipeline);
        pass.set_bind_group(0, &self.globals_bind, &[0]);
        pass.set_bind_group(1, &target.post_bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Draws every world's water surface the eye sees with the pipeline set (`slot`: a world's
    /// placement in the globals).
    fn draw_water(&self, pass: &mut wgpu::RenderPass<'_>, eye: &Frustum, slot: &dyn Fn(usize) -> u32, stats: &mut DrawStats) {
        for (k, w) in self.worlds.values().enumerate() {
            pass.set_bind_group(0, &self.globals_bind, &[slot(k)]);
            pass.set_bind_group(1, &w.bind, &[]);
            let off = w.place.offset;
            for sq in w.water_surface.values() {
                if !eye.sees(sq.lo + off, sq.hi + off) {
                    stats.culled += sq.pieces.len() as u32;
                    continue;
                }
                for (_, m) in &sq.pieces {
                    if !eye.sees(m.lo + off, m.hi + off) {
                        stats.culled += 1;
                        continue;
                    }
                    m.draw(pass);
                    stats.draws += 1;
                    stats.triangles += m.count / 3;
                }
            }
        }
    }

    /// Draws particle batches (`prepare`'s, each a run of this frame's particles) with
    /// `pipelines`: a copy of the unit quad a particle (or of its batch's mesh, with the mesh's
    /// pipeline), its batch's texture bound.
    fn draw_particles(&self, pass: &mut wgpu::RenderPass<'_>, pipelines: &ParticlePipelines, draws: &[ParticleDraw], stats: &mut DrawStats) {
        // which pipeline is set: the quad's (true) or a mesh's
        let mut quad = None;
        for d in draws {
            // the CPU's instances, or a GPU emitter's pool's
            let buffer = match d.source {
                None => self.particle_buffer.as_ref().map(|(b, _)| b),
                Some(key) => self.particle_sim.as_ref().and_then(|s| s.instances(key)),
            };
            let Some(buffer) = buffer else { continue };
            let mesh = match &d.mesh {
                Some(key) => match self.particle_meshes.get(key) {
                    Some(m) => Some(m),
                    None => continue,
                },
                None => None,
            };
            if quad != Some(mesh.is_none()) {
                pass.set_pipeline(if mesh.is_none() { &pipelines.quad } else { &pipelines.mesh });
                quad = Some(mesh.is_none());
            }
            pass.set_bind_group(1, &self.textures[&d.texture].bind, &[]);
            let at = d.first as u64 * PARTICLE_BYTES;
            pass.set_vertex_buffer(1, buffer.slice(at..at + d.count as u64 * PARTICLE_BYTES));
            match mesh {
                Some(m) => {
                    pass.set_vertex_buffer(0, m.vertices.slice(..));
                    pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..m.count, 0, 0..d.count);
                    stats.triangles += d.count * (m.count / 3);
                }
                None => {
                    pass.set_vertex_buffer(0, self.particle_quad.slice(..));
                    pass.draw(0..PARTICLE_QUAD.len() as u32, 0..d.count);
                    stats.triangles += d.count * 2;
                }
            }
            stats.draws += 1;
        }
    }

    /// The pass for what's solid: colour (cleared to `sky`), looks and what shines (cleared
    /// to nothing), the depth kept for the see-through pass.
    fn solid_pass<'e>(&self, encoder: &'e mut wgpu::CommandEncoder, target: &Target, sky: wgpu::Color) -> wgpu::RenderPass<'e> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("scene"),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment { view: &target.color_view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(sky), store: wgpu::StoreOp::Store } }),
                Some(wgpu::RenderPassColorAttachment { view: &target.look_view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } }),
                Some(wgpu::RenderPassColorAttachment { view: &target.emit_view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        })
    }

    /// The pass for what's see-through, over the solid one's colour and depth.
    fn clear_pass<'e>(encoder: &'e mut wgpu::CommandEncoder, target: &Target, keep_depth: bool) -> wgpu::RenderPass<'e> {
        Self::over_pass(encoder, "see-through", &target.color_view, &target.depth_view, keep_depth)
    }

    /// The pass for what glows of the see-through particles: what shines (the solid pass's),
    /// added onto, the depth as the see-through pass left it, read only.
    fn emit_pass<'e>(encoder: &'e mut wgpu::CommandEncoder, target: &Target) -> wgpu::RenderPass<'e> {
        Self::over_pass(encoder, "particles shining", &target.emit_view, &target.depth_view, false)
    }

    /// A pass drawing over `view` (kept as it is), against the depth (kept after it only when
    /// `keep_depth`: a pass after it reads it).
    fn over_pass<'e>(encoder: &'e mut wgpu::CommandEncoder, label: &str, view: &wgpu::TextureView, depth: &wgpu::TextureView, keep_depth: bool) -> wgpu::RenderPass<'e> {
        let store = if keep_depth { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard };
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store }), stencil_ops: None }),
            ..Default::default()
        })
    }

    fn make_target(&self, device: &wgpu::Device, size: [u32; 2]) -> Target {
        let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene colour"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let looks = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene looks"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: LOOK,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let emit = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("scene shining"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: EMIT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        // the bloom's chain: half the picture's size, halved again down to a few texels, a
        // texture a level (not one texture's mips: WebGL 2's views of one mip don't read
        // as that mip, and the chain smeared the glow across the whole picture)
        let half = [size[0].div_ceil(2).max(1), size[1].div_ceil(2).max(1)];
        let mips = BLOOM_MIPS.min(half[0].min(half[1]).ilog2() + 1).max(1);
        let bloom_views: Vec<wgpu::TextureView> = (0..mips)
            .map(|k| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("bloom"),
                        size: wgpu::Extent3d { width: (half[0] >> k).max(1), height: (half[1] >> k).max(1), depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: EMIT,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            })
            .collect();
        let bloom_binds = bloom_views
            .iter()
            .map(|v| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bloom"),
                    layout: &self.frost_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.linear) }],
                })
            })
            .collect();
        let color_view = color.create_view(&Default::default());
        let look_view = looks.create_view(&Default::default());
        let emit_view = emit.create_view(&Default::default());
        let post_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout: &self.post_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color_view) },
                // at a lower resolution, smoothed on the way up
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(if self.quality.scale < 1.0 { &self.linear } else { &self.nearest }) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&look_view) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&bloom_views[0]) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::Sampler(&self.linear) },
            ],
        });
        let bloom_first_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bloom first"),
            layout: &self.bloom_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.linear) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&emit_view) },
            ],
        });
        let gi_bind = self.gi.as_ref().map(|gi| gi.target_bind(device, &emit_view, &look_view));
        let particle_looks = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle looks"),
            layout: &self.particle_looks_layout,
            entries: &[wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&look_view) }],
        });
        Target { size, color_view, look_view, emit_view, depth_view: depth.create_view(&Default::default()), post_bind, bloom_first_bind, bloom_views, bloom_binds, gi_bind, particle_looks }
    }
}

/// What the shader needs to read the shadow map without acne and without detaching shadows
/// from what casts them: how far to move a surface along its normal before looking it up
/// (1.5 shadow texels, in the world), a small depth margin (half a texel, in the light's
/// depth), and a texel in uv. Both in world units, so the same at any zoom: a fixed margin
/// in the light's depth was a fraction of its whole range, up to a world unit on big views,
/// and every shadow started that far from its caster.
fn shadow_params(light_view_proj: &Mat4, size: u32) -> [f32; 4] {
    // an orthographic light: its first rows' lengths are its scales (2 / width, 1 / depth)
    let m = light_view_proj;
    let row = |i: usize| m.row(i).truncate().length();
    let texel = 2.0 / row(0).max(1e-6) / size as f32;
    [texel * 1.5, texel * 0.5 * row(2), 1.0 / size as f32, 0.0]
}

/// The sun's view moved by less than a texel so the world lies on the shadow map's texel
/// grid wherever the camera is: the shadows' edges stay still when it moves.
fn on_texels(light_view_proj: &Mat4, size: u32) -> Mat4 {
    let o = *light_view_proj * Vec4::W;
    let texel = 2.0 / size as f32;
    let snap = |v: f32| (v / texel).round() * texel - v;
    Mat4::from_translation(Vec3::new(snap(o.x), snap(o.y), 0.0)) * *light_view_proj
}

fn push_draw(draws: &mut Vec<DrawCall>, texture: &str, first: u32, count: u32) {
    if let Some(last) = draws.last_mut() {
        if last.texture == texture && last.first + last.count == first {
            last.count += count;
            return;
        }
    }
    draws.push(DrawCall { texture: texture.to_string(), first, count });
}

/// As `push_draw`, for particles: onto the last run when this one follows it in the same
/// buffer with the same texture and mesh.
fn push_particles(draws: &mut Vec<ParticleDraw>, texture: &str, mesh: Option<&str>, first: u32, count: u32, source: Option<u64>) {
    if let Some(last) = draws.last_mut() {
        if last.texture == texture && last.mesh.as_deref() == mesh && last.source == source && last.first + last.count == first {
            last.count += count;
            return;
        }
    }
    draws.push(ParticleDraw { texture: texture.to_string(), mesh: mesh.map(str::to_string), first, count, source });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A future that's ready at once (wgpu's are, on the desktop) run to its end.
    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            std::thread::yield_now();
        }
    }

    /// A GPU test's turn, held from its start (taken before its devices, let go after them):
    /// the tests take turns, a device made while another test's were at work or being torn
    /// down having hung the driver (Vulkan's, now and then).
    fn turn() -> std::sync::MutexGuard<'static, ()> {
        static TURNS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TURNS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A device on the GPU there is, if it does all WebGPU does (vertex shaders reading
    /// storage buffers: the skinned models' joints, the blades from the culling's lists); none
    /// on a machine without (CI's).
    fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
        let adapter = block_on(wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        if !adapter.get_downlevel_capabilities().is_webgpu_compliant() {
            return None;
        }
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// A device on the GPU there is, held to what the game gets in a browser on WebGL 2 (the
    /// limits eframe asks for there): no storage buffers, uniform blocks of 16 KB.
    fn webgl_limits() -> Option<(wgpu::Device, wgpu::Queue)> {
        let adapter = block_on(wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        let required_limits = wgpu::Limits { max_texture_dimension_2d: 8192, ..wgpu::Limits::downlevel_webgl2_defaults() };
        block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits, ..Default::default() })).ok()
    }

    /// A device on OpenGL (as WebGL 2 is, through ANGLE or the driver), where this machine has one.
    fn gl() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::GL, ..wgpu::InstanceDescriptor::new_without_display_handle() });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() })).ok()
    }

    /// A grey floor round the origin, 8 cells a side, in the scene's own space: a world's to
    /// draw, the skinned models with it.
    fn floor(r: &mut SceneRenderer, device: &wgpu::Device) {
        let corner = |x: f32, z: f32| MapVertex { pos: [x, -0.01, z], normal: [0.0, 1.0, 0.0], uv: [0.5, 0.5], color: [0.5, 0.5, 0.5, 1.0], toon: 0.0, wind: [0; 4] };
        r.set_world_extra(device, &[(WHITE.to_string(), vec![corner(-4.0, -4.0), corner(4.0, -4.0), corner(4.0, 4.0), corner(-4.0, 4.0)], vec![0, 1, 2, 0, 2, 3])]);
    }

    /// A frame of nothing but `animated`, from a camera looking down at the origin.
    fn frame_of(animated: Vec<Animated>) -> Frame {
        let light = Lighting {
            sun_dir: Vec3::new(0.3, 1.0, 0.2),
            sun: Vec3::ONE,
            ambient: Vec3::splat(0.3),
            hemi_sky: Vec3::splat(0.2),
            hemi_ground: Vec3::splat(0.1),
            sky: Vec3::new(0.5, 0.7, 0.9),
            fog_near: 50.0,
            fog_far: 100.0,
            light_view_proj: Mat4::orthographic_rh(-10.0, 10.0, -10.0, 10.0, -20.0, 20.0) * Mat4::look_at_rh(Vec3::new(3.0, 10.0, 2.0), Vec3::ZERO, Vec3::Y),
            lights: vec![],
            tint: Vec3::ONE,
        };
        Frame {
            view_proj: Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0) * Mat4::look_at_rh(Vec3::new(0.0, 5.0, 5.0), Vec3::ZERO, Vec3::Y),
            camera_pos: Vec3::new(0.0, 5.0, 5.0),
            light,
            shadows: true,
            billboards: vec![],
            shapes: vec![],
            glows: vec![],
            particles: vec![],
            gpu_particles: vec![],
            animated,
            streaks: vec![],
            time: 0.0,
            grid: false,
            focus: None,
            dim: 0.0,
            overlays: vec![],
            marks_through_water: false,
            water_opacity: 1.0,
            toon: Toon::default(),
            retro: Retro::default(),
            frost: false,
            wind: Wind { way: Vec2::new(1.0, 0.0), strength: 0.6, gusts: 0.5 },
            see_through: None,
            ceiling: None,
            pushers: vec![],
            radiance: Radiance::default(),
        }
    }

    /// The scene's shader holds with no GPU (the tests that build a renderer need one), the
    /// water's surface with its own entry points, its depth's constants the same as `shore`'s.
    #[test]
    fn the_scene_shader_holds_and_draws_the_water() {
        let module = naga::front::wgsl::parse_str(SHADER).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty()).validate(&module).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
        for name in ["vs_water", "fs_ground", "fs_ground_cut", "fs_water", "fs_water_cut", "fs_water_depth", "fs_water_depth_cut", "fs_water_absorb", "fs_water_add", "fs_water_absorb_cut", "fs_water_add_cut"] {
            assert!(module.entry_points.iter().any(|e| e.name == name), "{name}");
        }
        for (name, value) in [("FLOOR_FULL", crate::shore::FLOOR_FULL), ("FLOOR_GONE", crate::shore::FLOOR_GONE), ("DEEP_FULL", crate::shore::DEEP_FULL), ("SURFACE_DEPTH", crate::shore::SURFACE_DEPTH), ("BAND_SOFT", crate::shore::BAND_SOFT), ("BANDED", crate::shore::BANDED), ("CAUSTIC_LIGHT", crate::shore::CAUSTIC_LIGHT), ("CAUSTIC_CELL", crate::shore::CAUSTIC_CELL), ("STROKES", crate::shore::STROKES), ("SWASH_INLAND", crate::shore::SWASH_INLAND), ("SWASH_SEA", crate::shore::SWASH_SEA), ("BACKWASH", crate::shore::BACKWASH), ("SEA_K_OPEN", crate::shore::SEA_K_OPEN), ("SEA_K_SHORE", crate::shore::SEA_K_SHORE), ("SEA_SHOAL", crate::shore::SEA_SHOAL), ("SHORE_STEEP", crate::shore::SHORE_STEEP), ("SWELL_STEEP", crate::shore::SWELL_STEEP), ("CHOP", crate::shore::CHOP), ("SWASH_SETS", crate::shore::SWASH_SETS), ("SET_REACH", crate::shore::SET_REACH), ("DAMP", crate::shore::DAMP), ("DRY_TIME", crate::shore::DRY_TIME), ("GLASS_BAND", crate::shore::GLASS_BAND), ("GLASSY", crate::shore::GLASSY), ("SEA_H", crate::shore::SEA_H), ("SEA_L", crate::shore::SEA_L), ("BREAK_INDEX", crate::shore::BREAK_INDEX), ("SURF_SLOPE", crate::shore::SURF_SLOPE), ("WATER_ETA", crate::shore::WATER_ETA), ("CAUSTIC_W", crate::shore::CAUSTIC_W), ("CAUSTIC_LINES", crate::shore::CAUSTIC_LINES), ("CAUSTIC_ROUGH", crate::shore::CAUSTIC_ROUGH), ("WATER_AMP", crate::shore::WATER_AMP), ("WATER_RISE", crate::shore::WATER_RISE), ("WAVE_DEEP", crate::shore::WAVE_DEEP), ("WAVE_HEAVE", crate::shore::WAVE_HEAVE), ("WAVE_NEAR", crate::shore::WAVE_NEAR), ("WAVE_LIGHT", crate::shore::WAVE_LIGHT), ("WAVE_FAR", crate::shore::WAVE_FAR)] {
            assert!(SHADER.contains(&format!("const {name}: f32 = {value:?};")), "{name} = {value:?} in the shader too");
        }
        for (name, [r, g, b]) in [("ABSORB", crate::shore::ABSORB), ("DEEP_TINT", crate::shore::DEEP_TINT)] {
            let line = format!("const {name}: vec3<f32> = vec3<f32>({r:?}, {g:?}, {b:?});");
            assert!(SHADER.contains(&line), "{line} in the shader too");
        }
        assert!(SHADER.contains("let path = depth / max(down, 0.5);") && SHADER.contains("return exp(-ABSORB * path) * floor_seen(depth);"), "the shader's absorb as shore's");
        assert!(SHADER.contains("return max(SURFACE_DEPTH, 2.0 * under);"), "the shader's surface_depth as shore's");
        // a water cell at its surface: seen through the water as deep as its solid part shows
        // it, and solid only off its floor's bevel (no fake floor painted over a drawn one)
        assert!(SHADER.contains(&format!("const BEVEL: f32 = {:?};", crate::shore::BEVEL)), "BEVEL in the shader too");
        assert!(SHADER.contains("depth = max(depth, surface_depth(depth_under(hit.xz - place.offset.xz, rest)));"), "the shader's shallow_depth as shore's, at the surface's rest");
        // the water's surface moved by the sea's wave in `vs_water` (`waves:4`; as `shore::vertex_wave`
        // has it, within the room baked in its vertex, `world::mesh::wave_room`), every
        // test of it against its floor at its rest
        for line in [
            "let wave = vertex_wave(rest, v.wind.x * WATER_RISE);",
            "pos.y = pos.y + clamp(wave.x, -WATER_RISE, WATER_RISE);",
            "if (room <= 0.0 || near <= 0.0 || g.wind_c.w < 3.5) {",
            "let out = sh.d + shore_wobble(pg);",
            "let d = min(out, -WAVE_HEAVE);",
            "let h = depth_under(p, rest.y) * g.world.z;",
            "let a = min(WATER_AMP * swell(land) / 0.75 * pow(clamp(WAVE_DEEP / max(h, 0.01), 1.0, 2.0), 0.25), 0.5 * BREAK_INDEX * h);",
            "let amp = min(a, room) * near * mouth_swell(mouth_at(p));",
            "return select(1.0, clamp((m.s - 0.5) * 2.0, 0.0, 1.0), in_mouth(m));",
            "return m.s > 0.0 && m.s < 1.0 && m.inland >= 0 && m.sea >= 0;",
            "let ph = (sea_phase(d) - g.world.w * 0.38 + swirl.x * 0.8) * TAU;",
            "return vec3<f32>(amp * sin(ph), run * (amp * cos(ph) * TAU));",
            "o.light_pos = g.light_view_proj * vec4<f32>(pos + v.normal * g.shadow.x, 1.0);",
            "let on_top = top < rest - 0.001 * lh && (",
            "shallow = water_kind(face.x) > 0 && face_top >= rest - 0.01 * lh;",
            "place.offset.y + f32(own.y) * lh >= i.rest.y - 0.01 * lh",
            "let floor = floor_through(i.world, i.rest.y);",
        ] {
            assert!(SHADER.contains(line), "the water's surface at rest for its tests: {line}");
        }
        assert!(!SHADER.contains("depth_under(p, i.world.y)"), "the depth under the water at its rest, not where its waves move it");
        // what a swimmer bobs with (`shore::SeaField::surface_wave`): the same field, floor,
        // swell, phase and noise, line for line
        for line in [
            "let land = select(g.wind.xy, sh.land, dot(sh.land, sh.land) > 0.5);",
            "return 0.75 * (1.0 + 0.65 * g.wind.z * dot(g.wind.xy, land));",
            "return sea_phase(d) - g.world.w * 0.38 + fbm(pg * 0.22) * 0.8;",
            "return (noise(p) * 0.5 + noise(p * 2.03 + 17.1) * 0.25 + noise(p * 4.1 + 31.7) * 0.125) / 0.875;",
            "return w + (noise(pg * MEANDER_CELL + 3.7) * 2.0 - 1.0) * MEANDER;",
            "s.land = select(vec2<f32>(0.0, 0.0), v.gb / max(length(v.gb), 0.0001), length(v.gb) > 0.05);",
            "d[k] = select(max((y - place.offset.y) / lh - f32(c.y), 0.0), DEEP_FULL, c.y == ABYSS_LEVEL);",
            "let t = textureLoad(cells, clamp(c + vec2<i32>(1, 1), vec2<i32>(0, 0), size - vec2<i32>(1, 1)), 0);",
        ] {
            assert!(SHADER.contains(line), "the vertex wave as shore's SeaField has it: {line}");
        }
        // its slope (`shore::SeaField::surface_slope`): the water's normal the moved
        // surface's, so its light, the sky it mirrors and the sun's streak go with the wave
        // drawn (`shore::lifted`)
        for line in [
            "let swirl = fbm_d(pg * 0.22);",
            "let to_land = select(vec2<f32>(0.0), sh.land, dot(sh.land, sh.land) > 0.5);",
            "let meander = noise_d(pg * MEANDER_CELL + 3.7).yz * (2.0 * MEANDER * MEANDER_CELL);",
            "let run = select(vec2<f32>(0.0), (to_land + meander) * sea_k(-d), out < -WAVE_HEAVE) + swirl.yz * (0.8 * 0.22);",
            "return vec3<f32>(mix(mix(a, b, u.x), mix(c, d, u.x), u.y), du * vec2<f32>(b - a + k * u.y, c - a + k * u.x));",
            "return (noise_d(p) * 0.5 + noise_d(p * 2.03 + 17.1) * vec3<f32>(0.25, 0.5075, 0.5075) + noise_d(p * 4.1 + 31.7) * vec3<f32>(0.125, 0.5125, 0.5125)) / 0.875;",
            "o.lift = wave.yz;",
            "@location(7) lift: vec2<f32>,",
            "sn = lifted(n, lift * WAVE_LIGHT);",
            "let streak = sun_streak(dot(sn, normalize(g.sun_dir.xyz + v)), g.wind.z);",
            "let m = mirrored(i, gr, i.lift);",
            "return normalize(vec3<f32>(n.x / n.y - lift.x, 1.0, n.z / n.y - lift.y));",
        ] {
            assert!(SHADER.contains(line), "the moved surface's slope as shore's: {line}");
        }
        for (name, v) in [("WATER_AMP", crate::shore::WATER_AMP), ("WATER_RISE", crate::shore::WATER_RISE), ("WAVE_DEEP", crate::shore::WAVE_DEEP), ("WAVE_HEAVE", crate::shore::WAVE_HEAVE), ("WAVE_NEAR", crate::shore::WAVE_NEAR), ("WAVE_FAR", crate::shore::WAVE_FAR), ("MEANDER", crate::shore::MEANDER), ("MEANDER_CELL", crate::shore::MEANDER_CELL)] {
            assert!(SHADER.contains(&format!("const {name}: f32 = {v:?};")), "{name} as shore's");
        }
        assert!(SHADER.contains("let cuts = across & !(low.xxyy | low.zwzw);") && SHADER.contains("&& !over_bevel(cell, "), "the shader's over_bevel as shore's, the surface see-through over it");
        assert!(!SHADER.contains("RIM_OPEN") && !SHADER.contains("seen.x < 0.0"), "no fake floor painted down a face at the surface");
        let [a, b, c, d] = crate::shore::DEPTH_BANDS;
        let bands = format!("const DEPTH_BANDS: vec4<f32> = vec4<f32>({a:?}, {b:?}, {c:?}, {d:?});");
        assert!(SHADER.contains(&bands), "{bands} in the shader too");
        assert!(SHADER.contains("let x = depth + clamp(wobble, -0.24, 0.24) * 1.5;") && SHADER.contains("return mix(depth, banded, BANDED);"), "the shader's painted_depth as shore's");
        assert!(SHADER.contains("col = col * mix(vec3<f32>(1.0), DEEP_TINT, deep);"), "the deep body tinted each channel, as shore's tests take it");
        assert!(SHADER.contains("let k = 1.0 - smoothstep(1.0, FLOOR_GONE, depth);") && SHADER.contains("return smoothstep(0.6, 1.0, s.r / max(s.b, 0.0001));"), "the shader's caustic_fade and daylight as shore's");
        for line in ["let shore_d = depth + shore_wobble(pg);", "let ph = u * STROKES - g.wind_c.x + fbm(vec2<f32>(u * 0.3, v * 0.5)) * 1.6;", "let ph_shore = -shore_d * STROKES - g.wind_c.x + fbm(pg * 0.35 + 5.3) * 1.2;", "let w = (noise(pg * 1.7) - 0.5) * 0.36 + (noise(pg * 4.3 + 9.1) - 0.5) * 0.12;"] {
            assert!(SHADER.contains(line), "the inland ripples' phases as shore's tests take them: {line}");
        }
        for line in ["return smoothstep(0.0, 0.3, cycle) * (1.0 - smoothstep(0.3, 1.0, cycle));", "return 0.38 + min(1.2 * onshore(land), 0.5);", "let back = smoothstep(0.45, 0.75, cycle) * (1.0 - smoothstep(0.8, 1.0, cycle));", "return mix(reach * swash_up(cycle), -BACKWASH, back);", "let cycle = swash_cycle(pg, SWASH_INLAND);"] {
            assert!(SHADER.contains(line), "the swash and the shore's foam as shore's tests take them: {line}");
        }
        assert!(!SHADER.contains("g.wind_c.y"), "no shore foam on the wind's quick laps");
        // the waves bigger under a gust, never faster: the sea's phase never sees it, the factor
        // exactly 1 in a steady wind (`gust_at` 1), the shore's wash as it was
        assert!(SHADER.contains("return 1.0 + 0.7 * (gust - 1.0);") && SHADER.contains("let gust = gust_swell(gust_at(pg));"), "the sea's gust");
        assert!(SHADER.contains("let ph = shore_phase(pg, d);") && SHADER.contains("return sea_phase(d) - g.world.w * 0.38 + fbm(pg * 0.22) * 0.8;") && SHADER.contains("let sea = sea_phase(d);"), "the sea's phase, no gust in it");
        // the sea's swash on its waves, their reach and their breaking as shore's
        for line in [
            "return (0.25 - shore_phase(pg, 0.0)) / 2.0;",
            "return SEA_H * size / 0.75;",
            "return clamp(0.55 * sqrt(sea_height(size) * SEA_L), 0.45, 1.3);",
            "let h = max(min(floor, SURF_SLOPE * dist), 0.001);",
            "return smoothstep(1.0, 3.0, sea_height(size) / (BREAK_INDEX * h));",
            "breaking = breaking_at(depth, floor, strong) * strong * gust;",
            "return sea_reach(swell(land));",
        ] {
            assert!(SHADER.contains(line), "the sea's swash and breaking as shore's: {line}");
        }
        // the caustics through the waves summed as shore's
        for line in [
            "let a = (WATER_ETA * c - ct) / -ct;",
            "let q = WATER_ETA * (WATER_ETA - WATER_ETA * WATER_ETA * c / ct) / (ct * ct);",
            "return vec4<f32>(a + q * s.x * s.x, q * s.x * s.z, q * s.z * s.x, a + q * s.z * s.z);",
            "let jxx = 1.0 + dc * (m.x * w.hxx + m.y * w.hxz);",
            "let jxz = dc * (m.x * w.hxz + m.y * w.hzz);",
            "let jzx = dc * (m.z * w.hxx + m.w * w.hxz);",
            "let jzz = 1.0 + dc * (m.z * w.hxz + m.w * w.hzz);",
            "let lines = 1.0 - smoothstep(0.0, CAUSTIC_W * (1.0 + 0.15 * dc), abs(det));",
            "return lines + 0.6 * glow;",
            "let k = CAUSTIC_LIGHT * caustic_fade(depth) * sun * daylight() * (1.0 - CAUSTIC_ROUGH * g.wind.z);",
            "let e = at + WATER_ETA * s.xz * dc / ct;",
            "light = mix(light, focus, CAUSTIC_LINES);",
        ] {
            assert!(SHADER.contains(line), "the caustics as shore's: {line}");
        }
        // with `waves:0` and `waves:1` the caustics, the swash and the breaking as they were
        for line in ["shine_in = caustics(pg, depth, lit_by_sun(i.light_pos));", "return 0.45 + 0.7 * swell(land);", "var breaking = smoothstep(2.6, 0.3, depth) * strong * gust;"] {
            assert!(SHADER.contains(line), "the old water under waves:0: {line}");
        }
        // the sea's phase the integral of its wavenumber over the way in, as shore's
        for line in ["let more = SEA_SHOAL * (t - t * t * t * (1.0 - 0.5 * t) - 0.5);", "return max(d, 0.0) * SEA_K_SHORE - SEA_K_OPEN * depth - (SEA_K_SHORE - SEA_K_OPEN) * more;", "let wash = 0.5 + 0.5 * sin((time * 0.38 - sea) * TAU);"] {
            assert!(SHADER.contains(line), "the sea's phase as shore's sea_phase: {line}");
        }
        assert!(!SHADER.contains("d * k"), "no phase of the distance times the wavenumber");
        // the sea's waves summed as shore's `sea_waves`, its swells' constants shore's
        for (name, [k, turn, f]) in [("SWELL_A", crate::shore::SWELL_A), ("SWELL_B", crate::shore::SWELL_B)] {
            let line = format!("const {name}: vec3<f32> = vec3<f32>({k:?}, {turn:?}, {f:?});");
            assert!(SHADER.contains(&line), "{line} in the shader too");
        }
        for line in [
            "return mix(SEA_K_OPEN, SEA_K_SHORE, smoothstep(SEA_SHOAL, 0.0, depth));",
            "let q = CHOP * kl * a * s;",
            "(*w).h = (*w).h + a * s;",
            "(*w).grad = (*w).grad + k * (a * c);",
            "(*w).dxx = (*w).dxx + q * u.x * u.x;",
            "(*w).dxz = (*w).dxz + q * u.x * u.y;",
            "(*w).dzz = (*w).dzz + q * u.y * u.y;",
            "(*w).hxx = (*w).hxx - a * s * k.x * k.x;",
            "(*w).hxz = (*w).hxz - a * s * k.x * k.y;",
            "(*w).hzz = (*w).hzz - a * s * k.y * k.y;",
            "return vec2<f32>(way.x * c - way.y * s, way.x * s + way.y * c) * (TAU * sw.x);",
            "let k0 = land * (TAU * sea_k(depth));",
            "wave_add(&w, k0, SHORE_STEEP * size / length(k0), ph * TAU);",
            "let steep = SWELL_STEEP * size * (0.4 + 0.6 * g.wind.z) * smoothstep(1.0, 4.0, depth);",
            "wave_add(&w, ka, steep / length(ka), dot(ka, pg) - TAU * SWELL_A.z * time);",
            "wave_add(&w, kb, steep / length(kb), dot(kb, pg) - TAU * SWELL_B.z * time);",
            "let w = waves(pg, ph, depth, land, strong * gust, time);",
            "wave = 0.5 + 0.5 * clamp(w.h / max(w.main, 0.0001), -1.0, 1.0);",
            "w.main = w.amp;",
        ] {
            assert!(SHADER.contains(line), "the sea's waves as shore's sea_waves: {line}");
        }
        // with `waves:0` (wind_c.w 0) the sea painted as it was, line for line
        for line in ["if (g.wind_c.w > 0.5) {", "var wave = 0.5 + 0.5 * sin(ph * TAU);", "slope = land * cos(ph * TAU) * 0.22 * strong * gust;"] {
            assert!(SHADER.contains(line), "the old sea under waves:0: {line}");
        }
        // the open sea's foam where the waves squeeze the water, and its trail, as shore's
        // `folding` and `fold_foam`; the sky and the sun's streak the water mirrors as shore's
        // `sky_fresnel` and `sun_streak`, none on its foam (`shine`), the streak in the
        // sun's shadow none; all of it off under `waves:1`
        let [fx, fy] = crate::shore::FOLD_FOAM;
        for line in [
            format!("const FOLD_FOAM: vec2<f32> = vec2<f32>({fx:?}, {fy:?});"),
            format!("const FOAM_TAPS: i32 = {};", crate::shore::FOAM_TAPS),
            format!("const FOAM_TAP: f32 = {:?};", crate::shore::FOAM_TAP),
            format!("const FOAM_FADE: f32 = {:?};", crate::shore::FOAM_FADE),
            format!("const SKY_F0: f32 = {:?};", crate::shore::SKY_F0),
            format!("const SKY_WASH: f32 = {:?};", crate::shore::SKY_WASH),
            format!("const SKY_GRAZE: f32 = {:?};", crate::shore::SKY_GRAZE),
            format!("const STREAK_CALM: f32 = {:?};", crate::shore::STREAK_CALM),
            format!("const STREAK_WINDY: f32 = {:?};", crate::shore::STREAK_WINDY),
            format!("const STREAK_LIGHT: f32 = {:?};", crate::shore::STREAK_LIGHT),
            format!("const BANDED: f32 = {:?};", crate::shore::BANDED),
        ] {
            assert!(SHADER.contains(&line), "{line} in the shader too");
        }
        for line in [
            "let half = 0.5 * (w.dxx - w.dzz);",
            "return 1.0 - 0.5 * (w.dxx + w.dzz) - sqrt(half * half + w.dxz * w.dxz);",
            "return smoothstep(FOLD_FOAM.x, FOLD_FOAM.y, squeeze) * (1.0 - back * FOAM_FADE);",
            "if (g.wind_c.w > 1.5) {",
            "var folds = fold_foam(folding(w), 0.0);",
            "let was = waves(pg, ph + back * 0.38, depth, land, strong * gust, time - back);",
            "folds = max(folds, fold_foam(folding(was), back));",
            "return SKY_F0 + SKY_WASH * washes(smoothstep(0.0, SKY_GRAZE, 1.0 - c));",
            "let bands = (smoothstep(0.24, 0.36, t) + smoothstep(0.56, 0.68, t) + smoothstep(0.88, 1.0, t)) / 3.0;",
            "let x = (1.0 - facing) / mix(STREAK_CALM, STREAK_WINDY, wind);",
            "return (smoothstep(1.0, 0.92, x) + smoothstep(0.55, 0.5, x) + smoothstep(0.22, 0.19, x)) / 3.0;",
            "if (g.wind_c.w < 1.5 || gr.shine <= 0.0) {",
            "m.f = sky_fresnel(max(dot(n, v), 0.0)) * gr.shine;",
            "m.light = sky * m.f + g.sun_color.rgb * streak * STREAK_LIGHT * gr.shine * lit_by_sun(i.light_pos);",
            "o.through = through * lift * (1.0 - m.f);",
        ] {
            assert!(SHADER.contains(line), "the open sea's foam and the mirrored sky as shore's: {line}");
        }
        // the water's grain, Perlin's noise, as shore's `perlin`, `water_grain` and
        // `grain_amount`: light by the shore, stronger out on the open water; off under `waves:2`
        let [nx, ny] = crate::shore::GRAIN_NEAR;
        for line in [
            format!("const GRAIN_CELL: f32 = {:?};", crate::shore::GRAIN_CELL),
            format!("const GRAIN_CALM: f32 = {:?};", crate::shore::GRAIN_CALM),
            format!("const GRAIN_SHORE: f32 = {:?};", crate::shore::GRAIN_SHORE),
            format!("const GRAIN_SEA: f32 = {:?};", crate::shore::GRAIN_SEA),
            format!("const GRAIN_NEAR: vec2<f32> = vec2<f32>({nx:?}, {ny:?});"),
            format!("const GRAIN_TILT: f32 = {:?};", crate::shore::GRAIN_TILT),
            format!("const GRAIN_TONE: f32 = {:?};", crate::shore::GRAIN_TONE),
            format!("const GRAIN_DRIFT: f32 = {:?};", crate::shore::GRAIN_DRIFT),
        ] {
            assert!(SHADER.contains(&line), "{line} in the shader too");
        }
        for line in [
            "return vec2<f32>(hash2(i), hash2(i + vec2<f32>(19.19, 7.31))) * 2.0 - 1.0;",
            "let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);",
            "let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);",
            "let v = va + u.x * (vb - va) + u.y * (vc - va) + u.x * u.y * k;",
            "let d = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd) + du * (vec2<f32>(vb - va, vc - va) + u.yx * k);",
            "let b = perlin(p * 2.0 + vec2<f32>(5.3, 1.7));",
            "return vec3<f32>(a.x + 0.5 * b.x, (a.yz + b.yz) * GRAIN_CELL);",
            "return mix(GRAIN_SHORE, GRAIN_SEA, smoothstep(GRAIN_NEAR.x, GRAIN_NEAR.y, depth));",
            "if (g.wind_c.w > 2.5) {",
            "let grain = water_grain(pg, way * (time * GRAIN_DRIFT)) * grain_amount(depth);",
            "slope = slope + grain.yz * GRAIN_TILT * mix(GRAIN_CALM, 1.0, s);",
            "col = col * (1.0 + grain.x * GRAIN_TONE);",
        ] {
            assert!(SHADER.contains(line), "the water's grain as shore's: {line}");
        }
        // the shore's meander and the swash's cusps along a beach as shore's (`waves:3`)
        for line in [
            format!("const MEANDER: f32 = {:?};", crate::shore::MEANDER),
            format!("const MEANDER_CELL: f32 = {:?};", crate::shore::MEANDER_CELL),
            format!("const CUSP: f32 = {:?};", crate::shore::CUSP),
            format!("const CUSP_CELL: f32 = {:?};", crate::shore::CUSP_CELL),
            format!("const SHOAL_WANDER: f32 = {:?};", crate::shore::SHOAL_WANDER),
            format!("const SHOAL_CELL: f32 = {:?};", crate::shore::SHOAL_CELL),
            format!("const EDGE_FOAM: f32 = {:?};", crate::shore::EDGE_FOAM),
            format!("const EDGE_FOAM_CELL: f32 = {:?};", crate::shore::EDGE_FOAM_CELL),
        ] {
            assert!(SHADER.contains(&line), "{line} in the shader too");
        }
        for line in [
            "return w + (noise(pg * MEANDER_CELL + 3.7) * 2.0 - 1.0) * MEANDER;",
            "return 1.0 + (noise(pg * CUSP_CELL + 2.9) * 2.0 - 1.0) * CUSP;",
            "return 1.0 + (noise(pg * EDGE_FOAM_CELL + 8.3) * 2.0 - 1.0) * EDGE_FOAM;",
            "shoal = max(depth + (noise(pg * SHOAL_CELL + 6.1) * 2.0 - 1.0) * SHOAL_WANDER * smoothstep(0.0, 1.5, depth), 0.0);",
            "var col = mix(c2 * 0.9, c1, washes(smoothstep(0.0, select(2.2, 4.5, kind == 2), shoal)));",
            "let reach = cusped_reach(swash_reach(kind, land), pg, swash_set(turns));",
            "let reach = cusped_reach(base, pg, 0.0);",
            "let set_edge = cusped_reach(base, pg, 1.0) + (noise(pg * 2.3) - 0.5) * 0.12;",
            "return base * cusps(pg) + base * (SET_REACH - 1.0) * sets;",
        ] {
            assert!(SHADER.contains(line), "the shore's meander and cusps as shore's: {line}");
        }
        // the sets' swash and the damp they leave as shore's
        for line in [
            "return select(0.0, 1.0, n - SWASH_SETS * floor(n / SWASH_SETS) < 0.5);",
            "let last = SWASH_SETS * floor(turns / SWASH_SETS) + 0.3;",
            "let age = (turns - last + select(0.0, SWASH_SETS, turns < last)) * period;",
            "let t = clamp(age / DRY_TIME, 0.0, 1.0);",
            "return DAMP * (1.0 - t * t);",
        ] {
            assert!(SHADER.contains(line), "the sets' swash as shore's: {line}");
        }
        assert!(SHADER.contains("foam = foam + smoothstep((0.22 + 0.25 * strong * wash) * edge_foam(pg), 0.0, depth)"), "the shore's wash on the un-gusted swell");
        assert!(SHADER.contains("* 0.12 * (0.15 + 0.85 * s) * gust_swell(gust) * off;"), "the inland ripples' slope under a gust");
    }

    #[test]
    fn the_bones_buffer_leaves_a_window_past_the_last_model() {
        let window = (BONES_WINDOW as u64) * MAT4_BYTES;
        assert_eq!(bones_needed(0, 0, 0, 0), (window, window), "one model at offset 0");
        // a second model at 256 bytes: its window must fit after it
        let (cap, w) = bones_needed(512, 7, window, window);
        assert!(w == window && cap >= 256 + window && cap.is_power_of_two(), "{cap} {w}");
        // a model of more joints than the window: a wider one, the buffer past it
        let (cap, w) = bones_needed(300 * 64, 300, cap, w);
        assert!(w == 300 * 64 && cap >= 300 * 64 + w, "{cap} {w}");
        // never smaller than what's there
        assert_eq!(bones_needed(64, 1, 1 << 20, w), (1 << 20, w));
    }

    /// Skinned models in one frame, as many as a map has, each with its joints (the model
    /// requests' creatures have 3, 7 and 32; a joint binding takes up to BONES_WINDOW of them,
    /// one of more widens it, or on WebGL 2 keeps its first): drawn with no error from the GPU
    /// (a second one used to overrun the bones' buffer, and wgpu's error ended the game), from
    /// storage as on WebGPU and from a uniform buffer as on WebGL 2.
    #[test]
    fn many_skinned_models_draw_in_one_frame() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the skinned models' draw not checked");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            let stored = device.limits().max_storage_buffers_per_shader_stage > 0;
            assert_eq!(r.bones.stored, stored);
            floor(&mut r, &device);
            let vertex = |x: f32, z: f32, joint: u32| SkinnedVertex { pos: [x, 0.0, z], normal: [0.0, 1.0, 0.0], uv: [0.0; 2], color: [1.0; 4], joints: [joint, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0], toon: 0.0, wind: [200, 100, 50, 30] };
            let counts = [3usize, 7, 32, 2, 7, 3, 200, 32, 1, 300];
            for (i, &n) in counts.iter().enumerate() {
                let x = i as f32 * 0.5 - 2.0;
                let last = n as u32 - 1;
                r.set_skinned(&device, &format!("m{i}"), &[(WHITE.to_string(), vec![vertex(x, 0.0, 0), vertex(x + 0.4, 0.0, last), vertex(x, 0.4, last)], vec![0, 1, 2])]);
            }
            for shown in [1, 2, 5, counts.len()] {
                let animated = counts.iter().enumerate().take(shown).map(|(i, &n)| Animated { key: format!("m{i}"), model: Mat4::IDENTITY, joints: vec![Mat4::IDENTITY; n] }).collect();
                let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
                let mut encoder = device.create_command_encoder(&Default::default());
                r.prepare(&device, &queue, &mut encoder, &frame_of(animated), [64, 64]);
                queue.submit([encoder.finish()]);
                let error = block_on(scope.pop());
                assert!(error.is_none(), "{shown} skinned models (stored {stored}): {error:?}");
            }
            assert_eq!(r.bones.window, if stored { 300 * MAT4_BYTES } else { BONES_WINDOW as u64 * MAT4_BYTES });
        }
    }

    /// A skinned model drawn where its joints put it (each vertex half on two of them), the
    /// same from a uniform buffer (WebGL 2's way) as from storage, past other models' joints.
    #[test]
    fn skinned_models_pose_alike_from_storage_and_a_uniform_buffer() {
        let _turn = turn();
        let pictures: Vec<Vec<u8>> = [gpu(), webgl_limits()]
            .into_iter()
            .flatten()
            .map(|(device, queue)| {
                let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
                floor(&mut r, &device);
                // a crimson square at the origin, two cells wide: joints 5 and 6 carry it a cell
                // and a half east between them (another model's 7 joints first)
                let corner = |x: f32, z: f32| SkinnedVertex { pos: [x, 0.0, z], normal: [0.0, 1.0, 0.0], uv: [0.0; 2], color: [1.0, 0.0, 0.0, 1.0], joints: [5, 6, 0, 0], weights: [0.5, 0.5, 0.0, 0.0], toon: 0.0, wind: [0; 4] };
                let square = vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
                r.set_skinned(&device, "square", &[(WHITE.to_string(), square, vec![0, 1, 2, 0, 2, 3])]);
                r.set_skinned(&device, "other", &[(WHITE.to_string(), vec![corner(0.0, 0.0); 3], vec![0, 1, 2])]);
                let mut joints = vec![Mat4::from_translation(Vec3::new(9.0, 0.0, 0.0)); 7];
                joints[5] = Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0));
                joints[6] = Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0));
                let other = Animated { key: "other".into(), model: Mat4::IDENTITY, joints: vec![Mat4::from_translation(Vec3::new(0.0, -50.0, 0.0)); 7] };
                let frame = frame_of(vec![other, Animated { key: "square".into(), model: Mat4::IDENTITY, joints }]);
                let size = 64;
                let out = device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (size * size * 4) as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let mut encoder = device.create_command_encoder(&Default::default());
                r.prepare(&device, &queue, &mut encoder, &frame, [size, size]);
                {
                    let view = out.create_view(&Default::default());
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: None,
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                        ..Default::default()
                    });
                    r.paint(&mut pass);
                }
                encoder.copy_texture_to_buffer(
                    out.as_image_copy(),
                    wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 4), rows_per_image: None } },
                    wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                );
                queue.submit([encoder.finish()]);
                read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
                device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
                let rgba = read.slice(..).get_mapped_range().unwrap().to_vec();
                rgba
            })
            .collect();
        if pictures.is_empty() {
            eprintln!("no GPU here: the skinned models' poses not checked");
        }
        // the crimson pixels, and the column they're about: the square seen east of the middle
        let crimson: Vec<(usize, f32)> = pictures
            .iter()
            .map(|rgba| {
                let columns: Vec<usize> = rgba.chunks(4).enumerate().filter(|(_, p)| p[0] > 120 && p[1] < 80 && p[2] < 80).map(|(i, _)| i % 64).collect();
                (columns.len(), columns.iter().sum::<usize>() as f32 / columns.len().max(1) as f32)
            })
            .collect();
        for &(n, middle) in &crimson {
            assert!(n > 100 && middle > 40.0, "{n} crimson pixels about column {middle}");
        }
        if let [(n, middle), (m, uniform)] = crimson[..] {
            assert!(n.abs_diff(m) <= n / 50 && (middle - uniform).abs() < 0.5, "from storage {n} about {middle}, from a uniform buffer {m} about {uniform}");
        }
    }

    /// The pixelation's pixels are whole squares of the screen's: at density 0 the picture
    /// about as many as the GBC's screen had (on 1920 by 1080 nines, about 213 by 120, near its
    /// 23040), at 1 the screen's own, evenly between; smaller with the camera further out,
    /// bigger closer, never bigger than the fewest's; a screen too small keeps its own pixels.
    #[test]
    fn the_pixelations_pixels_are_whole_squares_as_dense_as_asked() {
        assert_eq!(pixel_size([1920, 1080], 0.0, 1.0), 9);
        assert_eq!(pixel_size([1400, 900], 0.0, 1.0), 7);
        assert_eq!(pixel_size([1920, 1080], 0.5, 1.0), 3);
        assert_eq!(pixel_size([1920, 1080], 1.0, 1.0), 1);
        assert_eq!(pixel_size([1920, 1080], 1.0, 3.0), 1, "none, however close");
        // the camera further out: smaller; closer: bigger, up to the fewest's
        assert_eq!(pixel_size([1920, 1080], 0.0, 0.4), 4);
        assert_eq!(pixel_size([1920, 1080], 0.5, 2.0), 6);
        assert_eq!(pixel_size([1920, 1080], 0.0, 3.0), 9);
        assert_eq!(pixel_size([200, 150], 0.0, 1.0), 1);
        assert_eq!(pixel_size([0, 0], 0.0, 1.0), 1);
        // the denser, the smaller (never bigger)
        let sizes: Vec<u32> = (0..=20).map(|i| pixel_size([1920, 1080], i as f32 / 20.0, 1.0)).collect();
        assert!(sizes.windows(2).all(|w| w[1] <= w[0]), "{sizes:?}");
    }

    /// A frame pixelated and in an old handheld's LCD colours, with frosted glass: drawn and
    /// blitted with no error from the GPU, the scene that small, the glass's texture there
    /// (its generation the same while the screen's size is).
    #[test]
    fn the_handhelds_screens_and_the_frost_draw() {
        let _turn = turn();
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU here: the handhelds' screens not drawn");
            return;
        };
        let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let out = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: 640, height: 480, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let out = out.create_view(&Default::default());
        let mut generations = vec![];
        for (pixels, lcd) in [(Some(0.2), Some(Handheld::Gba)), (Some(0.0), Some(Handheld::Gbc)), (None, Some(Handheld::Gba)), (Some(0.5), None)] {
            let mut frame = frame_of(vec![]);
            frame.retro = Retro { pixelation: pixels, lcd, ..Default::default() };
            frame.frost = true;
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let mut encoder = device.create_command_encoder(&Default::default());
            r.prepare(&device, &queue, &mut encoder, &frame, [640, 480]);
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &out, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                    ..Default::default()
                });
                r.paint(&mut pass);
            }
            queue.submit([encoder.finish()]);
            let error = block_on(scope.pop());
            assert!(error.is_none(), "{pixels:?} {lcd:?}: {error:?}");
            let k = pixels.map(|d| pixel_size([640, 480], d, 1.0)).unwrap_or(1);
            assert_eq!(r.target.as_ref().map(|t| t.size), Some([640u32.div_ceil(k), 480u32.div_ceil(k)]), "{pixels:?}");
            assert_eq!(r.stats().pixel, k);
            generations.push(r.frost_view().map(|(_, g)| g));
        }
        assert!(generations.iter().all(|g| *g == Some(1)), "{generations:?}");
    }

    /// What goes with the wind turns with it and never jumps: the clouds' drift and the gusts
    /// carry on from where they are when the wind changes its way or its strength; a long
    /// pause doesn't throw them far; the phases stay small.
    #[test]
    fn the_winds_clock_turns_and_never_jumps() {
        let mut c = WindClock::default();
        let east = Wind { way: Vec2::X, strength: 0.5, gusts: 0.5 };
        let north = Wind { way: Vec2::NEG_Y, strength: 1.0, gusts: 0.5 };
        let mut t = 0.0f32;
        for _ in 0..36_000 {
            c.step(t, east, 0.2);
            t += 1.0 / 60.0;
        }
        let (clouds, gusts, blown) = (c.clouds, c.gusts, c.blown);
        assert!((clouds.x - 120.0).abs() < 0.5 && clouds.y.abs() < 1e-3, "ten minutes at 0.2 cells a second, east: {clouds}");
        assert!((blown - 600.0 * 9.2).abs() < 10.0 && (blown - gusts.length() as f64).abs() < 1.0, "the gusts' fronts as far as the wind has blown: {blown}");
        c.step(t, north, 0.2);
        assert!((c.clouds - clouds).length() < 0.01 && (c.gusts - gusts).length() < 0.3 && (c.blown - blown).abs() < 0.3, "turned, not jumped");
        for _ in 0..60 {
            t += 1.0 / 60.0;
            c.step(t, north, 0.2);
        }
        assert!((c.clouds - clouds - Vec2::new(0.0, -0.2)).length() < 0.02, "a second later, 0.2 cells north: {}", c.clouds - clouds);
        let before = c.clouds;
        c.step(t + 30.0, north, 0.2);
        assert!((c.clouds - before).length() <= 0.05 + 1e-4, "a pause of 30 s counts as a quarter of one");
        assert!(c.sway < std::f64::consts::TAU && c.flutter < std::f64::consts::TAU && c.ripple < 1.0);
    }

    /// A grass model in levels of `blades`, each blade a quad a cell's fiftieth wide.
    fn grass_levels(blades: &[usize]) -> Vec<crate::grass::GrassLevel> {
        blades
            .iter()
            .map(|&n| {
                let (mut v, mut i) = (vec![], vec![]);
                for k in 0..n {
                    let x = (k % 20) as f32 * 0.05 - 0.5;
                    let base = v.len() as u32;
                    for (dx, y) in [(0.0, 0.0), (0.02, 0.0), (0.02, 0.6), (0.0, 0.6)] {
                        v.push(MapVertex { pos: [x + dx, y, (k / 20) as f32 * 0.04 - 0.5], normal: [0.0, 0.0, 1.0], uv: [0.5, 0.5], color: [0.3, 0.6, 0.2, 1.0], toon: 1.0, wind: [(y / 0.6 * 255.0) as u8, 40, 90, 2] });
                    }
                    i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                }
                vec![(WHITE.to_string(), v, i)]
            })
            .collect()
    }

    /// A field of grass copies, 96 x 96 cells a copy each, in two squares of a map placed 10
    /// cells east: gathered into the scene's space, culled and their levels picked on the GPU
    /// as on the CPU (`grass::pick`; a float's rounding may tip a copy or two over), drawn with
    /// no error from the GPU; and where there are no compute shaders, on the CPU, the same.
    #[test]
    fn grass_copies_cull_on_the_gpu_as_on_the_cpu() {
        let _turn = turn();
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU here: the grass's culling not checked");
            return;
        };
        let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let levels = grass_levels(&[500, 250, 125, 62]);
        let (lo, hi) = (Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 0.6, 0.5));
        r.set_grass_model(&device, "tuft", 1, &GrassModel { levels: &levels, cells: 1.0, lo, hi });
        // (one in three a meadow's: fewer further off, shorter at the furthest)
        let copies = |x0: i32| (x0..x0 + 48).flat_map(|x| (0..96).map(move |z| GrassCopy { at: [x as f32 + 0.5, 0.0, z as f32 + 0.5], turn: (x * 7 + z) as f32 * 0.3, scale: 1.0, far: if (x + z) % 3 == 0 { 1.0 } else { 0.0 }, ..Default::default() })).collect::<Vec<_>>();
        r.set_grass("field", (0, 0), vec![("tuft".into(), copies(0))]);
        r.set_grass("field", (1, 0), vec![("tuft".into(), copies(48))]);
        r.set_world_place("field", Place { offset: Vec3::new(10.0, 0.0, 0.0), ..Default::default() });
        let mut frame = frame_of(vec![]);
        let eye = Vec3::new(58.0, 18.0, 110.0);
        frame.view_proj = Mat4::perspective_rh(30f32.to_radians(), 1.6, 0.1, 600.0) * Mat4::look_at_rh(eye, Vec3::new(58.0, 0.0, 48.0), Vec3::Y);
        frame.camera_pos = eye;
        let size = [640, 400];
        let run = |r: &mut SceneRenderer| {
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let mut encoder = device.create_command_encoder(&Default::default());
            r.prepare(&device, &queue, &mut encoder, &frame, size);
            queue.submit([encoder.finish()]);
            let error = block_on(scope.pop());
            assert!(error.is_none(), "{error:?}");
        };
        run(&mut r);
        let gathered = r.grass.copies("tuft");
        assert_eq!(gathered.len(), 96 * 96);
        assert!(gathered.iter().all(|c| c.at[0] >= 10.0), "in the scene's space: their map's placement added");
        // the CPU's picks of the same
        let cull = crate::grass::Cull::new(frame.view_proj, size);
        let shape = crate::grass::Shape::of(lo, hi, 1.0);
        let costs: Vec<f32> = levels.iter().map(|l| l[0].1.len() as f32).collect();
        let mut want = vec![0u32; 4];
        let mut lists: Vec<Vec<[i32; 2]>> = vec![vec![]; 4];
        for (i, c) in gathered.iter().enumerate() {
            if let Some((l, _)) = crate::grass::pick(&cull, &shape, &costs, c, i as u32) {
                want[l] += 1;
                lists[l].push([c.at[0] as i32, c.at[2] as i32]);
            }
        }
        // each level's copies themselves, as the draws read them (in whatever order)
        let cells = |list: &[GrassCopy]| {
            let mut out: Vec<[i32; 2]> = list.iter().map(|c| [c.at[0] as i32, c.at[2] as i32]).collect();
            out.sort();
            out
        };
        for l in &mut lists {
            l.sort();
        }
        let drawn: u32 = want.iter().sum();
        assert!(drawn > 1000 && drawn < 96 * 96 && want.iter().filter(|&&n| n > 0).count() >= 2, "some out of sight, the rest at more than one level: {want:?}");
        assert_eq!(r.grass.first_list("tuft"), Some((0, 4)));
        if r.grass_on_gpu() {
            let got = r.grass.counts_now(&device, &queue);
            let read = r.grass.lists_now(&device, &queue, "tuft");
            for l in 0..4 {
                let (g, w) = (got[l] as i64, want[l] as i64);
                assert!((g - w).abs() <= (w / 100).max(3), "level {l}: the GPU's {got:?}, the CPU's {want:?}");
                let same = cells(&read[l]).iter().filter(|c| lists[l].binary_search(c).is_ok()).count() as i64;
                assert!(same >= w - (w / 100).max(3), "level {l}: {same} of the GPU's {g} copies are the CPU's {w}");
            }
        }
        // on the CPU
        r.grass.on_cpu();
        run(&mut r);
        assert_eq!(r.grass.counts_now(&device, &queue), want);
        // pixelated, the same levels: the pixelation only changes how the picture's drawn
        let mut pixelated = frame.clone();
        pixelated.retro = Retro { pixelation: Some(0.3), zoom: 1.0, lcd: None };
        let mut encoder = device.create_command_encoder(&Default::default());
        r.prepare(&device, &queue, &mut encoder, &pixelated, size);
        queue.submit([encoder.finish()]);
        assert_eq!(r.grass.counts_now(&device, &queue), want, "pixelated, the copies at the levels they're at without it");
        let read = r.grass.lists_now(&device, &queue, "tuft");
        for l in 0..4 {
            assert_eq!(cells(&read[l]), lists[l], "level {l}'s copies as the draws read them");
        }
        assert_eq!(r.stats().grass, drawn);
        assert_eq!(r.stats().grass_vertices, want.iter().zip(&costs).map(|(&n, &v)| n as u64 * v as u64).sum::<u64>(), "each copy its level's vertices");
        assert_eq!(r.stats().grass_levels[..4], want[..], "the copies at each level");
        // the square gone, its copies with it
        r.set_grass("field", (1, 0), vec![]);
        run(&mut r);
        assert_eq!(r.grass.copies("tuft").len(), 48 * 96);
    }

    /// A meadow of blades and flowers, 96 x 96 cells, four to a cell (a flower in twenty), in
    /// two squares of a map placed 10 cells east: gathered into the scene's space, culled and
    /// their templates picked on the GPU as on the CPU (`blades::pick`; a float's rounding may
    /// tip a blade or two over), drawn with no error from the GPU; and where there are no
    /// compute shaders, each square drawn as a whole, at least as many of its blades as the
    /// GPU draws of it.
    #[test]
    fn blades_cull_on_the_gpu_as_on_the_cpu() {
        let _turn = turn();
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU here: the blades' culling not checked");
            return;
        };
        let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let kinds = [
            BladeKind { form: [0.0, 0.3, 0.6, 0.035], bend: [0.3, 0.4, 1.0, 0.0], foot: [0.1, 0.3, 0.1, 5.0], tip: [0.4, 0.7, 0.3, 0.0], ..Default::default() },
            BladeKind { form: [1.0, 0.3, 0.5, 0.012], bend: [0.1, 0.2, 1.0, 0.1], foot: [0.1, 0.3, 0.1, 5.0], tip: [0.3, 0.5, 0.2, 0.0], petal: [0.9, 0.9, 0.9, 0.0], heart: [0.9, 0.7, 0.1, 0.0] },
        ];
        r.set_blade_kinds(&kinds);
        let blades = |x0: i32| {
            (x0..x0 + 48)
                .flat_map(|x| (0..96).flat_map(move |z| (0..4u32).map(move |k| (x, z, k))))
                .map(|(x, z, k)| {
                    let seed = crate::blades::mix_bits((x as u32) * 7919 + (z as u32) * 104_729 + k);
                    BladeInstance { at: [x as f32 + 0.25 + 0.5 * (k % 2) as f32, 0.0, z as f32 + 0.25 + 0.25 * k as f32], turn: k as f32, size: crate::blades::unit(seed >> 16), kind: u32::from(seed.is_multiple_of(20)), seed, ..Default::default() }
                })
                .collect::<Vec<_>>()
        };
        r.set_blades("field", (0, 0), blades(0));
        r.set_blades("field", (1, 0), blades(48));
        r.set_world_place("field", Place { offset: Vec3::new(10.0, 0.0, 0.0), ..Default::default() });
        let mut frame = frame_of(vec![]);
        let eye = Vec3::new(58.0, 14.0, 106.0);
        frame.view_proj = Mat4::perspective_rh(30f32.to_radians(), 1.6, 0.1, 600.0) * Mat4::look_at_rh(eye, Vec3::new(58.0, 0.0, 60.0), Vec3::Y);
        frame.camera_pos = eye;
        let size = [640, 400];
        let run = |r: &mut SceneRenderer| {
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let mut encoder = device.create_command_encoder(&Default::default());
            r.prepare(&device, &queue, &mut encoder, &frame, size);
            queue.submit([encoder.finish()]);
            let error = block_on(scope.pop());
            assert!(error.is_none(), "{error:?}");
        };
        run(&mut r);
        let gathered = r.blades.gathered();
        assert_eq!(gathered.len(), 96 * 96 * 4);
        assert!(gathered.iter().all(|b| b.at[0] >= 10.0), "in the scene's space: their map's placement added");
        // the CPU's picks of the same
        let sight = crate::blades::Sight::new(frame.view_proj, size);
        let mut want = [0u32; 6];
        for b in &gathered {
            if let Some(l) = crate::blades::pick(&sight, &kinds, b) {
                want[l] += 1;
            }
        }
        let drawn: u32 = want.iter().sum();
        assert!(drawn > 2000 && drawn < 96 * 96 * 4 / 2, "some out of sight, fewer further off: {want:?}");
        assert!(want[..3].iter().filter(|&&n| n > 0).count() >= 2 && want[3] + want[4] + want[5] > 0, "blades with more than one template, and flowers: {want:?}");
        if r.blades_on_gpu() {
            let got = r.blades.counts_now(&device, &queue);
            for l in 0..6 {
                let (g, w) = (got[l] as i64, want[l] as i64);
                assert!((g - w).abs() <= (w / 100).max(3), "list {l}: the GPU's {got:?}, the CPU's {want:?}");
            }
        }
        // on the CPU: each square of each shape whole, as many as its nearest point needs
        r.blades.on_cpu();
        run(&mut r);
        let (n, vertices, templates) = r.blades.drawn();
        assert!(n >= drawn && n < 96 * 96 * 4, "{n} drawn as wholes for {drawn} culled one by one");
        assert_eq!(templates.iter().sum::<u32>(), n);
        assert!(vertices > n as u64 * 3);
        assert_eq!(r.stats().blades, n);
        // the square gone, its blades with it
        r.set_blades("field", (1, 0), vec![]);
        run(&mut r);
        assert_eq!(r.blades.gathered().len(), 48 * 96 * 4);
        assert_eq!(r.blades.kinds().len(), 2);
    }

    /// On OpenGL (as WebGL 2 is), the blades drawn as each patch's instances, the drawing
    /// leaving out what isn't drawn: no error from the GPU, blades and flowers drawn.
    #[test]
    fn blades_draw_on_opengl_as_instances() {
        let _turn = turn();
        let Some((device, queue)) = gl() else {
            eprintln!("no OpenGL here: the blades' WebGL 2 way not checked");
            return;
        };
        let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        r.blades.on_cpu();
        r.set_blade_kinds(&[
            BladeKind { form: [0.0, 0.3, 0.6, 0.035], bend: [0.3, 0.4, 1.0, 0.0], foot: [0.1, 0.3, 0.1, 5.0], tip: [0.4, 0.7, 0.3, 0.0], ..Default::default() },
            BladeKind { form: [1.0, 0.3, 0.5, 0.012], bend: [0.1, 0.2, 1.0, 0.1], foot: [0.1, 0.3, 0.1, 5.0], petal: [0.9, 0.9, 0.9, 0.0], heart: [0.9, 0.7, 0.1, 0.0], ..Default::default() },
        ]);
        let blades: Vec<BladeInstance> = (0..40 * 40 * 8u32)
            .map(|k| {
                let seed = crate::blades::mix_bits(k);
                BladeInstance { at: [(k % 40) as f32 + crate::blades::unit(seed >> 3), 0.0, (k / 40 % 40) as f32 + crate::blades::unit(seed >> 7)], turn: k as f32, size: 0.5, kind: u32::from(k.is_multiple_of(17)), seed, ..Default::default() }
            })
            .collect();
        r.set_blades("field", (0, 0), blades);
        let mut frame = frame_of(vec![]);
        let eye = Vec3::new(20.0, 10.0, 52.0);
        frame.view_proj = Mat4::perspective_rh(30f32.to_radians(), 1.6, 0.1, 400.0) * Mat4::look_at_rh(eye, Vec3::new(20.0, 0.0, 20.0), Vec3::Y);
        frame.camera_pos = eye;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&Default::default());
        r.prepare(&device, &queue, &mut encoder, &frame, [640, 400]);
        queue.submit([encoder.finish()]);
        let error = block_on(scope.pop());
        assert!(error.is_none(), "{error:?}");
        let (n, _, templates) = r.blades.drawn();
        assert!(!r.blades_on_gpu() && n > 1000 && templates[3..].iter().sum::<u32>() > 0, "{n} drawn, by template {templates:?}");
    }

    /// The scene drawn and blitted into `size` pixels, read back (RGBA, the screen's values).
    fn pixels_of(r: &mut SceneRenderer, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame, size: u32) -> Vec<u8> {
        let out = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (size * size * 4) as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut encoder = device.create_command_encoder(&Default::default());
        r.prepare(device, queue, &mut encoder, frame, [size, size]);
        {
            let view = out.create_view(&Default::default());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            r.paint(&mut pass);
        }
        encoder.copy_texture_to_buffer(
            out.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size * 4), rows_per_image: None } },
            wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        );
        queue.submit([encoder.finish()]);
        let error = block_on(scope.pop());
        assert!(error.is_none(), "{error:?}");
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let rgba = read.slice(..).get_mapped_range().unwrap().to_vec();
        rgba
    }

    /// Particles may be simulated on the GPU on a device that does all WebGPU does, never on
    /// one held to WebGL 2's limits: there an emitter asking for the GPU gets the CPU.
    #[test]
    fn the_particles_compute_probe_says_yes_on_webgpu_and_no_on_webgl_2() {
        use crate::particles_gpu::{backend, can_compute, Backend, Sim};
        let _turn = turn();
        match gpu() {
            Some((device, _)) => {
                assert!(can_compute(&device));
                assert_eq!(backend(Sim::Gpu, can_compute(&device)), Backend::Gpu);
            }
            None => eprintln!("no GPU here: the particles' compute probe not checked on WebGPU"),
        }
        if let Some((device, _)) = webgl_limits() {
            assert!(!can_compute(&device));
            assert_eq!(backend(Sim::Gpu, can_compute(&device)), Backend::Cpu);
        }
    }

    /// A buffer's floats, read back at once.
    fn floats_of(device: &wgpu::Device, queue: &wgpu::Queue, buffer: &wgpu::Buffer) -> Vec<f32> {
        let bytes = buffer.size();
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: Some("floats read back"), size: bytes, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(buffer, 0, &read, 0, bytes);
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let out = bytemuck::cast_slice::<u8, f32>(&read.slice(..).get_mapped_range().unwrap()).to_vec();
        out
    }

    /// The GPU's particles step by the CPU step's formulas (`world::vfx_sim`): two spawned into
    /// slots 0 and 2 of a pool of 4 and run 10 steps over two frames (the second frame's log has
    /// the steps the first ran too, not run again) are where the CPU's arithmetic puts them,
    /// written as the renderers draw them (placed by the anchor's frame, turned in radians, the
    /// flipbook's frame, the batch's part); the one living 0.1 s is gone (no size) and the slots
    /// never used draw nothing. A new generation empties the pool, and one no frame names is let
    /// go.
    #[test]
    fn gpu_particles_step_by_the_cpu_formulas() {
        use crate::particles_gpu::{GpuFlipbook, GpuOp, GpuSpawn, GpuValue};
        let _turn = turn();
        let Some((device, queue)) = gpu() else {
            eprintln!("no GPU here: the GPU's particles not stepped");
            return;
        };
        let mut sim = ParticleSim::new(&device);
        let spawns = vec![
            GpuSpawn { position: [0.0, 1.0, 0.0], size: 0.2, velocity: [1.0, 2.0, 0.0], lifetime: 0.1, color: [1.0, 0.0, 0.0, 1.0], rotation: 10.0, spin: 90.0, slot: 0, die: 6 },
            GpuSpawn { position: [0.5, 0.0, 1.0], size: 0.4, velocity: [0.0, 3.0, -1.0], lifetime: 1.0, color: [0.0, 1.0, 0.0, 0.5], rotation: 0.0, spin: -45.0, slot: 2, die: 60 },
        ];
        let steps = |n: u64| (0..n).map(|c| (c, if c == 0 { spawns.clone() } else { vec![] })).collect::<Vec<_>>();
        let mut e = GpuEmitter {
            key: 9,
            identity: "test/sparks#3".into(),
            cap: 4,
            generation: 0,
            steps: steps(3),
            ops: vec![GpuOp::Gravity(GpuValue::Number(-6.0)), GpuOp::Drag(GpuValue::Number(1.2)), GpuOp::ScaleByAge(GpuValue::Curve(vec![[0.0, 1.0], [1.0, 0.5]])), GpuOp::ColourByAge { color: Some([0.0, 0.0, 1.0, 1.0]), alpha: None }],
            seed: 3,
            at: [10.0, 0.0, 5.0],
            right: [0.0, 0.0, -1.0],
            forward: [1.0, 0.0, 0.0],
            wind: [0.0; 3],
            renderers: vec![(ParticleBatch { glow: 2.0, ..particle_batch(ParticleBlend::Additive, &[], 1.0, [1.0; 4]) }, Some(GpuFlipbook { columns: 2, frames: 4, fps: 12.0, looping: false }))],
            drawn: true,
        };
        let run = |sim: &mut ParticleSim, e: &GpuEmitter| {
            let mut encoder = device.create_command_encoder(&Default::default());
            sim.prepare(&device, &queue, &mut encoder, std::slice::from_ref(e), &gpu_batch);
            queue.submit([encoder.finish()]);
        };
        run(&mut sim, &e);
        e.steps = steps(10);
        run(&mut sim, &e);
        let got = floats_of(&device, &queue, sim.instances(9).unwrap());
        assert_eq!(got.len(), 4 * 21);
        // the CPU's arithmetic, step by step (`particle_op`, then `Particles::end_step`)
        const DT: f32 = 1.0 / 60.0;
        let s = spawns[1];
        let (mut p, mut v, mut size, mut color, mut turned) = (Vec3::from(s.position), Vec3::from(s.velocity), s.size, s.color, s.rotation);
        for age in 0..10u32 {
            let t = ((age as f32 / 60.0) / s.lifetime).min(1.0);
            v.y += -6.0 * DT;
            v /= 1.0 + 1.2 * DT;
            size = s.size * (1.0 + (0.5 - 1.0) * t);
            color = [s.color[0] + (0.0 - s.color[0]) * t, s.color[1] + (0.0 - s.color[1]) * t, s.color[2] + (1.0 - s.color[2]) * t, color[3]];
            p += v * DT;
            turned += s.spin * DT;
        }
        let (right, forward) = (Vec3::new(0.0, 0.0, -1.0), Vec3::new(1.0, 0.0, 0.0));
        let world = Vec3::new(10.0, 0.0, 5.0) + right * p.x + Vec3::Y * p.y + forward * p.z;
        let way = right * v.x + Vec3::Y * v.y + forward * v.z;
        let batch = gpu_batch(&e.renderers[0].0);
        let want: Vec<f32> = world.to_array().into_iter().chain([size, size, turned.to_radians()]).chain(way.to_array()).chain(color).chain([0.0, 0.0, 0.5, 0.5]).chain(batch).collect();
        let slot = |k: usize| &got[k * 21..(k + 1) * 21];
        for (k, (a, b)) in slot(2).iter().zip(&want).enumerate() {
            assert!((a - b).abs() < 1e-4, "float {k} of the living one: {a} on the GPU, {b} by the CPU's arithmetic\n{:?}\n{want:?}", slot(2));
        }
        for k in [0, 1, 3] {
            assert_eq!(slot(k)[3..5], [0.0, 0.0], "slot {k}: no size, nothing drawn");
        }
        // a new generation: emptied
        e.generation = 1;
        e.steps = vec![(0, vec![])];
        run(&mut sim, &e);
        assert!(floats_of(&device, &queue, sim.instances(9).unwrap()).chunks(21).all(|i| i[3] == 0.0), "a new generation empties the pool");
        let mut encoder = device.create_command_encoder(&Default::default());
        sim.prepare(&device, &queue, &mut encoder, &[], &gpu_batch);
        assert_eq!(sim.pools(), 0, "a pool no frame names is let go");
    }

    /// An emitter the GPU simulates draws from its pool where the device can (`particles_on_gpu`):
    /// two added green ones spawned this frame show where they stand; the same frame again draws
    /// them again without stepping them twice; out of sight (`drawn` false) nothing is drawn;
    /// and on WebGL 2's limits there's no compute, so the frame is the one without them.
    #[test]
    fn gpu_particles_draw_from_their_pool_where_compute_runs() {
        use crate::particles_gpu::GpuSpawn;
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the GPU's particles not drawn");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            assert_eq!(r.particles_on_gpu(), crate::particles_gpu::can_compute(&device));
            floor(&mut r, &device);
            let mut frame = night();
            let (view_proj, size) = (frame.view_proj, 128u32);
            let bare = pixels_of(&mut r, &device, &queue, &frame, size);
            let spots = [Vec3::new(-1.5, 0.3, 0.0), Vec3::new(1.5, 0.3, -1.0)];
            let spawns: Vec<GpuSpawn> = spots.iter().enumerate().map(|(k, p)| GpuSpawn { position: p.to_array(), size: 0.6, color: [0.0, 0.6, 0.0, 1.0], lifetime: 1.0, slot: 2 * k as u32, die: 60, ..Default::default() }).collect();
            let emitter = |drawn: bool| GpuEmitter {
                key: 1,
                identity: "test/motes#1".into(),
                cap: 4,
                generation: 0,
                steps: vec![(0, spawns.clone())],
                ops: vec![],
                seed: 1,
                at: [0.0; 3],
                right: [1.0, 0.0, 0.0],
                forward: [0.0, 0.0, 1.0],
                wind: [0.0; 3],
                renderers: vec![(particle_batch(ParticleBlend::Additive, &[], 0.6, [1.0; 4]), None)],
                drawn,
            };
            frame.gpu_particles = vec![emitter(true)];
            let shown = pixels_of(&mut r, &device, &queue, &frame, size);
            let again = pixels_of(&mut r, &device, &queue, &frame, size);
            frame.gpu_particles = vec![emitter(false)];
            let hidden = pixels_of(&mut r, &device, &queue, &frame, size);
            for p in spots {
                let (c, was, twice, out) = (color_at(&shown, view_proj, size, p), color_at(&bare, view_proj, size, p), color_at(&again, view_proj, size, p), color_at(&hidden, view_proj, size, p));
                if r.particles_on_gpu() {
                    assert!(c[1] > 120 && c[0] < 20 && c[2] < 20, "a GPU particle shows its green where it stands: {c:?}");
                    assert_eq!(twice, c, "the same frame again: drawn again, not stepped again");
                } else {
                    assert_eq!(c, was, "no compute on WebGL 2: the frame without them");
                }
                assert_eq!(out, was, "out of sight: not drawn");
            }
        }
    }

    /// A 16 x 16 world map at night: a lava band along its west side (a terrain of its own
    /// look, glowing), grey ground elsewhere, a thin wall two cells high from the north edge
    /// down to z 9, three cells east of the lava. With the indirect light on, the ground
    /// beside the lava (east of it, south of the wall's end) is lit by it, the ground behind
    /// the wall is not (as dark as the far side of the map), and nothing is lit by it with
    /// the indirect light off; the lava shines whatever the light. On a device without
    /// compute shaders (WebGL 2's limits) the frame draws all the same, with no indirect light.
    #[test]
    fn a_glow_lights_the_cell_beside_it_and_not_the_one_behind_a_wall() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the indirect light not checked");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            let (w, h) = (16i32, 16i32);
            // the cells, with the ring round the map: the lava (terrain 1) in the four
            // westmost columns, the grey (terrain 0) elsewhere, all on level 0
            let mut cells = vec![];
            for z in -1..=h {
                for x in -1..=w {
                    cells.extend_from_slice(&[u8::from((0..4).contains(&x) && (0..h).contains(&z)), 0, 255, 255]);
                }
            }
            // the palette: two columns of crate::world's PALETTE_ROWS (19) rows: colour,
            // second colour, [pattern, priority, water, beach], the cliffs' colour, then the
            // look of its own: [size, sharpness, balance, grain], [shine, glow / 4, pulse,
            // flow], [angle, layers, 0, 0], and the layers' rows (none)
            let rows = 19;
            let mut palette = vec![0u8; rows * 2 * 4];
            let mut put = |t: usize, row: usize, v: [u8; 4]| palette[(row * 2 + t) * 4..(row * 2 + t) * 4 + 4].copy_from_slice(&v);
            put(0, 0, [128, 128, 128, 255]);
            put(0, 1, [136, 136, 136, 255]);
            put(0, 2, [1, 128, 0, 0]);
            put(0, 3, [90, 90, 90, 255]);
            put(1, 0, [255, 90, 16, 255]);
            put(1, 1, [255, 176, 48, 255]);
            put(1, 2, [9, 129, 0, 0]);
            put(1, 3, [42, 34, 32, 255]);
            put(1, 4, [153, 102, 128, 26]);
            put(1, 5, [0, 140, 0, 0]);
            put(1, 6, [0, 0, 0, 0]);
            r.set_world_ground(&device, &queue, "lava", &WorldGround { cells: &cells, size: [(w + 2) as u32, (h + 2) as u32], palette: &palette, palette_width: 2, level_height: 1.0 });
            r.set_world_place("lava", Place::default());
            // the cell tops: a quad a cell, each vertex carrying its cell's middle in uv
            let (mut v, mut i) = (vec![], vec![]);
            for z in 0..h {
                for x in 0..w {
                    let base = v.len() as u32;
                    for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                        v.push(MapVertex { pos: [(x + dx) as f32, 0.0, (z + dz) as f32], normal: [0.0, 1.0, 0.0], uv: [x as f32 + 0.5, z as f32 + 0.5], color: [1.0, 1.0, 1.0, 0.0], toon: 0.0, wind: [0; 4] });
                    }
                    i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                }
            }
            r.set_chunk(&device, "lava", "tops", (0, 0), &[(WHITE.to_string(), v, i)]);
            // the wall: a box x 6 to 6.3, z 0 to 9, two cells high (its faces inward and out)
            let (mut v, mut i) = (vec![], vec![]);
            let corner = |x: f32, y: f32, z: f32, n: [f32; 3]| MapVertex { pos: [x, y, z], normal: n, uv: [0.5, 0.5], color: [0.6, 0.6, 0.6, 1.0], toon: 0.0, wind: [0; 4] };
            let (x0, x1, z0, z1, top) = (6.0, 6.3, 0.0, 9.0, 2.0);
            let faces = [
                [corner(x0, 0.0, z0, [-1.0, 0.0, 0.0]), corner(x0, top, z0, [-1.0, 0.0, 0.0]), corner(x0, top, z1, [-1.0, 0.0, 0.0]), corner(x0, 0.0, z1, [-1.0, 0.0, 0.0])],
                [corner(x1, 0.0, z0, [1.0, 0.0, 0.0]), corner(x1, top, z0, [1.0, 0.0, 0.0]), corner(x1, top, z1, [1.0, 0.0, 0.0]), corner(x1, 0.0, z1, [1.0, 0.0, 0.0])],
                [corner(x0, top, z0, [0.0, 1.0, 0.0]), corner(x1, top, z0, [0.0, 1.0, 0.0]), corner(x1, top, z1, [0.0, 1.0, 0.0]), corner(x0, top, z1, [0.0, 1.0, 0.0])],
                [corner(x0, 0.0, z1, [0.0, 0.0, 1.0]), corner(x1, 0.0, z1, [0.0, 0.0, 1.0]), corner(x1, top, z1, [0.0, 0.0, 1.0]), corner(x0, top, z1, [0.0, 0.0, 1.0])],
            ];
            for f in faces {
                let base = v.len() as u32;
                v.extend(f);
                i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            r.set_chunk(&device, "lava", "buildings", (0, 0), &[(WHITE.to_string(), v, i)]);
            // night: no sun, no sky, no lamps; the camera straight above the map's middle
            let eye = Vec3::new(8.0, 30.0, 8.001);
            let view_proj = Mat4::perspective_rh(0.62, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(8.0, 0.0, 8.0), Vec3::Y);
            let mut frame = frame_of(vec![]);
            frame.view_proj = view_proj;
            frame.camera_pos = eye;
            frame.shadows = false;
            frame.light.sun = Vec3::ZERO;
            frame.light.ambient = Vec3::ZERO;
            frame.light.hemi_sky = Vec3::ZERO;
            frame.light.hemi_ground = Vec3::ZERO;
            frame.light.sky = Vec3::ZERO;
            frame.light.fog_near = 500.0;
            frame.light.fog_far = 1000.0;
            frame.toon.cloud_shadow = 0.0;
            frame.radiance = Radiance { bloom: 0.0, gi: 1.0, gi_range: 32.0, ..Radiance::default() };
            // (a row of pixels copies out in whole multiples of 256 bytes)
            let size = 192u32;
            let compute = r.indirect_on_gpu();
            // (twice: the field also reads what the picture last showed shining)
            pixels_of(&mut r, &device, &queue, &frame, size);
            let lit = pixels_of(&mut r, &device, &queue, &frame, size);
            frame.radiance.gi = 0.0;
            let unlit = pixels_of(&mut r, &device, &queue, &frame, size);
            // the brightness round a point of the ground, linear (the screen's values undone),
            // out of 255
            let bright = |rgba: &[u8], x: f32, z: f32| {
                let c = view_proj * Vec4::new(x, 0.0, z, 1.0);
                let (px, py) = (((c.x / c.w) * 0.5 + 0.5) * size as f32, (0.5 - (c.y / c.w) * 0.5) * size as f32);
                let linear = |v: u8| (v as f32 / 255.0).powf(2.2) * 255.0;
                let mut sum = 0.0;
                for dy in -2..=2i32 {
                    for dx in -2..=2i32 {
                        let i = ((py as i32 + dy) as usize * size as usize + (px as i32 + dx) as usize) * 4;
                        sum += linear(rgba[i]) * 0.2126 + linear(rgba[i + 1]) * 0.7152 + linear(rgba[i + 2]) * 0.0722;
                    }
                }
                sum / 25.0
            };
            let beside = bright(&lit, 7.5, 13.5);
            let behind = bright(&lit, 7.5, 4.5);
            let far = bright(&lit, 15.5, 13.5);
            let lava = bright(&lit, 2.0, 8.0);
            let lava_unlit = bright(&unlit, 2.0, 8.0);
            eprintln!("compute {compute}: beside the lava {beside:.1}, behind the wall {behind:.1}, far {far:.1}, the lava {lava:.1} ({lava_unlit:.1} with the indirect light off), beside with it off {:.1}", bright(&unlit, 7.5, 13.5));
            assert!(lava > 60.0 && lava_unlit > 60.0, "the lava shines of itself: {lava:.1}, {lava_unlit:.1}");
            if compute {
                assert!(beside > 5.0, "the ground beside the lava is lit by it: {beside:.1}");
                assert!(beside > behind * 4.0, "behind the wall it isn't: {behind:.1} against {beside:.1}");
                assert!(behind < far + 4.0, "behind the wall about as dark as far off: {behind:.1}, {far:.1}");
                assert!(bright(&unlit, 7.5, 13.5) < beside / 4.0, "nothing of it with the indirect light off: {:.1}", bright(&unlit, 7.5, 13.5));
            } else {
                assert!(beside < 2.0 && behind < 2.0, "no indirect light without compute shaders: {beside:.1}, {behind:.1}");
            }
        }
    }

    /// An editor's marks on the floor under the water show through its surface: a 12 x 12
    /// sea, its floor at -2, its surface at 0, a roof at 1 over its south-east corner (x and z
    /// 7 to 10). A magenta mark on the floor in the open water shows, tinted by the water over
    /// it as the floor is (it's drawn before the see-through water); one under the roof is
    /// hidden by it as before; and drawn as any shape (`marks_through_water` off) the water
    /// hides the open one too, as it did. Where there's no mark, the picture is the same.
    #[test]
    fn marks_under_the_water_show_through_it_and_not_through_a_roof() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the marks under the water not checked");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            let n = 12i32;
            // the cells, with the ring round the map: the sea (terrain 0) at -2 everywhere
            let mut cells = vec![];
            for _ in -1..=n {
                for _ in -1..=n {
                    cells.extend_from_slice(&[0, (-2i8) as u8, 255, 255]);
                }
            }
            // the palette (as `a_glow_lights_the_cell_beside_it...`'s): a sandy floor, water 1
            let mut palette = vec![0u8; 19 * 4];
            palette[..16].copy_from_slice(&[180, 160, 120, 255, 170, 150, 110, 255, 1, 128, 1, 0, 90, 80, 60, 255]);
            r.set_world_ground(&device, &queue, "sea", &WorldGround { cells: &cells, size: [(n + 2) as u32, (n + 2) as u32], palette: &palette, palette_width: 1, level_height: 1.0 });
            r.set_world_place("sea", Place::default());
            // the floor's cell tops at -2 and the surface's at 0: a quad a cell, its middle in uv
            let quads = |y: f32| {
                let (mut v, mut i) = (vec![], vec![]);
                for z in 0..n {
                    for x in 0..n {
                        let base = v.len() as u32;
                        for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                            v.push(MapVertex { pos: [(x + dx) as f32, y, (z + dz) as f32], normal: [0.0, 1.0, 0.0], uv: [x as f32 + 0.5, z as f32 + 0.5], color: [1.0, 1.0, 1.0, 0.0], toon: 0.0, wind: [0; 4] });
                        }
                        i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                    }
                }
                (v, i)
            };
            let (v, i) = quads(-2.0);
            r.set_chunk(&device, "sea", "tops", (0, 0), &[(WHITE.to_string(), v, i)]);
            let (v, i) = quads(0.0);
            r.set_chunk(&device, "sea", WATER, (0, 0), &[(WHITE.to_string(), v, i)]);
            let corner = |x: f32, z: f32| MapVertex { pos: [x, 1.0, z], normal: [0.0, 1.0, 0.0], uv: [0.5, 0.5], color: [0.3, 0.3, 0.3, 1.0], toon: 0.0, wind: [0; 4] };
            r.set_chunk(&device, "sea", "buildings", (0, 0), &[(WHITE.to_string(), vec![corner(7.0, 7.0), corner(10.0, 7.0), corner(10.0, 10.0), corner(7.0, 10.0)], vec![0, 1, 2, 0, 2, 3])]);
            let mut frame = frame_of(vec![]);
            let eye = Vec3::new(6.0, 14.0, 6.5);
            frame.view_proj = Mat4::perspective_rh(1.0, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(6.0, 0.0, 6.0), Vec3::Y);
            frame.camera_pos = eye;
            frame.radiance = Radiance { bloom: 0.0, gi: 0.0, ..Radiance::default() };
            let mark = |x: f32, z: f32| Shape { kind: ShapeKind::Rect { width: 1.0, depth: 1.0 }, center: Vec3::new(x, -2.0 + 0.04, z), color: [1.0, 0.0, 1.0, 1.0], additive: false };
            let size = 192u32;
            let bare = pixels_of(&mut r, &device, &queue, &frame, size);
            frame.shapes = vec![mark(3.5, 4.5), mark(8.5, 8.5)];
            frame.marks_through_water = true;
            let marked = pixels_of(&mut r, &device, &queue, &frame, size);
            frame.marks_through_water = false;
            let as_before = pixels_of(&mut r, &device, &queue, &frame, size);
            // the colour at a point of the floor (x, -2, z), and how far two pictures are apart there
            let at = |rgba: &[u8], x: f32, z: f32| {
                let c = frame.view_proj * Vec4::new(x, -2.0, z, 1.0);
                let (px, py) = (((c.x / c.w) * 0.5 + 0.5) * size as f32, (0.5 - (c.y / c.w) * 0.5) * size as f32);
                let i = (py as usize * size as usize + px as usize) * 4;
                [rgba[i] as i32, rgba[i + 1] as i32, rgba[i + 2] as i32]
            };
            let apart = |a: &[u8], b: &[u8], x: f32, z: f32| at(a, x, z).iter().zip(at(b, x, z)).map(|(p, q)| (p - q).abs()).sum::<i32>();
            let open = at(&marked, 3.5, 4.5);
            eprintln!("open water: bare {:?}, marked {open:?}, as before {:?}; under the roof: {:?} / {:?}", at(&bare, 3.5, 4.5), at(&as_before, 3.5, 4.5), at(&bare, 8.5, 8.5), at(&marked, 8.5, 8.5));
            assert!(open[0] > open[1] + 60 && open[2] > open[1] + 60, "the mark under the water shows, magenta: {open:?}");
            assert!(apart(&bare, &as_before, 3.5, 4.5) <= 6, "drawn as any shape, the water hides it");
            assert!(apart(&bare, &marked, 8.5, 8.5) <= 6, "the roof hides the one under it");
            assert!(apart(&bare, &marked, 5.5, 2.5) <= 6, "the water's left as it was where there's no mark");
        }
    }

    /// `Frame::water_opacity` as it's drawn: the game's 1 (and anything a hair under it, or
    /// not a number) is 1, a hair over 0 is 0, the rest kept, all in 0 to 1
    #[test]
    fn water_opacity_is_snapped_at_its_ends() {
        assert_eq!(water_opacity(1.0), 1.0);
        assert_eq!(water_opacity(0.9995), 1.0);
        assert_eq!(water_opacity(7.0), 1.0);
        assert_eq!(water_opacity(f32::NAN), 1.0);
        assert_eq!(water_opacity(0.0), 0.0);
        assert_eq!(water_opacity(0.0005), 0.0);
        assert_eq!(water_opacity(-3.0), 0.0);
        assert_eq!(water_opacity(0.2), 0.2);
        // the shader thins it under the same line the CPU draws it whole from
        assert!(SHADER.contains("return g.editor.z < 0.999;"), "water_thinned at WATER_FULL");
        assert_eq!(WATER_FULL, 0.999);
    }

    /// An editor can hide the water or see through it to its floor (`Frame::water_opacity`): a
    /// 12 x 12 sea, its floor at -10 (deeper than the water lets anything through), its surface
    /// at 0, looked at from above. At 1 the floor is hidden by the water; at 0 the picture is the
    /// floor's with no water at all; at 0.2 the floor shows, nearer that than the water at 1;
    /// and a hair under 1 is the water at 1, the same picture.
    #[test]
    fn an_editor_hides_the_water_or_sees_through_it_to_its_floor() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the water hidden for an editor not checked");
        }
        for (device, queue) in devices {
            let n = 12i32;
            let deep = -10i8;
            let mut cells = vec![];
            for _ in -1..=n {
                for _ in -1..=n {
                    cells.extend_from_slice(&[0, deep as u8, 255, 255]);
                }
            }
            // the palette (as `marks_under_the_water_show_through_it...`'s): water 1
            let mut palette = vec![0u8; 19 * 4];
            palette[..16].copy_from_slice(&[180, 160, 120, 255, 170, 150, 110, 255, 1, 128, 1, 0, 90, 80, 60, 255]);
            let quads = |y: f32| {
                let (mut v, mut i) = (vec![], vec![]);
                for z in 0..n {
                    for x in 0..n {
                        let base = v.len() as u32;
                        for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                            v.push(MapVertex { pos: [(x + dx) as f32, y, (z + dz) as f32], normal: [0.0, 1.0, 0.0], uv: [x as f32 + 0.5, z as f32 + 0.5], color: [1.0, 1.0, 1.0, 0.0], toon: 0.0, wind: [0; 4] });
                        }
                        i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                    }
                }
                (v, i)
            };
            // the sea, and the same floor with no water over it
            let scene = |water: bool| {
                let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
                r.set_world_ground(&device, &queue, "sea", &WorldGround { cells: &cells, size: [(n + 2) as u32, (n + 2) as u32], palette: &palette, palette_width: 1, level_height: 1.0 });
                r.set_world_place("sea", Place::default());
                let (v, i) = quads(f32::from(deep));
                r.set_chunk(&device, "sea", "tops", (0, 0), &[(WHITE.to_string(), v, i)]);
                if water {
                    let (v, i) = quads(0.0);
                    r.set_chunk(&device, "sea", WATER, (0, 0), &[(WHITE.to_string(), v, i)]);
                }
                r
            };
            let mut frame = frame_of(vec![]);
            let eye = Vec3::new(6.0, 24.0, 6.5);
            frame.view_proj = Mat4::perspective_rh(0.8, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(6.0, f32::from(deep), 6.0), Vec3::Y);
            frame.camera_pos = eye;
            frame.radiance = Radiance { bloom: 0.0, gi: 0.0, ..Radiance::default() };
            let size = 128u32;
            let mut dry = scene(false);
            let floor = pixels_of(&mut dry, &device, &queue, &frame, size);
            let mut r = scene(true);
            let mut at = |opacity: f32| {
                frame.water_opacity = opacity;
                pixels_of(&mut r, &device, &queue, &frame, size)
            };
            let (full, hair, clear, hidden) = (at(1.0), at(0.9995), at(0.2), at(0.0));
            // how far two pictures are apart, a pixel's channels on average, over the middle
            // (the floor under the open water, away from the map's edges)
            let apart = |a: &[u8], b: &[u8]| {
                let (lo, hi) = (size as usize / 4, size as usize * 3 / 4);
                let mut sum = 0i64;
                for y in lo..hi {
                    for x in lo..hi {
                        let i = (y * size as usize + x) * 4;
                        sum += (0..3).map(|c| (a[i + c] as i64 - b[i + c] as i64).abs()).sum::<i64>();
                    }
                }
                sum as f32 / ((hi - lo) * (hi - lo) * 3) as f32
            };
            let (water, thin, none) = (apart(&full, &floor), apart(&clear, &floor), apart(&hidden, &floor));
            eprintln!("from the floor with no water: the water at 1 {water:.2}, at 0.2 {thin:.2}, hidden {none:.2}");
            assert!(water > 10.0, "at 1 the water hides a floor 10 levels down: {water:.2}");
            assert!(none < 0.5, "hidden, the picture is the floor's as if there were no water: {none:.2}");
            assert!(thin < water * 0.5, "see-through at 0.2, the floor comes up: {thin:.2} against {water:.2}");
            assert!(thin > none, "but the water still tints it: {thin:.2}");
            assert_eq!(full, hair, "a hair under 1 is the water as the game draws it");
        }
    }

    /// With the water hidden for an editor, what was under it reads as ground and void, not
    /// sea: a 12 x 12 sea of a terrain whose cliff colour is blue, its floor at -10, a shelf at
    /// -6 along its north (its face down to the floor, facing the eye), and an Abyss 4 x 4 in
    /// the middle (its walls down to -14, its top closing it there). Hidden, the shelf's face is
    /// the seabed's rock (no blue lead) and the Abyss, walls and top, is dark; at 1 the face is
    /// the terrain's blue, as the game draws it.
    #[test]
    fn an_editor_hiding_the_water_shows_its_cliffs_as_rock_and_the_abyss_dark() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the Abyss with the water hidden not checked");
        }
        let n = 12i32;
        let (floor, shelf, foot) = (-10i8, -6i8, -14.0f32);
        let pit = |x: i32, z: i32| (4..8).contains(&x) && (4..8).contains(&z);
        // (the Abyss's level: `content::ABYSS`, the shader's ABYSS_LEVEL)
        let level = |x: i32, z: i32| if pit(x, z) { i8::MIN } else if z < 3 { shelf } else { floor };
        let mut cells = vec![];
        for z in -1..=n {
            for x in -1..=n {
                cells.extend_from_slice(&[0, level(x.clamp(0, n - 1), z.clamp(0, n - 1)) as u8, 255, 255]);
            }
        }
        // one terrain: water 1, its cliff colour blue
        let mut palette = vec![0u8; 19 * 4];
        palette[..16].copy_from_slice(&[180, 160, 120, 255, 170, 150, 110, 255, 1, 128, 1, 0, 40, 90, 150, 255]);
        let (mut tops, mut tops_i) = (vec![], vec![]);
        let (mut faces, mut faces_i) = (vec![], vec![]);
        // a quad, both ways round
        let quad = |v: &mut Vec<MapVertex>, i: &mut Vec<u32>, corners: [[f32; 3]; 4], normal: [f32; 3], uv: [f32; 2], rocky: f32| {
            let base = v.len() as u32;
            for pos in corners {
                v.push(MapVertex { pos, normal, uv, color: [1.0, 1.0, 1.0, rocky], toon: 0.0, wind: [0; 4] });
            }
            i.extend([base, base + 1, base + 2, base, base + 2, base + 3, base, base + 2, base + 1, base, base + 3, base + 2]);
        };
        for z in 0..n {
            for x in 0..n {
                let (fx, fz) = (x as f32, z as f32);
                let y = if pit(x, z) { foot } else { f32::from(level(x, z)) };
                quad(&mut tops, &mut tops_i, [[fx, y, fz], [fx + 1.0, y, fz], [fx + 1.0, y, fz + 1.0], [fx, y, fz + 1.0]], [0.0, 1.0, 0.0], [fx + 0.5, fz + 0.5], 0.0);
            }
        }
        // the shelf's face (cells z 2, facing +z), and the Abyss's north wall (cells z 3)
        let (s, f) = (f32::from(shelf), f32::from(floor));
        for x in 0..n {
            let fx = x as f32;
            quad(&mut faces, &mut faces_i, [[fx, s, 3.0], [fx + 1.0, s, 3.0], [fx + 1.0, f, 3.0], [fx, f, 3.0]], [0.0, 0.0, 1.0], [fx + 0.5, 2.5], 1.0);
        }
        for x in 4..8 {
            let fx = x as f32;
            quad(&mut faces, &mut faces_i, [[fx, f, 4.0], [fx + 1.0, f, 4.0], [fx + 1.0, foot, 4.0], [fx, foot, 4.0]], [0.0, 0.0, 1.0], [fx + 0.5, 3.5], 1.0);
        }
        let mut frame = frame_of(vec![]);
        let eye = Vec3::new(6.0, 10.0, 20.0);
        let view_proj = Mat4::perspective_rh(0.9, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(6.0, -10.0, 5.0), Vec3::Y);
        frame.view_proj = view_proj;
        frame.camera_pos = eye;
        frame.radiance = Radiance { bloom: 0.0, gi: 0.0, ..Radiance::default() };
        let size = 128u32;
        // the mean colour round where a point of the world is drawn
        let mean_at = |px: &[u8], at: Vec3| {
            let c = view_proj.project_point3(at);
            let (cx, cy) = (((c.x * 0.5 + 0.5) * size as f32) as i32, ((0.5 - c.y * 0.5) * size as f32) as i32);
            let mut sum = [0f32; 3];
            for y in cy - 2..=cy + 2 {
                for x in cx - 2..=cx + 2 {
                    let i = (y as usize * size as usize + x as usize) * 4;
                    for (k, s) in sum.iter_mut().enumerate() {
                        *s += f32::from(px[i + k]) / 25.0;
                    }
                }
            }
            sum
        };
        let luminance = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let blue_lead = |c: [f32; 3]| c[2] - (c[0] + c[1]) / 2.0;
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            r.set_world_ground(&device, &queue, "sea", &WorldGround { cells: &cells, size: [(n + 2) as u32, (n + 2) as u32], palette: &palette, palette_width: 1, level_height: 1.0 });
            r.set_world_place("sea", Place::default());
            r.set_chunk(&device, "sea", "tops", (0, 0), &[(WHITE.to_string(), tops.clone(), tops_i.clone())]);
            r.set_chunk(&device, "sea", CLIFFS, (0, 0), &[(WHITE.to_string(), faces.clone(), faces_i.clone())]);
            let mut at = |opacity: f32| {
                frame.water_opacity = opacity;
                pixels_of(&mut r, &device, &queue, &frame, size)
            };
            let (full, hidden) = (at(1.0), at(0.0));
            let (cliff, wall, top) = (Vec3::new(9.5, -8.0, 3.0), Vec3::new(6.0, -11.0, 4.0), Vec3::new(6.0, foot, 5.0));
            for (name, px) in [("at 1", &full), ("hidden", &hidden)] {
                eprintln!("{name}: cliff {:?}, the Abyss's wall {:?}, its top {:?}", mean_at(px, cliff), mean_at(px, wall), mean_at(px, top));
            }
            assert!(blue_lead(mean_at(&full, cliff)) > 15.0, "at 1 the face is the terrain's blue: {:?}", mean_at(&full, cliff));
            assert!(blue_lead(mean_at(&hidden, cliff)) <= 15.0, "hidden, the face is the seabed's rock: {:?}", mean_at(&hidden, cliff));
            assert!(luminance(mean_at(&hidden, wall)) <= 30.0, "hidden, the Abyss's wall is dark: {:?}", mean_at(&hidden, wall));
            assert!(luminance(mean_at(&hidden, top)) <= 30.0, "hidden, the Abyss's top is dark: {:?}", mean_at(&hidden, top));
            assert!(blue_lead(mean_at(&full, wall)) > 15.0, "at 1 the Abyss's wall is the terrain's own colour, as the game draws it: {:?}", mean_at(&full, wall));
        }
    }

    #[test]
    fn what_lies_under_the_water_shows_through_it_dimmed_red_first() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the see-through water not checked");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            let (w, h) = (16i32, 16i32);
            // the cells, with the ring round the map: a light grey floor (terrain 0) three
            // levels under the sea, the ring on level 0
            let mut cells = vec![];
            for z in -1..=h {
                for x in -1..=w {
                    let inside = (0..w).contains(&x) && (0..h).contains(&z);
                    cells.extend_from_slice(&[0, if inside { (-3i8) as u8 } else { 0 }, 255, 255]);
                }
            }
            // the palette (see `a_glow_lights_the_cell_beside_it_and_not_the_one_behind_a_wall`):
            // one plain dry terrain
            let rows = 19;
            let mut palette = vec![0u8; rows * 4];
            palette[0..4].copy_from_slice(&[200, 200, 200, 255]);
            palette[4..8].copy_from_slice(&[200, 200, 200, 255]);
            palette[8..12].copy_from_slice(&[1, 128, 0, 0]);
            palette[12..16].copy_from_slice(&[90, 90, 90, 255]);
            r.set_world_ground(&device, &queue, "sea", &WorldGround { cells: &cells, size: [(w + 2) as u32, (h + 2) as u32], palette: &palette, palette_width: 1, level_height: 1.0 });
            r.set_world_place("sea", Place::default());
            // the floor's tops at y -3 and the sea's surface over them at 0: a quad a cell
            let quads = |y: f32| {
                let (mut v, mut i) = (vec![], vec![]);
                for z in 0..h {
                    for x in 0..w {
                        let base = v.len() as u32;
                        for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                            v.push(MapVertex { pos: [(x + dx) as f32, y, (z + dz) as f32], normal: [0.0, 1.0, 0.0], uv: [x as f32 + 0.5, z as f32 + 0.5], color: [1.0, 1.0, 1.0, 0.0], toon: 0.0, wind: [0; 4] });
                        }
                        i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                    }
                }
                vec![(WHITE.to_string(), v, i)]
            };
            r.set_chunk(&device, "sea", "tops", (0, 0), &quads(-3.0));
            // a red block standing on the floor, its top a level under the surface
            let (mut v, mut i) = (vec![], vec![]);
            let top = |x: f32, z: f32| MapVertex { pos: [x, -1.0, z], normal: [0.0, 1.0, 0.0], uv: [0.5, 0.5], color: [0.9, 0.1, 0.1, 1.0], toon: 0.0, wind: [0; 4] };
            v.extend([top(3.0, 6.0), top(6.0, 6.0), top(6.0, 10.0), top(3.0, 10.0)]);
            i.extend([0, 1, 2, 0, 2, 3]);
            r.set_chunk(&device, "sea", "buildings", (0, 0), &[(WHITE.to_string(), v, i)]);
            // noon, straight above the map's middle, no fog
            let eye = Vec3::new(8.0, 30.0, 8.001);
            let view_proj = Mat4::perspective_rh(0.62, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(8.0, 0.0, 8.0), Vec3::Y);
            let mut frame = frame_of(vec![]);
            frame.view_proj = view_proj;
            frame.camera_pos = eye;
            frame.shadows = false;
            frame.light.fog_near = 500.0;
            frame.light.fog_far = 1000.0;
            frame.toon.cloud_shadow = 0.0;
            frame.radiance = Radiance { bloom: 0.0, gi: 0.0, ..Radiance::default() };
            let size = 192u32;
            let dry = pixels_of(&mut r, &device, &queue, &frame, size);
            r.set_chunk(&device, "sea", WATER, (0, 0), &quads(0.0));
            // (the water at eight moments over its waves' cycle, 2.63 s: what's under it shows
            // between its crests, wherever they pass at a given moment)
            let wets: Vec<Vec<u8>> = (0..8)
                .map(|k| {
                    frame.time = k as f32 * 0.33;
                    pixels_of(&mut r, &device, &queue, &frame, size)
                })
                .collect();
            // the colour round a point of the picture over (x, z), linear, out of 1
            let at = |rgba: &[u8], x: f32, z: f32| {
                let c = view_proj * Vec4::new(x, 0.0, z, 1.0);
                let (px, py) = (((c.x / c.w) * 0.5 + 0.5) * size as f32, (0.5 - (c.y / c.w) * 0.5) * size as f32);
                let mut sum = Vec3::ZERO;
                for dy in -2..=2i32 {
                    for dx in -2..=2i32 {
                        let i = ((py as i32 + dy) as usize * size as usize + (px as i32 + dx) as usize) * 4;
                        sum += Vec3::new(rgba[i] as f32, rgba[i + 1] as f32, rgba[i + 2] as f32).map(|v| (v / 255.0).powf(2.2));
                    }
                }
                sum / 25.0
            };
            // (each at its clearest moment, between the crests going by: the block at its
            // reddest, the floor at its darkest, the crests' strokes and dabs only lighting it)
            let block = wets.iter().map(|w| at(w, 4.5, 8.0)).max_by(|a, b| (a.x / a.y).total_cmp(&(b.x / b.y))).unwrap();
            let floor = wets.iter().map(|w| at(w, 12.5, 8.0)).min_by(|a, b| a.length().total_cmp(&b.length())).unwrap();
            let floor_dry = at(&dry, 12.5, 8.0);
            // the block shows through, redder than the floor beside it (it's drawn, not hidden)
            assert!(block.x > floor.x && block.x > block.y * 2.0 && floor.x < floor.y, "the red block under the water shows: {block:?} by the floor {floor:?}");
            // the floor shows too, dimmed, its red going first
            assert!(floor.length() < floor_dry.length(), "the floor under the water is darker than dry: {floor:?} against {floor_dry:?}");
            assert!(floor.x / floor_dry.x < floor.z / floor_dry.z, "red goes first: {floor:?} against {floor_dry:?}");
            assert!(floor.x > 0.03, "a floor three levels down still shows: {floor:?}");
            // the `waves:0`, `waves:1` and `waves:2` hooks take: the same moment, the waves
            // painted alone, summed alone, summed with the sky and the sun they mirror and their
            // foam, or all that with the water's grain
            frame.time = 0.0;
            r.waves = 0;
            let alone = pixels_of(&mut r, &device, &queue, &frame, size);
            r.waves = 1;
            let summed = pixels_of(&mut r, &device, &queue, &frame, size);
            r.waves = 2;
            let smooth = pixels_of(&mut r, &device, &queue, &frame, size);
            r.waves = 3;
            assert_ne!(alone, wets[0], "the sea's waves summed or painted alone look different");
            assert_ne!(summed, wets[0], "the sea mirrors the sky, or not");
            assert_ne!(smooth, wets[0], "the water has its grain, or not");
        }
    }

    #[test]
    fn a_rim_at_its_surface_shows_its_bevel_and_one_shade_down_its_face() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the water's rim not checked");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            let (w, h) = (16i32, 16i32);
            // a water rim (terrain 1) at its surface, level 0, west of x 4; a grey floor
            // (terrain 0) three levels down east of it; the ring on level 0
            let mut cells = vec![];
            for z in -1..=h {
                for x in -1..=w {
                    let floor = (4..w).contains(&x) && (0..h).contains(&z);
                    cells.extend_from_slice(&[u8::from(x < 4), if floor { (-3i8) as u8 } else { 0 }, 255, 255]);
                }
            }
            let rows = 19;
            let mut palette = vec![0u8; rows * 2 * 4];
            let mut put = |t: usize, row: usize, v: [u8; 4]| palette[(row * 2 + t) * 4..(row * 2 + t) * 4 + 4].copy_from_slice(&v);
            put(0, 0, [200, 200, 200, 255]);
            put(0, 1, [200, 200, 200, 255]);
            put(0, 2, [1, 128, 0, 0]);
            put(0, 3, [90, 90, 90, 255]);
            put(1, 0, [40, 110, 160, 255]);
            put(1, 1, [90, 170, 200, 255]);
            put(1, 2, [1, 128, 1, 0]);
            // (the rim's rock green, to tell from the sand of a floor painted at the surface)
            put(1, 3, [20, 230, 20, 255]);
            r.set_world_ground(&device, &queue, "rim", &WorldGround { cells: &cells, size: [(w + 2) as u32, (h + 2) as u32], palette: &palette, palette_width: 2, level_height: 1.0 });
            r.set_world_place("rim", Place::default());
            let quad = |v: &mut Vec<MapVertex>, i: &mut Vec<u32>, ps: [[f32; 3]; 4], n: [f32; 3], uv: [f32; 2], rock: f32| {
                let base = v.len() as u32;
                v.extend(ps.map(|pos| MapVertex { pos, normal: n, uv, color: [1.0, 1.0, 1.0, rock], toon: 0.0, wind: [0; 4] }));
                i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            };
            // as `world::mesh` draws it: the floor's tops; the rim's floor a hair under its
            // surface, bevelled down to the deep water (all rock down its bevel here, so it
            // tells from the sand a solid surface shows); its face down from the bevel's foot;
            // the surface over all
            let (c, sink) = (crate::shore::BEVEL, 0.02);
            let (mut v, mut i) = (vec![], vec![]);
            let (mut fv, mut fi) = (vec![], vec![]);
            let (mut sv, mut si) = (vec![], vec![]);
            for z in 0..h {
                for x in 0..w {
                    let (fx, fz) = (x as f32, z as f32);
                    let uv = [fx + 0.5, fz + 0.5];
                    if x >= 4 {
                        quad(&mut v, &mut i, [[fx, -3.0, fz], [fx + 1.0, -3.0, fz], [fx + 1.0, -3.0, fz + 1.0], [fx, -3.0, fz + 1.0]], [0.0, 1.0, 0.0], uv, 0.0);
                    } else if x == 3 {
                        quad(&mut v, &mut i, [[fx, -sink, fz], [4.0 - c, -sink, fz], [4.0 - c, -sink, fz + 1.0], [fx, -sink, fz + 1.0]], [0.0, 1.0, 0.0], uv, 0.0);
                        let n = Vec3::new(c, c, 0.0).normalize().to_array();
                        quad(&mut v, &mut i, [[4.0 - c, -sink, fz], [4.0, -sink - c, fz], [4.0, -sink - c, fz + 1.0], [4.0 - c, -sink, fz + 1.0]], n, uv, 1.0);
                    } else {
                        quad(&mut v, &mut i, [[fx, -sink, fz], [fx + 1.0, -sink, fz], [fx + 1.0, -sink, fz + 1.0], [fx, -sink, fz + 1.0]], [0.0, 1.0, 0.0], uv, 0.0);
                    }
                    quad(&mut sv, &mut si, [[fx, 0.0, fz], [fx + 1.0, 0.0, fz], [fx + 1.0, 0.0, fz + 1.0], [fx, 0.0, fz + 1.0]], [0.0, 1.0, 0.0], uv, 0.0);
                }
                let fz = z as f32;
                quad(&mut fv, &mut fi, [[4.0, -3.0, fz], [4.0, -c, fz], [4.0, -c, fz + 1.0], [4.0, -3.0, fz + 1.0]], [1.0, 0.0, 0.0], [3.5, fz + 0.5], 1.0);
            }
            r.set_chunk(&device, "rim", "tops", (0, 0), &[(WHITE.to_string(), v, i)]);
            r.set_chunk(&device, "rim", CLIFFS, (0, 0), &[(WHITE.to_string(), fv, fi)]);
            r.set_chunk(&device, "rim", WATER, (0, 0), &[(WHITE.to_string(), sv, si)]);
            // noon, looking west at the rim from over the deep water, a black sky
            let eye = Vec3::new(12.0, 5.0, 8.0);
            let view_proj = Mat4::perspective_rh(0.9, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(4.0, -0.5, 8.0), Vec3::Y);
            let mut frame = frame_of(vec![]);
            frame.view_proj = view_proj;
            frame.camera_pos = eye;
            frame.shadows = false;
            frame.light.sky = Vec3::ZERO;
            frame.light.fog_near = 500.0;
            frame.light.fog_far = 1000.0;
            frame.toon.cloud_shadow = 0.0;
            frame.radiance = Radiance { bloom: 0.0, gi: 0.0, ..Radiance::default() };
            let size = 192u32;
            let wet = pixels_of(&mut r, &device, &queue, &frame, size);
            // the colour where the view meets a point (on the surface in front of it), linear
            let rgb = |x: f32, y: f32, z: f32| {
                let c = view_proj * Vec4::new(x, y, z, 1.0);
                let (px, py) = (((c.x / c.w) * 0.5 + 0.5) * size as f32, (0.5 - (c.y / c.w) * 0.5) * size as f32);
                let i = (py as usize * size as usize + px as usize) * 4;
                let lin = |v: u8| (v as f32 / 255.0).powf(2.2);
                [lin(wet[i]), lin(wet[i + 1]), lin(wet[i + 2])]
            };
            let at = |x: f32, y: f32, z: f32| {
                let [r, g, b] = rgb(x, y, z);
                r * 0.2126 + g * 0.7152 + b * 0.0722
            };
            // its bevel seen as it's drawn (green rock), over its face and through the surface
            // over it (the view there meets it a little further on), never a floor painted at
            // the surface (sand), as its level floor is
            let green = |[r, g, b]: [f32; 3]| g / (r + b).max(1e-4);
            let level = green(rgb(2.0, 0.0, 8.0));
            for (x, y) in [(4.01, -0.1), (4.01, -0.16), (3.9, 0.0)] {
                let bevel = green(rgb(x, y, 8.0));
                assert!(bevel > level * 1.3, "the rim's bevel at {x}, {y} seen through the water as drawn: {bevel:.2} against its level floor's {level:.2}");
            }
            // its face one shade from its top down to its foot, as deep as the floor there (the
            // darkest of a few points each, off the rock's bright seams): no band of a
            // shallower shade at its top, whose foot would move as the view turns
            let darkest = |ys: &[f32]| ys.iter().map(|&y| at(4.01, y, 8.0)).fold(f32::MAX, f32::min);
            let top = darkest(&[-0.26, -0.3, -0.34, -0.38]);
            let wall = darkest(&[-0.6, -0.8, -1.0, -1.2, -1.4, -1.6, -1.8, -2.0, -2.2, -2.4, -2.6, -2.8]);
            assert!(top > 0.02 && (top - wall).abs() < 0.15 * wall.max(top), "the rim's face one shade down: {top:.3} at its top, {wall:.3} under it");
        }
    }

    /// `frame_of`'s at night: nothing lit (the floor black, the sky too), no shadows, clouds,
    /// fog, bloom or indirect light: what shows is what shines of itself.
    fn night() -> Frame {
        let mut frame = frame_of(vec![]);
        frame.shadows = false;
        frame.light.sun = Vec3::ZERO;
        frame.light.ambient = Vec3::ZERO;
        frame.light.hemi_sky = Vec3::ZERO;
        frame.light.hemi_ground = Vec3::ZERO;
        frame.light.sky = Vec3::ZERO;
        frame.light.fog_near = 500.0;
        frame.light.fog_far = 1000.0;
        frame.toon.cloud_shadow = 0.0;
        frame.radiance = Radiance { bloom: 0.0, gi: 0.0, ..Radiance::default() };
        frame
    }

    /// A batch of particles on the built-in white texture, facing the eye, glow 0: one at each
    /// of `at`, `size` cells wide, in `color`.
    fn particle_batch(blend: ParticleBlend, at: &[Vec3], size: f32, color: [f32; 4]) -> ParticleBatch {
        ParticleBatch {
            texture: WHITE.to_string(),
            blend,
            lit: false,
            glow: 0.0,
            soft: 0.0,
            facing: ParticleFacing::Camera,
            pixelated: false,
            pixel_style: PixelStyle::Auto,
            mesh: None,
            instances: at.iter().map(|p| ParticleInstance { pos: p.to_array(), size: [size; 2], color, ..Default::default() }).collect(),
        }
    }

    /// The colour (the screen's values) where a point of the world is drawn in a picture `size`
    /// pixels a side.
    fn color_at(rgba: &[u8], view_proj: Mat4, size: u32, p: Vec3) -> [i32; 3] {
        let c = view_proj.project_point3(p);
        let (x, y) = (((c.x * 0.5 + 0.5) * size as f32) as usize, ((0.5 - c.y * 0.5) * size as f32) as usize);
        let i = (y * size as usize + x) * 4;
        [rgba[i] as i32, rgba[i + 1] as i32, rgba[i + 2] as i32]
    }

    /// Particles over the grey floor at night (black: nothing lights it), the camera looking
    /// down at it, on the three test devices (WebGPU, WebGL 2's limits, OpenGL). Added ones show
    /// their colour where they stand and nothing round them, brighter at glow 2 than at glow 0;
    /// blended ones are laid back to front whatever their order in their batch; a cut-out one
    /// hides what stands behind it (an added one further down the same line of sight); and with
    /// no particles, or batches that draw nothing (none in them, a texture that isn't there), the
    /// picture is the one from before any were drawn.
    #[test]
    fn particles_shine_where_they_stand_and_cut_outs_hide_what_is_behind() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the particles not checked");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            floor(&mut r, &device);
            let mut frame = night();
            let (view_proj, size) = (frame.view_proj, 128u32);
            let at = |rgba: &[u8], p: Vec3| color_at(rgba, view_proj, size, p);
            let bare = pixels_of(&mut r, &device, &queue, &frame, size);
            // three added ones, green, a little over the floor
            let spots = [Vec3::new(-1.5, 0.3, 0.0), Vec3::new(0.0, 0.3, 1.5), Vec3::new(1.5, 0.3, -1.0)];
            let green = |glow: f32, g: f32| ParticleBatch { glow, ..particle_batch(ParticleBlend::Additive, &spots, 0.6, [0.0, g, 0.0, 1.0]) };
            frame.particles = vec![green(0.0, 0.6)];
            let added = pixels_of(&mut r, &device, &queue, &frame, size);
            for p in spots {
                let (c, was) = (at(&added, p), at(&bare, p));
                assert!(c[1] > 150 && c[0] < 20 && c[2] < 20, "an added particle shows its green where it stands: {c:?}");
                assert!(was.iter().all(|&v| v < 20), "where the floor was black: {was:?}");
            }
            let off = at(&added, Vec3::new(-1.5, 0.0, 2.5));
            assert!(off.iter().all(|&v| v < 20), "and nothing round them: {off:?}");
            // a dim green: brighter at glow 2 than at glow 0
            frame.particles = vec![green(0.0, 0.2)];
            let plain = pixels_of(&mut r, &device, &queue, &frame, size);
            frame.particles = vec![green(2.0, 0.2)];
            let glowing = pixels_of(&mut r, &device, &queue, &frame, size);
            for p in spots {
                let (a, b) = (at(&plain, p)[1], at(&glowing, p)[1]);
                assert!(a > 60 && b > a + 30, "glow 2 brighter than glow 0: {b} against {a}");
            }
            // two blended ones down one line of sight from the eye, the nearer red, the further
            // blue, the nearer listed first: laid back to front, the red one over the blue
            let (near, far) = (Vec3::new(0.0, 2.0, 2.0), Vec3::new(0.0, 1.0, 1.0));
            let mut blended = particle_batch(ParticleBlend::Alpha, &[near, far], 0.8, [0.6, 0.0, 0.0, 0.6]);
            blended.instances[1].color = [0.0, 0.0, 0.6, 0.6];
            frame.particles = vec![blended];
            let c = at(&pixels_of(&mut r, &device, &queue, &frame, size), far);
            assert!(c[0] > c[2] + 40 && c[2] > 40 && c[1] < 20, "the nearer red over the further blue: {c:?}");
            // an added one down that line alone, then with a cut-out one nearer the eye
            frame.particles = vec![particle_batch(ParticleBlend::Additive, &[far], 0.5, [0.0, 0.6, 0.0, 1.0])];
            let alone = at(&pixels_of(&mut r, &device, &queue, &frame, size), far);
            frame.particles.push(particle_batch(ParticleBlend::Cutout, &[near], 0.8, [0.6, 0.0, 0.0, 1.0]));
            let hidden = at(&pixels_of(&mut r, &device, &queue, &frame, size), far);
            assert!(alone[1] > 150, "the added one shows alone: {alone:?}");
            assert!(hidden[0] > 150 && hidden[1] < 20, "the cut-out one in front hides it: {hidden:?}");
            // nothing drawn: the picture as it was
            frame.particles = vec![];
            assert!(pixels_of(&mut r, &device, &queue, &frame, size) == bare, "no particles: the picture from before any were drawn");
            frame.particles = vec![particle_batch(ParticleBlend::Additive, &[], 1.0, [1.0; 4]), ParticleBatch { texture: "nowhere".into(), ..particle_batch(ParticleBlend::Alpha, &spots, 0.6, [1.0; 4]) }];
            assert!(pixels_of(&mut r, &device, &queue, &frame, size) == bare, "batches that draw nothing: the same");
        }
    }

    /// Glowing particles shine into what the bloom and the indirect light read, as a glowing
    /// terrain does. A 24 x 24 grey world map at night (nothing lights it), the camera straight
    /// above its middle, an added orange batch of glow 2 standing a cell over its middle. With
    /// the bloom on and a threshold nothing reaches, the ground round it is brighter than with
    /// the same batch at glow 0 (what blooms is its shine, not its colour). On WebGPU with the
    /// indirect light on, the ground two cells beside it is lit by it (brighter than far off, and
    /// as dark as far off with the indirect light off in the Options); on WebGL 2's limits and
    /// OpenGL the frame draws all the same and nothing beside it is lit. 64 glow 4 particles on
    /// one spot (and their shine clamped) leave the frame below white away from them.
    #[test]
    fn glowing_particles_bloom_and_light_the_ground_beside_them() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the particles' shine not checked");
        }
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            let n = 24i32;
            // the grey cells, the ring round the map too, all on level 0, and the palette's one
            // column (crate::world's 19 rows: see the lava test)
            let cells: Vec<u8> = (0..(n + 2) * (n + 2)).flat_map(|_| [0, 0, 255, 255]).collect();
            let mut palette = vec![0u8; 19 * 4];
            for (row, v) in [[128, 128, 128, 255], [136, 136, 136, 255], [1, 128, 0, 0], [90, 90, 90, 255]].into_iter().enumerate() {
                palette[row * 4..row * 4 + 4].copy_from_slice(&v);
            }
            r.set_world_ground(&device, &queue, "grey", &WorldGround { cells: &cells, size: [(n + 2) as u32; 2], palette: &palette, palette_width: 1, level_height: 1.0 });
            r.set_world_place("grey", Place::default());
            let (mut v, mut i) = (vec![], vec![]);
            for z in 0..n {
                for x in 0..n {
                    let base = v.len() as u32;
                    for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                        v.push(MapVertex { pos: [(x + dx) as f32, 0.0, (z + dz) as f32], normal: [0.0, 1.0, 0.0], uv: [x as f32 + 0.5, z as f32 + 0.5], color: [1.0, 1.0, 1.0, 0.0], toon: 0.0, wind: [0; 4] });
                    }
                    i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                }
            }
            r.set_chunk(&device, "grey", "tops", (0, 0), &[(WHITE.to_string(), v, i)]);
            let mid = n as f32 / 2.0;
            let eye = Vec3::new(mid, 36.0, mid + 0.001);
            let view_proj = Mat4::perspective_rh(0.7, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(mid, 0.0, mid), Vec3::Y);
            let mut frame = night();
            frame.view_proj = view_proj;
            frame.camera_pos = eye;
            let size = 192u32;
            // the brightness round a point of the ground, linear, out of 255
            let bright = |rgba: &[u8], x: f32, z: f32| {
                let c = view_proj * Vec4::new(x, 0.0, z, 1.0);
                let (px, py) = (((c.x / c.w) * 0.5 + 0.5) * size as f32, (0.5 - (c.y / c.w) * 0.5) * size as f32);
                let linear = |v: u8| (v as f32 / 255.0).powf(2.2) * 255.0;
                let mut sum = 0.0;
                for dy in -2..=2i32 {
                    for dx in -2..=2i32 {
                        let i = ((py as i32 + dy) as usize * size as usize + (px as i32 + dx) as usize) * 4;
                        sum += linear(rgba[i]) * 0.2126 + linear(rgba[i + 1]) * 0.7152 + linear(rgba[i + 2]) * 0.0722;
                    }
                }
                sum / 25.0
            };
            let spark = |glow: f32| ParticleBatch { glow, ..particle_batch(ParticleBlend::Additive, &[Vec3::new(mid, 1.0, mid)], 1.5, [1.0, 0.5, 0.1, 1.0]) };
            // the bloom: what shines of it only (the threshold out of reach)
            frame.radiance = Radiance { bloom: 0.35, threshold: 1000.0, gi: 0.0, ..Radiance::default() };
            frame.particles = vec![spark(0.0)];
            let plain = pixels_of(&mut r, &device, &queue, &frame, size);
            frame.particles = vec![spark(2.0)];
            let bloomed = pixels_of(&mut r, &device, &queue, &frame, size);
            let (round, round_plain) = (bright(&bloomed, mid + 1.6, mid), bright(&plain, mid + 1.6, mid));
            eprintln!("round the spark: {round:.1} at glow 2, {round_plain:.1} at glow 0");
            assert!(round > round_plain + 2.0, "a glowing particle blooms round it: {round:.1} against {round_plain:.1} at glow 0");
            // the indirect light (twice: the field reads what the picture last showed shining)
            frame.radiance = Radiance { bloom: 0.0, gi: 1.0, gi_range: 32.0, ..Radiance::default() };
            pixels_of(&mut r, &device, &queue, &frame, size);
            let lit = pixels_of(&mut r, &device, &queue, &frame, size);
            let (beside, far) = (bright(&lit, mid + 2.0, mid + 0.5), bright(&lit, mid + 11.0, mid + 11.0));
            let compute = r.indirect_on_gpu();
            eprintln!("compute {compute}: beside the spark {beside:.1}, far off {far:.1}");
            if compute {
                assert!(beside > 3.0 && beside > far * 4.0, "the ground beside a glowing particle is lit by it: {beside:.1} against {far:.1} far off");
            } else {
                assert!(beside < 1.0, "no indirect light without compute shaders: {beside:.1}");
            }
            // ... none at all with the indirect light off in the Options
            r.set_quality(&device, Quality { indirect: false, ..Quality::default() });
            pixels_of(&mut r, &device, &queue, &frame, size);
            let off = pixels_of(&mut r, &device, &queue, &frame, size);
            let (beside_off, far_off) = (bright(&off, mid + 2.0, mid + 0.5), bright(&off, mid + 11.0, mid + 11.0));
            assert!(beside_off < 1.0 && (beside_off - far_off).abs() < 1.0, "nothing lit with the indirect light off: {beside_off:.1}, {far_off:.1} far off");
            r.set_quality(&device, Quality::default());
            // 64 glow 4 ones on one spot, the bloom on: bright there, the frame away from them
            // below white
            frame.radiance = Radiance { gi: 0.0, ..Radiance::default() };
            frame.particles = vec![ParticleBatch { glow: 4.0, ..particle_batch(ParticleBlend::Additive, &[Vec3::new(mid, 1.0, mid); 64], 1.0, [1.0, 1.0, 1.0, 1.0]) }];
            let heap = pixels_of(&mut r, &device, &queue, &frame, size);
            let (on, away) = (bright(&heap, mid, mid), bright(&heap, mid + 6.0, mid + 6.0));
            eprintln!("64 glow 4 particles: {on:.1} on them, {away:.1} away");
            assert!(on > 200.0 && away < 128.0, "the heap shines, the frame away from it well below white: {on:.1}, {away:.1}");
        }
    }

    /// The particles' glow is the terrains' scale: at night a particle of glow 2, cut out or
    /// added over the black ground, is as bright as a terrain of glow 2 in the same colour, on the
    /// three test devices. A 16 x 16 map: a glowing terrain of a look of its own in its four
    /// westmost columns (its glow a quarter of itself in the palette, as `world::mesh` writes
    /// it), grey elsewhere; two particles lying flat on the grey east of it; the camera straight
    /// above.
    #[test]
    fn a_particle_of_glow_2_is_as_bright_as_a_terrain_of_glow_2() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the particles' glow not checked");
        }
        // the terrain's colour (sRGB, the palette's), and the same in linear light as the
        // ground's shader takes it (`to_linear`)
        let srgb = [150u8, 90, 40];
        let linear = srgb.map(|v| (v as f32 / 255.0).powf(2.2));
        let (w, h) = (16i32, 16i32);
        let mut cells = vec![];
        for z in -1..=h {
            for x in -1..=w {
                cells.extend_from_slice(&[u8::from((0..4).contains(&x) && (0..h).contains(&z)), 0, 255, 255]);
            }
        }
        // the palette (as `a_glow_lights_the_cell_beside_it_and_not_the_one_behind_a_wall`'s):
        // the grey, and the glowing terrain, its two colours the same, no grain, its glow 2 (a
        // quarter of 4: 128), steady, no layers
        let mut palette = vec![0u8; 19 * 2 * 4];
        let mut put = |t: usize, row: usize, v: [u8; 4]| palette[(row * 2 + t) * 4..(row * 2 + t) * 4 + 4].copy_from_slice(&v);
        put(0, 0, [128, 128, 128, 255]);
        put(0, 1, [136, 136, 136, 255]);
        put(0, 2, [1, 128, 0, 0]);
        put(0, 3, [90, 90, 90, 255]);
        put(1, 0, [srgb[0], srgb[1], srgb[2], 255]);
        put(1, 1, [srgb[0], srgb[1], srgb[2], 255]);
        put(1, 2, [9, 129, 0, 0]);
        put(1, 3, [42, 34, 32, 255]);
        put(1, 4, [153, 102, 128, 0]);
        put(1, 5, [0, 128, 0, 0]);
        put(1, 6, [0, 0, 0, 0]);
        // the cell tops: a quad a cell, each vertex carrying its cell's middle in uv
        let (mut tops, mut tops_i) = (vec![], vec![]);
        for z in 0..h {
            for x in 0..w {
                let base = tops.len() as u32;
                for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    tops.push(MapVertex { pos: [(x + dx) as f32, 0.0, (z + dz) as f32], normal: [0.0, 1.0, 0.0], uv: [x as f32 + 0.5, z as f32 + 0.5], color: [1.0, 1.0, 1.0, 0.0], toon: 0.0, wind: [0; 4] });
                }
                tops_i.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        let eye = Vec3::new(8.0, 30.0, 8.001);
        let mut frame = night();
        frame.view_proj = Mat4::perspective_rh(0.62, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::new(8.0, 0.0, 8.0), Vec3::Y);
        frame.camera_pos = eye;
        let flat = |blend: ParticleBlend, z: f32| ParticleBatch { glow: 2.0, facing: ParticleFacing::Ground, ..particle_batch(blend, &[Vec3::new(11.0, 0.2, z)], 3.0, [linear[0], linear[1], linear[2], 1.0]) };
        frame.particles = vec![flat(ParticleBlend::Cutout, 4.0), flat(ParticleBlend::Additive, 12.0)];
        let size = 192u32;
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            r.set_world_ground(&device, &queue, "glow", &WorldGround { cells: &cells, size: [(w + 2) as u32, (h + 2) as u32], palette: &palette, palette_width: 2, level_height: 1.0 });
            r.set_world_place("glow", Place::default());
            r.set_chunk(&device, "glow", "tops", (0, 0), &[(WHITE.to_string(), tops.clone(), tops_i.clone())]);
            let px = pixels_of(&mut r, &device, &queue, &frame, size);
            // the mean colour round where a point of the world is drawn
            let mean = |p: Vec3| {
                let c = frame.view_proj.project_point3(p);
                let (cx, cy) = (((c.x * 0.5 + 0.5) * size as f32) as usize, ((0.5 - c.y * 0.5) * size as f32) as usize);
                let mut sum = [0f32; 3];
                for y in cy - 2..=cy + 2 {
                    for x in cx - 2..=cx + 2 {
                        for (k, s) in sum.iter_mut().enumerate() {
                            *s += f32::from(px[(y * size as usize + x) * 4 + k]) / 25.0;
                        }
                    }
                }
                sum
            };
            let terrain = mean(Vec3::new(2.0, 0.0, 8.0));
            let (cut, added) = (mean(Vec3::new(11.0, 0.2, 4.0)), mean(Vec3::new(11.0, 0.2, 12.0)));
            eprintln!("the terrain of glow 2 {terrain:?}; particles of glow 2: cut out {cut:?}, added {added:?}");
            assert!(terrain[0] > 150.0, "the terrain glows: {terrain:?}");
            for (name, c) in [("cut out", cut), ("added", added)] {
                assert!((0..3).all(|k| (c[k] - terrain[k]).abs() <= 2.0), "a particle of glow 2 {name} {c:?} as bright as the terrain of glow 2 {terrain:?}");
            }
        }
    }

    /// How the particles' quads are made, looked at from straight above at night, on the three
    /// test devices: flat on the ground a square; upright, right under the eye, edge-on (next to
    /// nothing); facing the eye and turned an eighth anticlockwise, its length from bottom right
    /// to top left; along its velocity (south), long down the picture; of no size, none. The
    /// texture's part in its uv rect, its top left the rect's first corner (all of it, then a
    /// flipbook's frame). And one far too small for a pixel still one pixel of the scene, one of
    /// the pixelation's big ones too.
    #[test]
    fn particles_face_turn_and_show_their_frame() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the particles' quads not checked");
        }
        let one = |facing: ParticleFacing, at: Vec3, size: [f32; 2], rotation: f32, velocity: [f32; 3], color: [f32; 4]| ParticleBatch {
            facing,
            instances: vec![ParticleInstance { pos: at.to_array(), size, rotation, velocity, color, ..Default::default() }],
            ..particle_batch(ParticleBlend::Additive, &[], 1.0, color)
        };
        let mut frame = night();
        let eye = Vec3::new(0.0, 12.0, 0.001);
        frame.view_proj = Mat4::perspective_rh(0.8, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        frame.camera_pos = eye;
        let view_proj = frame.view_proj;
        // which channels a pixel has (over 128) and hasn't (under 64)
        let is = |p: &[u8], want: [bool; 3]| (0..3).all(|k| if want[k] { p[k] > 128 } else { p[k] < 64 });
        // a colour's pixels in a picture `side` pixels a side: how many, and their spread (x, y,
        // and how they go together: 1 all along a line down to the right)
        let spread = |rgba: &[u8], side: u32, want: [bool; 3]| {
            let at: Vec<(f32, f32)> = rgba.chunks(4).enumerate().filter(|(_, p)| is(p, want)).map(|(k, _)| ((k % side as usize) as f32, (k / side as usize) as f32)).collect();
            let n = at.len().max(1) as f32;
            let (mx, my) = (at.iter().map(|a| a.0).sum::<f32>() / n, at.iter().map(|a| a.1).sum::<f32>() / n);
            let (sx, sy) = ((at.iter().map(|a| (a.0 - mx).powi(2)).sum::<f32>() / n).sqrt(), (at.iter().map(|a| (a.1 - my).powi(2)).sum::<f32>() / n).sqrt());
            let together = at.iter().map(|a| (a.0 - mx) * (a.1 - my)).sum::<f32>() / n / (sx * sy).max(1e-6);
            (at.len(), sx, sy, together)
        };
        let (red, green, blue, yellow, cyan) = ([true, false, false], [false, true, false], [false, false, true], [true, true, false], [false, true, true]);
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            // a texture of four colours, pixel-sharp: red and green over blue and white
            r.add_texture(&device, &queue, "quarters", &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255], 2, 2, false);
            let size = 128u32;
            frame.retro = Retro::default();
            frame.particles = vec![
                one(ParticleFacing::Ground, Vec3::new(-3.0, 0.1, -3.0), [2.0, 2.0], 0.0, [0.0; 3], [1.0, 0.0, 0.0, 1.0]),
                one(ParticleFacing::Upright, Vec3::new(0.0, 0.1, 0.0), [2.0, 2.0], 0.0, [0.0; 3], [0.0, 1.0, 0.0, 1.0]),
                one(ParticleFacing::Camera, Vec3::new(-3.0, 0.1, 3.0), [0.4, 2.4], std::f32::consts::FRAC_PI_4, [0.0; 3], [0.0, 0.0, 1.0, 1.0]),
                one(ParticleFacing::Velocity, Vec3::new(3.0, 0.1, 3.0), [0.4, 2.4], 0.0, [0.0, 0.0, 2.0], [1.0, 1.0, 0.0, 1.0]),
                one(ParticleFacing::Camera, Vec3::new(3.0, 0.1, -3.0), [0.0, 0.0], 0.0, [0.0; 3], [0.0, 1.0, 1.0, 1.0]),
            ];
            let px = pixels_of(&mut r, &device, &queue, &frame, size);
            let (flat, upright, turned, along, none) = (spread(&px, size, red), spread(&px, size, green), spread(&px, size, blue), spread(&px, size, yellow), spread(&px, size, cyan));
            eprintln!("flat {flat:?}, upright {upright:?}, turned {turned:?}, along its velocity {along:?}, of no size {none:?}");
            assert!(flat.0 > 300 && (flat.1 / flat.2 - 1.0).abs() < 0.2, "flat on the ground, a square seen from above: {flat:?}");
            assert!(upright.0 < flat.0 / 10, "upright, edge-on from above: {upright:?} against {flat:?}");
            assert!(turned.0 > 20 && turned.3 > 0.6, "turned an eighth anticlockwise, from bottom right to top left: {turned:?}");
            assert!(along.0 > 20 && along.2 > along.1 * 3.0, "along its velocity, south: long down the picture: {along:?}");
            assert_eq!(none.0, 0, "of no size, nothing");
            // the texture's parts: all of it (its top left where the quad's is), then its top
            // right quarter alone (a flipbook's frame: green all over)
            let quad = |uv: [f32; 4]| ParticleBatch { texture: "quarters".into(), instances: vec![ParticleInstance { pos: [0.0, 0.1, 0.0], size: [4.0, 4.0], uv, ..Default::default() }], ..particle_batch(ParticleBlend::Additive, &[], 1.0, [1.0; 4]) };
            let corners = |rgba: &[u8]| [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, z)| color_at(rgba, view_proj, size, Vec3::new(x, 0.1, z)).map(|v| v > 128));
            frame.particles = vec![quad([0.0, 0.0, 1.0, 1.0])];
            let whole = corners(&pixels_of(&mut r, &device, &queue, &frame, size));
            assert_eq!(whole, [red, green, blue, [true; 3]], "the whole texture, its top left at the quad's (north-west)");
            frame.particles = vec![quad([0.5, 0.0, 1.0, 0.5])];
            let part = corners(&pixels_of(&mut r, &device, &queue, &frame, size));
            assert_eq!(part, [green; 4], "its top right quarter alone");
            // far too small for a pixel (a five-hundredth of a cell): still one of the scene's,
            // three of the screen's a side in the pixelation's (512 pixels a side, at its fewest)
            frame.particles = vec![one(ParticleFacing::Camera, Vec3::new(2.0, 0.1, 2.0), [0.002, 0.002], 0.0, [0.0; 3], [1.0, 1.0, 0.0, 1.0])];
            for (pixelation, side) in [(None, 128u32), (Some(0.0), 512)] {
                frame.retro = Retro { pixelation, ..Retro::default() };
                let k = pixelation.map_or(1, |d| pixel_size([side, side], d, 1.0)) as usize;
                let (n, ..) = spread(&pixels_of(&mut r, &device, &queue, &frame, side), side, yellow);
                assert!(n >= k * k && n <= 4 * k * k, "a speck {pixelation:?}: {n} pixels, at least one of the scene's ({k} of the screen's a side)");
            }
        }
    }

    /// What a batch tells each of its particles (no GPU needed): which way they face, their
    /// glow (at most 4), added on, lit (never when added on), dithered under the pixelation (an
    /// added one only when asked, a cut-out one never: its colour's alpha dithers it whatever),
    /// how soft their edges are (none for a cut-out one: it's solid). And runs of particles one
    /// after the other with the same texture and mesh drawn at once.
    #[test]
    fn a_batch_tells_its_particles_how_they_are_drawn() {
        let b = |blend: ParticleBlend, lit: bool, pixel_style: PixelStyle, soft: f32| ParticleBatch { lit, pixel_style, soft, facing: ParticleFacing::Ground, glow: 6.0, ..particle_batch(blend, &[], 1.0, [1.0; 4]) };
        assert_eq!(gpu_batch(&b(ParticleBlend::Alpha, true, PixelStyle::Auto, 0.3)), [3.0, 4.0, (PARTICLE_LIT | PARTICLE_DITHERED) as f32, 0.3]);
        assert_eq!(gpu_batch(&b(ParticleBlend::Alpha, false, PixelStyle::Smooth, f32::NAN))[2..], [0.0, 0.0]);
        assert_eq!(gpu_batch(&b(ParticleBlend::Additive, true, PixelStyle::Auto, 0.5)), [3.0, 4.0, PARTICLE_ADDED as f32, 0.5]);
        assert_eq!(gpu_batch(&b(ParticleBlend::Additive, false, PixelStyle::Dither, 0.0))[2], (PARTICLE_ADDED | PARTICLE_DITHERED) as f32);
        assert_eq!(gpu_batch(&b(ParticleBlend::Cutout, true, PixelStyle::Dither, 2.0)), [3.0, 4.0, PARTICLE_LIT as f32, 0.0]);
        let mut draws = vec![];
        push_particles(&mut draws, "a", None, 0, 4, None);
        push_particles(&mut draws, "a", None, 4, 2, None);
        push_particles(&mut draws, "a", Some("ball"), 6, 3, None);
        push_particles(&mut draws, "a", Some("ball"), 9, 1, None);
        push_particles(&mut draws, "b", Some("ball"), 10, 1, None);
        push_particles(&mut draws, "b", Some("ball"), 12, 1, None);
        // a GPU emitter's pool is a buffer of its own: never one run with the CPU's
        push_particles(&mut draws, "b", Some("ball"), 13, 2, Some(7));
        push_particles(&mut draws, "b", Some("ball"), 15, 2, Some(7));
        let runs: Vec<_> = draws.iter().map(|d| (d.texture.as_str(), d.mesh.as_deref(), d.first, d.count, d.source)).collect();
        assert_eq!(runs, [("a", None, 0, 6, None), ("a", Some("ball"), 6, 4, None), ("b", Some("ball"), 10, 1, None), ("b", Some("ball"), 12, 1, None), ("b", Some("ball"), 13, 4, Some(7))]);
    }

    /// Lit particles take the time of day and the lamps, as the billboards do; on the three test
    /// devices, nothing behind them (the sky black), the camera looking down at them. A grey one
    /// lit, blended or cut out, is darker and bluer at night (a little moonlight, the night's
    /// pictures' tint) than at noon (the tint white), and brighter at night under a lamp; the
    /// same unlit, or added on (marked lit or not: what's added never is), is as bright at
    /// night as at noon and takes no lamp. A white one lit is as bright as a billboard the game
    /// tints (its colour the tint), at noon and at night.
    #[test]
    fn lit_particles_take_the_time_of_day_and_the_lamps_and_added_ones_do_not() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the lit particles not checked");
        }
        // (no clouds' shadows: they darken what's solid by day)
        let mut noon = frame_of(vec![]);
        noon.shadows = false;
        noon.light.sky = Vec3::ZERO;
        noon.toon.cloud_shadow = 0.0;
        noon.radiance = Radiance { bloom: 0.0, gi: 0.0, ..Radiance::default() };
        let mut night = noon.clone();
        night.light.sun = Vec3::splat(0.05);
        night.light.ambient = Vec3::splat(0.02);
        night.light.hemi_sky = Vec3::ZERO;
        night.light.hemi_ground = Vec3::ZERO;
        // (the stage's tint at midnight, 0x8c9ccc, in linear light)
        night.light.tint = Vec3::new(0.267, 0.339, 0.612);
        let mut lamp = night.clone();
        lamp.light.lights = vec![SpotLight { pos: Vec3::new(0.0, 2.0, 0.0), dir: Vec3::NEG_Y, color: Vec3::splat(2.0), range: 5.0, inner: 3.0, outer: 3.1 }];
        // lit blended, unlit blended, lit cut out, unlit cut out, added marked lit, added; a
        // white one lit, cut out, and a billboard
        let spots = [(-2.0, -1.0), (-0.7, -1.0), (0.7, -1.0), (2.0, -1.0), (-0.7, 1.0), (0.7, 1.0), (-2.0, 1.0), (2.0, 1.0)].map(|(x, z)| Vec3::new(x, 0.5, z));
        let one = |k: usize, blend: ParticleBlend, lit: bool| ParticleBatch { lit, ..particle_batch(blend, &[spots[k]], 0.8, [0.6, 0.6, 0.6, 1.0]) };
        let batches = vec![
            one(0, ParticleBlend::Alpha, true),
            one(1, ParticleBlend::Alpha, false),
            one(2, ParticleBlend::Cutout, true),
            one(3, ParticleBlend::Cutout, false),
            one(4, ParticleBlend::Additive, true),
            one(5, ParticleBlend::Additive, false),
            ParticleBatch { lit: true, ..particle_batch(ParticleBlend::Cutout, &[spots[6]], 0.8, [1.0; 4]) },
        ];
        let size = 128u32;
        let sum = |c: [i32; 3]| c[0] + c[1] + c[2];
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            let mut shot = |frame: &Frame| {
                let mut frame = frame.clone();
                frame.particles = batches.clone();
                let t = frame.light.tint;
                frame.billboards = vec![Billboard { texture: WHITE.into(), pos: spots[7] - Vec3::Y * 0.4, size: Vec2::splat(0.8), offset: Vec2::ZERO, uv: [0.0, 0.0, 1.0, 1.0], color: [t.x, t.y, t.z, 1.0], casts_shadow: false, toon: false }];
                let px = pixels_of(&mut r, &device, &queue, &frame, size);
                spots.map(|p| color_at(&px, frame.view_proj, size, p))
            };
            let (day, dark, lamplit) = (shot(&noon), shot(&night), shot(&lamp));
            eprintln!("at noon {day:?}; at night {dark:?}; under a lamp {lamplit:?}");
            for (when, c) in [("at noon", day), ("at night", dark)] {
                assert!(c[6][0] > 60 && (0..3).all(|k| (c[6][k] - c[7][k]).abs() <= 1), "{when}, a white particle lit as bright as a billboard of the tint: {:?} against {:?}", c[6], c[7]);
            }
            for (k, name) in [(0, "blended"), (2, "cut out")] {
                let (d, n, l) = (day[k], dark[k], lamplit[k]);
                assert!(sum(n) + 120 < sum(d) && n[2] > n[0] + 20, "lit {name}: darker and bluer at night, {n:?}, than at noon, {d:?}");
                assert!(sum(l) > sum(n) + 60, "lit {name}: brighter under a lamp at night, {l:?}, than without, {n:?}");
            }
            for (k, name) in [(1, "blended"), (3, "cut out"), (4, "added, marked lit"), (5, "added")] {
                let (d, n, l) = (day[k], dark[k], lamplit[k]);
                assert!(sum(d) > 450 && (0..3).all(|c| (d[c] - n[c]).abs() <= 2 && (d[c] - l[c]).abs() <= 2), "{name}, unlit: as bright at noon, at night and under a lamp: {d:?}, {n:?}, {l:?}");
            }
        }
    }

    /// Soft particles fade where they meet what's solid: an added green one and a blended one
    /// standing half sunk into the floor (upright, a cell under it and a cell over it), seen from
    /// above and in front at night, on the three test devices. With soft edges a cell deep, just
    /// over the floor (where the floor behind it is a quarter of a cell further) each is much
    /// fainter than with none, and most of a cell up the same; its sunk half is hidden either way.
    #[test]
    fn a_soft_particle_fades_where_it_meets_the_floor() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the soft particles not checked");
        }
        let mut frame = night();
        let (view_proj, size) = (frame.view_proj, 128u32);
        let green = |px: &[u8], p: Vec3| color_at(px, view_proj, size, p)[1];
        let (low, high, under) = (Vec3::new(0.0, 0.15, 0.0), Vec3::new(0.0, 0.8, 0.0), Vec3::new(0.0, -0.5, 0.0));
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            floor(&mut r, &device);
            for blend in [ParticleBlend::Additive, ParticleBlend::Alpha] {
                let sunk = |soft: f32| ParticleBatch { soft, facing: ParticleFacing::Upright, ..particle_batch(blend, &[Vec3::ZERO], 2.0, [0.0, 0.6, 0.0, 1.0]) };
                frame.particles = vec![sunk(0.0)];
                let hard = pixels_of(&mut r, &device, &queue, &frame, size);
                frame.particles = vec![sunk(1.0)];
                let soft = pixels_of(&mut r, &device, &queue, &frame, size);
                eprintln!("{blend:?}: just over the floor {} soft, {} hard; up it {} soft, {} hard", green(&soft, low), green(&hard, low), green(&soft, high), green(&hard, high));
                assert!(green(&hard, low) > 150 && green(&soft, low) + 40 < green(&hard, low), "{blend:?}: fainter just over the floor with soft edges: {} against {}", green(&soft, low), green(&hard, low));
                assert!(green(&hard, high) > 150 && green(&soft, high) + 3 >= green(&hard, high), "{blend:?}: up it, the same: {} against {}", green(&soft, high), green(&hard, high));
                assert!(green(&hard, under) < 20 && green(&soft, under) < 20, "{blend:?}: its sunk half hidden");
            }
        }
    }

    /// A ball a cell across round the origin (as `world::fx::sphere` makes one): rings from its
    /// top, its normals out, its uv round it and down.
    fn ball_mesh() -> (Vec<MapVertex>, Vec<u32>) {
        let (rings, segments) = (8u32, 16u32);
        let mut vertices = vec![];
        for i in 0..=rings {
            let v = i as f32 / rings as f32 * std::f32::consts::PI;
            for k in 0..=segments {
                let a = k as f32 / segments as f32 * std::f32::consts::TAU;
                let n = Vec3::new(v.sin() * a.sin(), v.cos(), v.sin() * a.cos());
                vertices.push(MapVertex { pos: (n * 0.5).to_array(), normal: n.to_array(), uv: [k as f32 / segments as f32, i as f32 / rings as f32], color: [1.0; 4], toon: 0.0, wind: [0; 4] });
            }
        }
        let row = segments + 1;
        let indices = (0..rings).flat_map(|i| (0..segments).flat_map(move |k| [i * row + k, (i + 1) * row + k, (i + 1) * row + k + 1, i * row + k, (i + 1) * row + k + 1, i * row + k + 1])).collect();
        (vertices, indices)
    }

    /// A square a cell a side facing +z (as `world::fx::quad` makes one), its top left at uv 0, 0.
    fn square_mesh() -> (Vec<MapVertex>, Vec<u32>) {
        let corner = |x: f32, y: f32, uv: [f32; 2]| MapVertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], uv, color: [1.0; 4], toon: 0.0, wind: [0; 4] };
        (vec![corner(-0.5, 0.5, [0.0, 0.0]), corner(-0.5, -0.5, [0.0, 1.0]), corner(0.5, -0.5, [1.0, 1.0]), corner(0.5, 0.5, [1.0, 0.0])], vec![0, 1, 2, 0, 2, 3])
    }

    /// Particles drawn as copies of the meshes kept for them (`set_particle_mesh`), seen from
    /// straight above at night, on the three test devices: a ball where it stands, as wide as the
    /// particle, nothing past its edge; a square facing the eye as big as a quad of the same
    /// width, with the texture's part over it as the quad has it (all of it, then a flipbook's
    /// frame); on the ground a square standing as it's modelled (edge-on from above); a cut-out
    /// ball hiding an added quad under it; a lit ball lit by a lamp on its east side there and
    /// not on its west; and batches naming a mesh not kept (or kept no longer) draw nothing.
    #[test]
    fn particles_draw_as_the_meshes_kept_for_them() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the particles' meshes not checked");
        }
        let mut frame = night();
        let eye = Vec3::new(0.0, 12.0, 0.001);
        frame.view_proj = Mat4::perspective_rh(0.8, 1.0, 0.1, 100.0) * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        frame.camera_pos = eye;
        let (view_proj, size) = (frame.view_proj, 128u32);
        let at = |px: &[u8], p: Vec3| color_at(px, view_proj, size, p);
        // how many of a picture's pixels have a colour's channels (over 128) and not the others
        let count = |px: &[u8], want: [bool; 3]| px.chunks(4).filter(|p| (0..3).all(|k| if want[k] { p[k] > 128 } else { p[k] < 64 })).count();
        let (red, green, blue) = ([true, false, false], [false, true, false], [false, false, true]);
        let meshed = |mesh: &str, blend: ParticleBlend, p: Vec3, width: f32, color: [f32; 4]| ParticleBatch { mesh: Some(mesh.into()), ..particle_batch(blend, &[p], width, color) };
        let (ball, ball_indices) = ball_mesh();
        let (square, square_indices) = square_mesh();
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            r.set_particle_mesh(&device, "ball", &ball, &ball_indices);
            r.set_particle_mesh(&device, "square", &square, &square_indices);
            assert!(r.has_particle_mesh("ball") && r.has_particle_mesh("square") && !r.has_particle_mesh("cube"));
            frame.particles = vec![];
            frame.light.lights = vec![];
            let bare = pixels_of(&mut r, &device, &queue, &frame, size);
            // a ball 1.5 across: green over its middle and 0.55 from it, nothing 0.95 from it
            let middle = Vec3::new(-2.0, 0.5, -2.0);
            frame.particles = vec![meshed("ball", ParticleBlend::Additive, middle, 1.5, [0.0, 0.8, 0.0, 1.0])];
            let px = pixels_of(&mut r, &device, &queue, &frame, size);
            for d in [Vec3::ZERO, Vec3::X * 0.55, Vec3::Z * -0.55] {
                assert!(is_colour(at(&px, middle + d), green), "the ball where it stands ({d}): {:?}", at(&px, middle + d));
            }
            for d in [Vec3::X * 0.95, Vec3::Z * 0.95, Vec3::new(-0.7, 0.0, 0.7)] {
                assert!(at(&px, middle + d).iter().all(|&v| v < 20), "nothing past its edge ({d}): {:?}", at(&px, middle + d));
            }
            // a square facing the eye (red) and a quad as wide (blue): as many pixels each
            frame.particles = vec![meshed("square", ParticleBlend::Additive, Vec3::new(2.0, 0.1, -2.0), 2.0, [1.0, 0.0, 0.0, 1.0]), particle_batch(ParticleBlend::Additive, &[Vec3::new(2.0, 0.1, 2.0)], 2.0, [0.0, 0.0, 1.0, 1.0])];
            let px = pixels_of(&mut r, &device, &queue, &frame, size);
            let (squared, quad) = (count(&px, red), count(&px, blue));
            assert!(quad > 400 && (squared as f32 / quad as f32 - 1.0).abs() < 0.1, "a square facing the eye as big as a quad: {squared} pixels against {quad}");
            // ... on the ground: standing as it's modelled, edge-on from above
            frame.particles = vec![ParticleBatch { facing: ParticleFacing::Ground, ..meshed("square", ParticleBlend::Additive, Vec3::new(0.0, 0.1, 0.0), 2.0, [1.0, 0.0, 0.0, 1.0]) }];
            let standing = count(&pixels_of(&mut r, &device, &queue, &frame, size), red);
            assert!(standing < quad / 10, "a square on the ground stands as it's modelled, edge-on from above: {standing} pixels");
            // the texture's part over its uv: all of it (its top left at the square's), then
            // its top right quarter alone (a flipbook's frame: green all over)
            r.add_texture(&device, &queue, "quarters", &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255], 2, 2, false);
            let framed = |uv: [f32; 4]| ParticleBatch { texture: "quarters".into(), instances: vec![ParticleInstance { pos: [0.0, 0.1, 0.0], size: [4.0, 4.0], uv, ..Default::default() }], ..meshed("square", ParticleBlend::Additive, Vec3::ZERO, 1.0, [1.0; 4]) };
            let corners = |px: &[u8]| [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, z)| at(px, Vec3::new(x, 0.1, z)).map(|v| v > 128));
            frame.particles = vec![framed([0.0, 0.0, 1.0, 1.0])];
            assert_eq!(corners(&pixels_of(&mut r, &device, &queue, &frame, size)), [red, green, blue, [true; 3]], "the whole texture, its top left at the square's (north-west)");
            frame.particles = vec![framed([0.5, 0.0, 1.0, 0.5])];
            assert_eq!(corners(&pixels_of(&mut r, &device, &queue, &frame, size)), [green; 4], "its top right quarter alone");
            // a cut-out ball (red) over an added quad flat on the floor (green): the ball hides it
            let flat = ParticleBatch { facing: ParticleFacing::Ground, ..particle_batch(ParticleBlend::Additive, &[Vec3::new(2.0, 0.1, 2.0)], 1.0, [0.0, 1.0, 0.0, 1.0]) };
            frame.particles = vec![flat.clone()];
            assert!(is_colour(at(&pixels_of(&mut r, &device, &queue, &frame, size), Vec3::new(2.0, 0.1, 2.0)), green), "the added quad alone");
            frame.particles = vec![flat, meshed("ball", ParticleBlend::Cutout, Vec3::new(2.0, 1.0, 2.0), 1.2, [1.0, 0.0, 0.0, 1.0])];
            assert!(is_colour(at(&pixels_of(&mut r, &device, &queue, &frame, size), Vec3::new(2.0, 0.1, 2.0)), red), "the cut-out ball over it hides it");
            // a white ball, lit and not, a lamp east of it (the pictures' tint dim): lit, its
            // east side much brighter than its west; unlit, both the same
            frame.light.tint = Vec3::splat(0.1);
            frame.light.lights = vec![SpotLight { pos: Vec3::new(2.5, 0.8, 0.0), dir: Vec3::NEG_Y, color: Vec3::splat(4.0), range: 5.0, inner: 3.0, outer: 3.1 }];
            let (east, west) = (Vec3::new(0.45, 1.0, 0.0), Vec3::new(-0.45, 1.0, 0.0));
            for lit in [true, false] {
                frame.particles = vec![ParticleBatch { lit, ..meshed("ball", ParticleBlend::Alpha, Vec3::new(0.0, 0.5, 0.0), 1.5, [1.0; 4]) }];
                let px = pixels_of(&mut r, &device, &queue, &frame, size);
                let (e, w) = (at(&px, east), at(&px, west));
                eprintln!("a ball lit {lit}: east {e:?}, west {w:?}");
                if lit {
                    assert!(e[0] > w[0] + 60, "lit: the lamp's side brighter: {e:?} against {w:?}");
                } else {
                    assert!(e[0] > 200 && (e[0] - w[0]).abs() <= 2, "unlit: both sides as drawn: {e:?}, {w:?}");
                }
            }
            frame.light.tint = Vec3::ONE;
            frame.light.lights = vec![];
            // a mesh not kept, or kept no longer: nothing drawn
            frame.particles = vec![meshed("cube", ParticleBlend::Additive, middle, 1.5, [1.0; 4])];
            assert!(pixels_of(&mut r, &device, &queue, &frame, size) == bare, "a mesh not kept: nothing drawn");
            r.set_particle_mesh(&device, "ball", &ball, &[]);
            r.set_particle_mesh(&device, "square", &square, &[0, 1, 9]);
            assert!(!r.has_particle_mesh("ball") && !r.has_particle_mesh("square"), "no triangles, or an index past the vertices: the mesh goes");
            frame.particles = vec![meshed("ball", ParticleBlend::Additive, middle, 1.5, [1.0; 4])];
            assert!(pixels_of(&mut r, &device, &queue, &frame, size) == bare, "a mesh kept no longer: nothing drawn");
        }
    }

    /// Whether a colour (the screen's values) has a colour's channels (over 128) and not the
    /// others (under 64).
    fn is_colour(c: [i32; 3], want: [bool; 3]) -> bool {
        (0..3).all(|k| if want[k] { c[k] > 128 } else { c[k] < 64 })
    }

    /// Under the pixelation, a dithered batch's particles are whole or not at all in its big
    /// pixels: a red one half covering the black floor at night, on the three test devices, its
    /// middle every pixel full red or black, about as many of each, where a smooth one is half
    /// red all over. Blended batches are dithered unless they ask to be smooth, added ones only
    /// when they ask; with the pixelation off nothing is.
    #[test]
    fn dithered_particles_are_whole_or_none_in_the_big_pixels() {
        let _turn = turn();
        let devices: Vec<_> = [gpu(), webgl_limits(), gl()].into_iter().flatten().collect();
        if devices.is_empty() {
            eprintln!("no GPU here: the dithered particles not checked");
        }
        let mut frame = night();
        let size = 256u32;
        let middle = Vec3::new(0.0, 0.5, 0.0);
        // the reds round the particle's middle: 32 of the screen's pixels a side
        let reds = |px: &[u8], view_proj: Mat4| {
            let c = view_proj.project_point3(middle);
            let (cx, cy) = (((c.x * 0.5 + 0.5) * size as f32) as usize, ((0.5 - c.y * 0.5) * size as f32) as usize);
            (cy - 16..cy + 16).flat_map(|y| (cx - 16..cx + 16).map(move |x| (y, x))).map(|(y, x)| px[(y * size as usize + x) * 4]).collect::<Vec<u8>>()
        };
        let cases = [
            (Some(0.0), ParticleBlend::Alpha, PixelStyle::Auto, true),
            (Some(0.0), ParticleBlend::Alpha, PixelStyle::Dither, true),
            (Some(0.0), ParticleBlend::Alpha, PixelStyle::Smooth, false),
            (Some(0.0), ParticleBlend::Additive, PixelStyle::Auto, false),
            (Some(0.0), ParticleBlend::Additive, PixelStyle::Dither, true),
            (None, ParticleBlend::Alpha, PixelStyle::Auto, false),
            (None, ParticleBlend::Alpha, PixelStyle::Dither, false),
        ];
        for (device, queue) in devices {
            let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
            floor(&mut r, &device);
            for (pixelation, blend, pixel_style, dithered) in cases {
                frame.retro = Retro { pixelation, ..Retro::default() };
                frame.particles = vec![ParticleBatch { pixel_style, ..particle_batch(blend, &[middle], 3.0, [1.0, 0.0, 0.0, 0.5]) }];
                let got = reds(&pixels_of(&mut r, &device, &queue, &frame, size), frame.view_proj);
                let (whole, none, half) = (got.iter().filter(|&&v| v > 225).count(), got.iter().filter(|&&v| v < 40).count(), got.iter().filter(|&&v| (120..=225).contains(&v)).count());
                eprintln!("{pixelation:?} {blend:?} {pixel_style:?}: {whole} whole, {none} none, {half} half of {}", got.len());
                if dithered {
                    assert!(whole + none == got.len() && whole * 10 > got.len() * 3 && none * 10 > got.len() * 3, "{pixelation:?} {blend:?} {pixel_style:?}: whole or none, about as many of each: {whole} whole, {none} none of {}", got.len());
                } else {
                    assert!(half * 10 > got.len() * 9, "{pixelation:?} {blend:?} {pixel_style:?}: half red all over: {half} of {}", got.len());
                }
            }
        }
    }

    #[test]
    fn the_shader_holds_for_webgpu_and_webgl() {
        let module = naga::front::wgsl::parse_str(SHADER).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty()).validate(&module).unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
        assert!(["vs_blade", "vs_blade_shadow", "vs_blade_listed", "vs_blade_listed_shadow", "fs_blade", "fs_blade_shadow", "vs_skinned_uniform", "vs_skinned_uniform_shadow"].iter().all(|n| module.entry_points.iter().any(|e| e.name == *n)));
        // every entry point as WebGL 2 gets it, but the four reading a storage buffer, which it
        // hasn't got: the skinned models' (there their joints are in a uniform buffer, as many
        // as the scene binds) and the blades drawn from the culling's lists (there as instances)
        let stored = |i: usize| module.global_variables.iter().any(|(h, v)| matches!(v.space, naga::AddressSpace::Storage { .. }) && !info.get_entry_point(i)[h].is_empty());
        let mut webgpu_only: Vec<&str> = module.entry_points.iter().enumerate().filter(|&(i, _)| stored(i)).map(|(_, e)| e.name.as_str()).collect();
        webgpu_only.sort_unstable();
        assert_eq!(webgpu_only, ["vs_blade_listed", "vs_blade_listed_shadow", "vs_skinned", "vs_skinned_shadow"]);
        // the particles' (instanced, as the blades on WebGL 2 are; copies of the quad or of a
        // mesh): none reads storage, so WebGL 2 draws them as WebGPU does
        for name in ["vs_particle", "vs_particle_mesh", "fs_particle", "fs_particle_cutout", "fs_particle_emit"] {
            assert!(module.entry_points.iter().any(|e| e.name == name), "{name}");
            assert!(!webgpu_only.contains(&name), "{name} reads no storage");
        }
        // ... lit in the fragment shaders they share, when their batch says (no pipeline of its
        // own), soft by the looks in a group of their own, the cut-out ones' never read (the
        // solid pass writes them)
        let reads = |name: &str, global: &str| {
            let (k, _) = module.entry_points.iter().enumerate().find(|(_, e)| e.name == name).unwrap();
            let (h, _) = module.global_variables.iter().find(|(_, v)| v.name.as_deref() == Some(global)).unwrap();
            !info.get_entry_point(k)[h].is_empty()
        };
        for (name, light, looks) in [("fs_particle", true, true), ("fs_particle_cutout", true, false), ("fs_particle_emit", false, true)] {
            assert_eq!((reads(name, "gi_a"), reads(name, "particle_looks")), (light, looks), "{name}: the indirect light's probes, the looks");
        }
        let (_, looks) = module.global_variables.iter().find(|(_, v)| v.name.as_deref() == Some("particle_looks")).unwrap();
        assert_eq!(looks.binding, Some(naga::ResourceBinding { group: 3, binding: 3 }));
        let (_, uniform) = module.global_variables.iter().find(|(_, v)| v.name.as_deref() == Some("bones_uniform")).unwrap();
        assert_eq!(u64::from(module.types[uniform.ty].inner.size(module.to_ctx())), BONES_WINDOW as u64 * MAT4_BYTES);
        // (and nothing of the indirect light's compute shaders, which WebGL 2 never runs: a
        // storage texture anywhere in a module keeps its GLSL from reading any of it)
        assert!(module.entry_points.iter().all(|e| e.stage != naga::ShaderStage::Compute));
        let options = naga::back::glsl::Options { version: naga::back::glsl::Version::Embedded { version: 300, is_webgl: true }, ..Default::default() };
        for (_, ep) in module.entry_points.iter().enumerate().filter(|&(i, _)| !stored(i)) {
            let pipeline = naga::back::glsl::PipelineOptions { shader_stage: ep.stage, entry_point: ep.name.clone(), multiview: None };
            let mut out = String::new();
            let mut w = naga::back::glsl::Writer::new(&mut out, &module, &info, &options, &pipeline, naga::proc::BoundsCheckPolicies::default()).unwrap_or_else(|e| panic!("{}: {e}", ep.name));
            w.write().unwrap_or_else(|e| panic!("{}: {e}", ep.name));
        }
    }

    #[test]
    fn frustum_sees_what_is_in_front() {
        let view = Mat4::look_at_rh(Vec3::new(0.0, 10.0, 10.0), Vec3::ZERO, Vec3::Y);
        let f = Frustum::new(&(Mat4::perspective_rh(1.0, 1.5, 0.1, 200.0) * view));
        assert!(f.sees(Vec3::splat(-1.0), Vec3::splat(1.0)));
        // behind the camera, and far off to the side
        assert!(!f.sees(Vec3::new(-1.0, 9.0, 30.0), Vec3::new(1.0, 11.0, 32.0)));
        assert!(!f.sees(Vec3::new(300.0, 0.0, 0.0), Vec3::new(310.0, 1.0, 1.0)));
        // a box straddling the edge counts
        assert!(f.sees(Vec3::new(-100.0, -1.0, -1.0), Vec3::new(0.0, 1.0, 1.0)));
    }

    #[test]
    fn shadow_texels_hold_still() {
        // two targets a fraction of a texel apart: the world lands on the same texel grid
        let light = |x: f32| {
            let view = Mat4::look_at_rh(Vec3::new(x - 30.0, 60.0, 40.0), Vec3::new(x, 0.0, 0.0), Vec3::Y);
            on_texels(&(Mat4::orthographic_rh(-32.0, 32.0, -32.0, 32.0, 1.0, 200.0) * view), 2048)
        };
        let texel = 2.0 / 2048.0;
        for x in [0.0, 0.013, 0.4, 7.77] {
            let p = light(x) * Vec4::new(5.0, 1.0, 3.0, 1.0);
            let q = light(0.0) * Vec4::new(5.0, 1.0, 3.0, 1.0);
            let frac = |v: f32| (v / texel - (v / texel).round()).abs();
            assert!((frac(p.x) - frac(q.x)).abs() < 1e-2 && (frac(p.y) - frac(q.y)).abs() < 1e-2, "{x}");
        }
    }

    #[test]
    fn shadow_margins_are_world_sized() {
        // the same view at two depth ranges: the normal offset doesn't change, and the depth
        // margin is the same distance in the world
        let view = Mat4::look_at_rh(Vec3::new(-30.0, 60.0, 40.0), Vec3::ZERO, Vec3::Y);
        let near = shadow_params(&(Mat4::orthographic_rh(-20.0, 20.0, -20.0, 20.0, 1.0, 200.0) * view), 2048);
        let far = shadow_params(&(Mat4::orthographic_rh(-20.0, 20.0, -20.0, 20.0, 1.0, 2000.0) * view), 2048);
        assert!((near[0] - far[0]).abs() < 1e-6);
        assert!((near[0] - 40.0 / 2048.0 * 1.5).abs() < 1e-4);
        assert!((near[1] * 199.0 - far[1] * 1999.0).abs() < 1e-5);
    }
}
