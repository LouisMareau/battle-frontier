// Particles simulated on the GPU (`particles_gpu.rs`), a pool of slots an emitter: the CPU
// spawns each particle as for any emitter (its particle spawn lane) and hands it to a slot here
// (`spawn_particles`); each step `update_particles` runs the emitter's particle update lane on
// every live one, then the step's end (one that has reached the age it dies at dies; every
// other moves by its velocity, turns by its spin and ages a step), and writes it as the particle
// renderers draw it, a copy for each of the emitter's renderers (a slot with nothing alive at no
// size, which draws nothing). The formulas are the CPU step's (`world::vfx_sim`), the curl
// noise's hash included (splitmix64 on pairs of 32-bit words: WGSL has no 64-bit integer), so a
// particle plays as on the CPU within a float's rounding.

// one step in seconds: 1 / 60 as an f32 (the CPU's `DT`)
const DT: f32 = 0.016666668;
// degrees to radians, as `f32::to_radians` has it
const RADIANS: f32 = 0.017453292;
// a particle in the instance buffer, in floats (`scene::ParticleGpu`)
const INSTANCE: u32 = 21u;

// one step of one pool: its spawns (`first` and `count` in `spawns`), its slots, its update
// lane's modules and its renderers, the noise's seed (the instance's, low and high words), and
// the anchor's frame in the world (its particles are kept in it: where it is, its right and its
// forward on the ground) with the air's velocity in that frame
struct Tick {
    first: u32,
    count: u32,
    cap: u32,
    ops: u32,
    draws: u32,
    seed_lo: u32,
    seed_hi: u32,
    pad: u32,
    at: vec4<f32>,
    right: vec4<f32>,
    forward: vec4<f32>,
    wind: vec4<f32>,
};

// a particle the CPU spawned: as its spawn lane left it, in the anchor's frame (rotation in
// degrees, spin in degrees a second), the slot it takes and the age in steps it dies at
struct Spawn {
    position: vec3<f32>,
    size: f32,
    velocity: vec3<f32>,
    lifetime: f32,
    color: vec4<f32>,
    rotation: f32,
    spin: f32,
    slot: u32,
    die: u32,
};

// a slot of the pool: a particle as it is, the colour and size it was spawned with (what the
// modules over age start from), its age and the age it dies at (steps), whether it's alive
struct Slot {
    position: vec3<f32>,
    size: f32,
    velocity: vec3<f32>,
    lifetime: f32,
    color: vec4<f32>,
    base_color: vec4<f32>,
    rotation: f32,
    spin: f32,
    base_size: f32,
    age: u32,
    die: u32,
    alive: u32,
    pad_a: u32,
    pad_b: u32,
};

// a module of the update lane: `code` which (1 gravity, 2 drag, 3 curl_noise, 4 wind, 5
// scale_by_age, 6 colour_by_age); `a` and `b` its first and second number's curve (its place in
// `curves` and 1; 0: the number is `v.x`, `v.y`); `flags` colour_by_age's (1 a colour, `color`;
// 2 an alpha, its second number)
struct Op {
    code: u32,
    a: u32,
    b: u32,
    flags: u32,
    v: vec4<f32>,
    color: vec4<f32>,
};

// a renderer: what its particles carry of it (`scene::gpu_batch`), and its flipbook (`mode` 0
// none, 1 spread over a particle's life, 2 played at `fps` round and round)
struct Draw {
    batch: vec4<f32>,
    columns: u32,
    frames: u32,
    fps: f32,
    mode: u32,
};

// a curve over a particle's normalised age: `n.x` points, two to a vec4 (age, value, age, value)
struct Curve {
    n: vec4<u32>,
    points: array<vec4<f32>, 8>,
};

struct Emitter {
    ops: array<Op, 32>,
    draws: array<Draw, 8>,
    curves: array<Curve, 32>,
};

@group(0) @binding(0) var<uniform> tick: Tick;
@group(0) @binding(1) var<uniform> emitter: Emitter;
@group(0) @binding(2) var<storage, read> spawns: array<Spawn>;
@group(0) @binding(3) var<storage, read_write> slots: array<Slot>;
@group(0) @binding(4) var<storage, read_write> instances: array<f32>;

// ---------------------------------------------------------------- the noise's hash

// a 64-bit word is a pair of 32-bit ones, low first

// the whole 64-bit product of two 32-bit words, by 16-bit halves
fn mul32(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 0xffffu;
    let a1 = a >> 16u;
    let b0 = b & 0xffffu;
    let b1 = b >> 16u;
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let p11 = a1 * b1;
    let mid = (p00 >> 16u) + (p01 & 0xffffu) + (p10 & 0xffffu);
    return vec2<u32>((p00 & 0xffffu) | (mid << 16u), p11 + (p01 >> 16u) + (p10 >> 16u) + (mid >> 16u));
}

// the low 64 bits of a product (`u64::wrapping_mul`)
fn mul64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let lo = mul32(a.x, b.x);
    return vec2<u32>(lo.x, lo.y + a.x * b.y + a.y * b.x);
}

// a sum, wrapping (`u64::wrapping_add`)
fn add64(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let lo = a.x + b.x;
    return vec2<u32>(lo, a.y + b.y + select(0u, 1u, lo < a.x));
}

// shifted right by `n`, 1 to 63
fn shr64(a: vec2<u32>, n: u32) -> vec2<u32> {
    if (n >= 32u) {
        return vec2<u32>(a.y >> (n - 32u), 0u);
    }
    return vec2<u32>((a.x >> n) | (a.y << (32u - n)), a.y >> n);
}

// splitmix64's number from a state (`Dice::new(state).next_u64()`)
fn splitmix(state: vec2<u32>) -> vec2<u32> {
    var z = add64(state, vec2<u32>(0x7f4a7c15u, 0x9e3779b9u));
    z = mul64(z ^ shr64(z, 30u), vec2<u32>(0x1ce4e5b9u, 0xbf58476du));
    z = mul64(z ^ shr64(z, 27u), vec2<u32>(0x133111ebu, 0x94d049bbu));
    return z ^ shr64(z, 31u);
}

// three values in [-1, 1) at a point of the noise's lattice, 21 bits each of a hash of the
// point and the instance's seed (`vfx_sim::lattice`)
fn lattice(x: i32, y: i32, z: i32) -> vec3<f32> {
    let kx = mul64(vec2<u32>(bitcast<u32>(x), 0u), vec2<u32>(0x7f4a7c15u, 0x9e3779b9u));
    let ky = mul64(vec2<u32>(bitcast<u32>(y), 0u), vec2<u32>(0x27d4eb4fu, 0xc2b2ae3du));
    let kz = mul64(vec2<u32>(bitcast<u32>(z), 0u), vec2<u32>(0x9e3779f9u, 0x165667b1u));
    let h = splitmix(vec2<u32>(tick.seed_lo, tick.seed_hi) ^ kx ^ ky ^ kz);
    let part = vec3<u32>(shr64(h, 43u).x, shr64(h, 22u).x, shr64(h, 1u).x) & vec3<u32>(0x1fffffu);
    return vec3<f32>(part) * (1.0 / 1048576.0) - vec3<f32>(1.0);
}

// the flow curl_noise pushes along at `p` (`vfx_sim::curl`): the curl of three hashed value
// noises taken as a vector potential, from their slopes; none where `p` isn't a number or lies
// past a million cells
fn curl(p: vec3<f32>) -> vec3<f32> {
    if (!all(abs(p) <= vec3<f32>(1e6))) {
        return vec3<f32>(0.0);
    }
    // the cell, by casts (a whole one down where the cast went up)
    var i = vec3<i32>(p);
    i = i - vec3<i32>(vec3<f32>(i) > p);
    let f = p - vec3<f32>(i);
    let u = f.x * f.x * (3.0 - 2.0 * f.x);
    let du = 6.0 * f.x * (1.0 - f.x);
    let v = f.y * f.y * (3.0 - 2.0 * f.y);
    let dv = 6.0 * f.y * (1.0 - f.y);
    let w = f.z * f.z * (3.0 - 2.0 * f.z);
    let dw = 6.0 * f.z * (1.0 - f.z);
    let c000 = lattice(i.x, i.y, i.z);
    let c100 = lattice(i.x + 1, i.y, i.z);
    let c010 = lattice(i.x, i.y + 1, i.z);
    let c110 = lattice(i.x + 1, i.y + 1, i.z);
    let c001 = lattice(i.x, i.y, i.z + 1);
    let c101 = lattice(i.x + 1, i.y, i.z + 1);
    let c011 = lattice(i.x, i.y + 1, i.z + 1);
    let c111 = lattice(i.x + 1, i.y + 1, i.z + 1);
    // each potential's slope along x, y and z (a potential a component)
    let sx = ((1.0 - v) * (1.0 - w) * (c100 - c000) + v * (1.0 - w) * (c110 - c010) + (1.0 - v) * w * (c101 - c001) + v * w * (c111 - c011)) * du;
    let sy = ((1.0 - u) * (1.0 - w) * (c010 - c000) + u * (1.0 - w) * (c110 - c100) + (1.0 - u) * w * (c011 - c001) + u * w * (c111 - c101)) * dv;
    let sz = ((1.0 - u) * (1.0 - v) * (c001 - c000) + u * (1.0 - v) * (c101 - c100) + (1.0 - u) * v * (c011 - c010) + u * v * (c111 - c110)) * dw;
    return vec3<f32>(sy.z - sz.y, sz.x - sx.z, sx.y - sy.x) * 0.5;
}

// ---------------------------------------------------------------- the update lane

// a particle's age over its lifetime, at most 1 (1 for none: `Particles::normalized_age`)
fn normalized_age(age: u32, lifetime: f32) -> f32 {
    if (lifetime > 0.0) {
        return min((f32(age) / 60.0) / lifetime, 1.0);
    }
    return 1.0;
}

// point `k` of curve `c`
fn curve_point(c: u32, k: u32) -> vec2<f32> {
    let q = emitter.curves[c].points[k / 2u];
    return select(q.xy, q.zw, (k & 1u) == 1u);
}

// curve `c` at `t`: straight between its points, flat before the first and after the last
// (`vfx_sim::Curve::at`)
fn curve_at(c: u32, t: f32) -> f32 {
    let n = min(emitter.curves[c].n.x, 16u);
    if (n == 0u) {
        return 0.0;
    }
    let first = curve_point(c, 0u);
    if (t <= first.x) {
        return first.y;
    }
    for (var k = 1u; k < n; k = k + 1u) {
        let a = curve_point(c, k - 1u);
        let b = curve_point(c, k);
        if (t <= b.x) {
            let span = b.x - a.x;
            if (span > 0.0) {
                return a.y + (b.y - a.y) * ((t - a.x) / span);
            }
            return b.y;
        }
    }
    return curve_point(c, n - 1u).y;
}

// a module's number: as written (`number`), or its curve at the particle's age
fn input(curve: u32, number: f32, t: f32) -> f32 {
    if (curve == 0u) {
        return number;
    }
    return curve_at(curve - 1u, t);
}

// one module of the update lane on a particle of normalised age `t` (`vfx_sim::particle_op`)
fn run_op(op: Op, q: Slot, t: f32) -> Slot {
    var p = q;
    switch op.code {
        case 1u: {
            // gravity: up `accel` cells a second squared
            p.velocity.y = p.velocity.y + input(op.a, op.v.x, t) * DT;
        }
        case 2u: {
            // drag: the velocity over 1 + amount times the step
            let k = max(input(op.a, op.v.x, t), 0.0) * DT;
            p.velocity = p.velocity / (1.0 + k);
        }
        case 3u: {
            // curl_noise: pushed along the instance's flow, `strength` cells a second squared
            let s = input(op.a, op.v.x, t);
            let f = input(op.b, op.v.y, t);
            let push = curl(p.position * f) * s;
            p.velocity = p.velocity + push * DT;
        }
        case 4u: {
            // wind: the velocity across the ground drawn toward the air's
            let k = max(input(op.a, op.v.x, t), 0.0) * DT;
            let air = tick.wind.xyz;
            let v = p.velocity;
            p.velocity = vec3<f32>((v.x + air.x * k) / (1.0 + k), v.y, (v.z + air.z * k) / (1.0 + k));
        }
        case 5u: {
            // scale_by_age: the size it was spawned with times the curve
            p.size = p.base_size * input(op.a, op.v.x, t);
        }
        case 6u: {
            // colour_by_age: from the colour it was spawned with toward the colour, its alpha the
            // spawned one's times the curve
            let born = p.base_color;
            if ((op.flags & 1u) != 0u) {
                let goal = op.color;
                p.color = vec4<f32>(born.x + (goal.x - born.x) * t, born.y + (goal.y - born.y) * t, born.z + (goal.z - born.z) * t, p.color.w);
            }
            if ((op.flags & 2u) != 0u) {
                p.color.w = born.w * input(op.b, op.v.y, t);
            }
        }
        default: {}
    }
    return p;
}

// ---------------------------------------------------------------- what's drawn

// the part of a renderer's texture a particle shows (`world::fx::frame_uv` of
// `vfx_sim::flipbook_frame`): all of it without a flipbook; else its frame, spread over its life
// or played at `fps`
fn frame_uv(d: Draw, age: u32, t: f32) -> vec4<f32> {
    if (d.mode == 0u) {
        return vec4<f32>(0.0, 0.0, 1.0, 1.0);
    }
    let frames = max(d.frames, 1u);
    var k = u32(t * f32(frames));
    if (d.mode == 2u) {
        k = u32(f32(age) * d.fps / 60.0) % frames;
    }
    k = min(k, frames - 1u);
    let columns = max(d.columns, 1u);
    let rows = (frames + columns - 1u) / columns;
    let x = f32(k % columns);
    let y = f32(k / columns);
    return vec4<f32>(x / f32(columns), y / f32(rows), (x + 1.0) / f32(columns), (y + 1.0) / f32(rows));
}

// slot `k` as each renderer draws it (`ParticleGpu`): placed in the world (`Anchor::to_world`),
// as wide as high, turned in radians, its velocity in the world, its colour, its frame and its
// renderer's part
fn show(k: u32, p: Slot) {
    let up = vec3<f32>(0.0, 1.0, 0.0);
    let world = tick.at.xyz + tick.right.xyz * p.position.x + up * p.position.y + tick.forward.xyz * p.position.z;
    let way = tick.right.xyz * p.velocity.x + up * p.velocity.y + tick.forward.xyz * p.velocity.z;
    let t = normalized_age(p.age, p.lifetime);
    for (var r = 0u; r < min(tick.draws, 8u); r = r + 1u) {
        let d = emitter.draws[r];
        let uv = frame_uv(d, p.age, t);
        let at = (r * tick.cap + k) * INSTANCE;
        instances[at] = world.x;
        instances[at + 1u] = world.y;
        instances[at + 2u] = world.z;
        instances[at + 3u] = p.size;
        instances[at + 4u] = p.size;
        instances[at + 5u] = p.rotation * RADIANS;
        instances[at + 6u] = way.x;
        instances[at + 7u] = way.y;
        instances[at + 8u] = way.z;
        instances[at + 9u] = p.color.x;
        instances[at + 10u] = p.color.y;
        instances[at + 11u] = p.color.z;
        instances[at + 12u] = p.color.w;
        instances[at + 13u] = uv.x;
        instances[at + 14u] = uv.y;
        instances[at + 15u] = uv.z;
        instances[at + 16u] = uv.w;
        instances[at + 17u] = d.batch.x;
        instances[at + 18u] = d.batch.y;
        instances[at + 19u] = d.batch.z;
        instances[at + 20u] = d.batch.w;
    }
}

// slot `k` with nothing alive: at no size, which the particle shaders draw as nothing
fn hide(k: u32) {
    for (var r = 0u; r < min(tick.draws, 8u); r = r + 1u) {
        let at = (r * tick.cap + k) * INSTANCE;
        instances[at + 3u] = 0.0;
        instances[at + 4u] = 0.0;
    }
}

// ---------------------------------------------------------------- the kernels

// this step's new particles, each into its slot as its spawn lane left it
@compute @workgroup_size(64)
fn spawn_particles(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= tick.count) {
        return;
    }
    let s = spawns[tick.first + id.x];
    if (s.slot >= tick.cap) {
        return;
    }
    var p: Slot;
    p.position = s.position;
    p.size = s.size;
    p.velocity = s.velocity;
    p.lifetime = s.lifetime;
    p.color = s.color;
    p.base_color = s.color;
    p.rotation = s.rotation;
    p.spin = s.spin;
    p.base_size = s.size;
    p.age = 0u;
    p.die = s.die;
    p.alive = 1u;
    slots[s.slot] = p;
}

// every slot: the update lane's modules in order, then the step's end, then what's drawn
@compute @workgroup_size(64)
fn update_particles(@builtin(global_invocation_id) id: vec3<u32>) {
    let k = id.x;
    if (k >= tick.cap) {
        return;
    }
    var p = slots[k];
    if (p.alive == 0u) {
        hide(k);
        return;
    }
    let t = normalized_age(p.age, p.lifetime);
    for (var o = 0u; o < min(tick.ops, 32u); o = o + 1u) {
        p = run_op(emitter.ops[o], p, t);
    }
    if (p.age >= p.die) {
        p.alive = 0u;
        slots[k] = p;
        hide(k);
        return;
    }
    p.position = p.position + p.velocity * DT;
    p.rotation = p.rotation + p.spin * DT;
    p.age = p.age + 1u;
    slots[k] = p;
    show(k, p);
}
