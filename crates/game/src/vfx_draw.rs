//! The particle systems playing (`world::vfx_sim::Effects`) as the renderer draws them: a batch
//! of `Frame.particles` per sprite or mesh renderer per emitter, a point light per live particle
//! of a `light` renderer (the lights' budget keeps the nearest: `lights::merge`), and the
//! pictures to load. The runtime keeps its particles in each system's anchor's frame; here they
//! are placed in the world. An emitter the GPU simulates (`place_on_gpu`) is handed over as a
//! `Frame.gpu_particles` entry instead (`render::particles_gpu`).

use content::{Content, Space, VfxBind, VfxRenderer, VfxType};
use glam::{Mat4, Vec3, Vec4};
use render::map::MapVertex;
use render::particles_gpu::{Backend, GpuEmitter, GpuFlipbook, GpuOp, GpuSpawn, GpuValue, Resolver, Sim, GPU_CURVES, GPU_DRAWS, GPU_OPS};
use render::scene::{ParticleBatch, ParticleBlend, ParticleFacing, ParticleInstance, PixelStyle, SpotLight, WHITE};
use world::vfx_sim::{self, Anchor, At, Bind, Effects, EmitterProgram, Engine, Instance, Module, Op, Val};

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
    /// the emitters the GPU simulates, every one playing (stepped there seen or not; drawn when
    /// seen)
    pub gpu: Vec<GpuEmitter>,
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
/// with none), drawn: the systems' pictures in the spaces their records are in. Every emitter
/// the GPU simulates is handed over, seen or not (its steps run there either way).
pub fn draw(effects: &Effects, content: &Content, hours: f32, view_proj: Option<Mat4>) -> Drawn {
    let mut out = Drawn::default();
    for (key, i) in effects.instances() {
        let seen = view_proj.is_none_or(|vp| {
            let (centre, half) = i.bounds();
            sees(vp, centre, half)
        });
        let space = content.vfx.entry(&i.program().record.id).map_or(Space::Content, |e| e.space);
        if seen {
            draw_one(i, space, hours, &mut out);
        }
        gpu_one(key, i, space, seen, &mut out);
    }
    out.textures.sort();
    out.textures.dedup();
    out
}

/// The emitters of instance `key` the GPU simulates (`Instance::gpu`), as the renderer takes
/// them: each its pool's key and what it is, its steps, its update lane as this frame reads it
/// (`gpu_op`), its anchor's frame and its sprite and mesh renderers, drawn when `seen`.
fn gpu_one(key: u64, i: &Instance, space: Space, seen: bool, out: &mut Drawn) {
    let anchor = i.anchor();
    let (right, forward) = anchor.axes();
    for e in i.emitters() {
        let Some(g) = i.gpu(e.index) else { continue };
        let mut renderers = vec![];
        for r in e.renderers().iter().filter(|r| matches!(r.ty.as_str(), "sprite" | "mesh")).take(GPU_DRAWS) {
            let batch = batch_of(r, space, e.particles, &anchor, &|v| v);
            if !batch.texture.starts_with('#') {
                out.textures.push((batch.texture.clone(), r.pixelated));
            }
            let book = r.flipbook.as_ref().map(|b| GpuFlipbook { columns: u32::from(b.columns), frames: u32::from(b.frames), fps: b.fps as f32, looping: b.mode == "loop" });
            renderers.push((batch, book));
        }
        out.gpu.push(GpuEmitter {
            key: (key << 16) | e.index as u64,
            identity: format!("{}/{}#{}", i.program().record.id, e.id(), i.seed()),
            cap: e.particles.cap() as u32,
            generation: g.generation,
            steps: g.steps.iter().map(|s| (s.clock, s.spawns.iter().map(spawn).collect())).collect(),
            ops: e.program.particle_update.iter().filter_map(|op| gpu_op(i, op)).collect(),
            seed: i.seed(),
            at: anchor.at.to_array(),
            right: right.to_array(),
            forward: forward.to_array(),
            wind: i.engine().wind.to_array(),
            renderers,
            drawn: seen,
        });
    }
}

/// A particle the runtime spawned for the GPU, as the renderer takes it.
fn spawn(s: &vfx_sim::GpuSpawn) -> GpuSpawn {
    GpuSpawn { position: s.position.to_array(), size: s.size, velocity: s.velocity.to_array(), lifetime: s.lifetime, color: s.color, rotation: s.rotation, spin: s.spin, slot: s.slot, die: s.die }
}

/// A module of an update lane as the GPU runs it, its numbers as this frame reads them (a user
/// parameter's value now); none for one the GPU doesn't run (`gpu_ready` keeps such an emitter
/// on the CPU).
fn gpu_op(i: &Instance, op: &Op) -> Option<GpuOp> {
    let value = |b: &Bind| match b {
        Bind::Curve(c) => GpuValue::Curve(c.0.clone()),
        b => GpuValue::Number(now(i, b).map_or(0.0, Val::float)),
    };
    Some(match &op.module {
        Module::Gravity { accel } => GpuOp::Gravity(value(accel)),
        Module::Drag { amount } => GpuOp::Drag(value(amount)),
        Module::CurlNoise { strength, frequency } => GpuOp::CurlNoise { strength: value(strength), frequency: value(frequency) },
        Module::Wind { strength } => GpuOp::Wind(value(strength)),
        Module::ScaleByAge { curve } => GpuOp::ScaleByAge(value(curve)),
        Module::ColourByAge { color, alpha } => GpuOp::ColourByAge { color: color.as_ref().map(|c| now(i, c).map_or([0.0; 4], Val::color)), alpha: alpha.as_ref().map(value) },
        _ => return None,
    })
}

/// A binding that's the same for every particle as it reads now: a constant, a user parameter.
fn now(i: &Instance, b: &Bind) -> Option<Val> {
    match b {
        Bind::Const(v) => Some(*v),
        Bind::User(k) => i.user(&i.program().user.get(*k)?.name),
        _ => None,
    }
}

/// Why emitter `ep` (as it plays) can't be simulated on the GPU, if it can't: a part of it that
/// needs the CPU (`content::VfxEmitter::cpu_parts`: an event raised or handled, the ground, a
/// light), a module of its update lane the GPU doesn't run or a number it reads there in a way
/// the GPU doesn't (a range drawn each step, an attribute; a constant, a user parameter and a
/// curve over age are what it takes), or more than the GPU has room for.
pub fn gpu_ready(ep: &EmitterProgram) -> Result<(), String> {
    if let Some((at, why)) = ep.record.cpu_parts().into_iter().next() {
        return Err(format!("{at}: {why}"));
    }
    let lane = &ep.particle_update;
    if lane.len() > GPU_OPS {
        return Err(format!("particle_update: {} modules, the GPU runs {GPU_OPS} at most", lane.len()));
    }
    let mut curves = 0;
    for (k, op) in lane.iter().enumerate() {
        let at = format!("particle_update[{}]", if op.id.is_empty() { k.to_string() } else { op.id.clone() });
        let inputs: Vec<(&str, Option<&Bind>)> = match &op.module {
            Module::Gravity { accel } => vec![("accel", Some(accel))],
            Module::Drag { amount } => vec![("amount", Some(amount))],
            Module::CurlNoise { strength, frequency } => vec![("strength", Some(strength)), ("frequency", Some(frequency))],
            Module::Wind { strength } => vec![("strength", Some(strength))],
            Module::ScaleByAge { curve } => vec![("curve", Some(curve))],
            Module::ColourByAge { color, alpha } => {
                if color.as_ref().is_some_and(|c| !matches!(c, Bind::Const(_) | Bind::User(_))) {
                    return Err(format!("{at}.color: a colour or a user parameter is what the GPU takes"));
                }
                vec![("alpha", alpha.as_ref())]
            }
            m => return Err(format!("{at}: module \"{}\" isn't one the GPU runs", m.name())),
        };
        for (name, b) in inputs {
            match b {
                None | Some(Bind::Const(_) | Bind::User(_)) => {}
                Some(Bind::Curve(_)) => curves += 1,
                Some(Bind::Range { .. }) => return Err(format!("{at}.{name}: a range drawn each step, which the GPU doesn't")),
                Some(Bind::Attr(a)) => return Err(format!("{at}.{name}: the GPU doesn't read {}", a.name())),
            }
        }
    }
    if curves > GPU_CURVES {
        return Err(format!("particle_update: {curves} curves, the GPU reads {GPU_CURVES} at most"));
    }
    let drawn = ep.record.renderers.iter().flatten().filter(|r| matches!(r.ty.as_str(), "sprite" | "mesh")).count();
    if drawn > GPU_DRAWS {
        return Err(format!("renderers: {drawn} sprites and meshes, the GPU draws {GPU_DRAWS} at most"));
    }
    Ok(())
}

/// Puts on the GPU, in every instance `effects` plays from now on, each emitter of its systems
/// that asks for it (`sim: "gpu"`) where `resolver`'s device can and that the GPU can run
/// (`gpu_ready`); every other one steps on the CPU, the resolver saying once of each that asked
/// where there's no compute, and this saying of each the GPU can't run.
pub fn place_on_gpu(effects: &mut Effects, resolver: &mut Resolver) {
    let mut placed = vec![];
    for p in effects.programs() {
        let mut on = vec![];
        for (k, ep) in p.emitters.iter().enumerate() {
            let id = format!("{}/{}", p.record.id, ep.id());
            if resolver.resolve(&id, Sim::from_field(ep.record.sim())) != Backend::Gpu {
                continue;
            }
            match gpu_ready(ep) {
                Ok(()) => on.push(k),
                Err(why) => eprintln!("vfx: emitter {id} wants the GPU, which can't run it ({why}): simulating on the CPU"),
            }
        }
        placed.push((p.record.id.clone(), on));
    }
    for (id, on) in placed {
        effects.set_gpu(&id, on);
    }
}

/// The emitters of `effects` the GPU simulates, every instance's (the `vfxgpu` page hook).
pub fn on_gpu(effects: &Effects) -> usize {
    effects.instances().map(|(_, i)| i.emitters().filter(|e| i.gpu(e.index).is_some()).count()).sum()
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
                        // (a night-only light by day is no light: nothing pushed, no slot of the budget)
                        out.lights.extend(crate::lights::particle_light(Vec3::new(color[0], color[1], color[2]), intensity, range, pos, r.night_only, hours));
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

    /// An emitter asking for the GPU goes there only where the device can and the GPU runs all
    /// of its update lane (cosmetic modules reading constants, user parameters and curves over
    /// age); a range drawn each step, an attribute or a module the GPU doesn't run keep it on the
    /// CPU. On the GPU it's handed over (no batch of the CPU's) with its steps, its lane as this
    /// frame reads it, its anchor's frame and its renderers, seen or not, drawn when seen.
    #[test]
    fn an_emitter_goes_to_the_gpu_only_as_the_gpu_can_run_it() {
        use std::collections::BTreeMap;
        use std::sync::Arc;
        use world::vfx_sim::{Flat, Program, Quality};
        let program = |update: &str| {
            let text = format!(
                r##"{{ "id": "motes", "duration": 1.0, "user": {{ "Pull": {{ "type": "float", "default": -2.0 }} }}, "emitters": [{{ "id": "m", "sim": "gpu", "max_particles": 16,
                "spawn": [{{ "module": "spawn_burst", "count": 4 }}], "particle_spawn": [{{ "module": "initial_lifetime", "seconds": 1.0 }}], "particle_update": [{update}],
                "renderers": [{{ "type": "sprite", "texture": "fx/m.png", "flipbook": {{ "frames": 4, "columns": 2, "mode": "loop", "fps": 8 }} }}] }}] }}"##
            );
            Program::new(&serde_json::from_str(&text).unwrap(), &|_| None).unwrap()
        };
        let lane = r##"{ "module": "gravity", "accel": { "user": "Pull" } }, { "module": "scale_by_age", "curve": [[0, 1], [1, 0]] }, { "module": "colour_by_age", "color": "#0000ff", "alpha": { "curve": [[0, 1], [1, 0]] } }, { "module": "curl_noise" }, { "module": "wind" }, { "module": "drag", "amount": 1 }"##;
        let ok = program(lane);
        assert_eq!(gpu_ready(&ok.emitters[0]), Ok(()));
        for (update, why) in [
            (r#"{ "module": "drag", "amount": { "range": [0, 1] } }"#, "particle_update[0].amount: a range drawn each step, which the GPU doesn't"),
            (r#"{ "module": "gravity", "accel": { "attr": "Engine.Hours" } }"#, "particle_update[0].accel: the GPU doesn't read Engine.Hours"),
            (r#"{ "module": "attractor" }"#, "particle_update[0]: module \"attractor\" needs the CPU (the GPU doesn't run it yet)"),
        ] {
            assert_eq!(gpu_ready(&program(update).emitters[0]), Err(why.to_string()), "{update}");
        }
        // where there's no compute every emitter stays on the CPU; where there is, it goes
        let mut fx = Effects::new([Arc::new(ok)], Quality::MANY);
        place_on_gpu(&mut fx, &mut Resolver::new(false));
        assert!(fx.gpu_emitters("motes").is_empty());
        place_on_gpu(&mut fx, &mut Resolver::new(true));
        assert_eq!(fx.gpu_emitters("motes"), [0]);
        let key = fx.play("motes", &BTreeMap::new(), 1, Anchor::at(Vec3::new(2.0, 0.0, 3.0))).unwrap();
        fx.run(3, &Flat(0.0));
        let content = Content::default();
        let drawn = draw(&fx, &content, 12.0, None);
        assert!(drawn.batches.is_empty(), "no batch of the CPU's");
        let [g] = drawn.gpu.as_slice() else { panic!("{} handed over", drawn.gpu.len()) };
        assert_eq!((g.key, g.identity.as_str(), g.cap, g.generation, g.drawn), (key << 16, format!("motes/m#{}", fx.get(key).unwrap().seed()).as_str(), 16, 0, true));
        assert_eq!(g.steps.iter().map(|(clock, s)| (*clock, s.len())).collect::<Vec<_>>(), [(0, 4), (1, 0), (2, 0)]);
        assert_eq!((g.ops.len(), &g.ops[0]), (6, &GpuOp::Gravity(GpuValue::Number(-2.0))), "the user parameter as it is now");
        assert!(matches!(&g.ops[2], GpuOp::ColourByAge { color: Some(c), alpha: Some(GpuValue::Curve(_)) } if c[2] > 0.99 && c[0] == 0.0));
        assert_eq!((g.at, g.right, g.forward), ([2.0, 0.0, 3.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
        assert_eq!(g.renderers.iter().map(|(b, book)| (b.texture.clone(), *book)).collect::<Vec<_>>(), [(Space::Content.asset("fx/m.png"), Some(GpuFlipbook { columns: 2, frames: 4, fps: 8.0, looping: true }))]);
        assert_eq!(drawn.textures, [(Space::Content.asset("fx/m.png"), false)]);
        // out of the camera's sight: handed over all the same, not drawn
        let away = Mat4::perspective_rh(0.8, 1.0, 0.1, 100.0) * Mat4::look_at_rh(Vec3::new(2.0, 1.0, 20.0), Vec3::new(2.0, 1.0, 40.0), Vec3::Y);
        let unseen = draw(&fx, &content, 12.0, Some(away));
        assert_eq!(unseen.gpu.iter().map(|g| g.drawn).collect::<Vec<_>>(), [false]);
    }

    /// A GPU that does all WebGPU does, if this machine has one (none on CI's).
    fn gpu_device() -> Option<(eframe::wgpu::Device, eframe::wgpu::Queue)> {
        use eframe::wgpu;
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
        let adapter = block_on(wgpu::Instance::default().request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
        if !adapter.get_downlevel_capabilities().is_webgpu_compliant() {
            return None;
        }
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
    }

    /// The instance buffer of pool `key` (every slot of every renderer, `ParticleGpu`'s 21
    /// floats each: the `ParticleInstance`'s 17, then the batch's 4), read back.
    fn read_pool(device: &eframe::wgpu::Device, queue: &eframe::wgpu::Queue, sim: &render::particles_gpu::ParticleSim, key: u64) -> Vec<f32> {
        use eframe::wgpu;
        let pool = sim.instances(key).expect("a pool");
        let read = device.create_buffer(&wgpu::BufferDescriptor { label: None, size: pool.size(), usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(pool, 0, &read, 0, pool.size());
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let floats = read.slice(..).get_mapped_range().unwrap().as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        floats
    }

    /// The GPU's particles play as the CPU's (where this machine has a GPU): 32 sparks spread
    /// through a box and swirled by curl noise (its 64-bit hash done in 32-bit words on the GPU)
    /// and slowed by drag, stepped 5 times through the runtime, the bridge and the compute pass,
    /// stand and go where the same sparks do on the CPU, each in the slot it was handed.
    #[test]
    fn particles_on_the_gpu_go_where_the_cpu_puts_them() {
        use render::particles_gpu::ParticleSim;
        use std::collections::BTreeMap;
        use std::sync::Arc;
        use world::vfx_sim::{Flat, Program, Quality};
        let Some((device, queue)) = gpu_device() else {
            eprintln!("no GPU here: the GPU's particles not compared with the CPU's");
            return;
        };
        let text = r##"{ "id": "swirl", "duration": 1.0, "emitters": [{ "id": "s", "sim": "gpu", "max_particles": 32,
            "spawn": [{ "module": "spawn_burst", "count": 32 }],
            "particle_spawn": [{ "module": "initial_position", "shape": "box", "size": [6, 6, 6] }, { "module": "initial_lifetime", "seconds": 2.0 }],
            "particle_update": [{ "module": "curl_noise", "strength": 3.0, "frequency": 0.7 }, { "module": "drag", "amount": 0.5 }],
            "renderers": [{ "type": "sprite", "texture": "#glow" }] }] }"##;
        let program = Arc::new(Program::new(&serde_json::from_str(text).unwrap(), &|_| None).unwrap());
        let (mut cpu, mut gpu) = (Effects::new([program.clone()], Quality::MANY), Effects::new([program], Quality::MANY));
        gpu.set_gpu("swirl", vec![0]);
        let anchor = Anchor::at(Vec3::new(1.0, 2.0, 3.0));
        let on_cpu = cpu.play("swirl", &BTreeMap::new(), 7, anchor).unwrap();
        gpu.play("swirl", &BTreeMap::new(), 7, anchor).unwrap();
        let mut sim = ParticleSim::new(&device);
        let mut drawn = Drawn::default();
        for _ in 0..5 {
            cpu.run(1, &Flat(0.0));
            gpu.run(1, &Flat(0.0));
            drawn = draw(&gpu, &Content::default(), 12.0, None);
            let mut encoder = device.create_command_encoder(&Default::default());
            sim.prepare(&device, &queue, &mut encoder, &drawn.gpu, &|_| [0.0; 4]);
            queue.submit([encoder.finish()]);
        }
        let g = &drawn.gpu[0];
        let floats = read_pool(&device, &queue, &sim, g.key);
        let ps = cpu.get(on_cpu).unwrap().emitters().next().unwrap().particles;
        let spawned = &g.steps[0].1;
        assert_eq!((g.steps[0].0, spawned.len(), ps.len()), (0, 32, 32));
        let mut swirled = 0.0f32;
        for (i, s) in spawned.iter().enumerate() {
            let at = s.slot as usize * 21;
            let (pos, vel) = (Vec3::new(floats[at], floats[at + 1], floats[at + 2]), Vec3::new(floats[at + 6], floats[at + 7], floats[at + 8]));
            let (want_pos, want_vel) = (anchor.to_world(ps.position()[i]), ps.velocity()[i]);
            assert!((pos - want_pos).length() < 1e-4 && (vel - want_vel).length() < 1e-4, "spark {i}: at {pos} going {vel} on the GPU, at {want_pos} going {want_vel} on the CPU");
            swirled = swirled.max(want_vel.length());
        }
        assert!(swirled > 0.1, "the noise pushed them ({swirled} cells a second at most)");
    }

    /// The parity fixture: a fountain spawning all the time (a burst, then a rate; more than its
    /// pool holds, so slots are freed and taken again), its particles lasting a range of times,
    /// thrown up a cone, turned and spinning, pulled down, blown by the wind, swirled, slowed by
    /// a curve, grown and faded over their lives, drawn by two flipbooks (by age and looping).
    const FOUNTAIN: &str = r##"{ "id": "fountain", "duration": 3.0, "emitters": [{ "id": "f", "sim": "gpu", "max_particles": 48,
        "spawn": [{ "module": "spawn_burst", "count": 20 }],
        "update": [{ "module": "spawn_rate", "per_second": 80 }],
        "particle_spawn": [
            { "module": "initial_position", "shape": "sphere", "radius": 0.5, "offset": [0, 0.5, 0] },
            { "module": "initial_velocity", "shape": "cone", "axis": [0, 1, 0], "angle": 40, "speed": { "range": [1.5, 4] } },
            { "module": "initial_lifetime", "seconds": { "range": [0.25, 1.1] } },
            { "module": "initial_size", "size": { "range": [0.1, 0.3] } },
            { "module": "initial_color", "color": "#ffaa33" },
            { "module": "initial_rotation", "angle": { "range": [0, 360] }, "spin": { "range": [-180, 180] } }
        ],
        "particle_update": [
            { "module": "gravity", "accel": -3.0 },
            { "module": "wind", "strength": 2.0 },
            { "module": "curl_noise", "strength": 2.5, "frequency": 0.8 },
            { "module": "drag", "amount": { "curve": [[0, 0], [1, 2]] } },
            { "module": "scale_by_age", "curve": [[0, 1], [0.5, 1.6], [1, 0.4]] },
            { "module": "colour_by_age", "color": "#3366ff", "alpha": { "curve": [[0, 1], [1, 0.2]] } }
        ],
        "renderers": [
            { "type": "sprite", "texture": "#glow", "flipbook": { "frames": 8, "columns": 4, "mode": "by_age" } },
            { "type": "sprite", "texture": "#glow", "flipbook": { "frames": 6, "columns": 3, "mode": "loop", "fps": 10 } }
        ] }] }"##;

    /// The GPU follows the CPU step by step (where this machine has a GPU): the fountain, played
    /// with the same seed on both, turned (its anchor facing north-east) and in a wind, run 180
    /// steps (3 s) in frames of 1, 2 and 3 steps (so a frame runs several steps in one pass), its
    /// pool read back after every frame. Each frame: as many particles drawn on the GPU as alive
    /// on the CPU, each in the slot it was handed (the slots mirrored here as the runtime keeps
    /// them), no other slot drawn, and every particle as the CPU's renderers draw it: where it
    /// is, its size, turn, velocity, colour and flipbook frame, within 1e-3 (the research note's
    /// bar: `docs/research/vfx-gpu-simulation.md`). The widest gap of each is printed.
    #[test]
    fn the_gpu_follows_the_cpu_step_by_step() {
        follows_the_cpu_step_by_step(FOUNTAIN);
    }

    /// The same over an area: the fountain spread over a jittered 6 by 4 rect turned with its
    /// anchor, each particle's point of it drawn on the CPU as it spawns and handed over there.
    #[test]
    fn the_gpu_follows_the_cpu_step_by_step_over_an_area() {
        let area = r#""duration": 3.0, "placement": "area", "area": { "distribute": "jittered", "spacing": 1.5, "size": [6, 4] },"#;
        let text = FOUNTAIN.replace(r#""duration": 3.0,"#, area);
        assert!(text.contains(r#""placement": "area""#), "the fountain made an area");
        follows_the_cpu_step_by_step(&text);
    }

    fn follows_the_cpu_step_by_step(text: &str) {
        use render::particles_gpu::ParticleSim;
        use std::collections::BTreeMap;
        use std::sync::Arc;
        use world::vfx_sim::{Flat, Program, Quality};
        let Some((device, queue)) = gpu_device() else {
            eprintln!("no GPU here: the GPU's particles not followed step by step");
            return;
        };
        let program = Arc::new(Program::new(&serde_json::from_str(text).unwrap(), &|_| None).unwrap());
        let (mut cpu, mut gpu) = (Effects::new([program.clone()], Quality::MANY), Effects::new([program], Quality::MANY));
        gpu.set_gpu("fountain", vec![0]);
        let anchor = Anchor { at: Vec3::new(4.0, 1.0, -2.0), forward: Vec3::new(1.0, 0.0, 1.0).normalize() };
        let on_cpu = cpu.play("fountain", &BTreeMap::new(), 41, anchor).unwrap();
        let on_gpu = gpu.play("fountain", &BTreeMap::new(), 41, anchor).unwrap();
        for (fx, key) in [(&mut cpu, on_cpu), (&mut gpu, on_gpu)] {
            let i = fx.get_mut(key).unwrap();
            i.set_engine(Engine { wind: Vec3::new(3.0, 0.0, -1.5), ..i.engine() });
        }
        let mut sim = ParticleSim::new(&device);
        // the slots as the runtime keeps them: each live particle's slot, age and death age
        let mut live: Vec<(u32, u32, u32)> = vec![];
        let mut seen = None;
        // the widest gap: where, size, turn, velocity, colour, frame
        let mut gap = [0.0f32; 6];
        let (mut steps, mut frames, mut most, mut reused) = (0, 0, 0, false);
        let mut taken = std::collections::HashSet::new();
        while steps < 180 {
            let n = 1 + frames % 3;
            cpu.run(n, &Flat(0.0));
            gpu.run(n, &Flat(0.0));
            (steps, frames) = (steps + n, frames + 1);
            let drawn = draw(&gpu, &Content::default(), 12.0, None);
            let [g] = drawn.gpu.as_slice() else { panic!("{} emitters handed over", drawn.gpu.len()) };
            let before = seen;
            for (clock, spawns) in g.steps.iter().filter(|(clock, _)| before.is_none_or(|s| *clock > s)) {
                for s in spawns {
                    reused |= !taken.insert(s.slot);
                    live.push((s.slot, 0, s.die));
                }
                live.retain_mut(|(_, age, die)| {
                    *age += 1;
                    *age <= *die
                });
                seen = Some(*clock);
            }
            let mut encoder = device.create_command_encoder(&Default::default());
            sim.prepare(&device, &queue, &mut encoder, &drawn.gpu, &|_| [0.0; 4]);
            queue.submit([encoder.finish()]);
            let floats = read_pool(&device, &queue, &sim, g.key);
            let want = draw(&cpu, &Content::default(), 12.0, None);
            assert_eq!(want.batches.len(), 2, "the CPU's two renderers");
            let alive = want.batches[0].instances.len();
            assert_eq!((live.len(), gpu.get(on_gpu).unwrap().alive()), (alive, alive), "step {steps}: as many alive on both");
            most = most.max(alive);
            let cap = g.cap as usize;
            for (r, batch) in want.batches.iter().enumerate() {
                let shown: Vec<usize> = (0..cap).filter(|k| floats[(r * cap + k) * 21 + 3] > 0.0).collect();
                let mut held: Vec<usize> = live.iter().map(|l| l.0 as usize).collect();
                held.sort();
                assert_eq!(shown, held, "step {steps}, renderer {r}: the slots drawn are those held");
                for (p, (slot, _, _)) in batch.instances.iter().zip(&live) {
                    let at = (r * cap + *slot as usize) * 21;
                    let f = &floats[at..at + 17];
                    let far = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
                    let gaps = [far(&f[0..3], &p.pos), far(&f[3..5], &p.size), far(&f[5..6], &[p.rotation]), far(&f[6..9], &p.velocity), far(&f[9..13], &p.color), far(&f[13..17], &p.uv)];
                    for (w, x) in gap.iter_mut().zip(gaps) {
                        *w = w.max(x);
                    }
                    assert!(gaps.iter().all(|x| *x < 1e-3), "step {steps}, renderer {r}, slot {slot}: {gaps:?} apart, the GPU's {f:?}, the CPU's {p:?}");
                }
            }
        }
        eprintln!("{steps} steps in {frames} frames, {most} alive at most: widest gaps where {:.2e}, size {:.2e}, turn {:.2e}, velocity {:.2e}, colour {:.2e}, frame {:.2e}", gap[0], gap[1], gap[2], gap[3], gap[4], gap[5]);
        assert!(reused, "slots freed and taken again");
        assert_eq!(most, 48, "the pool full at times");
    }

    /// A GPU emitter keeps to the frame's cap as the CPU does (no device needed: the CPU counts
    /// the GPU's particles): ten big fountains (bursts of 500, pools of 512) on the cap of 4096,
    /// stepped on the CPU in one set of effects and on the GPU in another, are as many alive,
    /// instance by instance, at every step, never above the cap, the pool counting them; and
    /// fountains on the GPU and on the CPU side by side share the cap as all on the CPU do.
    #[test]
    fn a_gpu_emitter_keeps_to_the_frame_cap() {
        use std::collections::BTreeMap;
        use std::sync::Arc;
        use world::vfx_sim::{Flat, Program, Quality};
        let big = FOUNTAIN.replace(r#""max_particles": 48"#, r#""max_particles": 512"#).replace(r#""count": 20"#, r#""count": 500"#).replace(r#""per_second": 80"#, r#""per_second": 300"#);
        let program = Arc::new(Program::new(&serde_json::from_str(&big).unwrap(), &|_| None).unwrap());
        let cap = Quality::MANY.frame_cap();
        let (mut cpu, mut gpu) = (Effects::new([program.clone()], Quality::MANY), Effects::new([program.clone()], Quality::MANY));
        gpu.set_gpu("fountain", vec![0]);
        let mut keys = vec![];
        for seed in 0..10 {
            let at = Anchor::at(Vec3::new(seed as f32, 0.0, 0.0));
            keys.push((cpu.play("fountain", &BTreeMap::new(), seed, at).unwrap(), gpu.play("fountain", &BTreeMap::new(), seed, at).unwrap()));
        }
        assert_eq!((on_gpu(&gpu), on_gpu(&cpu)), (10, 0), "the emitters on the GPU, counted");
        let mut full = 0;
        for step in 0..150 {
            cpu.run(1, &Flat(0.0));
            gpu.run(1, &Flat(0.0));
            assert!(gpu.alive() <= cap, "step {step}: {} alive", gpu.alive());
            full += usize::from(gpu.alive() == cap);
            assert_eq!(cpu.alive(), gpu.alive(), "step {step}");
            for (c, g) in &keys {
                let (c, g) = (cpu.get(*c).unwrap(), gpu.get(*g).unwrap());
                assert_eq!(c.alive(), g.alive(), "step {step}");
                assert_eq!(g.alive(), g.gpu(0).unwrap().alive, "step {step}: the pool counts them");
            }
        }
        assert!(full > 10, "the cap was reached ({full} steps at it)");
        // every other fountain on the GPU, the rest on the CPU: as with all on the CPU
        let mut mixed = Effects::new([program.clone()], Quality::MANY);
        let mut plain = Effects::new([program], Quality::MANY);
        for seed in 0..10 {
            mixed.set_gpu("fountain", if seed % 2 == 0 { vec![0] } else { vec![] });
            let at = Anchor::at(Vec3::new(seed as f32, 0.0, 0.0));
            let k = mixed.play("fountain", &BTreeMap::new(), seed, at).unwrap();
            assert_eq!(mixed.get(k).unwrap().gpu(0).is_some(), seed % 2 == 0);
            plain.play("fountain", &BTreeMap::new(), seed, at).unwrap();
        }
        assert_eq!(on_gpu(&mixed), 5);
        for step in 0..150 {
            mixed.run(1, &Flat(0.0));
            plain.run(1, &Flat(0.0));
            assert_eq!(mixed.alive(), plain.alive(), "step {step}");
            assert!(mixed.alive() <= cap);
        }
    }

    /// Where there's no compute, an emitter asking for the GPU plays exactly as on the CPU: placed
    /// by a resolver without compute, the fountain is on the CPU, its state (`Instance::hash`) the
    /// same as one never asked for the GPU at every step, drawn as the CPU's batches, nothing
    /// handed to the GPU.
    #[test]
    fn without_compute_the_gpu_emitter_plays_exactly_as_on_the_cpu() {
        use std::collections::BTreeMap;
        use std::sync::Arc;
        use world::vfx_sim::{Flat, Program, Quality};
        let program = Arc::new(Program::new(&serde_json::from_str(FOUNTAIN).unwrap(), &|_| None).unwrap());
        let (mut plain, mut fell) = (Effects::new([program.clone()], Quality::MANY), Effects::new([program], Quality::MANY));
        let mut resolver = Resolver::new(false);
        place_on_gpu(&mut fell, &mut resolver);
        assert!(fell.gpu_emitters("fountain").is_empty());
        let at = Anchor::at(Vec3::new(1.0, 0.0, 2.0));
        let (a, b) = (plain.play("fountain", &BTreeMap::new(), 9, at).unwrap(), fell.play("fountain", &BTreeMap::new(), 9, at).unwrap());
        assert!(fell.get(b).unwrap().gpu(0).is_none());
        assert_eq!(on_gpu(&fell), 0);
        for step in 0..90 {
            plain.run(1, &Flat(0.0));
            fell.run(1, &Flat(0.0));
            assert_eq!(plain.get(a).unwrap().hash(), fell.get(b).unwrap().hash(), "step {step}");
        }
        let (want, got) = (draw(&plain, &Content::default(), 12.0, None), draw(&fell, &Content::default(), 12.0, None));
        assert!(got.gpu.is_empty());
        assert_eq!(got.batches.len(), 2);
        for (w, g) in want.batches.iter().zip(&got.batches) {
            assert_eq!(instance_floats(&w.instances), instance_floats(&g.instances));
        }
    }

    fn instance_floats(instances: &[ParticleInstance]) -> Vec<[f32; 17]> {
        instances.iter().map(|p| {
            let mut out = [0.0; 17];
            let all = p.pos.iter().chain(&p.size).chain([&p.rotation]).chain(&p.velocity).chain(&p.color).chain(&p.uv);
            for (o, x) in out.iter_mut().zip(all) {
                *o = *x;
            }
            out
        }).collect()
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
