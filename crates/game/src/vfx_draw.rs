//! The particle systems playing (`world::vfx_sim::Effects`) as the renderer draws them: a batch
//! of `Frame.particles` per sprite or mesh renderer per emitter, a point light per live particle
//! of a `light` renderer (the lights' budget keeps the nearest: `lights::merge`), and the
//! pictures to load. The runtime keeps its particles in each system's anchor's frame; here they
//! are placed in the world.

use content::{Content, Space, VfxBind, VfxRenderer, VfxType};
use glam::{Mat4, Vec3, Vec4};
use render::map::MapVertex;
use render::scene::{ParticleBatch, ParticleBlend, ParticleFacing, ParticleInstance, PixelStyle, SpotLight, WHITE};
use world::vfx_sim::{self, Anchor, At, Effects, Engine, Instance, Val};

/// The `fx` shapes a `mesh` renderer names, kept by the renderer under these names
/// (`meshes`).
pub const MESHES: [&str; 4] = ["quad", "sphere", "dome", "ring"];

/// What the systems playing draw this frame.
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub batches: Vec<ParticleBatch>,
    /// one a live particle of a `light` renderer, before the budget
    pub lights: Vec<SpotLight>,
    /// the pictures they name (texture keys, pixel-sharp or not), the built-ins left out
    pub textures: Vec<(String, bool)>,
}

/// The four `fx` shapes, a cell each way, as the renderer's particle meshes.
pub fn meshes() -> Vec<(&'static str, Vec<MapVertex>, Vec<u32>)> {
    MESHES
        .iter()
        .map(|&name| {
            let m = world::fx::shape(name, Vec3::ONE);
            (name, crate::mapedit::gpu(&m.vertices), m.indices)
        })
        .collect()
}

/// A renderer's picture as a texture key: a built-in (`#glow`, `#white`) as it is, none as the
/// white one, any other a picture under the space's assets.
pub fn texture_key(space: Space, texture: &str) -> String {
    match texture {
        "" => WHITE.to_string(),
        t if t.starts_with('#') => t.to_string(),
        t => space.asset(t),
    }
}

/// What the stage tells a system (`Engine.`): the clock's hours (night by the lamps' clock),
/// the Options' particles scale, and where its owner stands and what it aims at, in the world
/// (turned into its anchor's frame here).
pub fn engine(anchor: &Anchor, hours: f32, quality: f32, owner: Vec3, target: Vec3) -> Engine {
    let local = |p: Vec3| anchor.local_way(p - anchor.at);
    Engine { hours, night: crate::stage::lamps_at(hours) > 0.0, quality, owner: local(owner), target: local(target), wind: Vec3::ZERO }
}

/// Every system of `effects` the camera may see (its `bounds` against `view_proj`; all of them
/// with none), drawn: the systems' pictures in the spaces their records are in.
pub fn draw(effects: &Effects, content: &Content, hours: f32, view_proj: Option<Mat4>) -> Drawn {
    let mut out = Drawn::default();
    for (_, i) in effects.instances() {
        if let Some(vp) = view_proj {
            let (centre, half) = i.bounds();
            if !sees(vp, centre, half) {
                continue;
            }
        }
        let space = content.vfx.entry(&i.program().record.id).map_or(Space::Content, |e| e.space);
        draw_one(i, space, hours, &mut out);
    }
    out.textures.sort();
    out.textures.dedup();
    out
}

/// One system's batches, lights and pictures, added to `out`.
pub fn draw_one(i: &Instance, space: Space, hours: f32, out: &mut Drawn) {
    let anchor = i.anchor();
    let way = |v: Vec3| anchor.to_world(v) - anchor.to_world(Vec3::ZERO);
    for e in i.emitters() {
        let ps = e.particles;
        if ps.is_empty() {
            continue;
        }
        for r in e.renderers() {
            match r.ty.as_str() {
                "light" => {
                    for k in 0..ps.len() {
                        let at = At::Particle(e.index, k);
                        let age = ps.normalized_age(k);
                        let color = bound(i, r.color.as_ref(), VfxType::Color, at, age).map_or([1.0; 4], Val::color);
                        let intensity = bound(i, r.intensity.as_ref(), VfxType::Float, at, age).map_or(1.0, Val::float);
                        let range = bound(i, r.range.as_ref(), VfxType::Float, at, age).map_or(4.0, Val::float);
                        let pos = anchor.to_world(ps.position()[k]);
                        out.lights.push(crate::lights::particle_light(Vec3::new(color[0], color[1], color[2]), intensity, range, pos, r.night_only, hours));
                    }
                }
                "sprite" | "mesh" => {
                    let batch = batch_of(r, space, ps, &anchor, &way);
                    if !batch.texture.starts_with('#') {
                        out.textures.push((batch.texture.clone(), r.pixelated));
                    }
                    out.batches.push(batch);
                }
                // a ribbon is reserved (the check refuses it)
                _ => {}
            }
        }
    }
}

/// A sprite or mesh renderer's batch: its particles placed in the world, each with its
/// flipbook's frame.
fn batch_of(r: &VfxRenderer, space: Space, ps: &vfx_sim::Particles, anchor: &Anchor, way: &dyn Fn(Vec3) -> Vec3) -> ParticleBatch {
    let blend = match r.blend.as_str() {
        "alpha" => ParticleBlend::Alpha,
        "cutout" => ParticleBlend::Cutout,
        _ => ParticleBlend::Additive,
    };
    let facing = match r.facing.as_str() {
        "upright" => ParticleFacing::Upright,
        "velocity" => ParticleFacing::Velocity,
        "ground" => ParticleFacing::Ground,
        _ => ParticleFacing::Camera,
    };
    let pixel_style = match r.pixel_style.as_str() {
        "smooth" => PixelStyle::Smooth,
        "dither" => PixelStyle::Dither,
        _ => PixelStyle::Auto,
    };
    let mesh = (r.ty == "mesh" && MESHES.contains(&r.shape.as_str())).then(|| r.shape.clone());
    let instances = (0..ps.len())
        .map(|k| {
            let uv = match &r.flipbook {
                Some(book) => world::fx::frame_uv(ps.frame(k, book) as u8, book.frames, book.columns, 1),
                None => [0.0, 0.0, 1.0, 1.0],
            };
            let s = ps.size()[k];
            ParticleInstance {
                pos: anchor.to_world(ps.position()[k]).to_array(),
                size: [s, s],
                rotation: ps.rotation()[k].to_radians(),
                velocity: way(ps.velocity()[k]).to_array(),
                color: ps.color()[k],
                uv,
            }
        })
        .collect();
    ParticleBatch {
        texture: texture_key(space, &r.texture),
        blend,
        // unwritten: by the blend (what's added full bright, the rest lit)
        lit: r.lit.unwrap_or(blend != ParticleBlend::Additive),
        glow: (r.glow as f32).clamp(0.0, 4.0),
        // unwritten: smoke's soft edges for what's blended, none for the rest
        soft: r.soft.map_or(if blend == ParticleBlend::Alpha { 0.3 } else { 0.0 }, |s| s as f32),
        facing,
        pixelated: r.pixelated,
        pixel_style,
        mesh,
        instances,
    }
}

/// A renderer's value (a light's colour, intensity, range) as it is now at `at`: a constant, a
/// user parameter, an attribute; a range at its middle and a curve at `age` (the particle's
/// age over its life), so a light doesn't flicker from frame to frame.
fn bound(i: &Instance, v: Option<&serde_json::Value>, ty: VfxType, at: At, age: f32) -> Option<Val> {
    let val = match VfxBind::read(v?).ok()? {
        VfxBind::Const(c) => vfx_sim::constant(&c, ty),
        VfxBind::User(name) => i.user(&name),
        VfxBind::Range([lo, hi]) => Some(Val::Float(((lo + hi) / 2.0) as f32)),
        VfxBind::Curve(points) => Some(Val::Float(vfx_sim::Curve(points.iter().map(|p| [p[0] as f32, p[1] as f32]).collect()).at(age))),
        VfxBind::Attr(name) => i.read(&name, at),
    }?;
    val.to(ty)
}

/// Whether a box (its centre and half its size each way) may show in `view_proj`'s picture:
/// not when all its corners lie past one side of it.
pub fn sees(view_proj: Mat4, centre: Vec3, half: Vec3) -> bool {
    let corners: Vec<Vec4> = (0..8)
        .map(|k| {
            let s = Vec3::new(if k & 1 == 0 { -1.0 } else { 1.0 }, if k & 2 == 0 { -1.0 } else { 1.0 }, if k & 4 == 0 { -1.0 } else { 1.0 });
            view_proj * (centre + half * s).extend(1.0)
        })
        .collect();
    let past = |f: &dyn Fn(&Vec4) -> bool| corners.iter().all(f);
    !(past(&|c| c.x < -c.w) || past(&|c| c.x > c.w) || past(&|c| c.y < -c.w) || past(&|c| c.y > c.w) || past(&|c| c.z < 0.0) || past(&|c| c.z > c.w))
}

/// The `vfx:` page command: a system to spawn (`<id>[@x,z][&Name=value...]`: at that point of
/// the ground, else the camera's target, with its user parameters, each value JSON when it reads
/// as such, else a word such as `#ff8800`), or `off` to clear them all. (`&` and not `;`, which
/// separates page commands.)
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Spawn { id: String, at: Option<(f32, f32)>, params: std::collections::BTreeMap<String, serde_json::Value> },
    Off,
}

/// The `vfx:` command's argument read; none when it names no system or a point it can't read.
pub fn command(arg: &str) -> Option<Command> {
    let arg = arg.trim();
    if arg.eq_ignore_ascii_case("off") {
        return Some(Command::Off);
    }
    let mut parts = arg.split('&');
    let head = parts.next()?;
    let (id, at) = match head.split_once('@') {
        Some((id, xz)) => {
            let (x, z) = xz.split_once(',')?;
            (id, Some((x.trim().parse().ok()?, z.trim().parse().ok()?)))
        }
        None => (head, None),
    };
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), serde_json::from_str(v.trim()).unwrap_or_else(|_| serde_json::Value::String(v.trim().to_string()))))
        .collect();
    Some(Command::Spawn { id: id.to_string(), at, params })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `vfx:` command: an id, at a point or not, with user parameters (JSON, else words),
    /// or off; nothing for what it can't read.
    #[test]
    fn the_vfx_command_reads_an_id_a_point_and_parameters() {
        assert_eq!(command("off"), Some(Command::Off));
        assert_eq!(command("embers"), Some(Command::Spawn { id: "embers".into(), at: None, params: Default::default() }));
        let Some(Command::Spawn { id, at, params }) = command("embers@10.5,12&Colour=#ff8800&Size=1.5") else { panic!() };
        assert_eq!((id.as_str(), at), ("embers", Some((10.5, 12.0))));
        assert_eq!(params["Colour"], serde_json::json!("#ff8800"));
        assert_eq!(params["Size"], serde_json::json!(1.5));
        assert_eq!(command("embers@ten,12"), None);
        assert_eq!(command("@1,2"), None);
    }

    /// The textures: a built-in as it is, none as white, a picture under its space's assets.
    #[test]
    fn a_texture_key_is_a_built_in_or_an_asset() {
        assert_eq!(texture_key(Space::Content, "#glow"), "#glow");
        assert_eq!(texture_key(Space::Content, ""), WHITE);
        assert_eq!(texture_key(Space::Content, "fx/spark.png"), Space::Content.asset("fx/spark.png"));
    }

    /// A box in front of the camera is seen, one behind it isn't; the four shapes are meshes.
    #[test]
    fn a_box_behind_the_camera_is_not_seen_and_the_shapes_are_meshes() {
        let vp = Mat4::perspective_rh(0.8, 1.0, 0.1, 100.0) * Mat4::look_at_rh(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
        assert!(sees(vp, Vec3::new(0.0, 0.0, -10.0), Vec3::ONE));
        assert!(!sees(vp, Vec3::new(0.0, 0.0, 10.0), Vec3::ONE));
        assert!(!sees(vp, Vec3::new(50.0, 0.0, -10.0), Vec3::ONE));
        let m = meshes();
        assert_eq!(m.iter().map(|x| x.0).collect::<Vec<_>>(), MESHES);
        assert!(m.iter().all(|(_, v, i)| !v.is_empty() && i.iter().all(|&k| (k as usize) < v.len())));
    }
}
