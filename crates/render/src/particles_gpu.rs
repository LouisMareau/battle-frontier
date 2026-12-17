//! Where a VFX emitter's particles are simulated: the CPU step (the reference, and the only
//! way on WebGL 2) or, for cosmetic emitters that ask for it (`sim: "gpu"`), a compute pass.
//! This holds the capability probe, the one place the choice is made (`backend`, `Resolver`)
//! and the compute pass (`ParticleSim`, `particles_gpu.wgsl`;
//! `docs/research/vfx-gpu-simulation.md`): the CPU keeps the schedule and spawns each particle
//! (`world::vfx_sim::Instance::set_gpu`), the GPU runs the update lane, moves, ages and draws.

use std::collections::{HashMap, HashSet};

use crate::scene::ParticleBatch;

/// What an emitter asks for: its `sim` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sim {
    #[default]
    Cpu,
    Gpu,
}

impl Sim {
    /// From an emitter's `sim` field: "gpu" asks for the GPU, anything else is the CPU (the
    /// content check refuses other words).
    pub fn from_field(sim: &str) -> Sim {
        if sim == "gpu" {
            Sim::Gpu
        } else {
            Sim::Cpu
        }
    }
}

/// Where an emitter is actually simulated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Cpu,
    Gpu,
}

/// Whether these limits let particles be simulated on the GPU: compute shaders, and storage
/// buffers both the compute pass and the particles' vertex shader read (WebGL 2 has neither;
/// wgpu gives one storage limit for every stage). Same test as the blades' and the grass's.
pub fn limits_compute(l: &wgpu::Limits) -> bool {
    l.max_compute_workgroups_per_dimension > 0 && l.max_compute_workgroup_size_x >= 64 && l.max_storage_buffers_per_shader_stage >= 3
}

/// Whether this device can simulate particles on the GPU (`limits_compute`).
pub fn can_compute(device: &wgpu::Device) -> bool {
    limits_compute(&device.limits())
}

/// The only place the choice is made: the GPU when the emitter asks for it and the device
/// can, else the CPU.
pub fn backend(sim: Sim, can_compute: bool) -> Backend {
    match (sim, can_compute) {
        (Sim::Gpu, true) => Backend::Gpu,
        _ => Backend::Cpu,
    }
}

/// `backend` for one device, saying once per emitter when one that wants the GPU falls back.
#[derive(Debug, Default)]
pub struct Resolver {
    can_compute: bool,
    told: HashSet<String>,
}

impl Resolver {
    /// For a device probed with `can_compute` (false in tests: the golden runs stay on the CPU).
    pub fn new(can_compute: bool) -> Resolver {
        Resolver { can_compute, told: HashSet::new() }
    }

    pub fn can_compute(&self) -> bool {
        self.can_compute
    }

    /// Where emitter `id` runs; the first time one asking for the GPU gets the CPU, says so.
    pub fn resolve(&mut self, id: &str, sim: Sim) -> Backend {
        let (chosen, note) = self.choose(id, sim);
        if let Some(note) = note {
            eprintln!("{note}");
        }
        chosen
    }

    /// `resolve` without printing: the backend and the line to say, if any.
    fn choose(&mut self, id: &str, sim: Sim) -> (Backend, Option<String>) {
        let chosen = backend(sim, self.can_compute);
        let fell_back = sim == Sim::Gpu && chosen == Backend::Cpu;
        let note = (fell_back && self.told.insert(id.to_string())).then(|| format!("vfx: emitter {id} wants the GPU, no compute here: simulating on the CPU"));
        (chosen, note)
    }
}

/// An emitter's update lane's modules the GPU runs, at most (`content::VFX_MAX_MODULES`) ...
pub const GPU_OPS: usize = 32;
/// ... the renderers it draws it with ...
pub const GPU_DRAWS: usize = 8;
/// ... the curves its modules read ...
pub const GPU_CURVES: usize = 32;
/// ... the points a curve has (`content::VFX_MAX_CURVE_POINTS`) ...
pub const GPU_CURVE_POINTS: usize = 16;
/// ... and the steps a pool runs in a frame (`world::vfx_sim::GPU_STEPS_KEPT`). An emitter past
/// any of these stays on the CPU (the game's to see to).
pub const GPU_STEPS: usize = 16;

/// A number a module of the update lane reads: the same for every particle this frame (a
/// constant, a user parameter), or a curve over the particle's normalised age.
#[derive(Clone, Debug, PartialEq)]
pub enum GpuValue {
    Number(f32),
    Curve(Vec<[f32; 2]>),
}

/// A module of an emitter's particle update lane as the GPU runs it, by the CPU step's
/// formulas (`world::vfx_sim`): only these, the cosmetic ones.
#[derive(Clone, Debug, PartialEq)]
pub enum GpuOp {
    Gravity(GpuValue),
    Drag(GpuValue),
    CurlNoise { strength: GpuValue, frequency: GpuValue },
    Wind(GpuValue),
    ScaleByAge(GpuValue),
    /// toward `color` over its life (none: kept), its alpha the spawned one's times `alpha`
    ColourByAge { color: Option<[f32; 4]>, alpha: Option<GpuValue> },
}

/// A renderer's flipbook as the GPU shows it: `frames` pictures `columns` across, spread over a
/// particle's life or (`looping`) played at `fps`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuFlipbook {
    pub columns: u32,
    pub frames: u32,
    pub fps: f32,
    pub looping: bool,
}

/// A particle the CPU spawned for the GPU (`world::vfx_sim::GpuSpawn`): as its spawn lane left
/// it, in its system's anchor's frame (rotation in degrees, spin in degrees a second), the slot
/// it takes and the age in steps it dies at.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuSpawn {
    pub position: [f32; 3],
    pub size: f32,
    pub velocity: [f32; 3],
    pub lifetime: f32,
    pub color: [f32; 4],
    pub rotation: f32,
    pub spin: f32,
    pub slot: u32,
    pub die: u32,
}

/// One emitter whose particles the GPU simulates, as a frame hands it over
/// (`Frame::gpu_particles`): its pool (kept frame to frame under `key`, made anew when `identity`
/// or the size changes, emptied when `generation` does), its last steps oldest first, each the
/// instance's clock and what it spawned (the pool runs those it hasn't yet; one that fell further
/// behind starts over), its update lane, the noise's seed, its anchor's frame in the world (where
/// it is, its right and its forward) and the air's velocity in it, and its sprite and mesh
/// renderers (a batch each, `instances` empty: the pool draws them) with their flipbooks. Out of
/// sight (`drawn` false) it's stepped and not drawn.
#[derive(Clone, Debug)]
pub struct GpuEmitter {
    pub key: u64,
    pub identity: String,
    pub cap: u32,
    pub generation: u64,
    pub steps: Vec<(u64, Vec<GpuSpawn>)>,
    pub ops: Vec<GpuOp>,
    pub seed: u64,
    pub at: [f32; 3],
    pub right: [f32; 3],
    pub forward: [f32; 3],
    pub wind: [f32; 3],
    pub renderers: Vec<(ParticleBatch, Option<GpuFlipbook>)>,
    pub drawn: bool,
}

/// One step of a pool, as the kernels read it (`Tick` in particles_gpu.wgsl).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct TickGpu {
    first: u32,
    count: u32,
    cap: u32,
    ops: u32,
    draws: u32,
    seed_lo: u32,
    seed_hi: u32,
    pad: u32,
    at: [f32; 4],
    right: [f32; 4],
    forward: [f32; 4],
    wind: [f32; 4],
}

/// A module of the update lane (`Op`): which, its numbers' curves (place and 1, or 0), its
/// numbers and colour.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct OpGpu {
    code: u32,
    a: u32,
    b: u32,
    flags: u32,
    v: [f32; 4],
    color: [f32; 4],
}

/// A renderer (`Draw`): its batch's part, its flipbook (mode 0 none, 1 by age, 2 looping).
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct DrawGpu {
    batch: [f32; 4],
    columns: u32,
    frames: u32,
    fps: f32,
    mode: u32,
}

/// A curve (`Curve`): its points, two to a row.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct CurveGpu {
    n: [u32; 4],
    points: [[f32; 4]; 8],
}

/// A slot of a pool, in bytes (`Slot`).
const SLOT_BYTES: u64 = 96;
/// A particle in the instance buffer, in bytes (`scene::ParticleGpu`).
const INSTANCE_BYTES: u64 = 84;
/// A pool's emitter block, in bytes (`Emitter`).
const EMITTER_BYTES: u64 = (GPU_OPS * std::mem::size_of::<OpGpu>() + GPU_DRAWS * std::mem::size_of::<DrawGpu>() + GPU_CURVES * std::mem::size_of::<CurveGpu>()) as u64;

/// The emitter block of `e`: its update lane's modules (each number written, or its curve's
/// place), its renderers' parts (`batch`, the scene's) and flipbooks, its curves.
fn emitter_block(e: &GpuEmitter, batch: &dyn Fn(&ParticleBatch) -> [f32; 4]) -> Vec<u8> {
    let mut ops = [OpGpu::default(); GPU_OPS];
    let mut curves = [CurveGpu::default(); GPU_CURVES];
    let mut used = 0;
    let mut read = |v: &GpuValue| -> (u32, f32) {
        match v {
            GpuValue::Number(x) => (0, *x),
            GpuValue::Curve(points) if used < GPU_CURVES => {
                let c = &mut curves[used];
                c.n[0] = points.len().min(GPU_CURVE_POINTS) as u32;
                for (k, p) in points.iter().take(GPU_CURVE_POINTS).enumerate() {
                    c.points[k / 2][(k % 2) * 2] = p[0];
                    c.points[k / 2][(k % 2) * 2 + 1] = p[1];
                }
                used += 1;
                (used as u32, 0.0)
            }
            // past the curves there's room for (the game keeps such an emitter on the CPU)
            GpuValue::Curve(_) => (0, 0.0),
        }
    };
    for (o, op) in ops.iter_mut().zip(&e.ops) {
        match op {
            GpuOp::Gravity(a) => (o.code, (o.a, o.v[0])) = (1, read(a)),
            GpuOp::Drag(a) => (o.code, (o.a, o.v[0])) = (2, read(a)),
            GpuOp::CurlNoise { strength, frequency } => {
                (o.code, (o.a, o.v[0])) = (3, read(strength));
                (o.b, o.v[1]) = read(frequency);
            }
            GpuOp::Wind(a) => (o.code, (o.a, o.v[0])) = (4, read(a)),
            GpuOp::ScaleByAge(a) => (o.code, (o.a, o.v[0])) = (5, read(a)),
            GpuOp::ColourByAge { color, alpha } => {
                o.code = 6;
                if let Some(c) = color {
                    o.flags |= 1;
                    o.color = *c;
                }
                if let Some(a) = alpha {
                    o.flags |= 2;
                    (o.b, o.v[1]) = read(a);
                }
            }
        }
    }
    let mut draws = [DrawGpu::default(); GPU_DRAWS];
    for (d, (b, book)) in draws.iter_mut().zip(&e.renderers) {
        d.batch = batch(b);
        if let Some(book) = book {
            (d.columns, d.frames, d.fps, d.mode) = (book.columns, book.frames, book.fps, if book.looping { 2 } else { 1 });
        }
    }
    let mut out = bytemuck::cast_slice(&ops).to_vec();
    out.extend_from_slice(bytemuck::cast_slice(&draws));
    out.extend_from_slice(bytemuck::cast_slice(&curves));
    out
}

/// An emitter's pool on the GPU: its slots (`Slot`), what its renderers draw (a copy of every
/// slot a renderer, `scene::ParticleGpu`: a vertex buffer the particle draws read too), the
/// frame's spawns, a block a step it runs in a frame (`TickGpu`, at the device's uniform offset
/// alignment apart) and its emitter block; what it is, and how far it has run.
struct Pool {
    identity: String,
    cap: u32,
    draws: u32,
    generation: u64,
    /// the clock of the last step it ran (none yet)
    ran: Option<u64>,
    slots: wgpu::Buffer,
    instances: wgpu::Buffer,
    spawns: wgpu::Buffer,
    /// the spawns its buffer holds
    room: u64,
    ticks: wgpu::Buffer,
    emitter: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

/// The compute pass stepping the emitters the GPU simulates (`GpuEmitter`), where the device can
/// (`can_compute`): a pool each, kept frame to frame by key, and two kernels
/// (particles_gpu.wgsl): `spawn_particles` puts a step's new particles in their slots, then
/// `update_particles` runs the update lane and the step's end on every slot and writes what the
/// renderers draw. Its steps are run into the frame's encoder before any pass, so the particle
/// draws (`SceneRenderer::draw_particles`, reading a pool's instances as they read the CPU's)
/// see this frame's.
pub struct ParticleSim {
    spawn: wgpu::ComputePipeline,
    update: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    /// a step's block apart from the next (a whole number of the device's uniform offset
    /// alignment)
    stride: u64,
    pools: HashMap<u64, Pool>,
}

impl ParticleSim {
    pub fn new(device: &wgpu::Device) -> ParticleSim {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("particles on the GPU"), source: wgpu::ShaderSource::Wgsl(include_str!("particles_gpu.wgsl").into()) });
        let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None };
        let uniform = |dynamic: bool, size: u64| wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: dynamic, min_binding_size: wgpu::BufferSize::new(size) };
        let storage = |read_only: bool| wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particles on the GPU"),
            entries: &[entry(0, uniform(true, std::mem::size_of::<TickGpu>() as u64)), entry(1, uniform(false, EMITTER_BYTES)), entry(2, storage(true)), entry(3, storage(false)), entry(4, storage(false))],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("particles on the GPU"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = |entry_point: &str| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(entry_point), layout: Some(&pipeline_layout), module: &module, entry_point: Some(entry_point), compilation_options: Default::default(), cache: None });
        let align = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(1);
        let stride = (std::mem::size_of::<TickGpu>() as u64).div_ceil(align) * align;
        ParticleSim { spawn: pipeline("spawn_particles"), update: pipeline("update_particles"), layout, stride, pools: HashMap::new() }
    }

    fn pool(&self, device: &wgpu::Device, identity: &str, cap: u32, draws: u32, room: u64, generation: u64) -> Pool {
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false });
        let slots = buffer("particle slots", u64::from(cap) * SLOT_BYTES, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let instances = buffer("particles from the GPU", u64::from(draws * cap) * INSTANCE_BYTES, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC);
        let spawns = buffer("particle spawns", room * std::mem::size_of::<GpuSpawn>() as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let ticks = buffer("particle steps", GPU_STEPS as u64 * self.stride, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let emitter = buffer("particle emitter", EMITTER_BYTES, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let bind = self.bind(device, &ticks, &emitter, &spawns, &slots, &instances);
        Pool { identity: identity.to_string(), cap, draws, generation, ran: None, slots, instances, spawns, room, ticks, emitter, bind }
    }

    fn bind(&self, device: &wgpu::Device, ticks: &wgpu::Buffer, emitter: &wgpu::Buffer, spawns: &wgpu::Buffer, slots: &wgpu::Buffer, instances: &wgpu::Buffer) -> wgpu::BindGroup {
        let tick = wgpu::BufferBinding { buffer: ticks, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<TickGpu>() as u64) };
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particles on the GPU"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(tick) },
                wgpu::BindGroupEntry { binding: 1, resource: emitter.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: spawns.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: slots.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: instances.as_entire_binding() },
            ],
        })
    }

    /// Runs this frame's steps of `emitters` into `encoder` (those each pool hasn't run yet, in
    /// order: a step's spawns, then the update over every slot), before the frame's passes;
    /// makes a pool for an emitter new to it (or changed), empties one whose generation moved on
    /// or that fell behind its steps, and lets go of those not in this frame. `batch` is what a
    /// renderer's particles carry of it (`scene::gpu_batch`).
    pub fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, emitters: &[GpuEmitter], batch: &dyn Fn(&ParticleBatch) -> [f32; 4]) {
        let keep: HashSet<u64> = emitters.iter().map(|e| e.key).collect();
        self.pools.retain(|k, _| keep.contains(k));
        for e in emitters {
            let (cap, draws) = (e.cap.max(1), e.renderers.len().clamp(1, GPU_DRAWS) as u32);
            let wanted: u64 = e.steps.iter().map(|(_, s)| s.len() as u64).sum();
            let fits = self.pools.get(&e.key).is_some_and(|p| p.identity == e.identity && p.cap == cap && p.draws == draws);
            if !fits {
                let pool = self.pool(device, &e.identity, cap, draws, wanted.max(64), e.generation);
                self.pools.insert(e.key, pool);
            }
            if self.pools[&e.key].room < wanted {
                let room = wanted.next_power_of_two();
                let spawns = device.create_buffer(&wgpu::BufferDescriptor { label: Some("particle spawns"), size: room * std::mem::size_of::<GpuSpawn>() as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
                let p = &self.pools[&e.key];
                let bind = self.bind(device, &p.ticks, &p.emitter, &spawns, &p.slots, &p.instances);
                let p = self.pools.get_mut(&e.key).unwrap();
                (p.spawns, p.bind, p.room) = (spawns, bind, room);
            }
            let p = self.pools.get_mut(&e.key).unwrap();
            // a new generation (the instance started over): emptied, run from its first step
            let mut empty = p.generation != e.generation;
            if empty {
                (p.generation, p.ran) = (e.generation, None);
            }
            let todo: Vec<&(u64, Vec<GpuSpawn>)> = e.steps.iter().filter(|(clock, _)| p.ran.is_none_or(|r| *clock > r)).take(GPU_STEPS).collect();
            // fallen behind what's kept: emptied too, the particles there spawned again from now
            if let (Some(r), Some((clock, _))) = (p.ran, todo.first()) {
                empty |= *clock > r + 1;
            }
            if empty {
                encoder.clear_buffer(&p.slots, 0, None);
                encoder.clear_buffer(&p.instances, 0, None);
            }
            if todo.is_empty() {
                continue;
            }
            queue.write_buffer(&p.emitter, 0, &emitter_block(e, batch));
            let mut spawns: Vec<GpuSpawn> = vec![];
            let mut ticks = vec![0u8; todo.len() * self.stride as usize];
            for (s, (_, list)) in todo.iter().enumerate() {
                let tick = TickGpu {
                    first: spawns.len() as u32,
                    count: list.len() as u32,
                    cap,
                    ops: e.ops.len().min(GPU_OPS) as u32,
                    draws: e.renderers.len().min(GPU_DRAWS) as u32,
                    seed_lo: e.seed as u32,
                    seed_hi: (e.seed >> 32) as u32,
                    pad: 0,
                    at: [e.at[0], e.at[1], e.at[2], 0.0],
                    right: [e.right[0], e.right[1], e.right[2], 0.0],
                    forward: [e.forward[0], e.forward[1], e.forward[2], 0.0],
                    wind: [e.wind[0], e.wind[1], e.wind[2], 0.0],
                };
                let at = s * self.stride as usize;
                ticks[at..at + std::mem::size_of::<TickGpu>()].copy_from_slice(bytemuck::bytes_of(&tick));
                spawns.extend_from_slice(list);
            }
            if !spawns.is_empty() {
                queue.write_buffer(&p.spawns, 0, bytemuck::cast_slice(&spawns));
            }
            queue.write_buffer(&p.ticks, 0, &ticks);
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("particles on the GPU"), timestamp_writes: None });
            for (s, (_, list)) in todo.iter().enumerate() {
                pass.set_bind_group(0, &p.bind, &[(s as u64 * self.stride) as u32]);
                if !list.is_empty() {
                    pass.set_pipeline(&self.spawn);
                    pass.dispatch_workgroups((list.len() as u32).div_ceil(64), 1, 1);
                }
                pass.set_pipeline(&self.update);
                pass.dispatch_workgroups(cap.div_ceil(64), 1, 1);
            }
            drop(pass);
            p.ran = todo.last().map(|(clock, _)| *clock);
        }
    }

    /// What emitter `key`'s renderers draw (a copy of every slot a renderer, `cap` apart): its
    /// pool's instances, a vertex buffer of `scene::ParticleGpu`.
    pub fn instances(&self, key: u64) -> Option<&wgpu::Buffer> {
        self.pools.get(&key).map(|p| &p.instances)
    }

    /// The pools kept (tests).
    #[cfg(test)]
    pub(crate) fn pools(&self) -> usize {
        self.pools.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cpu_is_chosen_unless_the_gpu_is_asked_for_and_there() {
        assert_eq!(backend(Sim::Cpu, false), Backend::Cpu);
        assert_eq!(backend(Sim::Cpu, true), Backend::Cpu);
        assert_eq!(backend(Sim::Gpu, false), Backend::Cpu);
        assert_eq!(backend(Sim::Gpu, true), Backend::Gpu);
    }

    #[test]
    fn the_sim_field_reads_gpu_only_as_gpu() {
        assert_eq!(Sim::from_field("gpu"), Sim::Gpu);
        assert_eq!(Sim::from_field("cpu"), Sim::Cpu);
        assert_eq!(Sim::from_field(""), Sim::Cpu);
        assert_eq!(Sim::from_field("GPU"), Sim::Cpu);
        assert_eq!(Sim::default(), Sim::Cpu);
    }

    #[test]
    fn webgl_2_and_downlevel_limits_have_no_compute() {
        assert!(!limits_compute(&wgpu::Limits::downlevel_webgl2_defaults()));
        assert!(limits_compute(&wgpu::Limits::downlevel_defaults()));
        assert!(limits_compute(&wgpu::Limits::default()));
        // compute but no storage the vertex shader can read
        let no_storage = wgpu::Limits { max_storage_buffers_per_shader_stage: 0, ..wgpu::Limits::default() };
        assert!(!limits_compute(&no_storage));
        let small_groups = wgpu::Limits { max_compute_workgroup_size_x: 32, ..wgpu::Limits::default() };
        assert!(!limits_compute(&small_groups));
    }

    /// The kernels parse and validate, and each block is laid out as the shader reads it (the
    /// sizes naga gives the shader's structs, against the ones written here).
    #[test]
    fn the_kernels_hold_and_read_the_blocks_as_they_are_written() {
        let src = include_str!("particles_gpu.wgsl");
        let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty()).validate(&module).unwrap_or_else(|e| panic!("{}", e.emit_to_string(src)));
        let compute: Vec<&str> = module.entry_points.iter().filter(|e| e.stage == naga::ShaderStage::Compute).map(|e| e.name.as_str()).collect();
        assert_eq!(compute, ["spawn_particles", "update_particles"]);
        let mut layouter = naga::proc::Layouter::default();
        layouter.update(module.to_ctx()).unwrap();
        let size = |name: &str| module.types.iter().find(|(_, t)| t.name.as_deref() == Some(name)).map(|(h, _)| u64::from(layouter[h].size)).unwrap();
        let ours = [std::mem::size_of::<TickGpu>(), std::mem::size_of::<GpuSpawn>(), SLOT_BYTES as usize, std::mem::size_of::<OpGpu>(), std::mem::size_of::<DrawGpu>(), std::mem::size_of::<CurveGpu>(), EMITTER_BYTES as usize];
        let theirs = ["Tick", "Spawn", "Slot", "Op", "Draw", "Curve", "Emitter"].map(size);
        assert_eq!(theirs.map(|s| s as usize), ours);
        assert_eq!(INSTANCE_BYTES as usize, 21 * 4, "a particle in the instance buffer, as the shader writes it");
    }

    /// An emitter's block: each module its code, its numbers written or its curves' places (one
    /// and up), its colour and flags; each renderer its batch's part and flipbook; the curves'
    /// points, two to a row.
    #[test]
    fn the_emitter_block_holds_the_lane_the_renderers_and_the_curves() {
        use crate::scene::{ParticleBlend, ParticleFacing, PixelStyle};
        let batch = || ParticleBatch { texture: "#glow".into(), blend: ParticleBlend::Additive, lit: false, glow: 2.0, soft: 0.0, facing: ParticleFacing::Camera, pixelated: false, pixel_style: PixelStyle::Auto, mesh: None, instances: vec![] };
        let fade = vec![[0.0, 1.0], [0.5, 0.8], [1.0, 0.0]];
        let e = GpuEmitter {
            key: 1,
            identity: "a/b#1".into(),
            cap: 8,
            generation: 0,
            steps: vec![],
            ops: vec![
                GpuOp::Gravity(GpuValue::Number(-4.0)),
                GpuOp::ScaleByAge(GpuValue::Curve(fade.clone())),
                GpuOp::ColourByAge { color: Some([0.0, 0.0, 1.0, 1.0]), alpha: Some(GpuValue::Curve(vec![[0.0, 1.0], [1.0, 0.0]])) },
                GpuOp::CurlNoise { strength: GpuValue::Number(0.5), frequency: GpuValue::Number(0.25) },
                GpuOp::ColourByAge { color: None, alpha: Some(GpuValue::Number(0.5)) },
            ],
            seed: 0,
            at: [0.0; 3],
            right: [1.0, 0.0, 0.0],
            forward: [0.0, 0.0, 1.0],
            wind: [0.0; 3],
            renderers: vec![(batch(), Some(GpuFlipbook { columns: 2, frames: 4, fps: 12.0, looping: true })), (batch(), None)],
            drawn: true,
        };
        let block = emitter_block(&e, &|_| [3.0, 2.0, 1.0, 0.5]);
        assert_eq!(block.len() as u64, EMITTER_BYTES);
        let (ops_end, draws_end) = (GPU_OPS * std::mem::size_of::<OpGpu>(), GPU_OPS * std::mem::size_of::<OpGpu>() + GPU_DRAWS * std::mem::size_of::<DrawGpu>());
        let ops: Vec<OpGpu> = bytemuck::pod_collect_to_vec(&block[..ops_end]);
        let draws: Vec<DrawGpu> = bytemuck::pod_collect_to_vec(&block[ops_end..draws_end]);
        let curves: Vec<CurveGpu> = bytemuck::pod_collect_to_vec(&block[draws_end..]);
        let op = |k: usize| (ops[k].code, ops[k].a, ops[k].b, ops[k].flags, ops[k].v[0], ops[k].v[1]);
        assert_eq!([op(0), op(1), op(2), op(3), op(4), op(5)], [(1, 0, 0, 0, -4.0, 0.0), (5, 1, 0, 0, 0.0, 0.0), (6, 0, 2, 3, 0.0, 0.0), (3, 0, 0, 0, 0.5, 0.25), (6, 0, 0, 2, 0.0, 0.5), (0, 0, 0, 0, 0.0, 0.0)]);
        assert_eq!(ops[2].color, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!((curves[0].n[0], curves[0].points[0], curves[0].points[1][..2].to_vec()), (3, [0.0, 1.0, 0.5, 0.8], vec![1.0, 0.0]));
        assert_eq!((curves[1].n[0], curves[1].points[0], curves[2].n[0]), (2, [0.0, 1.0, 1.0, 0.0], 0));
        let draw = |k: usize| (draws[k].batch, draws[k].columns, draws[k].frames, draws[k].fps, draws[k].mode);
        assert_eq!([draw(0), draw(1)], [([3.0, 2.0, 1.0, 0.5], 2, 4, 12.0, 2), ([3.0, 2.0, 1.0, 0.5], 0, 0, 0.0, 0)]);
    }

    #[test]
    fn a_fallback_is_said_once_per_emitter() {
        let mut off = Resolver::new(false);
        let (chosen, note) = off.choose("sparks", Sim::Gpu);
        assert_eq!(chosen, Backend::Cpu);
        assert_eq!(note.as_deref(), Some("vfx: emitter sparks wants the GPU, no compute here: simulating on the CPU"));
        assert_eq!(off.choose("sparks", Sim::Gpu), (Backend::Cpu, None));
        assert!(off.choose("smoke", Sim::Gpu).1.is_some());
        assert_eq!(off.choose("dust", Sim::Cpu), (Backend::Cpu, None));
        assert_eq!(off.resolve("sparks", Sim::Gpu), Backend::Cpu);

        let mut on = Resolver::new(true);
        assert!(on.can_compute());
        assert_eq!(on.choose("sparks", Sim::Gpu), (Backend::Gpu, None));
        assert_eq!(on.choose("dust", Sim::Cpu), (Backend::Cpu, None));
    }
}
