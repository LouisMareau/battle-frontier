//! A map's geometry, for the renderer: the cells' tops and the cliff faces (coloured by the
//! terrain shader from a texture of the cells, so painting only changes that texture; the
//! tops bevelled where the ground steps down, the faces and bevels rock), the tall grass
//! (vertex colours), and the props and trees (their stand-in models, made from the simple
//! shapes their records list).

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::TAU;

use content::{Content, Level, Part, Prop};
use glam::{Mat3, Mat4, Vec3};

use crate::trees::{trees, Tree};
use crate::{color, ramps, Rng, WorldMap};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// on cell tops: the cell's centre (x, z), so the shader knows which cell it's on
    pub uv: [f32; 2],
    /// linear
    pub color: [f32; 4],
    /// 1: drawn with the toon look (its prop's or creature's `toon`)
    pub toon: f32,
    /// how it moves in the wind (`WIND`): r sway, g flutter, b phase, a height above its
    /// thing's foot (0 to `WIND_REACH` cells); all 0: it doesn't
    pub wind: [u8; 4],
}

/// The wind's weights as painted (a model's "wind" colour layer, the 0 to 1 a painter sees):
/// R, how far a point sways with the wind (0 rooted: a trunk's or a stem's foot; 1 free: the
/// tips, a crown, hair's ends); G, how much it flutters (leaves, petals, fur's ends, a
/// cloth's edge); B, its phase (different values on different leaves or tufts, so they
/// don't all move together). The game sets the fourth itself: how high above its thing's
/// foot the point is (taller things bend further).
pub const WIND: [&str; 3] = ["sway", "flutter", "phase"];

/// The height the wind's fourth weight reaches, in cells (higher counts as this).
pub const WIND_REACH: f32 = 8.0;

/// A vertex's wind: its painted weights (0 to 1) and its height above its thing's foot.
pub fn wind_of(sway: f32, flutter: f32, phase: f32, height: f32) -> [u8; 4] {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(sway), byte(flutter), byte(phase), byte(height / WIND_REACH)]
}

/// A sway weight on a terrain of `rigidity` (`Terrain::rigidity`, 0 to 1): the rigidity
/// taken off it, so what's painted under it stays still (the plant stiff from the ground up
/// that far along its spine) and the rest gives that much less (a tip at 1 gives 1 less the
/// rigidity); the wind and whoever tramples it both go by it.
pub fn stiffened(weight: f32, rigidity: f32) -> f32 {
    (weight - rigidity.clamp(0.0, 1.0)).max(0.0)
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    fn vertex(&mut self, pos: Vec3, normal: Vec3, color: [f32; 4]) -> u32 {
        self.vertices.push(Vertex { pos: pos.to_array(), normal: normal.to_array(), uv: [0.5, 0.5], color, toon: 0.0, wind: [0; 4] });
        self.vertices.len() as u32 - 1
    }

    /// A flat quad, corners counter-clockwise seen from the front.
    pub(crate) fn quad(&mut self, c: [Vec3; 4], color: [f32; 4]) {
        let n = (c[1] - c[0]).cross(c[2] - c[0]).normalize_or(Vec3::Y);
        let i = self.vertices.len() as u32;
        for p in c {
            self.vertex(p, n, color);
        }
        self.indices.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
    }

    pub(crate) fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
        let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
        let i = self.vertices.len() as u32;
        for p in [a, b, c] {
            self.vertex(p, n, color);
        }
        self.indices.extend_from_slice(&[i, i + 1, i + 2]);
    }

    /// Adds another mesh moved by `m` (rotation, scale, translation); what moves in the wind
    /// keeps its height above its foot, scaled too.
    pub fn append(&mut self, other: &Mesh, m: Mat4) {
        self.append_put(other, &Put::plain(m));
    }

    /// Adds another mesh put down as `put` says: stretched along x (what lies along a ramp),
    /// then moved; its normals turned and leaning as its faces do.
    pub fn append_put(&mut self, other: &Mesh, put: &Put) {
        let base = self.vertices.len() as u32;
        let normals = Mat3::from_mat4(put.m).inverse().transpose();
        let up = put.m.y_axis.truncate().length();
        for v in &other.vertices {
            let p = Vec3::from(v.pos);
            let (x, s) = match put.along {
                Some(a) => (a.x(p.x), a.stretch(p.x)),
                None => (p.x, 1.0),
            };
            let pos = put.m.transform_point3(Vec3::new(x, p.y, p.z));
            let n = Vec3::from(v.normal);
            let normal = (normals * Vec3::new(n.x / s, n.y, n.z)).normalize_or(Vec3::Y);
            let mut wind = v.wind;
            if wind != [0; 4] && (up - 1.0).abs() > 1e-4 {
                wind[3] = (wind[3] as f32 * up).round().min(255.0) as u8;
            }
            // grown on stiff ground: its sway weights that much less, from the ground up
            if put.rigidity > 0.0 && wind[0] > 0 {
                wind[0] = (stiffened(wind[0] as f32 / 255.0, put.rigidity) * 255.0).round() as u8;
            }
            self.vertices.push(Vertex { pos: pos.to_array(), normal: normal.to_array(), wind, ..*v });
        }
        // put down mirrored (a floor tile laid flipped), its faces would be wound inside out:
        // each triangle wound back, so it faces the way it did
        if Mat3::from_mat4(put.m).determinant() < 0.0 {
            for [a, b, c] in other.indices.as_chunks::<3>().0 {
                self.indices.extend([a + base, c + base, b + base]);
            }
        } else {
            self.indices.extend(other.indices.iter().map(|i| i + base));
        }
    }
}

/// A model's x stretched from half its width as made (`half`) to half the width it's put
/// down at (`to`), its `ends` either side keeping their size: what lies along a ramp. Where
/// there's no middle left to stretch, all of it is, ends and all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Along {
    pub half: f32,
    pub to: f32,
    pub ends: f32,
}

impl Along {
    /// The ends kept: none when they'd leave no middle.
    fn kept(&self) -> f32 {
        let e = self.ends.clamp(0.0, self.half);
        if self.half - e < 1e-4 || self.to - e < 1e-4 { 0.0 } else { e }
    }

    /// Where a point of the model at `x` goes along x.
    pub fn x(&self, x: f32) -> f32 {
        let e = self.kept();
        let (from, to) = ((self.half - e).max(1e-6), self.to - e);
        if x.abs() <= from { x * to / from } else { x.signum() * (to + x.abs() - from) }
    }

    /// How much the model is stretched along x at `x`.
    pub fn stretch(&self, x: f32) -> f32 {
        let e = self.kept();
        let from = (self.half - e).max(1e-6);
        if x.abs() <= from + 1e-5 { (self.to - e) / from } else { 1.0 }
    }
}

/// Where a placed thing's model goes: stretched along x first (`along`: what lies along a
/// ramp), then moved by `m` (turned, scaled, put at its foot).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Put {
    pub m: Mat4,
    pub along: Option<Along>,
    /// its terrain's rigidity (what grows there: `stiffened`); 0 for what's placed by hand
    pub rigidity: f32,
}

impl Put {
    pub fn plain(m: Mat4) -> Put {
        Put { m, along: None, rigidity: 0.0 }
    }

    /// A point of the model, put down.
    pub fn point(&self, p: Vec3) -> Vec3 {
        let x = self.along.map(|a| a.x(p.x)).unwrap_or(p.x);
        self.m.transform_point3(Vec3::new(x, p.y, p.z))
    }

    /// A way in the model (a light's aim), put down: stretched as its middle is.
    pub fn way(&self, v: Vec3) -> Vec3 {
        let s = self.along.map(|a| a.stretch(0.0)).unwrap_or(1.0);
        self.m.transform_vector3(Vec3::new(v.x * s, v.y, v.z))
    }

    /// All of it as one matrix, the stretch even along it (what a rig is posed by).
    pub fn matrix(&self) -> Mat4 {
        let s = self.along.map(|a| a.to / a.half.max(1e-6)).unwrap_or(1.0);
        self.m * Mat4::from_scale(Vec3::new(s, 1.0, 1.0))
    }
}

fn shade(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}

/// Darker at the bottom of a part, as if the ground kept the light off.
fn ao(c: [f32; 4], y: f32, h: f32) -> [f32; 4] {
    shade(c, 0.72 + 0.28 * (y / h.max(0.01)).clamp(0.0, 1.0))
}

// ---------------------------------------------------------------- shapes

fn shape_box(m: &mut Mesh, s: Vec3, c: [f32; 4]) {
    let (x, y, z) = (s.x / 2.0, s.y, s.z / 2.0);
    let p = |px: f32, py: f32, pz: f32| Vec3::new(px, py, pz);
    let faces = [
        [p(-x, y, z), p(-x, 0.0, z), p(x, 0.0, z), p(x, y, z)],     // south
        [p(x, y, -z), p(x, 0.0, -z), p(-x, 0.0, -z), p(-x, y, -z)], // north
        [p(x, y, z), p(x, 0.0, z), p(x, 0.0, -z), p(x, y, -z)],     // east
        [p(-x, y, -z), p(-x, 0.0, -z), p(-x, 0.0, z), p(-x, y, z)], // west
        [p(-x, y, -z), p(-x, y, z), p(x, y, z), p(x, y, -z)],       // top
    ];
    for f in faces {
        let i = m.vertices.len() as u32;
        let n = (f[1] - f[0]).cross(f[2] - f[0]).normalize_or(Vec3::Y);
        for q in f {
            m.vertex(q, n, ao(c, q.y, y));
        }
        m.indices.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
    }
}

/// A wedge: a box whose top slopes from its full height along its back (-z) down to nothing
/// along its front (+z); no bottom face, as a box has none.
fn shape_wedge(m: &mut Mesh, s: Vec3, c: [f32; 4]) {
    let (x, y, z) = (s.x / 2.0, s.y, s.z / 2.0);
    let p = |px: f32, py: f32, pz: f32| Vec3::new(px, py, pz);
    let faces: [&[Vec3]; 4] = [
        &[p(-x, y, -z), p(-x, 0.0, z), p(x, 0.0, z), p(x, y, -z)],   // the slope
        &[p(x, y, -z), p(x, 0.0, -z), p(-x, 0.0, -z), p(-x, y, -z)], // north
        &[p(x, 0.0, z), p(x, 0.0, -z), p(x, y, -z)],                 // east
        &[p(-x, y, -z), p(-x, 0.0, -z), p(-x, 0.0, z)],              // west
    ];
    for f in faces {
        let i = m.vertices.len() as u32;
        let n = (f[1] - f[0]).cross(f[2] - f[0]).normalize_or(Vec3::Y);
        for &q in f {
            m.vertex(q, n, ao(c, q.y, y));
        }
        m.indices.extend_from_slice(&[i, i + 1, i + 2]);
        if f.len() == 4 {
            m.indices.extend_from_slice(&[i, i + 2, i + 3]);
        }
    }
}

/// A cylinder, or a cone when `top` is 0 (the top's radius, as a share of the bottom's).
fn shape_round(m: &mut Mesh, s: Vec3, c: [f32; 4], top: f32, segments: usize) {
    let (rx, rz, h) = (s.x / 2.0, s.z / 2.0, s.y);
    let ring = |k: usize, y: f32, r: f32| {
        let a = k as f32 / segments as f32 * TAU;
        Vec3::new(a.cos() * rx * r, y, a.sin() * rz * r)
    };
    let slope = (rx.max(rz) * (1.0 - top)) / h.max(0.01);
    for k in 0..segments {
        let (a0, a1) = (k as f32 / segments as f32 * TAU, (k + 1) as f32 / segments as f32 * TAU);
        let n0 = Vec3::new(a0.cos(), slope, a0.sin()).normalize();
        let n1 = Vec3::new(a1.cos(), slope, a1.sin()).normalize();
        let (b0, b1, t0, t1) = (ring(k, 0.0, 1.0), ring(k + 1, 0.0, 1.0), ring(k, h, top), ring(k + 1, h, top));
        let i = m.vertices.len() as u32;
        m.vertex(t0, n0, ao(c, h, h));
        m.vertex(b0, n0, ao(c, 0.0, h));
        m.vertex(b1, n1, ao(c, 0.0, h));
        m.vertex(t1, n1, ao(c, h, h));
        // counter-clockwise from outside: t0, t1, b1 / t0, b1, b0 (the ring goes towards +z)
        m.indices.extend_from_slice(&[i, i + 3, i + 2, i, i + 2, i + 1]);
        if top > 0.0 {
            let centre = Vec3::new(0.0, h, 0.0);
            m.tri(centre, t1, t0, c);
        }
    }
}

/// An ellipsoid standing on its base.
fn shape_sphere(m: &mut Mesh, s: Vec3, c: [f32; 4]) {
    let (rings, segments) = (6, 10);
    let r = s * 0.5;
    let point = |i: usize, k: usize| {
        let v = i as f32 / rings as f32 * std::f32::consts::PI;
        let a = k as f32 / segments as f32 * TAU;
        let unit = Vec3::new(v.sin() * a.cos(), -v.cos(), v.sin() * a.sin());
        (Vec3::new(unit.x * r.x, r.y + unit.y * r.y, unit.z * r.z), unit)
    };
    let base = m.vertices.len() as u32;
    for i in 0..=rings {
        for k in 0..=segments {
            let (p, n) = point(i, k);
            let n = Vec3::new(n.x / r.x.max(0.01), n.y / r.y.max(0.01), n.z / r.z.max(0.01)).normalize_or(Vec3::Y);
            m.vertex(p, n, ao(c, p.y, s.y));
        }
    }
    let row = segments as u32 + 1;
    for i in 0..rings as u32 {
        for k in 0..segments as u32 {
            let (a, b, cc, d) = (base + i * row + k, base + (i + 1) * row + k, base + (i + 1) * row + k + 1, base + i * row + k + 1);
            m.indices.extend_from_slice(&[a, b, cc, a, cc, d]);
        }
    }
}

/// A faceted rock: a jittered icosahedron, flat at the bottom.
fn shape_rock(m: &mut Mesh, s: Vec3, c: [f32; 4], seed: u32) {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let mut v: Vec<Vec3> = [
        (-1.0, t, 0.0), (1.0, t, 0.0), (-1.0, -t, 0.0), (1.0, -t, 0.0),
        (0.0, -1.0, t), (0.0, 1.0, t), (0.0, -1.0, -t), (0.0, 1.0, -t),
        (t, 0.0, -1.0), (t, 0.0, 1.0), (-t, 0.0, -1.0), (-t, 0.0, 1.0),
    ]
    .iter()
    .map(|&(x, y, z)| Vec3::new(x, y, z).normalize())
    .collect();
    let faces = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    let mut rng = Rng::new(seed);
    for p in v.iter_mut() {
        *p *= rng.range(0.82, 1.08);
        p.y = p.y.max(-0.35);
    }
    let r = s * 0.5;
    let place = |p: Vec3| Vec3::new(p.x * r.x, (p.y + 0.35) / 1.35 * s.y, p.z * r.z);
    for f in faces {
        let (a, b, cc) = (place(v[f[0]]), place(v[f[1]]), place(v[f[2]]));
        let k = 0.9 + 0.1 * rng.next();
        let y = (a.y + b.y + cc.y) / 3.0;
        m.tri(a, b, cc, ao(shade(c, k), y, s.y));
    }
}

pub(crate) fn part_mesh(p: &Part, seed: u32) -> Mesh {
    let mut m = Mesh::default();
    let s = Vec3::new(p.size[0] as f32, p.size[1] as f32, p.size[2] as f32);
    let c = color(&p.color);
    match p.shape.as_str() {
        "box" => shape_box(&mut m, s, c),
        "cylinder" => shape_round(&mut m, s, c, 1.0, 10),
        "cone" => shape_round(&mut m, s, c, 0.0, 10),
        "sphere" => shape_sphere(&mut m, s, c),
        "rock" => shape_rock(&mut m, s, c, seed),
        "wedge" => shape_wedge(&mut m, s, c),
        _ => shape_box(&mut m, s, [1.0, 0.0, 1.0, 1.0]),
    }
    m
}

/// Geometry by texture: `plain` is coloured by its vertices alone (drawn on white), each
/// `textured` mesh by its texture too (the key a model's images are known by).
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub plain: Mesh,
    pub textured: BTreeMap<String, Mesh>,
}

impl Scene {
    /// Adds another scene moved by `m`.
    pub fn append(&mut self, other: &Scene, m: Mat4) {
        self.append_put(other, &Put::plain(m));
    }

    /// Adds another scene put down as `put` says (stretched along a ramp, say).
    pub fn append_put(&mut self, other: &Scene, put: &Put) {
        self.plain.append_put(&other.plain, put);
        for (k, mesh) in &other.textured {
            self.textured.entry(k.clone()).or_default().append_put(mesh, put);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.plain.indices.is_empty() && self.textured.values().all(|m| m.indices.is_empty())
    }

    /// Drawn with the toon look, all of it.
    pub fn make_toon(&mut self) {
        for v in self.plain.vertices.iter_mut().chain(self.textured.values_mut().flat_map(|m| m.vertices.iter_mut())) {
            v.toon = 1.0;
        }
    }
}

impl From<Mesh> for Scene {
    fn from(plain: Mesh) -> Scene {
        Scene { plain, textured: BTreeMap::new() }
    }
}

/// Props' real models, loaded from their files, by prop id.
pub type Models = HashMap<String, crate::gltf_in::Model>;

/// What a prop looks like: its real model when it has one loaded, else its stand-in;
/// toon, as every prop is.
pub fn prop_scene(prop: &Prop, models: &Models) -> Scene {
    let mut s: Scene = match models.get(&prop.id) {
        Some(m) => m.scene.clone(),
        None => prop_model(prop).into(),
    };
    s.make_toon();
    s
}

/// How far a placed prop may stand from its cells' centre, along x and z: as far as its
/// model (turned and scaled) leaves room within its footprint's cells, and always as far as
/// where it was put (0). ([least x, least z], [most x, most z]); none when it fills them.
pub fn offset_room(prop: &Prop, models: &Models, turn: f64, scale: f64) -> ([f64; 2], [f64; 2]) {
    let scene: Scene = match models.get(&prop.id) {
        Some(m) => m.rest_scene(),
        None => prop_model(prop).into(),
    };
    let m = Mat4::from_rotation_y(-(turn as f32).to_radians()) * Mat4::from_scale(Vec3::splat(scale as f32));
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for v in scene.plain.vertices.iter().chain(scene.textured.values().flat_map(|t| t.vertices.iter())) {
        let p = m.transform_point3(Vec3::from(v.pos));
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if lo.x > hi.x {
        return ([0.0; 2], [0.0; 2]);
    }
    let quarter = ((turn / 90.0).round() as i64).rem_euclid(2) == 1;
    let fp = prop.footprint;
    let (w, d) = if quarter { (fp[1].max(1), fp[0].max(1)) } else { (fp[0].max(1), fp[1].max(1)) };
    let room = |half: f64, a: f32, b: f32| {
        let (least, most) = (-half - a as f64, half - b as f64);
        if least > most { (0.0, 0.0) } else { (least.min(0.0), most.max(0.0)) }
    };
    let (xl, xh) = room(w as f64 / 2.0, lo.x, hi.x);
    let (zl, zh) = room(d as f64 / 2.0, lo.z, hi.z);
    ([xl, zl], [xh, zh])
}

/// A prop's stand-in model, its footprint's centre at the origin, standing on y = 0; moving
/// in the wind as its record says (`breeze`).
pub fn prop_model(prop: &Prop) -> Mesh {
    let mut out = Mesh::default();
    for (i, p) in prop.parts.iter().enumerate() {
        let mut m = part_mesh(p, 7 + i as u32 * 31 + prop.id.len() as u32);
        let at = Vec3::new(p.at[0] as f32, p.at[1] as f32, p.at[2] as f32);
        breeze(prop, i, &mut m, at.y);
        out.append(&m, Mat4::from_translation(at) * Mat4::from_rotation_y(-(p.turn as f32).to_radians()));
    }
    out
}

/// A stand-in's part (`part`: its place in the prop's parts, standing `foot` high) moving in
/// the wind as its prop's record says (`Prop::wind`): swaying more the higher up, rooted at
/// the prop's foot, fluttering, in the part's own time. Nothing when the record asks for no
/// wind.
pub fn breeze(prop: &Prop, part: usize, mesh: &mut Mesh, foot: f32) {
    if prop.wind.still() {
        return;
    }
    let top = (prop.height as f32).max(0.05);
    let phase = hash(part as i32, prop.id.len() as i32, 5);
    for v in mesh.vertices.iter_mut() {
        let y = (v.pos[1] + foot).max(0.0);
        let up = (y / top).clamp(0.0, 1.0);
        v.wind = wind_of(prop.wind.sway as f32 * up.powf(1.4), prop.wind.flutter as f32 * up, phase, y);
    }
}

/// Where a placed thing stands: at its foot, turned clockwise (seen from above), scaled.
pub fn placement(at: Vec3, turn_degrees: f32, scale: f32) -> Mat4 {
    Mat4::from_translation(at) * Mat4::from_rotation_y(-turn_degrees.to_radians()) * Mat4::from_scale(Vec3::splat(scale))
}

/// Where a floor tile lies on its cell: `at` its middle, mirrored first when `flip` (its east
/// and west swapped, as `FloorTile::edge_as` has its edges), then turned `turn` quarter turns
/// clockwise.
pub fn tile_placement(at: Vec3, turn: u8, flip: bool) -> Mat4 {
    let m = placement(at, turn as f32 * 90.0, 1.0);
    if flip {
        m * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0))
    } else {
        m
    }
}

// ---------------------------------------------------------------- the ground

/// How each terrain pattern is drawn by the shader.
pub fn pattern_id(pattern: &str) -> u8 {
    match pattern {
        "grass" => 1,
        "meadow" => 2,
        "tall" => 3,
        "dirt" => 4,
        "sand" => 5,
        "stones" => 6,
        "rock" => 7,
        "water" => 8,
        "custom" => 9,
        _ => 0,
    }
}

pub struct Ground {
    /// cell tops, drawn by the terrain shader, bevelled where the ground steps down
    pub tops: Mesh,
    /// cliff faces, drawn by the terrain shader too, as rock
    pub cliffs: Mesh,
    /// tall grass (vertex colours)
    pub grass: Mesh,
    /// the water's surface (`ground_region_surfaced`)
    pub water: Mesh,
    /// see `cells_texture`
    pub cells: Vec<u8>,
    /// see `palette`
    pub palette: Vec<u8>,
    pub palette_width: u32,
}

/// A cliff side's colour when its terrain gives none.
const SIDE: &str = "#8a6a48";

/// The colour of the cliffs under a terrain (linear).
pub fn side_color(t: Option<&content::Terrain>) -> [f32; 4] {
    color(t.map(|t| t.side.as_str()).filter(|s| !s.is_empty()).unwrap_or(SIDE))
}

fn hex_bytes(hex: &str) -> [u8; 4] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0xff00ff);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8, 255]
}

pub(crate) fn hash(x: i32, z: i32, k: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (z as u32).wrapping_mul(668265263) ^ (k as u32).wrapping_mul(2246822519);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65535.0
}

/// The cells past a map's edge, from the maps next to it in the world, in the map's own
/// coordinates: a cell's level (the Abyss too: it's drawn as no ground), and its terrain (its
/// index in the content's terrains, as the palette has them); none where no map is.
pub trait Beyond {
    fn level(&self, x: i32, z: i32) -> Option<Level>;
    fn terrain(&self, x: i32, z: i32) -> Option<u8>;
}

/// No map past the edge: the map stands alone.
pub struct Alone;

impl Beyond for Alone {
    fn level(&self, _: i32, _: i32) -> Option<Level> {
        None
    }

    fn terrain(&self, _: i32, _: i32) -> Option<u8> {
        None
    }
}

/// A terrain's column in the palette: its place among the content's terrains (one past
/// them, magenta, for a terrain the content hasn't got).
pub fn terrain_index(content: &Content, id: &str) -> u8 {
    content.terrains.iter().position(|t| t.id == id).unwrap_or(content.terrains.iter().count()).min(255) as u8
}

/// The cells' texture (what changes when terrain is painted): (width + 2) x (height + 2)
/// texels, a ring of the cells around the map first (the maps' next to it, else its own
/// edge's again): the terrain's column in the palette, the level (as a byte, two's complement:
/// -1 is 255, the Abyss 128; the shader reads it back signed), 0, 255.
pub fn cells_texture(map: &WorldMap, content: &Content, beyond: &dyn Beyond) -> Vec<u8> {
    let columns: Vec<u8> = map.terrains.iter().map(|id| terrain_index(content, id)).collect();
    let (w, h) = (map.width as i32, map.height as i32);
    let mut cells = Vec::with_capacity(((w + 2) * (h + 2) * 4) as usize);
    for z in -1..=h {
        for x in -1..=w {
            let (t, l) = texel(map, &columns, beyond, x, z);
            cells.extend_from_slice(&[t, l, 0, 255]);
        }
    }
    cells
}

/// A texel of the cells' texture: the terrain's column in the palette (`columns`, by the
/// map's terrain) and the level of the cell there, on the ring the next map's (else its own
/// edge's again).
fn texel(map: &WorldMap, columns: &[u8], beyond: &dyn Beyond, x: i32, z: i32) -> (u8, u8) {
    let (w, h) = (map.width as i32, map.height as i32);
    let own = |x: i32, z: i32| {
        let i = map.index(x.clamp(0, w - 1), z.clamp(0, h - 1)).unwrap_or(0);
        (columns.get(map.terrain[i] as usize).copied().unwrap_or(255), map.level[i] as u8)
    };
    match map.index(x, z) {
        Some(_) => own(x, z),
        None => match (beyond.terrain(x, z), beyond.level(x, z)) {
            (Some(t), Some(l)) => (t, l as u8),
            _ => own(x, z),
        },
    }
}

/// Some of the cells' texture's texels written again (x from -1 to the width, z from -1 to
/// the height: the ring too), as `cells_texture` has them; what marks the focus left as it
/// was.
pub fn cells_texels(map: &WorldMap, content: &Content, beyond: &dyn Beyond, cells: &mut [u8], at: impl IntoIterator<Item = (i32, i32)>) {
    let columns: Vec<u8> = map.terrains.iter().map(|id| terrain_index(content, id)).collect();
    let (w, h) = (map.width as i32, map.height as i32);
    for (x, z) in at.into_iter().filter(|&(x, z)| x >= -1 && z >= -1 && x <= w && z <= h) {
        let i = (((z + 1) * (w + 2) + x + 1) * 4) as usize;
        if let Some(t) = cells.get_mut(i..i + 2) {
            let (c, l) = texel(map, &columns, beyond, x, z);
            t.copy_from_slice(&[c, l]);
        }
    }
}

/// Where a map cell is in `cells_texture`'s texels.
pub fn cell_texel(map: &WorldMap, x: i32, z: i32) -> Option<usize> {
    map.index(x, z).map(|_| ((z + 1) * (map.width as i32 + 2) + x + 1) as usize)
}

/// The palette's rows (`palette`): a terrain's four, then its look's three and each of its
/// layers' three.
pub const PALETTE_ROWS: usize = 7 + 3 * content::Look::LAYERS;

/// 0 to 255 for where `v` is from `lo` to `hi`.
fn unorm(v: f64, lo: f64, hi: f64) -> u8 {
    (((v - lo) / (hi - lo)).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// A size (cells, 1/64 to 32) on a scale of twos, 0 to 255 (the shader's `exp2(v * 11 - 6)`).
fn size_byte(v: f64) -> u8 {
    unorm(v.max(1e-3).log2(), -6.0, 5.0)
}

/// An angle (degrees), 0 to 255 for once round.
fn angle_byte(a: f64) -> u8 {
    ((a.rem_euclid(360.0) / 360.0 * 256.0).floor() as i32).clamp(0, 255) as u8
}

/// A look's rows in the palette (`PALETTE_ROWS` less the terrain's own four): [its blotches'
/// size, sharpness, its second colour's share, grain], [shine, glow / 4, pulse / 2, flow / 2],
/// [its drift's angle, its layers, 0, 0]; then each layer's [colour (sRGB), glow / 4], [shape
/// (`LAYER_SHAPES`' place, from 1), size, amount, softness], [pulse / 2, flow / 2, relief from
/// -1 to 1, angle]; none past its layers.
fn look_rows(l: &content::Look) -> Vec<[u8; 4]> {
    let layers = &l.layers[..l.layers.len().min(content::Look::LAYERS)];
    let mut out = vec![
        [size_byte(l.scale), unorm(l.sharpness, 0.0, 1.0), unorm(l.balance, 0.0, 1.0), unorm(l.grain, 0.0, 1.0)],
        [unorm(l.shine, 0.0, 1.0), unorm(l.glow, 0.0, 4.0), unorm(l.pulse, 0.0, 2.0), unorm(l.flow, 0.0, 2.0)],
        [angle_byte(l.angle), layers.len() as u8, 0, 0],
    ];
    for y in layers {
        let [r, g, b, _] = hex_bytes(&y.color);
        let shape = content::LAYER_SHAPES.iter().position(|s| *s == y.shape).map(|k| k as u8 + 1).unwrap_or(0);
        out.push([r, g, b, unorm(y.glow, 0.0, 4.0)]);
        out.push([shape, size_byte(y.scale), unorm(y.amount, 0.0, 1.0), unorm(y.softness, 0.0, 1.0)]);
        out.push([unorm(y.pulse, 0.0, 2.0), unorm(y.flow, 0.0, 2.0), unorm(y.relief, -1.0, 1.0), angle_byte(y.angle)]);
    }
    out.resize(PALETTE_ROWS - 4, [0; 4]);
    out
}

/// Every terrain of the content, a column each, then one for a terrain it hasn't got
/// (magenta), in `PALETTE_ROWS` rows: colour, second colour (sRGB), [pattern, priority + 128,
/// water (0 none, 1 inland, 2 oceanic: `water_code`), beach (255) or not (0)], the cliff
/// side's colour, then a look of its own (`look_rows`; nothing for the engine's patterns).
pub fn palette(content: &Content) -> (Vec<u8>, u32) {
    let mut rows: Vec<Vec<u8>> = vec![vec![]; PALETTE_ROWS];
    let all: Vec<Option<&content::Terrain>> = content.terrains.iter().map(Some).chain(std::iter::once(None)).collect();
    for t in &all {
        let (c1, c2, params, side) = match t {
            Some(t) => (
                hex_bytes(&t.color),
                hex_bytes(if t.color2.is_empty() { &t.color } else { &t.color2 }),
                [pattern_id(&t.pattern), (t.priority.clamp(-128, 127) + 128) as u8, water_code(t), if t.beach { 255 } else { 0 }],
                hex_bytes(if t.side.is_empty() { SIDE } else { &t.side }),
            ),
            None => ([255, 0, 255, 255], [128, 0, 128, 255], [0, 128, 0, 0], hex_bytes(SIDE)),
        };
        let look = match t {
            Some(t) if t.pattern == "custom" => look_rows(&t.look),
            _ => vec![[0; 4]; PALETTE_ROWS - 4],
        };
        for (row, texel) in rows.iter_mut().zip([c1, c2, params, side].into_iter().chain(look)) {
            row.extend_from_slice(&texel);
        }
    }
    (rows.concat(), all.len() as u32)
}

/// The kind of water a terrain is, as the palette (and the renderer's shore field) has it:
/// 0 none, 1 inland, 2 oceanic.
pub fn water_code(t: &content::Terrain) -> u8 {
    match t.water_kind() {
        Some("oceanic") => 2,
        Some(_) => 1,
        None => 0,
    }
}

pub fn ground(map: &WorldMap, content: &Content, level_height: f32) -> Ground {
    let g = ground_region_all(map, content, level_height, whole(map), &Alone, &|_| 0);
    let (palette, palette_width) = palette(content);
    Ground { tops: g.tops, cliffs: g.cliffs, grass: g.grass, water: g.water, cells: cells_texture(map, content, &Alone), palette, palette_width }
}

/// A region holding the whole map: x0, z0 (in) to x1, z1 (out).
pub fn whole(map: &WorldMap) -> [i32; 4] {
    [0, 0, map.width as i32, map.height as i32]
}

/// The cells of a region, clipped to the map.
pub fn region_cells(map: &WorldMap, region: [i32; 4]) -> impl Iterator<Item = (i32, i32)> {
    let (x0, z0) = (region[0].max(0), region[1].max(0));
    let (x1, z1) = (region[2].min(map.width as i32), region[3].min(map.height as i32));
    (z0..z1).flat_map(move |z| (x0..x1).map(move |x| (x, z)))
}

fn in_region(region: [i32; 4], x: i32, z: i32) -> bool {
    x >= region[0] && z >= region[1] && x < region[2] && z < region[3]
}

/// How far a cliff's edges are bevelled, in cells: its top edge (in and down), its foot (the
/// ground below rising into it) and its outer corners (cut off down its height).
pub const CHAMFER: f32 = 0.22;

/// How far under its water's surface the floor of a water cell right at it lies: the surface
/// over it is solid and drawn before the ground, so a floor level with it would show through.
pub const BED_SINK: f32 = 0.02;

/// Where the faces around the map go down to (on a map with ground under 0: this far under
/// its lowest ground, all round, so the map's outline has no notch).
const SKIRT: f32 = -0.6;

/// How many levels the faces round the Abyss go down under the map's lowest ground (or 0):
/// it has no floor, they go on past what one sees.
pub const ABYSS_DEPTH: f32 = 4.0;

/// Where a face going down into a hole stops, `bottom` the height of the map's lowest ground
/// (0 when none is under 0): at the map's edge, the skirt's foot; into the Abyss,
/// `ABYSS_DEPTH` levels further down. The same for every face, so they meet.
fn hole_foot(abyss: bool, bottom: f32, level_height: f32) -> f32 {
    if abyss {
        bottom - ABYSS_DEPTH * level_height
    } else {
        bottom + SKIRT
    }
}

/// The height of a map's lowest ground, or 0 when none is under 0 (`hole_foot`).
fn bottom(map: &WorldMap, level_height: f32) -> f32 {
    map.level.iter().copied().filter(|&l| l != content::ABYSS).min().unwrap_or(0).min(0) as f32 * level_height
}

/// The cells across a cell's sides (north, south, west, east).
const SIDES: [(i32, i32); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];
/// A cell's corner: the two sides meeting at it (their indices in SIDES), its u and v, and
/// the cell across it.
type Corner = (usize, usize, f32, f32, (i32, i32));
/// The corners: north-west, north-east, south-west, south-east.
const CORNERS: [Corner; 4] = [(0, 2, 0.0, 0.0, (-1, -1)), (0, 3, 1.0, 0.0, (1, -1)), (1, 2, 0.0, 1.0, (-1, 1)), (1, 3, 1.0, 1.0, (1, 1))];

/// What's around a cell, for the shape of its top: the sides where the ground steps down (or
/// the map ends: `low`) and where it steps up (`high`, the foot of a cliff; water stays
/// flat); the corners where only the cell across the corner is lower (`cuts`: cut down) or
/// higher (`bumps`: raised); and the corners where both sides step down to one level all
/// round (`round`), cut off down the cliff's height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Edges {
    low: [bool; 4],
    high: [bool; 4],
    cuts: [bool; 4],
    bumps: [bool; 4],
    round: [bool; 4],
}

impl Edges {
    fn of(level: &dyn Fn(i32, i32) -> Option<Level>, flat: &dyn Fn(i32, i32) -> bool, x: i32, z: i32) -> Edges {
        let own = level(x, z).unwrap_or(0);
        let at = |(dx, dz): (i32, i32)| level(x + dx, z + dz);
        let low = SIDES.map(|d| at(d).map(|l| l < own).unwrap_or(true));
        let rises = !flat(x, z);
        let high = SIDES.map(|d| rises && at(d).map(|l| l > own).unwrap_or(false));
        let mut e = Edges { low, high, ..Default::default() };
        for (k, &(a, b, _, _, across)) in CORNERS.iter().enumerate() {
            let diag = at(across);
            e.cuts[k] = !low[a] && !low[b] && diag.map(|l| l < own).unwrap_or(true);
            e.bumps[k] = rises && !high[a] && !high[b] && diag.map(|l| l > own).unwrap_or(false);
            let (la, lb) = (at(SIDES[a]), at(SIDES[b]));
            e.round[k] = low[a] && low[b] && la.is_some() && la == lb && lb == diag;
        }
        e
    }

    /// Level with everything around it.
    fn plain(&self) -> bool {
        ![self.low, self.high, self.cuts, self.bumps].iter().flatten().any(|&b| b)
    }

    /// How far below and above the cell's level its top is at a point of it (u, v from its
    /// north-west corner, 0 to 1): CHAMFER down at a side that steps down, back to the level
    /// CHAMFER in, and at a cut corner, across it; CHAMFER up at a side that steps up, and
    /// at a raised corner. Where two sides do the same, they meet in a mitre.
    fn drop_rise(&self, u: f32, v: f32) -> (f32, f32) {
        let c = CHAMFER;
        let (iu, iv) = (1.0 - u, 1.0 - v);
        let sides = [v, iv, u, iu];
        let corners = [u + v, iu + v, u + iv, iu + iv];
        let (mut drop, mut rise) = (0.0f32, 0.0f32);
        for k in 0..4 {
            if self.low[k] {
                drop = drop.max(c - sides[k]);
            }
            if self.high[k] {
                rise = rise.max(c - sides[k]);
            }
            if self.cuts[k] {
                drop = drop.max(c - corners[k]);
            }
            if self.bumps[k] {
                rise = rise.max(c - corners[k]);
            }
        }
        (drop.clamp(0.0, c), rise.clamp(0.0, c))
    }

    /// The top's height at a point of the cell, from its level.
    fn height(&self, u: f32, v: f32) -> f32 {
        let (d, r) = self.drop_rise(u, v);
        r - d
    }

    /// Whether a point of the cell is cut away with a rounded corner.
    fn cut_away(&self, u: f32, v: f32) -> bool {
        CORNERS.iter().enumerate().any(|(k, &(_, _, cu, cv, _))| self.round[k] && (u - cu).abs() + (v - cv).abs() < CHAMFER)
    }
}

/// A flat piece of a cell's top (a triangle or a planar quad), facing up; each vertex's alpha
/// says how much rock it is (down a bevel or up a cliff's foot: 0 on the level, 1 a whole
/// CHAMFER off it).
fn top_piece(m: &mut Mesh, ps: &[(Vec3, f32)], uv: [f32; 2]) {
    let mut n = (ps[1].0 - ps[0].0).cross(ps[2].0 - ps[0].0).normalize_or(Vec3::Y);
    if n.y < 0.0 {
        n = -n;
    }
    let i = m.vertices.len() as u32;
    for &(p, rock) in ps {
        m.vertices.push(Vertex { pos: p.to_array(), normal: n.to_array(), uv, color: [1.0, 1.0, 1.0, rock], toon: 0.0, wind: [0; 4] });
    }
    for k in 1..ps.len() as u32 - 1 {
        m.indices.extend_from_slice(&[i, i + k, i + k + 1]);
    }
}

/// A cell's top: one quad when the ground around it is level with it, else a 3 x 3 grid
/// whose rim is bevelled (down to lower ground, up to higher). A corner piece folds where its
/// planes meet: along the diagonal through the cell's corner where both sides do the same (a
/// mitre), along the other one at a cut or raised corner, along both when both; at a rounded
/// corner only the piece inside the cut is left.
fn cell_top(m: &mut Mesh, fx: f32, fz: f32, y: f32, e: &Edges) {
    let uv = [fx + 0.5, fz + 0.5];
    let c = CHAMFER;
    let p = |u: f32, v: f32| {
        let (d, r) = e.drop_rise(u, v);
        (Vec3::new(fx + u, y + r - d, fz + v), (d.max(r) / c).clamp(0.0, 1.0))
    };
    if e.plain() {
        top_piece(m, &[p(0.0, 0.0), p(0.0, 1.0), p(1.0, 1.0), p(1.0, 0.0)], uv);
        return;
    }
    let at = [0.0, c, 1.0 - c, 1.0];
    for j in 0..3 {
        for i in 0..3 {
            let (u0, u1, v0, v1) = (at[i], at[i + 1], at[j], at[j + 1]);
            let q = [p(u0, v0), p(u0, v1), p(u1, v1), p(u1, v0)];
            // a corner piece: which corner, which of q is the cell's corner, and whether the
            // diagonal through it is q0-q2 (else q1-q3)
            let corner = match (i, j) {
                (0, 0) => Some((0, 0, true)),
                (2, 0) => Some((1, 3, false)),
                (0, 2) => Some((2, 1, false)),
                (2, 2) => Some((3, 2, true)),
                _ => None,
            };
            let Some((k, at_corner, through_02)) = corner else {
                top_piece(m, &q, uv);
                continue;
            };
            if e.round[k] {
                let inside: Vec<(Vec3, f32)> = (0..4).filter(|&n| n != at_corner).map(|n| q[n]).collect();
                top_piece(m, &inside, uv);
                continue;
            }
            let (a, b, _, _, _) = CORNERS[k];
            let mitre = (e.low[a] && e.low[b]) || (e.high[a] && e.high[b]);
            let across = e.cuts[k] || e.bumps[k];
            if mitre && across {
                let mid = p((u0 + u1) / 2.0, (v0 + v1) / 2.0);
                for n in 0..4 {
                    top_piece(m, &[q[n], q[(n + 1) % 4], mid], uv);
                }
            } else if mitre || across {
                if through_02 == mitre {
                    top_piece(m, &[q[0], q[1], q[2]], uv);
                    top_piece(m, &[q[0], q[2], q[3]], uv);
                } else {
                    top_piece(m, &[q[0], q[1], q[3]], uv);
                    top_piece(m, &[q[1], q[2], q[3]], uv);
                }
            } else {
                top_piece(m, &q, uv);
            }
        }
    }
}

/// How far a cliff face bulges out at most, in cells (it dents in a little too).
const RELIEF: f32 = 0.13;

/// Smooth noise in space, 0 to 1: values on a lattice `scale` apart, eased between.
pub(crate) fn noise3(p: Vec3, scale: f32, seed: i32) -> f32 {
    let q = p / scale;
    let i = q.floor();
    let f = q - i;
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (x, y, z) = (i.x as i32, i.y as i32, i.z as i32);
    let h = |dx: i32, dy: i32, dz: i32| hash(x + dx + seed * 7919, z + dz, y + dy);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let plane = |dy: i32| lerp(lerp(h(0, dy, 0), h(1, dy, 0), u.x), lerp(h(0, dy, 1), h(1, dy, 1), u.x), u.z);
    lerp(plane(0), plane(1), u.y)
}

/// How far a cliff face stands out from its cell's edge at a point: lumps of rock.
fn relief(p: Vec3) -> f32 {
    let n = noise3(p, 0.55, 1) * 0.7 + noise3(p, 0.23, 2) * 0.3;
    (n * 1.35 - 0.35) * RELIEF
}

/// A cliff face down a run of points on the ground (x, z, its top, its foot), in order along
/// it: in rows, darker towards the foot, lumpy inside (out along `out`); its edges stay put
/// where they meet the bevel, the ground and other faces, but at an end where the face goes
/// on unchanged into the next cell's (`free`). uv: the cell above's centre; alpha 1, all rock.
fn face(m: &mut Mesh, points: &[(f32, f32, f32, f32)], rows: usize, out: Vec3, free: [bool; 2], uv: [f32; 2]) {
    let base = m.vertices.len() as u32;
    let last = points.len() - 1;
    for (ci, &(px, pz, top, foot)) in points.iter().enumerate() {
        // (a low face, a ramp's wall near its foot, is only as lumpy as it's high)
        let lumpy = ((top - foot) / 0.6).clamp(0.0, 1.0);
        for r in 0..=rows {
            let f = r as f32 / rows as f32;
            let p = Vec3::new(px, foot + (top - foot) * f, pz);
            let pinned = r == 0 || r == rows || (ci == 0 && !free[0]) || (ci == last && !free[1]);
            let p = if pinned { p } else { p + out * relief(p) * lumpy };
            let s = 0.72 + 0.28 * f;
            m.vertices.push(Vertex { pos: p.to_array(), normal: out.to_array(), uv, color: [s, s, s, 1.0], toon: 0.0, wind: [0; 4] });
        }
    }
    let n = rows as u32 + 1;
    for c in 0..last as u32 {
        for r in 0..rows as u32 {
            let (a0, a1, b0, b1) = (base + c * n + r, base + c * n + r + 1, base + (c + 1) * n + r, base + (c + 1) * n + r + 1);
            m.indices.extend_from_slice(&[a1, a0, b0, a1, b0, b1]);
        }
    }
}

/// Where a ramp cell's grid runs across it (and its walls' points along its edges): every
/// quarter, and where the cells next to it bend at their rims (so they meet without cracks).
const RAMP_AT: [f32; 7] = [0.0, CHAMFER, 0.25, 0.5, 0.75, 1.0 - CHAMFER, 1.0];

/// A void's floor's colour, and its ceiling's and walls' (rock).
const VOID_ROCK: [f32; 4] = [0.72, 0.72, 0.72, 1.0];

/// A ramp cell's top: a grid of quads on its ground (`at`: the height at a point of it), lit
/// as it slopes there, its colour `paint` there (on the open ground white, its alpha the rock
/// showing; dug under ground, rock).
fn ramp_top(m: &mut Mesh, fx: f32, fz: f32, paint: &dyn Fn(f32, f32) -> [f32; 4], at: &dyn Fn(f32, f32) -> f32) {
    let uv = [fx + 0.5, fz + 0.5];
    let base = m.vertices.len() as u32;
    let e = 0.04;
    for v in RAMP_AT {
        for u in RAMP_AT {
            let (px, pz) = (fx + u, fz + v);
            let n = Vec3::new(at(px - e, pz) - at(px + e, pz), 2.0 * e, at(px, pz - e) - at(px, pz + e)).normalize();
            m.vertices.push(Vertex { pos: [px, at(px, pz), pz], normal: n.to_array(), uv, color: paint(px, pz), toon: 0.0, wind: [0; 4] });
        }
    }
    let row = RAMP_AT.len() as u32;
    for j in 0..row - 1 {
        for i in 0..row - 1 {
            let a = base + j * row + i;
            m.indices.extend_from_slice(&[a, a + row, a + row + 1, a, a + row + 1, a + 1]);
        }
    }
}

/// A wall down a run of points (x, z, its top, its foot), as a cliff face, unless it has no
/// height anywhere.
fn wall(m: &mut Mesh, points: &[(f32, f32, f32, f32)], out: Vec3, uv: [f32; 2]) {
    let high = points.iter().map(|&(_, _, top, foot)| top - foot).fold(0.0f32, f32::max);
    if high > 1e-4 {
        face(m, points, (high / 0.5).ceil().max(1.0) as usize, out, [false, false], uv);
    }
}

/// The heights from `lo` to `hi` left between open spans of a column (in levels, from and
/// to, sorted, apart): below the first, between two, above the last.
fn gaps(open: impl Iterator<Item = (Level, Level)>, level_height: f32, lo: f32, hi: f32) -> Vec<(f32, f32)> {
    let mut out = vec![];
    let mut from = lo;
    for (a, b) in open {
        out.push((from, (a as f32 * level_height).min(hi)));
        from = from.max(b as f32 * level_height);
    }
    out.push((from, hi));
    out.retain(|&(a, b)| a < b);
    out
}

/// The pieces of a face down a run of points (x, z, its top, its foot) inside each of `gaps`
/// (heights from, to): a piece's top no higher than its gap's, its foot no lower, and where
/// a point has nothing in the gap, nothing (flat at the gap's edge, so the piece's own edge
/// along it stays straight). Pieces with no height anywhere are left out.
fn pieces(points: &[(f32, f32, f32, f32)], gaps: &[(f32, f32)]) -> Vec<Vec<(f32, f32, f32, f32)>> {
    pieces_at(points, &vec![gaps.to_vec(); points.len()])
}

/// `gaps` at a point of a run: the open spans there in heights (from, to: a void's, its floor
/// down a ramp dug on it), each left in, empty or not, so every point of the run has as many.
fn gaps_at(open: &[(f32, f32)], lo: f32, hi: f32) -> Vec<(f32, f32)> {
    let mut out = vec![];
    let mut from = lo;
    for &(a, b) in open {
        out.push((from, a.min(hi)));
        from = from.max(b);
    }
    out.push((from, hi));
    out
}

/// `pieces`, each point with its own gaps (`gaps_at`: as many at every point, the k-th
/// piece in each point's k-th gap).
fn pieces_at(points: &[(f32, f32, f32, f32)], gaps: &[Vec<(f32, f32)>]) -> Vec<Vec<(f32, f32, f32, f32)>> {
    let n = gaps.iter().map(Vec::len).min().unwrap_or(0);
    (0..n)
        .filter_map(|k| {
            let piece: Vec<(f32, f32, f32, f32)> = points
                .iter()
                .zip(gaps)
                .map(|(&(px, pz, top, foot), g)| {
                    let (lo, hi) = g[k];
                    let t = top.min(hi).max(lo);
                    (px, pz, t, foot.max(lo).min(t))
                })
                .collect();
            piece.iter().any(|p| p.2 - p.3 > 1e-4).then_some(piece)
        })
        .collect()
}

/// A void's floor (facing up) or its ceiling (facing down), across its cell, as rock.
fn void_lid(m: &mut Mesh, fx: f32, fz: f32, y: f32, up: bool, uv: [f32; 2]) {
    let i = m.vertices.len() as u32;
    let n = if up { Vec3::Y } else { Vec3::NEG_Y };
    for (u, v) in [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)] {
        m.vertices.push(Vertex { pos: [fx + u, y, fz + v], normal: n.to_array(), uv, color: VOID_ROCK, toon: 0.0, wind: [0; 4] });
    }
    m.indices.extend_from_slice(&if up { [i, i + 1, i + 2, i, i + 2, i + 3] } else { [i, i + 2, i + 1, i, i + 3, i + 2] });
}

/// Tufts of tall grass on a cell, swaying from their feet: each standing where `foot` says
/// (its height at a point of the cell, from its north-west corner; none where it's cut away).
fn tall_grass(grass: &mut Mesh, t: &content::Terrain, x: i32, z: i32, foot: &dyn Fn(f32, f32) -> Option<f32>) {
    let (c1, c2) = (color(&t.color), color(&t.color2));
    let (fx, fz) = (x as f32, z as f32);
    for k in 0..9 {
        let (u, v) = (0.12 + 0.76 * hash(x, z, k * 3), 0.12 + 0.76 * hash(x, z, k * 3 + 1));
        let Some(y) = foot(u, v) else { continue };
        let tall = 0.42 + 0.22 * hash(x, z, k * 3 + 2);
        let colour = if k % 3 == 0 { c2 } else { c1 };
        let mut blade = Mesh::default();
        shape_round(&mut blade, Vec3::new(0.2, tall, 0.2), colour, 0.0, 4);
        // swaying from its foot, each tuft in its own time
        let phase = hash(x, z, k * 3 + 7);
        for b in blade.vertices.iter_mut() {
            let up = (b.pos[1] / tall).clamp(0.0, 1.0);
            b.wind = wind_of(up.powf(1.5), 0.3 * up, phase, b.pos[1]);
        }
        grass.append(&blade, placement(Vec3::new(fx + u, y, fz + v), hash(x, z, k) * 90.0, 1.0));
    }
}

/// A grass prop grown through tall ground (`content::Growth`), or one of a meadow's models
/// (`content::Meadow`): where it stands (its foot), turned (degrees, clockwise seen from above)
/// and sized, and whether it's a meadow's (thinned and shortened further off as its blades
/// are: `far`).
#[derive(Clone, Debug, PartialEq)]
pub struct Tuft {
    pub prop: String,
    pub at: Vec3,
    pub turn: f32,
    pub scale: f32,
    pub far: bool,
    /// its terrain's rigidity: its model's sway weights that much less (`stiffened`)
    pub rigidity: f32,
}

/// The most vertices grass grown through tall ground may cost a cell at its thinnest (the
/// renderer draws copies of a grass model, each at the level as fine as its cells look big:
/// `world::grass`; the far ones at its thinnest). A grass prop that would cost more there
/// (`grown_cost`; a model of one piece can't be thinned) grows nowhere, the engine's blades in
/// its place: what the far field costs stays within what a frame can draw.
pub const GROWN_MOST: usize = 1_000;

/// The most vertices a grass prop may have a cell as made, to grow (more takes too long to
/// thin and too much of the GPU to hold).
pub const GROWN_HEAVIEST: usize = 60_000;

/// What a grass prop whose model has `vertices` costs each cell it grows through as `g` grows
/// it: scattered, its vertices as many times as grow to a cell; tiled, its vertices shared by
/// its footprint's cells.
pub fn grown_cost(g: &content::Growth, prop: &Prop, vertices: usize) -> usize {
    if g.tiled {
        vertices.div_ceil(prop.footprint[0].max(1) as usize * prop.footprint[1].max(1) as usize)
    } else {
        (vertices as f64 * g.density.clamp(0.0, content::Growth::MOST)).ceil() as usize
    }
}

/// A prop's vertices as it's drawn: its model's once loaded, else its stand-in's.
pub fn prop_vertices(prop: &Prop, models: &Models) -> usize {
    match models.get(&prop.id) {
        Some(m) => m.scene.plain.vertices.len() + m.scene.textured.values().map(|t| t.vertices.len()).sum::<usize>(),
        None => prop_model(prop).vertices.len(),
    }
}

/// What a tall terrain grows (`content::Growth`), as it can: the grass props it lists that are
/// there, weigh something and are light enough (`GROWN_MOST`, their vertices at their thinnest
/// from `weigh`),
/// each with its footprint (cells along x and z); tiled, their footprints with how often each
/// is picked (the weights of its props together), and the blocks they're laid in.
struct Growing<'a> {
    g: &'a content::Growth,
    props: Vec<(&'a content::Grower, [i32; 2])>,
    shapes: Vec<([i32; 2], f64)>,
    block: [i32; 2],
    /// the terrain's rigidity, for what grows (`Tuft::rigidity`)
    rigidity: f32,
}

impl<'a> Growing<'a> {
    fn of(g: &'a content::Growth, rigidity: f32, content: &Content, weigh: &dyn Fn(&Prop) -> usize) -> Self {
        let props: Vec<(&content::Grower, [i32; 2])> = g
            .props
            .iter()
            .filter(|p| p.weight > 0.0)
            .filter_map(|p| {
                let prop = content.props.get(&p.prop)?;
                (grown_cost(g, prop, weigh(prop)) <= GROWN_MOST).then(|| (p, prop.footprint.map(|n| n.max(1) as i32)))
            })
            .collect();
        let mut shapes: Vec<([i32; 2], f64)> = vec![];
        for &(p, f) in &props {
            match shapes.iter_mut().find(|(s, _)| *s == f) {
                Some((_, w)) => *w += p.weight,
                None => shapes.push((f, p.weight)),
            }
        }
        // a block's side: the largest footprint's, as a power of two up to 8 (a block is never
        // split between two of the editor's squares, CHUNK cells a side)
        let side = |k: usize| (props.iter().map(|(_, f)| f[k]).max().unwrap_or(1).clamp(1, 8) as u32).next_power_of_two() as i32;
        let block = [side(0), side(1)];
        Growing { g, props, shapes, block, rigidity }
    }
}

/// The one of `items` that `r` (0 to 1) falls on along their weights (the last past them).
fn pick_by<T: Copy>(items: &[(T, f64)], r: f32) -> T {
    let total: f64 = items.iter().map(|(_, w)| w.max(0.0)).sum();
    let mut left = r as f64 * total;
    for &(item, w) in items {
        left -= w.max(0.0);
        if left < 0.0 {
            return item;
        }
    }
    items[items.len() - 1].0
}

/// The grass props grown through a tall cell, scattered (its terrain's `growth`): so many to
/// it on average, fewer where the ground thins in patches, spread over it each in its own part
/// of it (standing where `foot` says: none where it's cut away), picked by their weights, each
/// turned and sized its own way; the same every time. False when none can grow there (the
/// engine's blades then).
fn grow(g: &Growing, x: i32, z: i32, foot: &dyn Fn(f32, f32) -> Option<f32>, out: &mut Vec<Tuft>) -> bool {
    let props: Vec<(&content::Grower, f64)> = g.props.iter().map(|&(p, _)| (p, p.weight)).collect();
    if props.is_empty() {
        return false;
    }
    let growth = g.g;
    // the ground thinning in patches a few cells across (bare in the thinnest, all patchy)
    let k = ((noise3(Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5), 3.5, 41) - 0.3) / 0.4).clamp(0.0, 1.0);
    let thin = 1.0 - growth.patchy.clamp(0.0, 1.0) as f32 * k * k * (3.0 - 2.0 * k);
    let n = (growth.density.clamp(0.0, content::Growth::MOST) as f32 * thin + hash(x, z, 91)).floor() as i32;
    // each somewhere in its own part of the cell (a grid as fine as they need)
    let side = (n as f32).sqrt().ceil().max(1.0) as i32;
    let (lo, hi) = (growth.scale[0].min(growth.scale[1]), growth.scale[0].max(growth.scale[1]));
    for k in 0..n {
        let r = |i: i32| hash(x, z, 100 + k * 7 + i);
        let (u, v) = (((k % side) as f32 + 0.1 + 0.8 * r(0)) / side as f32, ((k / side) as f32 + 0.1 + 0.8 * r(1)) / side as f32);
        let Some(y) = foot(u, v) else { continue };
        let prop = pick_by(&props, r(2));
        out.push(Tuft {
            prop: prop.prop.clone(),
            at: Vec3::new(x as f32 + u, y, z as f32 + v),
            turn: if growth.turn { r(3) * 360.0 } else { 0.0 },
            scale: (lo + (hi - lo) * r(4) as f64) as f32,
            far: false,
            rigidity: g.rigidity,
        });
    }
    true
}

/// The grass props tiled over tall cells (`Growth::tiled`): whether cell x, z grows one (else
/// the engine's blades), and the one standing from it if one does. The cells go in blocks
/// lined up with the map (`Growing::block` cells a side); each block picks a footprint by its
/// props' weights and is laid with copies side by side from its corner, as many as fit, each
/// copy one of those props picked by weight. A copy whole over its cells (each of them able to
/// take it: `fits`) stands from its first cell, its foot on the lowest of their tops (`lowest`:
/// down a rim's bevel, so it's never over it in the air), turned half or quarter turns its own
/// way when they turn; a cell no copy covers whole takes a cell-sized one, if one grows.
fn tile(g: &Growing, x: i32, z: i32, fits: &dyn Fn(i32, i32) -> bool, lowest: &dyn Fn([i32; 2], [i32; 2]) -> f32, out: &mut Vec<Tuft>) -> bool {
    if g.props.is_empty() {
        return false;
    }
    let [bw, bd] = g.block;
    let (bx, bz) = (x - x.rem_euclid(bw), z - z.rem_euclid(bd));
    let [w, d] = pick_by(&g.shapes, hash(bx, bz, 61));
    // the copy this cell is in: whole when it's all in the block and all its cells take it
    let (ax, az) = (bx + (x - bx) / w * w, bz + (z - bz) / d * d);
    let whole = ax + w <= bx + bw && az + d <= bz + bd && (ax..ax + w).all(|cx| (az..az + d).all(|cz| fits(cx, cz)));
    let (at, size) = if whole { ([ax, az], [w, d]) } else { ([x, z], [1, 1]) };
    let these: Vec<(&content::Grower, f64)> = g.props.iter().filter(|(_, f)| *f == size).map(|&(p, _)| (p, p.weight)).collect();
    if these.is_empty() {
        return false;
    }
    if [x, z] == at {
        let p = pick_by(&these, hash(at[0], at[1], 63));
        let r = hash(at[0], at[1], 65);
        let turn = match (g.g.turn, size[0] == size[1]) {
            (false, _) => 0.0,
            (true, true) => (r * 4.0).floor().min(3.0) * 90.0,
            (true, false) => (r * 2.0).floor().min(1.0) * 180.0,
        };
        let foot = Vec3::new(at[0] as f32 + size[0] as f32 / 2.0, lowest(at, size), at[1] as f32 + size[1] as f32 / 2.0);
        out.push(Tuft { prop: p.prop.clone(), at: foot, turn, scale: 1.0, far: false, rigidity: g.rigidity });
    }
    true
}

/// Grass props grown through tall ground (`ground_region_grown`'s tufts) as their props'
/// models (their real ones once loaded), where they stand.
pub fn grown(tufts: &[Tuft], content: &Content, models: &Models) -> Scene {
    let mut cache: HashMap<&str, Scene> = HashMap::new();
    let mut out = Scene::default();
    for t in tufts {
        let Some(prop) = content.props.get(&t.prop) else { continue };
        let scene = cache.entry(prop.id.as_str()).or_insert_with(|| prop_scene(prop, models));
        // (on stiff ground, its sway weights that much less)
        out.append_put(scene, &Put { m: placement(t.at, t.turn, t.scale), along: None, rigidity: t.rigidity });
    }
    out
}

/// A jump's little ramp (cells): how far in from its cell's edge it starts, how far past the
/// edge its lip pokes out, half its top's width, how high its top rises (where its lip's
/// bevel starts), the bevel round its top (45 degrees, its sides and its lip), and how far
/// below the level it ever comes down (where the ground falls away under it, rock below).
const KICK_BACK: f32 = 0.36;
const KICK_OUT: f32 = 0.12;
const KICK_HALF: f32 = 0.25;
const KICK_RISE: f32 = 0.12;
const KICK_BEVEL: f32 = 0.05;
const KICK_DIP: f32 = 0.05;
/// Its rows from its back to the cell's edge, less one (two more past the edge: where its lip's
/// bevel starts, and its lip), and its columns across its top, less one.
const KICK_ROWS: usize = 5;
const KICK_COLS: usize = 6;

/// A jump's little ramp at the edge of the cell it's jumped from (its level's height `y`, its
/// top's bevels `e`), in the style of the cell's own edges: its top one slope rising the way
/// `d` towards the other end, from flush with the cell's top to a lip poking out past the
/// edge; round it a bevel at 45 degrees as round the cell's own edges, its corners mitred,
/// then straight down as a cliff goes, to the ground (past the edge, to a little below the
/// edge's foot; under it there, a face across). Painted as the cell's top and its edges: its
/// terrain on top, down its bevel rock showing more the further down (all rock at its foot,
/// as at a cell's bevel's, where it stands a bevel's height above the ground; less where
/// less), rock straight down from there; on the ground, the ground's own. A hair above the
/// ground, all of it, so the two never fight where they meet.
fn kicker(m: &mut Mesh, e: &Edges, x: i32, z: i32, y: f32, d: (i32, i32), uv: [f32; 2]) {
    let f = Vec3::new(d.0 as f32, 0.0, d.1 as f32);
    let s = Vec3::new(-f.z, 0.0, f.x);
    let edge = Vec3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5) + f * 0.5;
    let lift = Vec3::Y * 0.004;
    // the top under a point (past the edge, as at the edge), and what its bevels come down to
    let ground = |p: Vec3| y + e.height((p.x - x as f32).clamp(0.0, 1.0), (p.z - z as f32).clamp(0.0, 1.0));
    let bed = |p: Vec3| ground(p).max(y - KICK_DIP);
    // what's under it past the edge: a little below the edge's foot
    let under = ground(edge) - 0.1;
    let crest = KICK_OUT - KICK_BEVEL;
    // its rows: from its back to the cell's edge, then where its lip's bevel starts, its lip
    let rows: Vec<f32> = (0..=KICK_ROWS).map(|j| -KICK_BACK * (1.0 - j as f32 / KICK_ROWS as f32)).chain([crest, KICK_OUT]).collect();
    // its top along it: one slope from the level at its back up to its lip's bevel
    let top = |a: f32| y + KICK_RISE * ((a + KICK_BACK) / (KICK_BACK + crest)).clamp(0.0, 1.0);
    // a point of it: its top, bevelled 45 degrees down from its sides and its lip (never below
    // its bed)
    let point = |a: f32, c: f32| {
        let p = edge + f * a + s * c;
        let bevel = (c.abs() - KICK_HALF).max(a - crest).max(0.0);
        Vec3::new(p.x, (top(a) - bevel).max(bed(p)), p.z)
    };
    // its paint: the terrain on top; down its bevel, rock the further down, as much as it
    // stands above the ground (a bevel's height or more: all rock at its foot); on the ground,
    // the ground's own
    let rock = |a: f32, p: Vec3| {
        let above = p.y - ground(p);
        if above > 1e-3 {
            ((top(a) - p.y) / KICK_BEVEL).clamp(0.0, 1.0) * (above / KICK_BEVEL).clamp(0.0, 1.0)
        } else {
            ((y - p.y) / CHAMFER).clamp(0.0, 1.0)
        }
    };
    // each row: the foot of one side's bevel, across its top, the foot of the other's
    let wide = KICK_HALF + KICK_BEVEL;
    let grid: Vec<Vec<(Vec3, f32)>> = rows
        .iter()
        .map(|&a| {
            let across = (0..=KICK_COLS).map(|i| KICK_HALF * (2.0 * i as f32 / KICK_COLS as f32 - 1.0));
            std::iter::once(-wide)
                .chain(across)
                .chain(std::iter::once(wide))
                .map(|c| {
                    let p = point(a, c);
                    (p, rock(a, p))
                })
                .collect()
        })
        .collect();
    // a flat face (a triangle, or a quad on one plane: its corners in turn round it), lit as
    // it faces (`out`: its outside)
    let face = |m: &mut Mesh, corners: &[(Vec3, f32)], out: Vec3| {
        let n = (corners[1].0 - corners[0].0).cross(corners[2].0 - corners[0].0).normalize_or(out);
        let n = if n.dot(out) < 0.0 { -n } else { n };
        let i = m.vertices.len() as u32;
        for &(p, rock) in corners {
            m.vertices.push(Vertex { pos: p.to_array(), normal: n.to_array(), uv, color: [1.0, 1.0, 1.0, rock], toon: 0.0, wind: [0; 4] });
        }
        for k in 1..corners.len() as u32 - 1 {
            m.indices.extend_from_slice(&[i, i + k, i + k + 1]);
        }
    };
    let up = |(p, r): (Vec3, f32)| (p + lift, r);
    let last = KICK_COLS + 2;
    // its top and bevels, a face a triangle: a bevel's quads folded from its top's side to the
    // next row's foot, as its mitred corner folds
    for j in 0..rows.len() - 1 {
        for i in 0..last {
            let (a, b, c, d) = (up(grid[j][i]), up(grid[j][i + 1]), up(grid[j + 1][i + 1]), up(grid[j + 1][i]));
            if i == 0 {
                face(m, &[a, b, d], Vec3::Y);
                face(m, &[b, c, d], Vec3::Y);
            } else {
                face(m, &[a, b, c], Vec3::Y);
                face(m, &[a, c, d], Vec3::Y);
            }
        }
    }
    // straight down from its bevel's foot, as a cliff from its bevel: a quad from each two of
    // their points down to their feet
    let down = |m: &mut Mesh, tops: &[((Vec3, f32), f32)], out: Vec3| {
        for w in tops.windows(2) {
            let (((p, r), foot), ((q, t), qfoot)) = (w[0], w[1]);
            face(m, &[(p + lift, r), (Vec3::new(p.x, foot, p.z), 1.0), (Vec3::new(q.x, qfoot, q.z), 1.0), (q + lift, t)], out);
        }
    };
    // its lip's end, down to under it
    let end: Vec<((Vec3, f32), f32)> = grid[rows.len() - 1].iter().map(|&t| (t, under)).collect();
    down(m, &end, f);
    // its sides, down into the ground (past the edge, to under it); none where its bevel comes
    // down to the ground
    for (side, out) in [(0, -s), (last, s)] {
        let cheek: Vec<((Vec3, f32), f32)> = rows
            .iter()
            .zip(&grid)
            .map(|(&a, row)| {
                let (p, r) = row[side];
                let foot = if a >= 0.0 {
                    under
                } else if ground(p) >= p.y - 1e-3 {
                    p.y + lift.y
                } else {
                    ground(p) - 0.05
                };
                ((p, r), foot)
            })
            .collect();
        down(m, &cheek, out);
    }
    // under it past the edge: from the cell's edge to its lip, from side to side
    let past = &grid[KICK_ROWS..];
    let at = |p: Vec3| (Vec3::new(p.x, under, p.z), 1.0);
    let outline: Vec<(Vec3, f32)> = past.iter().map(|row| at(row[last].0)).chain(past.iter().rev().map(|row| at(row[0].0))).collect();
    face(m, &outline, -Vec3::Y);
}

/// The cell tops, the cliff faces and the tall grass of a region's cells. Every edge of a
/// step in the ground is bevelled: the top edge (the higher cell's rim goes down), the foot
/// (the lower cell's rim comes up, unless it's water), and an outer corner standing on one
/// level all round (cut off down its height, the ground below filling the cut). The faces
/// run from the higher cell's rim down to the lower's, lumpy; they look at the neighbours
/// (two cells out), so the whole grid is read, and past the edge `beyond` (the map next to
/// this one: on its level, no face at all). A ramp's cells follow its ground (`ramps`: down a
/// level from their own; straight under what lies along it, without tall grass), with walls on
/// their sides where the ground next to them is lower,
/// or on their level (the step's top either side, down to the ramp's slope); the ground next
/// to a ramp on its level, or a level down, meets it unbevelled (its top, its foot, the walls
/// between), and higher ground has its cliff down onto it.
pub fn ground_region(map: &WorldMap, content: &Content, level_height: f32, region: [i32; 4], beyond: &dyn Beyond) -> (Mesh, Mesh, Mesh) {
    let (tops, cliffs, grass, _) = ground_region_grown(map, content, level_height, region, beyond, &|_| 0);
    (tops, cliffs, grass)
}

/// `ground_region`, with the grass props grown through its tall cells whose terrain lists them
/// (`content::Growth`, in place of the engine's own blades there): `grown` makes them, or the
/// renderer draws them as copies. `weigh` says a prop's vertices at its thinnest (its model in
/// levels, `world::grass`; as it's drawn, `prop_vertices`, where it isn't thinned): one too
/// heavy to grow (`GROWN_MOST`) doesn't, and where none of a terrain's can, the blades grow.
/// (Its meadows' blades left out: `ground_region_all` has them.)
pub fn ground_region_grown(map: &WorldMap, content: &Content, level_height: f32, region: [i32; 4], beyond: &dyn Beyond, weigh: &dyn Fn(&Prop) -> usize) -> (Mesh, Mesh, Mesh, Vec<Tuft>) {
    let g = ground_region_all(map, content, level_height, region, beyond, weigh);
    (g.tops, g.cliffs, g.grass, g.tufts)
}

/// A region's ground as `ground_region_all` makes it: its tops, its cliffs, the engine's own
/// tufts of tall grass, the grass props grown through it (and its meadows' models), and its
/// meadows' blades and flowers for the renderer to make (`meadow::Blade`).
pub struct Grown {
    pub tops: Mesh,
    pub cliffs: Mesh,
    pub grass: Mesh,
    pub tufts: Vec<Tuft>,
    pub blades: Vec<crate::meadow::Blade>,
    /// the water's surface (`ground_region_surfaced`)
    pub water: Mesh,
}

/// `ground_region_surfaced`, the map's water surfaces worked out for it.
pub fn ground_region_all(map: &WorldMap, content: &Content, level_height: f32, region: [i32; 4], beyond: &dyn Beyond, weigh: &dyn Fn(&Prop) -> usize) -> Grown {
    ground_region_surfaced(map, content, level_height, region, beyond, weigh, &map.water_surfaces(content))
}

/// A flat piece of water's surface over a cell, at `y` (uv: the cell's centre).
fn water_quad(m: &mut Mesh, fx: f32, fz: f32, y: f32) {
    let p = |u: f32, v: f32| (Vec3::new(fx + u, y, fz + v), 0.0);
    top_piece(m, &[p(0.0, 0.0), p(0.0, 1.0), p(1.0, 1.0), p(1.0, 0.0)], [fx + 0.5, fz + 0.5]);
}

/// The most the sea's waves move the water's surface up or down (world units: the shader's
/// `WATER_RISE`, its squares' boxes padded by as much).
pub const WATER_RISE: f32 = 0.5;
/// How much of the depth under it the waves may take, crest or trough: a trough never comes
/// nearer its floor than 0.61 of the depth (shore note finding 15's 0.39 of the shallowest).
pub const WAVE_ROOM: f32 = 0.39;
/// Over how many cells in from the map's edge the waves grow from nothing (the map beside it
/// meets it there flat: no crack at the seam, whatever its own waves are).
pub const EDGE_TAPER: f32 = 2.0;

/// How far the sea's waves may move the water's surface at a point of the half-cell grid (`x2`,
/// `z2`: twice its x, z on the map; `surfaces` as `WorldMap::water_surfaces` has them):
/// WAVE_ROOM of the depth under the shallowest cell touching it, tapered to nothing over
/// EDGE_TAPER cells to the map's edge, never more than WATER_RISE. None (exactly 0) where any
/// cell touching it is dry, at its water's surface (its bevel's too), a ramp, inland water or
/// off the map: only the sea's waves move it, and every shore stays where it is.
pub fn wave_room(map: &WorldMap, content: &Content, surfaces: &[Option<Level>], level_height: f32, x2: i32, z2: i32) -> f32 {
    let touching = |h: i32| if h.rem_euclid(2) == 0 { [h / 2 - 1, h / 2] } else { [h.div_euclid(2); 2] };
    let mut least = f32::INFINITY;
    for cz in touching(z2) {
        for cx in touching(x2) {
            let Some(i) = map.index(cx, cz) else { return 0.0 };
            let (level, Some(s)) = (map.level[i], surfaces.get(i).copied().flatten()) else { return 0.0 };
            if (level != content::ABYSS && level >= s) || map.ramps.iter().any(|r| r.has(cx, cz)) {
                return 0.0;
            }
            if map.terrain_at(cx, cz).and_then(|id| content.terrains.get(id)).and_then(|t| t.water_kind()) == Some("inland") {
                return 0.0;
            }
            if level != content::ABYSS {
                least = least.min((s as i32 - level as i32) as f32 * level_height);
            }
        }
    }
    let (px, pz) = (x2 as f32 / 2.0, z2 as f32 / 2.0);
    let edge = px.min(pz).min(map.width as f32 - px).min(map.height as f32 - pz);
    (WAVE_ROOM * least).min(WATER_RISE) * (edge / EDGE_TAPER).clamp(0.0, 1.0)
}

/// `wave_room` as a water vertex's wind carries it (its x, of WATER_RISE: rounded down, so never
/// more than the room).
pub fn room_byte(room: f32) -> u8 {
    (room / WATER_RISE * 255.0).clamp(0.0, 255.0).floor() as u8
}

/// `water_quad` for a square near the camera, where the sea's waves move it (`vs_water`): in
/// 2 x 2, each corner's room (`room`, on the half-cell grid, as `room_byte`) in its wind's x. A
/// cell with no room at any of its nine points stays one quad: the middles of its edges have
/// none either, so a neighbour's in 2 x 2 meets it with no crack.
fn water_quad_waved(m: &mut Mesh, x: i32, z: i32, y: f32, room: &dyn Fn(i32, i32) -> u8) {
    let rooms: Vec<u8> = (0..9).map(|k| room(2 * x + k % 3, 2 * z + k / 3)).collect();
    let (fx, fz) = (x as f32, z as f32);
    if rooms.iter().all(|&r| r == 0) {
        water_quad(m, fx, fz, y);
        return;
    }
    for (u, v) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let from = m.vertices.len();
        let p = |du: i32, dv: i32| (Vec3::new(fx + (u + du) as f32 * 0.5, y, fz + (v + dv) as f32 * 0.5), 0.0);
        top_piece(m, &[p(0, 0), p(0, 1), p(1, 1), p(1, 0)], [fx + 0.5, fz + 0.5]);
        for (vert, (du, dv)) in m.vertices[from..].iter_mut().zip([(0, 0), (0, 1), (1, 1), (1, 0)]) {
            vert.wind[0] = rooms[((v + dv) * 3 + u + du) as usize];
        }
    }
}

/// `ground_region_grown`, with the meadows its terrains grow (`content::Meadow`: on any ground
/// but water, never under a building or a floor laid out of doors, on a ramp's slope unless
/// something lies along it): their blades, and their models with the tufts. On tall ground a
/// meadow grows in place of the engine's own tufts, with its props or alone.
///
/// And the water's surface, from each cell's (`surfaces`: as
/// `WorldMap::water_surfaces` has them, the whole map's): a piece of its own, drawn by the
/// renderer's water (never into the sun's shadow map), over every cell under it (the sea's
/// floor, the Abyss, a body's floor and its cells at its surface), at the surface's height. A
/// water cell at its body's surface has no top of its own (the surface in its place, its rim
/// bevelled the same down to lower ground); a cell on its level by the water bevelled down to
/// it (the sea's shore) has the surface on its bevel too, so no ground under the water shows
/// between them. Its outline follows the cells: nothing spans a gap.
pub fn ground_region_surfaced(map: &WorldMap, content: &Content, level_height: f32, region: [i32; 4], beyond: &dyn Beyond, weigh: &dyn Fn(&Prop) -> usize, surfaces: &[Option<Level>]) -> Grown {
    // what each tall terrain grows, as it can
    let growing: HashMap<&str, Growing> = content.terrains.iter().filter(|t| t.pattern == "tall" && t.growth.grows_props()).map(|t| (t.id.as_str(), Growing::of(&t.growth, t.rigidity as f32, content, weigh))).collect();
    // the meadows' plants, and the cells nothing grows on (a building's, a floor's)
    let kinds = crate::meadow::Kinds::of(content);
    let mut covered: std::collections::HashSet<(i32, i32)> = map.floors.iter().map(|t| (t.cell[0], t.cell[1])).filter(|&(x, z)| in_region(region, x, z)).collect();
    if !kinds.list.is_empty() {
        for b in &map.buildings {
            let (w, d) = (b.cells.iter().map(|r| r.len()).max().unwrap_or(0) as i32, b.cells.len() as i32);
            if b.at[0] < region[2] && b.at[1] < region[3] && b.at[0] + w > region[0] && b.at[1] + d > region[1] {
                covered.extend(b.cells().into_iter().map(|(x, z)| (x + b.at[0], z + b.at[1])));
            }
        }
    }
    let first_kind = |t: &content::Terrain, x: i32, z: i32| kinds.first(&t.id).filter(|_| !covered.contains(&(x, z)));
    let mut blades = vec![];
    let mut tufts = vec![];
    let mut tops = Mesh::default();
    let mut cliffs = Mesh::default();
    let mut grass = Mesh::default();
    // (the water's surface)
    let mut sheet = Mesh::default();
    let c = CHAMFER;
    // a cell's water surface, and whether it's under it (none on dry bank above it)
    let surface_of = |x: i32, z: i32| map.index(x, z).and_then(|i| surfaces.get(i).copied().flatten());
    // how far the sea's waves may move it at a point of the half-cell grid (`wave_room`)
    let room = |x2: i32, z2: i32| room_byte(wave_room(map, content, surfaces, level_height, x2, z2));
    let wet = |x: i32, z: i32| map.index(x, z).is_some_and(|i| surface_of(x, z).is_some_and(|s| map.level[i] == content::ABYSS || map.level[i] <= s));
    // the ground's level (none on the Abyss: no ground, as past the edge with no map there)
    let level = |x: i32, z: i32| if map.inside(x, z) { map.ground_at(x, z) } else { beyond.level(x, z).filter(|&l| l != content::ABYSS) };
    let terrain = |x: i32, z: i32| map.terrain_at(x, z).and_then(|id| content.terrains.get(id));
    let water: Vec<bool> = content.terrains.iter().map(|t| t.walk == "water").collect();
    let flat = |x: i32, z: i32| match map.terrain_at(x, z) {
        Some(id) => content.terrains.get(id).map(|t| t.walk == "water").unwrap_or(false),
        None => beyond.terrain(x, z).and_then(|t| water.get(t as usize).copied()).unwrap_or(false),
    };
    // the ramps here and round about (the cells next to them see them): on the tops, and dug
    // on a void's floor under them
    let about = |r: &&content::Ramp| r.at[0] - 3 < region[2] && r.at[1] - 3 < region[3] && r.at[0] + r.size[0] as i32 + 3 > region[0] && r.at[1] + r.size[1] as i32 + 3 > region[1];
    let near: Vec<&content::Ramp> = map.ramps.iter().filter(|r| r.floor.is_none()).filter(about).collect();
    let under: Vec<&content::Ramp> = map.ramps.iter().filter(|r| r.floor.is_some()).filter(about).collect();
    let ramp = |x: i32, z: i32| near.iter().copied().find(|r| r.has(x, z) && map.inside(x, z));
    let dug = |x: i32, z: i32, floor: Level| under.iter().copied().find(|r| r.floor == Some(floor) && r.has(x, z) && map.inside(x, z));
    let dug_any = |x: i32, z: i32| under.iter().any(|r| r.has(x, z));
    // a cell's voids as open spans of heights at a point (from, to), a void's floor down the
    // ramp dug on it there
    let open_at = |x: i32, z: i32, px: f32, pz: f32| -> Vec<(f32, f32)> {
        map.voids_at(x, z)
            .iter()
            .map(|v| {
                let lo = v.from as f32 * level_height;
                (dug(x, z, v.from).map_or(lo, |r| ramps::height(r, lo, level_height, px, pz)), v.to as f32 * level_height)
            })
            .collect()
    };
    // those something lies along (stairs, a mud slide): their ground straight under it
    let covered: Vec<bool> = near.iter().map(|r| map.ramp_cover(r, content).is_some()).collect();
    let even = |r: &content::Ramp| near.iter().zip(&covered).any(|(o, &c)| c && std::ptr::eq(*o, r));
    let ground = |r: &content::Ramp, top: f32, px: f32, pz: f32| if even(r) { ramps::even(r, top, level_height, px, pz) } else { ramps::height(r, top, level_height, px, pz) };
    // the levels around a cell on `own`, as it sees them: a ramp's cell is level with it
    // when it's on the ramp's level or a level down (the ramp's walls fill in between)
    let seen = |own: Option<Level>| {
        move |x: i32, z: i32| -> Option<Level> {
            let l = level(x, z);
            match (own, l) {
                (Some(o), Some(r)) if (o == r || o as i32 + 1 == r as i32) && ramp(x, z).is_some() => Some(o),
                _ => l,
            }
        }
    };
    let abyss = |x: i32, z: i32| if map.inside(x, z) { map.level_at(x, z) } else { beyond.level(x, z) } == Some(content::ABYSS);
    // (the map's lowest ground: looked for once, and only if a face goes down into a hole)
    let deepest = std::cell::OnceCell::new();
    let hole = |x: i32, z: i32| hole_foot(abyss(x, z), *deepest.get_or_init(|| bottom(map, level_height)), level_height);
    // a cell's top at a point on it (world x, z); off the map or on the Abyss, where a face
    // down into it stops (`hole_foot`)
    let surface = |x: i32, z: i32, px: f32, pz: f32| match level(x, z) {
        Some(l) => match ramp(x, z) {
            Some(r) => ground(r, l as f32 * level_height, px, pz),
            None => l as f32 * level_height + Edges::of(&seen(Some(l)), &flat, x, z).height(px - x as f32, pz - z as f32),
        },
        None => hole(x, z),
    };
    // a tiled copy's foot: the lowest of its cells' tops (their middles and their sides'
    // middles: down a rim's bevel too, so it never stands over it in the air)
    let lowest = |at: [i32; 2], size: [i32; 2]| {
        let mut low = f32::MAX;
        for cx in at[0]..at[0] + size[0] {
            for cz in at[1]..at[1] + size[1] {
                for (u, v) in [(0.5, 0.5), (0.04, 0.5), (0.96, 0.5), (0.5, 0.04), (0.5, 0.96)] {
                    low = low.min(surface(cx, cz, cx as f32 + u, cz as f32 + v));
                }
            }
        }
        low
    };
    for (x, z) in region_cells(map, region) {
        let own = level(x, z);
        let (fx, fz) = (x as f32, z as f32);
        // the Abyss: no ground; its neighbours' faces go down past it (`hole_foot`), and a flat
        // top closes it where they stop, so nothing behind the world shows through (the shader
        // draws all of it as the sea's dark water over no floor). Nothing over it at the sea's
        // surface: that would shade the floors next to it from the sun.
        let Some(y) = own.map(|l| l as f32 * level_height) else {
            if abyss(x, z) {
                let y = hole(x, z);
                top_piece(&mut tops, &[(Vec3::new(fx, y, fz), 0.0), (Vec3::new(fx, y, fz + 1.0), 0.0), (Vec3::new(fx + 1.0, y, fz + 1.0), 0.0), (Vec3::new(fx + 1.0, y, fz), 0.0)], [fx + 0.5, fz + 0.5]);
            }
            if let Some(s) = surface_of(x, z).filter(|_| wet(x, z)) {
                water_quad_waved(&mut sheet, x, z, s as f32 * level_height, &room);
            }
            continue;
        };
        // the water over it, deeper than its floor (a ramp's too: flat over it)
        let over = surface_of(x, z).filter(|_| wet(x, z));
        if let Some(s) = over.filter(|&s| own != Some(s) || ramp(x, z).is_some()) {
            water_quad_waved(&mut sheet, x, z, s as f32 * level_height, &room);
        }
        let uv = [fx + 0.5, fz + 0.5];
        // each side's run along the cell's edge, seen from outside, and its corners
        let sides = [
            ([(fx + 1.0, fz), (fx, fz)], [1, 0]),
            ([(fx, fz + 1.0), (fx + 1.0, fz + 1.0)], [2, 3]),
            ([(fx, fz), (fx, fz + 1.0)], [0, 2]),
            ([(fx + 1.0, fz + 1.0), (fx + 1.0, fz)], [3, 1]),
        ];
        if let Some(r) = ramp(x, z) {
            let at = |px: f32, pz: f32| ground(r, y, px, pz);
            // (under what lies along it, its walls down a hair in from its ends: behind that
            // thing's own ends, not through them)
            let tuck = if even(r) { ramps::TUCK } else { 0.0 };
            ramp_top(&mut tops, fx, fz, &|px, pz| [1.0, 1.0, 1.0, ramps::rock(r.along(px as f64, pz as f64).0 as f32)], &at);
            for (k, ([(ax, az), (bx, bz)], _)) in sides.into_iter().enumerate() {
                let (dx, dz) = SIDES[k];
                let (nx, nz) = (x + dx, z + dz);
                let next = ramp(nx, nz);
                if next.is_some_and(|o| std::ptr::eq(o, r)) {
                    continue;
                }
                let sampled: Vec<(f32, f32, f32, f32)> = RAMP_AT
                    .iter()
                    .map(|&t| {
                        let (px, pz) = (ax + (bx - ax) * t, az + (bz - az) * t);
                        (px, pz, at(px, pz), surface(nx, nz, px, pz))
                    })
                    .collect();
                // where the ramp's ground and the ground next to it cross between two points,
                // a point there too: the walls down and up both end on it, with nothing left
                // between them and the ground next door
                let mut points = vec![sampled[0]];
                for w in sampled.windows(2) {
                    let ((x0, z0, t0, o0), (x1, z1, t1, o1)) = (w[0], w[1]);
                    let (d0, d1) = (t0 - o0, t1 - o1);
                    if d0 * d1 < 0.0 {
                        let k = d0 / (d0 - d1);
                        points.push((x0 + (x1 - x0) * k, z0 + (z1 - z0) * k, t0 + (t1 - t0) * k, o0 + (o1 - o0) * k));
                    }
                    points.push(w[1]);
                }
                // down to lower ground
                let down: Vec<(f32, f32, f32, f32)> = points.iter().map(|&(px, pz, top, other)| (px - dx as f32 * tuck, pz - dz as f32 * tuck, top, other.min(top))).collect();
                wall(&mut cliffs, &down, Vec3::new(dx as f32, 0.0, dz as f32), uv);
                // up to the ground on its level next to it (the step's top either side, or its
                // foot's level where it dips under); higher ground has its own cliff down to it
                let up_to = level(nx, nz).zip(own).is_some_and(|(l, o)| l <= o);
                if next.is_none() && up_to {
                    let up: Vec<(f32, f32, f32, f32)> = points.iter().rev().map(|&(px, pz, top, other)| (px, pz, other.max(top), top)).collect();
                    wall(&mut cliffs, &up, Vec3::new(-dx as f32, 0.0, -dz as f32), uv);
                }
            }
            // (none through what lies along it)
            if let Some(t) = terrain(x, z).filter(|_| !even(r)) {
                let foot = |u: f32, v: f32| Some(at(fx + u, fz + v));
                let meadow = first_kind(t, x, z).map(|first| crate::meadow::grow(t, first, x, z, &foot, &mut blades, &mut tufts)).is_some();
                // (scattered, on its slope; what's tiled lies flat: not on a ramp)
                let grows = t.pattern == "tall" && growing.get(t.id.as_str()).is_some_and(|g| !g.g.tiled && grow(g, x, z, &foot, &mut tufts));
                if t.pattern == "tall" && !grows && !meadow {
                    tall_grass(&mut grass, t, x, z, &foot);
                }
            }
            continue;
        }
        let mut e = Edges::of(&seen(own), &flat, x, z);
        // a corner is never rounded onto a ramp: the cut's floor is level ground, a ramp's
        // isn't (the faces either side meet in the corner instead, down onto it)
        for (k, &(a, b, _, _, across)) in CORNERS.iter().enumerate() {
            if [SIDES[a], SIDES[b], across].iter().any(|&(dx, dz)| ramp(x + dx, z + dz).is_some()) {
                e.round[k] = false;
            }
        }
        // dug under: never rounded (its voids' squares would stick out of the cut)
        let voids = map.voids_at(x, z);
        if !voids.is_empty() {
            e.round = [false; 4];
        }
        if over.is_some_and(|s| own == Some(s)) {
            // at its water's surface: the surface in its top's place, flat over the water
            // round it and on past the map's edge where the next map's water goes on, bevelled
            // as the top would be down to lower ground and where no map is (so it meets the
            // faces there, and the land beside it bevelled down the map's edge), rounded only
            // where the top would be
            let wl = |nx: i32, nz: i32| if !map.inside(nx, nz) && flat(nx, nz) { own } else if wet(nx, nz) { surface_of(nx, nz) } else { seen(own)(nx, nz) };
            let mut we = Edges::of(&wl, &|_, _| true, x, z);
            for k in 0..4 {
                we.round[k] &= e.round[k];
            }
            cell_top(&mut sheet, fx, fz, y, &we);
            // its floor under it, bevelled down to deeper water as a deeper cell's is: a hair
            // under the surface, which is drawn first and solid there and would lose to it.
            // Its faces come down from that floor's bevel, as a deeper cell's do (the view
            // through the water over its bevel meets the floor: no slit into the cell; and none
            // of a face stands over the bevel's foot, to be seen from the shore as a second edge)
            cell_top(&mut tops, fx, fz, y - BED_SINK, &e);
        } else {
            cell_top(&mut tops, fx, fz, y, &e);
            // on the water's level, bevelled down to it (the sea's shore): the surface over the
            // bevel too, as far as it's under it
            let shore = |dx: i32, dz: i32| wet(x + dx, z + dz) && surface_of(x + dx, z + dz) == own;
            for (k, &(dx, dz)) in SIDES.iter().enumerate() {
                if !e.low[k] || !shore(dx, dz) {
                    continue;
                }
                let (u0, u1, v0, v1) = match k {
                    0 => (0.0, 1.0, 0.0, c),
                    1 => (0.0, 1.0, 1.0 - c, 1.0),
                    2 => (0.0, c, 0.0, 1.0),
                    _ => (1.0 - c, 1.0, 0.0, 1.0),
                };
                let p = |u: f32, v: f32| (Vec3::new(fx + u, y, fz + v), 0.0);
                top_piece(&mut sheet, &[p(u0, v0), p(u0, v1), p(u1, v1), p(u1, v0)], [fx + dx as f32 + 0.5, fz + dz as f32 + 0.5]);
            }
            for (k, &(_, _, cu, cv, (dx, dz))) in CORNERS.iter().enumerate() {
                if !e.cuts[k] || !shore(dx, dz) {
                    continue;
                }
                let (su, sv) = (if cu == 0.0 { c } else { -c }, if cv == 0.0 { c } else { -c });
                let p = |u: f32, v: f32| (Vec3::new(fx + u, y, fz + v), 0.0);
                // (wound as the quads are)
                let (a, b) = (p(cu + su, cv), p(cu, cv + sv));
                let tri = if su * sv > 0.0 { [p(cu, cv), b, a] } else { [p(cu, cv), a, b] };
                top_piece(&mut sheet, &tri, [fx + dx as f32 + 0.5, fz + dz as f32 + 0.5]);
            }
        }
        // a jump jumped from here: its little ramp at the edge towards the other end, of the
        // top's own ground
        for j in map.jumps.iter().filter(|j| j.from_cell([x, z]).is_some()) {
            kicker(&mut tops, &e, x, z, y, j.way_from([x, z]), uv);
        }
        // a face on each side that steps down, sampled where the rims either side bend; it
        // stops short of a rounded corner
        for (k, ([(ax, az), (bx, bz)], ends)) in sides.into_iter().enumerate() {
            if !e.low[k] {
                continue;
            }
            let (dx, dz) = SIDES[k];
            let across = level(x + dx, z + dz);
            let foot = across.map(|l| l as f32 * level_height).unwrap_or_else(|| hole(x + dx, z + dz));
            let rows = ((y - c - foot) / 0.5).ceil().max(1.0) as usize;
            let (ex, ez) = ((bx - ax) as i32, (bz - az) as i32);
            // (not into a ramp: its walls meet the face where it stops, pinned; nor on from a
            // face down onto one, whose neighbour stops pinned where it starts; nor where
            // either cell is dug under: a void's walls meet the faces there, pinned)
            let onto_ramp = ramp(x + dx, z + dz).is_some();
            let goes_on = |cx: i32, cz: i32| {
                !onto_ramp && level(cx, cz) == level(x, z) && level(cx + dx, cz + dz) == across && ramp(cx, cz).is_none() && ramp(cx + dx, cz + dz).is_none() && voids.is_empty() && map.voids_at(cx, cz).is_empty()
            };
            let free = [goes_on(x - ex, z - ez), goes_on(x + ex, z + ez)];
            // down onto a ramp, its foot follows the ramp's ground point for point (and open
            // down a ramp dug in the cell, its gap does)
            let mut cols = if onto_ramp || dug_any(x, z) { RAMP_AT.to_vec() } else { vec![0.0, c, 0.5, 1.0 - c, 1.0] };
            if e.round[ends[0]] {
                cols.remove(0);
            }
            if e.round[ends[1]] {
                cols.pop();
            }
            let points: Vec<(f32, f32, f32, f32)> = cols
                .iter()
                .map(|&t| {
                    let (px, pz) = (ax + (bx - ax) * t, az + (bz - az) * t);
                    (px, pz, y + e.height(px - fx, pz - fz), surface(x + dx, z + dz, px, pz))
                })
                .collect();
            let out = Vec3::new(dx as f32, 0.0, dz as f32);
            if voids.is_empty() {
                face(&mut cliffs, &points, rows, out, free, uv);
            } else if !dug_any(x, z) {
                // in pieces, open where a void comes out of the cliff (a tunnel's mouth)
                for piece in pieces(&points, &gaps(voids.iter().map(|v| (v.from, v.to)), level_height, f32::MIN, f32::MAX)) {
                    wall(&mut cliffs, &piece, out, uv);
                }
            } else {
                // (open down to a ramp dug in the mouth, point by point)
                let at: Vec<Vec<(f32, f32)>> = points.iter().map(|&(px, pz, ..)| gaps_at(&open_at(x, z, px, pz), f32::MIN, f32::MAX)).collect();
                for piece in pieces_at(&points, &at) {
                    wall(&mut cliffs, &piece, out, uv);
                }
            }
        }
        // what's dug under the top: each void's floor and ceiling, and its walls where the
        // ground beside it is solid (under that cell's surface, outside its own voids): none
        // where it opens onto another void or out of a cliff. A ramp dug on a void's floor
        // takes its place, sloping down a level to its foot (into the slab under it), the
        // walls round it down to its ground and open onto whatever is open beside it.
        for v in voids {
            let (lo, hi) = (v.from as f32 * level_height, v.to as f32 * level_height);
            let slope = dug(x, z, v.from);
            match slope {
                Some(r) => ramp_top(&mut cliffs, fx, fz, &|_, _| VOID_ROCK, &|px, pz| ramps::height(r, lo, level_height, px, pz)),
                None => void_lid(&mut cliffs, fx, fz, lo, true, uv),
            }
            void_lid(&mut cliffs, fx, fz, hi, false, uv);
            for (k, ([(ax, az), (bx, bz)], _)) in sides.into_iter().enumerate() {
                let (dx, dz) = SIDES[k];
                let (nx, nz) = (x + dx, z + dz);
                let inward = Vec3::new(-dx as f32, 0.0, -dz as f32);
                if slope.is_some() || dug_any(nx, nz) {
                    // by the ramp's ground point for point (theirs or this one's)
                    let (mut points, mut at) = (vec![], vec![]);
                    for &t in RAMP_AT.iter().rev() {
                        let (px, pz) = (ax + (bx - ax) * t, az + (bz - az) * t);
                        points.push((px, pz, surface(nx, nz, px, pz), f32::MIN));
                        let floor = slope.map_or(lo, |r| ramps::height(r, lo, level_height, px, pz));
                        at.push(gaps_at(&open_at(nx, nz, px, pz), floor, hi));
                    }
                    for piece in pieces_at(&points, &at) {
                        wall(&mut cliffs, &piece, inward, uv);
                    }
                    continue;
                }
                let theirs = map.voids_at(nx, nz).iter().filter(|o| o.to > v.from && o.from < v.to).map(|o| (o.from, o.to));
                // (facing into the void: the run the other way round)
                let points: Vec<(f32, f32, f32, f32)> = [1.0, 1.0 - c, 0.5, c, 0.0]
                    .iter()
                    .map(|&t| {
                        let (px, pz) = (ax + (bx - ax) * t, az + (bz - az) * t);
                        (px, pz, surface(nx, nz, px, pz), f32::MIN)
                    })
                    .collect();
                for piece in pieces(&points, &gaps(theirs, level_height, lo, hi)) {
                    wall(&mut cliffs, &piece, inward, uv);
                }
            }
        }
        // a rounded corner: a face down the cut, and the ground across the corner under it
        for (k, &(a, b, cu, cv, (dx, dz))) in CORNERS.iter().enumerate() {
            if !e.round[k] {
                continue;
            }
            // the cut's ends: on side a's edge (along x) and side b's (along z)
            let pa = (fx + cu + if cu == 0.0 { c } else { -c }, fz + cv);
            let pb = (fx + cu, fz + cv + if cv == 0.0 { c } else { -c });
            let (sa, sb) = (SIDES[a], SIDES[b]);
            let foot_a = surface(x + sa.0, z + sa.1, pa.0, pa.1);
            let foot_b = surface(x + sb.0, z + sb.1, pb.0, pb.1);
            let below = level(x + dx, z + dz).unwrap_or(0) as f32 * level_height;
            let rows = ((y - c - below) / 0.5).ceil().max(1.0) as usize;
            let out = Vec3::new(dx as f32, 0.0, dz as f32).normalize();
            face(&mut cliffs, &[(pa.0, pa.1, y - c, foot_a), (pb.0, pb.1, y - c, foot_b)], rows, out, [false, false], uv);
            let corner = surface(x + dx, z + dz, fx + cu, fz + cv);
            let rock = |h: f32| ((h - below) / c).clamp(0.0, 1.0);
            let floor = [
                (Vec3::new(fx + cu, corner, fz + cv), rock(corner)),
                (Vec3::new(pa.0, foot_a, pa.1), rock(foot_a)),
                (Vec3::new(pb.0, foot_b, pb.1), rock(foot_b)),
            ];
            top_piece(&mut tops, &floor, [fx + dx as f32 + 0.5, fz + dz as f32 + 0.5]);
        }
        // a meadow, standing on the top (on its rim too)
        let foot = |u: f32, v: f32| (!e.cut_away(u, v)).then(|| y + e.height(u, v));
        let meadow = terrain(x, z).and_then(|t| first_kind(t, x, z).map(|first| crate::meadow::grow(t, first, x, z, &foot, &mut blades, &mut tufts))).is_some();
        // tall grass: tufts of blades (or the grass props its terrain grows, or its meadow),
        // standing on the top (on its rim too)
        if let Some(t) = terrain(x, z).filter(|t| t.pattern == "tall") {
            let grows = growing.get(t.id.as_str()).is_some_and(|g| {
                if g.g.tiled {
                    // the cells a copy lies over: this ground, on this level, none a ramp's
                    let fits = |cx: i32, cz: i32| map.inside(cx, cz) && map.terrain_at(cx, cz).is_some_and(|id| id == t.id) && map.level_at(cx, cz) == own && ramp(cx, cz).is_none();
                    tile(g, x, z, &fits, &lowest, &mut tufts)
                } else {
                    grow(g, x, z, &foot, &mut tufts)
                }
            });
            if !grows && !meadow {
                tall_grass(&mut grass, t, x, z, &foot);
            }
        }
    }
    Grown { tops, cliffs, grass, tufts, blades, water: sheet }
}

/// The props placed on the map.
pub fn props(map: &WorldMap, content: &Content, level_height: f32, models: &Models) -> Scene {
    props_region(map, content, level_height, models, whole(map))
}

/// The props whose foot stands in a region.
pub fn props_region(map: &WorldMap, content: &Content, level_height: f32, models: &Models, region: [i32; 4]) -> Scene {
    props_region_as(map, content, level_height, models, region, &|_| None)
}

/// The props whose foot stands in a region, each drawn as `look` says (the id of the prop to
/// draw in its place: a container's emptied look once its item was taken; None: as it is).
pub fn props_region_as<'c>(map: &WorldMap, content: &'c Content, level_height: f32, models: &Models, region: [i32; 4], look: &dyn Fn(&content::Placed) -> Option<&'c str>) -> Scene {
    let mut cache: HashMap<&str, Scene> = HashMap::new();
    let mut out = Scene::default();
    for p in map.props.iter().filter(|p| in_region(region, p.at[0].floor() as i32, p.at[1].floor() as i32)) {
        let Some(prop) = look(p).and_then(|id| content.props.get(id)).or_else(|| content.props.get(&p.prop)) else { continue };
        let scene = cache.entry(prop.id.as_str()).or_insert_with(|| prop_scene(prop, models));
        for put in map.puts(p, prop, level_height) {
            out.append_put(scene, &put);
        }
    }
    // the cells laid with flooring out of doors, each on its ground, turned (never on a ramp's
    // slope)
    for t in map.floors.iter().filter(|t| in_region(region, t.cell[0], t.cell[1])) {
        let [x, z] = t.cell;
        let (Some(prop), Some(level)) = (content.props.get(&t.tile), map.ground_at(x, z)) else { continue };
        if map.ramp_at(x, z).is_some() {
            continue;
        }
        let scene = cache.entry(prop.id.as_str()).or_insert_with(|| prop_scene(prop, models));
        out.append(scene, tile_placement(Vec3::new(x as f32 + 0.5, level as f32 * level_height + 0.005, z as f32 + 0.5), t.turn, t.flip));
    }
    out
}

/// The tree areas' trees.
pub fn tree_mesh(map: &WorldMap, content: &Content, level_height: f32, models: &Models) -> Scene {
    trees_from(&trees(map, content, level_height), content, models, whole(map))
}

/// The trees (placed by `trees::trees`) whose foot stands in a region.
pub fn trees_from(trees: &[Tree], content: &Content, models: &Models, region: [i32; 4]) -> Scene {
    let mut cache: HashMap<&str, Scene> = HashMap::new();
    let mut out = Scene::default();
    for t in trees.iter().filter(|t| in_region(region, t.pos[0].floor() as i32, t.pos[2].floor() as i32)) {
        let Some(prop) = content.props.get(&t.prop) else { continue };
        let scene = cache.entry(prop.id.as_str()).or_insert_with(|| prop_scene(prop, models));
        out.append(scene, placement(Vec3::from(t.pos), t.turn, t.scale));
    }
    out
}

/// How many cells a far square's blocks are a side.
pub const FAR_STEP: i32 = 4;

/// A region as seen from afar: the ground as one quad per FAR_STEP x FAR_STEP block, its
/// corners at the corner cells' levels (slopes instead of cliffs, and no gaps), drawn by
/// the terrain shader like the cell tops; and, plain, a canopy over the blocks that are
/// mostly tree area and a box per building. Cheap enough for a whole map at once.
pub fn far_region(map: &WorldMap, content: &Content, level_height: f32, region: [i32; 4]) -> (Mesh, Mesh) {
    let (w, h) = (map.width as i32, map.height as i32);
    let (x0, z0) = (region[0].max(0), region[1].max(0));
    let (x1, z1) = (region[2].min(w), region[3].min(h));
    let mut tops = Mesh::default();
    let mut plain = Mesh::default();
    if x1 <= x0 || z1 <= z0 {
        return (tops, plain);
    }
    // (a corner on the Abyss drops into it, as its faces do near by)
    let deepest = std::cell::OnceCell::new();
    let level = |x: i32, z: i32| map.ground_at(x.min(w - 1), z.min(h - 1)).map(|l| l as f32 * level_height).unwrap_or_else(|| hole_foot(true, *deepest.get_or_init(|| bottom(map, level_height)), level_height));
    let canopy = color("#2d6a38");
    // the woods' canopy: about two thirds of the way up their tallest trees
    let crowns = map
        .tree_areas
        .iter()
        .flat_map(|a| a.trees.iter().filter_map(|id| content.props.get(id)).map(move |p| p.height * (a.height[0] + a.height[1]) / 2.0))
        .fold(0.0f64, f64::max);
    let above = if crowns > 0.0 { crowns as f32 * 0.65 } else { 1.7 };
    let mut z = z0;
    while z < z1 {
        let zb = (z + FAR_STEP).min(z1);
        let mut x = x0;
        while x < x1 {
            let xb = (x + FAR_STEP).min(x1);
            let i = tops.vertices.len() as u32;
            for (px, pz) in [(x, z), (x, zb), (xb, zb), (xb, z)] {
                tops.vertices.push(Vertex { pos: [px as f32, level(px, pz), pz as f32], normal: [0.0, 1.0, 0.0], uv: [px as f32 + 0.01, pz as f32 + 0.01], color: [1.0, 1.0, 1.0, 0.0], toon: 0.0, wind: [0; 4] });
            }
            tops.indices.extend_from_slice(&[i, i + 1, i + 2, i, i + 2, i + 3]);
            let (mut n, mut forest, mut sum) = (0, 0, 0.0f32);
            for cz in z..zb {
                for cx in x..xb {
                    if let Some(idx) = map.index(cx, cz).filter(|&i| map.level[i] != content::ABYSS) {
                        n += 1;
                        forest += (map.area[idx] > 0) as i32;
                        sum += map.level[idx] as f32;
                    }
                }
            }
            if n > 0 && forest * 2 >= n {
                let y = sum / n as f32 * level_height + above;
                plain.quad([Vec3::new(x as f32, y, z as f32), Vec3::new(x as f32, y, zb as f32), Vec3::new(xb as f32, y, zb as f32), Vec3::new(xb as f32, y, z as f32)], canopy);
            }
            x = xb;
        }
        z = zb;
    }
    for b in map.buildings.iter().filter(|b| b.at[0] >= region[0] && b.at[1] >= region[1] && b.at[0] < region[2] && b.at[1] < region[3]) {
        let wall = content.props.get(&b.wall).map(|p| color(p.color(0))).unwrap_or([0.9, 0.86, 0.8, 1.0]);
        let (bw, bh) = b.size();
        let y0 = b.level as f32 * level_height;
        let y1 = y0 + b.floors.len().max(1) as f32 * crate::floor_height(level_height) + 0.5;
        crate::buildings::aabb(&mut plain, Vec3::new(b.at[0] as f32, y0, b.at[1] as f32), Vec3::new((b.at[0] + bw) as f32, y1, (b.at[1] + bh) as f32), wall);
    }
    (tops, plain)
}

/// A region's water seen from afar (with `far_region`): a flat quad at its surface over each
/// cell under it (`surfaces`: `WorldMap::water_surfaces`), no bevels.
pub fn far_water(map: &WorldMap, level_height: f32, region: [i32; 4], surfaces: &[Option<Level>]) -> Mesh {
    let mut water = Mesh::default();
    for (x, z) in region_cells(map, region) {
        let Some(i) = map.index(x, z) else { continue };
        if let Some(s) = surfaces.get(i).copied().flatten().filter(|&s| map.level[i] == content::ABYSS || map.level[i] <= s) {
            water_quad(&mut water, x as f32, z as f32, s as f32 * level_height);
        }
    }
    water
}

/// Props and trees together.
pub fn objects(map: &WorldMap, content: &Content, level_height: f32, models: &Models) -> Scene {
    let mut out = props(map, content, level_height, models);
    let trees = tree_mesh(map, content, level_height, models);
    out.append(&trees, Mat4::IDENTITY);
    out
}

#[cfg(test)]
mod bevel_tests {
    use super::*;

    /// A little landscape: a plateau with a notch and a hole, a step down to the south, a
    /// lone pillar; '.' is off the map.
    const ROWS: [&str; 7] = ["0000000.", "0111110.", "0110110.", "0111110.", "0001000.", "0000020.", "00000000"];

    fn level(x: i32, z: i32) -> Option<Level> {
        let row = ROWS.get(usize::try_from(z).ok()?)?;
        let c = *row.as_bytes().get(usize::try_from(x).ok()?)?;
        (c != b'.').then(|| (c - b'0') as Level)
    }

    fn dry(_: i32, _: i32) -> bool {
        false
    }

    #[test]
    fn tops_on_one_level_meet_without_steps() {
        for z in 0..7 {
            for x in 0..8 {
                let Some(l) = level(x, z) else { continue };
                let a = Edges::of(&level, &dry, x, z);
                for (dx, dz) in [(1, 0), (0, 1)] {
                    if level(x + dx, z + dz) != Some(l) {
                        continue;
                    }
                    let b = Edges::of(&level, &dry, x + dx, z + dz);
                    for t in [0.0, CHAMFER * 0.5, CHAMFER, 0.5, 1.0 - CHAMFER, 1.0] {
                        // the shared edge, in each cell's own (u, v)
                        let (ua, va, ub, vb) = if dx == 1 { (1.0, t, 0.0, t) } else { (t, 1.0, t, 0.0) };
                        assert!((a.height(ua, va) - b.height(ub, vb)).abs() < 1e-6, "{x},{z} and the cell {dx},{dz} on at {t}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_ground_comes_up_into_a_cliff_unless_it_is_water() {
        // north of the plateau: its south side steps up
        let e = Edges::of(&level, &dry, 2, 0);
        assert_eq!(e.high, [false, true, false, false]);
        assert!((e.height(0.5, 1.0) - CHAMFER).abs() < 1e-6 && e.height(0.5, 1.0 - CHAMFER).abs() < 1e-6);
        // and where the plateau's corner only touches a cell's corner, that corner comes up
        let e = Edges::of(&level, &dry, 0, 0);
        assert!(e.bumps[3] && (e.height(1.0, 1.0) - CHAMFER).abs() < 1e-6);
        // water stays flat
        let wet = |_: i32, _: i32| true;
        assert!(Edges::of(&level, &wet, 2, 0).height(0.5, 1.0).abs() < 1e-6);
    }

    /// A map past the east edge: level 1 along the plateau's rows, 0 elsewhere.
    struct East;

    impl Beyond for East {
        fn level(&self, x: i32, z: i32) -> Option<Level> {
            (x >= 8 && (0..7).contains(&z)).then_some(if (1..4).contains(&z) { 1 } else { 0 })
        }

        fn terrain(&self, x: i32, z: i32) -> Option<u8> {
            self.level(x, z).map(|_| 2)
        }
    }

    #[test]
    fn a_map_next_door_on_the_same_level_leaves_no_face_at_the_seam() {
        let mut map = WorldMap::new("t", "t", 8, 7, "grass");
        for z in 0..7 {
            for x in 0..8 {
                if let Some(i) = map.index(x, z) {
                    map.level[i] = level(x, z).unwrap_or(0);
                }
            }
        }
        let east_faces = |beyond: &dyn Beyond| {
            let (_, cliffs, _) = ground_region(&map, &Content::default(), 2.0, whole(&map), beyond);
            cliffs.vertices.iter().filter(|v| (v.pos[0] - 8.0).abs() < 1e-4 && v.normal[0] > 0.5).count()
        };
        // alone, the east edge has its skirt; with the map next door (level 0 there, as
        // the edge's cells are), none
        assert!(east_faces(&Alone) > 0);
        assert_eq!(east_faces(&East), 0);
        // and the cells texture's ring holds the next map's cells
        let content = Content::default();
        let cells = cells_texture(&map, &content, &East);
        assert_eq!(cells.len(), 10 * 9 * 4);
        let ring = |x: i32, z: i32| ((z + 1) * 10 + x + 1) as usize * 4;
        assert_eq!(&cells[ring(8, 2)..ring(8, 2) + 2], &[2, 1]);
        // where no map is, the edge's own cell again
        assert_eq!(cells[ring(-1, 3) + 1], level(0, 3).unwrap() as u8);
        assert_eq!(cell_texel(&map, 0, 0), Some(11));
    }

    #[test]
    fn a_side_that_steps_down_is_bevelled_all_along() {
        // the plateau's north-west cell: north and west step down, its corner rounded (the
        // ground all round it is on one level)
        let e = Edges::of(&level, &dry, 1, 1);
        assert_eq!(e.low, [true, false, true, false]);
        assert_eq!(e.round, [true, false, false, false]);
        for t in [0.0, 0.3, 1.0] {
            assert!((e.height(t, 0.0) + CHAMFER).abs() < 1e-6 && (e.height(0.0, t) + CHAMFER).abs() < 1e-6);
        }
        assert!(e.height(0.5, 0.5).abs() < 1e-6);
        assert!(e.cut_away(0.05, 0.1) && !e.cut_away(0.2, 0.2));
        // north-west of the hole: the north side steps down, the corner towards the hole is cut
        let e = Edges::of(&level, &dry, 2, 1);
        assert_eq!((e.low, e.cuts), ([true, false, false, false], [false, false, false, true]));
        let e = Edges::of(&level, &dry, 2, 3);
        assert_eq!(e.cuts, [false, true, false, false], "the hole is north-east of 2,3");
        assert!((e.height(1.0, 0.0) + CHAMFER).abs() < 1e-6 && e.height(1.0 - CHAMFER, 0.0).abs() < 1e-6);
        // off the map counts as lower, and a corner off the map isn't rounded
        let e = Edges::of(&level, &dry, 6, 0);
        assert_eq!((e.low, e.round), ([true, false, false, true], [false; 4]));
        // the plateau's tongue to the south: its south corners stand on one level all round
        assert_eq!(Edges::of(&level, &dry, 3, 4).round, [false, false, true, true]);
        // the corners over two levels (north 1, the rest 0) keep their edge
        let steps = |x: i32, z: i32| Some(match (x, z) {
            (0, 0) => 2,
            (0, -1) => 1,
            _ => 0,
        });
        let e = Edges::of(&steps, &dry, 0, 0);
        assert_eq!((e.low, e.round), ([true, true, true, true], [false, false, true, true]));
    }

    #[test]
    fn faces_run_from_under_the_bevel_to_the_ground_across() {
        let mut map = WorldMap::new("t", "t", 8, 7, "grass");
        for z in 0..7 {
            for x in 0..8 {
                if let Some(i) = map.index(x, z) {
                    map.level[i] = level(x, z).unwrap_or(0);
                }
            }
        }
        let (tops, cliffs, _) = ground_region(&map, &Content::default(), 2.0, whole(&map), &Alone);
        assert!(!tops.indices.is_empty() && !cliffs.indices.is_empty());
        // every face vertex lies by a cell edge (no further than the lumps), all rock
        for v in &cliffs.vertices {
            let off = |a: f32| (a - a.round()).abs();
            assert!(off(v.pos[0]).min(off(v.pos[2])) <= RELIEF + 1e-5, "{:?}", v.pos);
            assert_eq!(v.color[3], 1.0);
        }
        // the plateau's north side runs on from cell to cell: the two faces either side of
        // x = 3 share that column, lumps and all (each point twice, some of them lumped)
        let near_north = |v: &&Vertex| v.pos[2] <= 1.0 + 1e-6 && v.pos[2] >= 1.0 - RELIEF - 1e-6;
        let shared: Vec<[f32; 3]> = cliffs.vertices.iter().filter(near_north).filter(|v| v.pos[0] == 3.0).map(|v| v.pos).collect();
        assert!(shared.len() >= 6, "{shared:?}");
        for p in &shared {
            assert_eq!(shared.iter().filter(|q| *q == p).count() % 2, 0, "{p:?} in only one of the faces");
        }
        assert!(shared.iter().any(|p| p[2] != 1.0), "no lumps: {shared:?}");
        // the plateau's corner (1, 1) is rounded: the north face stops CHAMFER short of it,
        // and a face down the cut joins it to the west one
        assert!(cliffs.vertices.iter().filter(near_north).filter(|v| v.normal[2] < -0.99).all(|v| v.pos[0] >= 1.0 + CHAMFER - 1e-4));
        let cut: Vec<[f32; 3]> = cliffs.vertices.iter().filter(|v| v.normal[0] < -0.5 && v.normal[2] < -0.5).map(|v| v.pos).collect();
        assert!(cut.iter().any(|p| (p[0] - 1.0 - CHAMFER).abs() < 1e-4 && p[2] == 1.0), "{cut:?}");
        assert!(cut.iter().any(|p| p[0] == 1.0 && (p[2] - 1.0 - CHAMFER).abs() < 1e-4), "{cut:?}");
        // and its foot stands on the ground come up to it
        assert!(cut.iter().map(|p| p[1]).fold(f32::MAX, f32::min) > CHAMFER - 1e-4);
        // the tops' rock share: 0 inside, 1 a whole bevel off the level
        assert!(tops.vertices.iter().all(|v| (0.0..=1.0).contains(&v.color[3])));
        assert!(tops.vertices.iter().any(|v| v.color[3] == 1.0) && tops.vertices.iter().any(|v| v.color[3] == 0.0));
        // and every top faces up
        assert!(tops.vertices.iter().all(|v| v.normal[1] > 0.5));
    }
}

#[cfg(test)]
mod room_tests {
    use super::*;
    use content::Part;

    #[test]
    fn a_small_prop_moves_within_its_cell_a_big_one_does_not() {
        let part = |size: f64| Part { shape: "box".into(), size: [size, 1.0, size], at: [0.0, 0.0, 0.0], color: "#888888".into(), turn: 0.0 };
        let small = Prop { id: "pebble".into(), footprint: [1, 1], parts: vec![part(0.4)], ..Default::default() };
        let (lo, hi) = offset_room(&small, &Models::new(), 0.0, 1.0);
        assert!((lo[0] + 0.3).abs() < 1e-4 && (hi[0] - 0.3).abs() < 1e-4 && (hi[1] - 0.3).abs() < 1e-4, "{lo:?} {hi:?}");
        // turned 45 degrees it's wider: less room
        let (_, hi45) = offset_room(&small, &Models::new(), 45.0, 1.0);
        assert!(hi45[0] < 0.3 - 0.05, "{hi45:?}");
        // half the size, more room
        let (_, hi_half) = offset_room(&small, &Models::new(), 0.0, 0.5);
        assert!((hi_half[0] - 0.4).abs() < 1e-4, "{hi_half:?}");
        let big = Prop { id: "block".into(), footprint: [1, 1], parts: vec![part(1.0)], ..Default::default() };
        assert_eq!(offset_room(&big, &Models::new(), 0.0, 1.0), ([0.0, 0.0], [0.0, 0.0]));
        // a long prop on two cells has room along its length
        let bench = Prop { id: "bench".into(), footprint: [2, 1], parts: vec![Part { size: [1.2, 0.5, 0.4], ..part(0.0) }], ..Default::default() };
        let (lo, hi) = offset_room(&bench, &Models::new(), 0.0, 1.0);
        assert!((hi[0] - 0.4).abs() < 1e-4 && (lo[1] + 0.3).abs() < 1e-4, "{lo:?} {hi:?}");
        // a quarter turn: its length runs along z now
        let (_, hi90) = offset_room(&bench, &Models::new(), 90.0, 1.0);
        assert!((hi90[1] - 0.4).abs() < 1e-3 && (hi90[0] - 0.3).abs() < 1e-3, "{hi90:?}");
    }

    #[test]
    fn stretched_along_its_faces_lean_as_they_do() {
        // a face on the plane x + y = 1, its normal halfway between x and up
        let mut face = Mesh::default();
        face.tri(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 1.0, 1.0), [1.0; 4]);
        let n = Vec3::from(face.vertices[0].normal);
        assert!(n.distance(Vec3::new(1.0, 1.0, 0.0).normalize()) < 1e-5, "{n:?}");
        // twice as long along x: the plane x / 2 + y = 1, steeper no more
        let mut out = Mesh::default();
        out.append_put(&face, &Put { m: Mat4::IDENTITY, along: Some(Along { half: 1.0, to: 2.0, ends: 0.0 }), rigidity: 0.0 });
        assert_eq!(out.vertices[0].pos, [2.0, 0.0, 0.0]);
        // (past its width as made, a part keeps its size)
        assert_eq!(Along { half: 0.5, to: 1.0, ends: 0.0 }.x(0.75), 1.25);
        let n = Vec3::from(out.vertices[0].normal);
        assert!(n.distance(Vec3::new(0.5, 1.0, 0.0).normalize()) < 1e-5, "{n:?}");
        // turned and scaled evenly, as before: turned only
        let mut turned = Mesh::default();
        turned.append(&face, placement(Vec3::ZERO, 90.0, 2.0));
        let n = Vec3::from(turned.vertices[0].normal);
        assert!(n.distance(Mat4::from_rotation_y(-90f32.to_radians()).transform_vector3(Vec3::new(1.0, 1.0, 0.0).normalize())) < 1e-5, "{n:?}");
        // a wedge: its slope from its back's top to its front's foot
        let w = part_mesh(&Part { shape: "wedge".into(), size: [1.0, 2.0, 1.0], color: "#888888".into(), ..Default::default() }, 1);
        let slope: Vec<&Vertex> = w.vertices.iter().filter(|v| v.normal[1] > 0.1).collect();
        assert_eq!((w.vertices.len(), w.indices.len(), slope.len()), (14, 18, 4));
        assert!(slope.iter().all(|v| (v.pos[1] - (1.0 - 2.0 * v.pos[2])).abs() < 1e-5 && (v.normal[2] - 2.0 / 5f32.sqrt()).abs() < 1e-5));
    }
}

#[cfg(test)]
mod tile_tests {
    use super::*;

    /// A floor tile laid mirrored: its east and west swapped (then turned), its faces still
    /// facing up as they did.
    #[test]
    fn a_tile_laid_mirrored_is_mirrored_facing_the_same_way() {
        let mut tile = Mesh::default();
        tile.tri(Vec3::new(0.3, 0.05, -0.4), Vec3::new(-0.4, 0.05, 0.4), Vec3::new(0.4, 0.05, 0.4), [1.0; 4]);
        let face = |m: &Mesh| {
            let p = |i: usize| Vec3::from(m.vertices[m.indices[i] as usize].pos);
            (p(1) - p(0)).cross(p(2) - p(0)).normalize()
        };
        let at = Vec3::new(5.5, 0.0, 2.5);
        let (mut plain, mut flipped) = (Mesh::default(), Mesh::default());
        plain.append(&tile, tile_placement(at, 0, false));
        flipped.append(&tile, tile_placement(at, 0, true));
        assert!((flipped.vertices[0].pos[0] - (5.5 - 0.3)).abs() < 1e-5, "its east now west: {:?}", flipped.vertices[0].pos);
        assert!(face(&plain).dot(face(&flipped)) > 0.99, "facing the same way: {} {}", face(&plain), face(&flipped));
        assert!((Vec3::from(flipped.vertices[0].normal) - Vec3::from(plain.vertices[0].normal)).length() < 1e-5, "its normals as they were (a flat face)");
        // mirrored, then turned a quarter clockwise: what was east (mirrored west) faces north
        let mut turned = Mesh::default();
        turned.append(&tile, tile_placement(at, 1, true));
        let p = Vec3::from(turned.vertices[0].pos) - at;
        assert!((p.x - 0.4).abs() < 1e-5 && (p.z + 0.3).abs() < 1e-5, "{p}");
    }
}

#[cfg(test)]
mod stiff_tests {
    use super::*;
    use content::Part;

    /// On stiff ground, what grows sways less: the rigidity comes off a model's sway weights
    /// as it's put down there, so its lower reaches stay still and its tip gives what's left;
    /// placed by hand (no rigidity), the weights are as painted; nothing else of the wind
    /// changes.
    #[test]
    fn stiff_ground_stiffens_what_grows_on_it() {
        assert_eq!((stiffened(1.0, 0.3), stiffened(0.3, 0.3), stiffened(0.1, 0.3), stiffened(0.5, 0.0)), (0.7, 0.0, 0.0, 0.5));
        let mut grass = Prop { id: "grass".into(), footprint: [1, 1], height: 1.0, ..Default::default() };
        grass.parts = vec![Part { shape: "cylinder".into(), size: [0.2, 1.0, 0.2], color: "#4c9a3e".into(), ..Default::default() }];
        grass.wind = content::Breeze { sway: 1.0, flutter: 0.5 };
        let m = prop_model(&grass);
        let mut stiff = Mesh::default();
        stiff.append_put(&m, &Put { m: Mat4::IDENTITY, along: None, rigidity: 0.3 });
        let mut plain = Mesh::default();
        plain.append(&m, Mat4::IDENTITY);
        assert_eq!(stiff.vertices.len(), m.vertices.len());
        for (a, b) in m.vertices.iter().zip(&stiff.vertices) {
            let want = ((a.wind[0] as f32 / 255.0 - 0.3).max(0.0) * 255.0).round() as u8;
            assert_eq!(b.wind[0], want, "{:?} -> {:?}", a.wind, b.wind);
            assert_eq!(&b.wind[1..], &a.wind[1..], "only its sway: {:?} -> {:?}", a.wind, b.wind);
        }
        assert!(plain.vertices.iter().zip(&m.vertices).all(|(a, b)| a.wind == b.wind), "placed by hand: as painted");
        let top = stiff.vertices.iter().max_by(|a, b| a.pos[1].total_cmp(&b.pos[1])).unwrap();
        let low = stiff.vertices.iter().filter(|v| v.pos[1] < 0.3).map(|v| v.wind[0]).max().unwrap();
        assert!(top.wind[0] > 150 && low == 0, "its tip gives what's left ({}), its lower reaches stay still ({low})", top.wind[0]);
    }
}

#[cfg(test)]
mod wind_tests {
    use super::*;
    use content::Part;

    /// A stand-in in the wind sways more the higher up (its foot rooted), flutters, each part
    /// in its own time, its height above its foot kept (scaled with it); one that isn't, and
    /// the ground, don't move; the tall grass sways from its foot.
    #[test]
    fn what_moves_in_the_wind_is_weighted_by_height() {
        let mut tree = Prop { id: "tree".into(), footprint: [1, 1], height: 3.0, ..Default::default() };
        tree.parts = vec![
            Part { shape: "cylinder".into(), size: [0.3, 1.2, 0.3], color: "#7a5434".into(), ..Default::default() },
            Part { shape: "sphere".into(), size: [1.6, 1.4, 1.6], at: [0.0, 1.0, 0.0], color: "#4c9a3e".into(), ..Default::default() },
        ];
        assert!(prop_model(&tree).vertices.iter().all(|v| v.wind == [0; 4]), "no wind asked: still");
        tree.wind = content::Breeze { sway: 1.0, flutter: 0.5 };
        let m = prop_model(&tree);
        let foot = m.vertices.iter().filter(|v| v.pos[1] < 0.01).map(|v| v.wind[0]).max().unwrap();
        let top = m.vertices.iter().max_by(|a, b| a.pos[1].total_cmp(&b.pos[1])).unwrap();
        assert_eq!(foot, 0, "rooted");
        // (its top at 2.4 of the prop's 3: swaying (0.8)^1.4, fluttering half of 0.8)
        let up = top.pos[1] / 3.0;
        assert!((top.wind[0] as f32 - up.powf(1.4) * 255.0).abs() <= 1.0 && (top.wind[1] as f32 - 0.5 * up * 255.0).abs() <= 1.0, "the top sways and flutters: {:?}", top.wind);
        assert!((top.wind[3] as f32 / 255.0 * WIND_REACH - top.pos[1]).abs() < 0.05, "its height kept: {:?} at {}", top.wind, top.pos[1]);
        let phases: std::collections::BTreeSet<u8> = m.vertices.iter().map(|v| v.wind[2]).collect();
        assert_eq!(phases.len(), 2, "each part in its own time");
        // placed twice as big: twice as high above its foot
        let mut placed = Mesh::default();
        placed.append(&m, placement(Vec3::new(4.0, 2.0, 4.0), 30.0, 2.0));
        let high = placed.vertices.iter().map(|v| v.wind[3]).max().unwrap();
        assert!((high as f32 - top.wind[3] as f32 * 2.0).abs() <= 1.0, "{high} vs {}", top.wind[3]);
        // the tall grass sways from its foot
        let mut map = WorldMap::new("t", "T", 3, 3, "tall_grass");
        map.terrains = vec!["tall_grass".into()];
        let mut content = Content::default();
        content.terrains.put(content::Terrain { id: "tall_grass".into(), pattern: "tall".into(), color: "#3f9a3e".into(), color2: "#2e7430".into(), ..Default::default() }, content::Space::Content);
        let g = ground(&map, &content, 2.0);
        assert!(!g.grass.vertices.is_empty());
        assert!(g.grass.vertices.iter().any(|v| v.wind[0] > 200) && g.grass.vertices.iter().any(|v| v.wind[0] == 0));
        assert!(g.tops.vertices.iter().all(|v| v.wind == [0; 4]), "the ground stays");
    }

    /// The palette says what's water (and of which kind) and what's a beach.
    #[test]
    fn the_palette_knows_the_waters_and_the_beaches() {
        let mut content = Content::default();
        for (id, pattern, water, beach) in [("grass", "grass", "", false), ("sand", "sand", "", true), ("water", "water", "", false), ("sea", "water", "oceanic", false)] {
            content.terrains.put(content::Terrain { id: id.into(), pattern: pattern.into(), color: "#808080".into(), water: water.into(), beach, ..Default::default() }, content::Space::Content);
        }
        let (palette, width) = palette(&content);
        let at = |id: &str| terrain_index(&content, id) as usize;
        let row2 = |t: usize| &palette[(2 * width as usize + t) * 4..(2 * width as usize + t) * 4 + 4];
        assert_eq!((row2(at("grass"))[2], row2(at("grass"))[3]), (0, 0));
        assert_eq!((row2(at("sand"))[2], row2(at("sand"))[3]), (0, 255), "sand: a beach");
        assert_eq!(row2(at("water"))[2], 1, "water drawn as water: inland");
        assert_eq!(row2(at("sea"))[2], 2, "the sea: oceanic");
    }

    /// A terrain of its own look in the palette (`look_rows`): its base, its layers (as many as
    /// it has, their shapes, sizes on a scale of twos, glow, relief, angle); the engine's
    /// patterns none of it.
    #[test]
    fn the_palette_holds_a_look_of_its_own() {
        let mut content = Content::default();
        let look = content::Look {
            scale: 4.0,
            glow: 2.0,
            angle: 90.0,
            layers: vec![
                content::Layer { shape: "cracks".into(), color: "#ff8000".into(), scale: 0.5, amount: 1.0, glow: 4.0, relief: -1.0, ..Default::default() },
                content::Layer { shape: "dots".into(), color: "#000000".into(), scale: 2.0, angle: 180.0, ..Default::default() },
            ],
            ..Default::default()
        };
        content.terrains.put(content::Terrain { id: "grass".into(), pattern: "grass".into(), color: "#808080".into(), ..Default::default() }, content::Space::Content);
        content.terrains.put(content::Terrain { id: "lava".into(), pattern: "custom".into(), color: "#ff4000".into(), look, ..Default::default() }, content::Space::Content);
        let (palette, width) = palette(&content);
        assert_eq!(palette.len(), PALETTE_ROWS * width as usize * 4, "{PALETTE_ROWS} rows");
        let texel = |row: usize, t: usize| &palette[(row * width as usize + t) * 4..(row * width as usize + t) * 4 + 4];
        let (grass, lava) = (terrain_index(&content, "grass") as usize, terrain_index(&content, "lava") as usize);
        assert_eq!(texel(2, lava)[0], 9, "drawn by its look");
        assert!((4..PALETTE_ROWS).all(|row| texel(row, grass) == [0; 4]), "the engine's pattern: none of it");
        // its base: size 4 cells (2 on a scale of twos from -6 to 5), its glow, its way a quarter round
        let size = |b: u8| 2f64.powf(b as f64 / 255.0 * 11.0 - 6.0);
        assert!((size(texel(4, lava)[0]) - 4.0).abs() < 0.2, "{}", size(texel(4, lava)[0]));
        assert_eq!((texel(5, lava)[1], texel(6, lava)[0], texel(6, lava)[1]), (128, 64, 2), "glow 2 of 4, 90 degrees, two layers");
        // its layers: cracks then dots, their sizes, glow and relief
        assert_eq!((texel(7, lava), texel(8, lava)[0], texel(8, lava)[2]), (&[255, 128, 0, 255][..], 3, 255), "cracks: orange, glowing all it can, as wide as they go");
        assert!((size(texel(8, lava)[1]) - 0.5).abs() < 0.03 && texel(9, lava)[2] == 0, "half a cell, sunk all it can");
        assert_eq!((texel(11, lava)[0], texel(12, lava)[3]), (4, 128), "dots, half way round");
        assert!((size(texel(11, lava)[1]) - 2.0).abs() < 0.1);
        assert!((13..PALETTE_ROWS).all(|row| texel(row, lava) == [0; 4]), "none past its layers");
    }
}

#[cfg(test)]
mod growth_tests {
    use content::{Content, Grower, Growth, Part, Prop, Space, Terrain};

    use super::*;

    /// Grass and tall grass, the tall growing two grass props (a tuft three times as often as
    /// clover), and the props themselves (stand-ins).
    fn meadow(growth: Growth) -> Content {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        c.terrains.put(Terrain { id: "tall".into(), pattern: "tall".into(), walk: "walk".into(), color: "#3f9a3e".into(), color2: "#2e7430".into(), growth, ..Default::default() }, Space::Content);
        for id in ["tuft", "clover"] {
            let parts = vec![Part { shape: "cone".into(), size: [0.2, 0.4, 0.2], color: "#4a8a3a".into(), ..Default::default() }];
            c.props.put(Prop { id: id.into(), name: id.into(), category: "grass".into(), footprint: [1, 1], height: 0.4, parts, ..Default::default() }, Space::Content);
        }
        c
    }

    fn grows(density: f64, patchy: f64) -> Growth {
        Growth { props: vec![Grower { prop: "tuft".into(), weight: 3.0 }, Grower { prop: "clover".into(), weight: 1.0 }], density, scale: [0.5, 1.5], patchy, turn: true, tiled: false, ..Default::default() }
    }

    /// Tall ground growing grass made to fill its cells, tiled (`props`: by their weights): one
    /// a cell ("sod"), one over 2 x 2 cells ("mat"), one over 1 x 2 ("strip").
    fn tiles(props: &[(&str, f64)]) -> Content {
        let growth = Growth { props: props.iter().map(|&(p, weight)| Grower { prop: p.into(), weight }).collect(), tiled: true, ..Default::default() };
        let mut c = meadow(growth);
        for (id, footprint) in [("sod", [1, 1]), ("mat", [2, 2]), ("strip", [1, 2])] {
            c.props.put(Prop { id: id.into(), name: id.into(), category: "grass".into(), footprint, height: 0.6, ..Default::default() }, Space::Content);
        }
        c
    }

    /// The cells each tuft lies over (its prop's footprint round its foot), and how many lie
    /// over each.
    fn covered(tufts: &[Tuft], c: &Content) -> HashMap<(i32, i32), usize> {
        let mut out = HashMap::new();
        for t in tufts {
            let f = c.props.get(&t.prop).unwrap().footprint.map(|n| n as i32);
            let (x0, z0) = ((t.at.x - f[0] as f32 / 2.0).round() as i32, (t.at.z - f[1] as f32 / 2.0).round() as i32);
            for x in x0..x0 + f[0] {
                for z in z0..z0 + f[1] {
                    *out.entry((x, z)).or_default() += 1;
                }
            }
        }
        out
    }

    /// 10 x 10 of tall grass on level 0 but a column of short grass (x 0), and a plateau a
    /// level up north of z 3 (its rim bevelled, its corners cut).
    fn field() -> WorldMap {
        let mut map = WorldMap::new("field", "Field", 10, 10, "tall");
        let grass = map.terrain_index("grass");
        for z in 0..10 {
            map.terrain[z * 10] = grass;
            for x in 0..10 {
                if z < 3 && (2..8).contains(&x) {
                    map.level[z * 10 + x] = 1;
                }
            }
        }
        map
    }

    #[test]
    fn grass_props_grow_through_tall_ground_in_place_of_the_blades() {
        let content = meadow(grows(8.0, 0.0));
        let map = field();
        let (_, _, blades, tufts) = ground_region_grown(&map, &content, 2.0, whole(&map), &Alone, &|_| 0);
        assert!(blades.vertices.is_empty(), "the engine's blades no longer, where grass props grow");
        // eight to a cell (fewer where a corner is cut away), each in its cell, on its ground
        let tall_cells = 90;
        assert!(tufts.len() <= tall_cells * 8 && tufts.len() >= tall_cells * 8 - 40, "{}", tufts.len());
        for t in &tufts {
            let (cx, cz) = (t.at.x.floor() as i32, t.at.z.floor() as i32);
            assert!(cx >= 1, "none on the short grass: {t:?}");
            let level = map.level_at(cx, cz).unwrap() as f32 * 2.0;
            assert!((t.at.y - level).abs() <= CHAMFER + 1e-4, "on its cell's ground: {t:?}");
            assert!((0.5..=1.5).contains(&t.scale) && (0.0..360.0).contains(&t.turn), "{t:?}");
        }
        // picked by their weights: about three tufts to a clover
        let n = tufts.iter().filter(|t| t.prop == "tuft").count() as f32 / tufts.len() as f32;
        assert!((n - 0.75).abs() < 0.06, "{n}");
        // the same every time
        assert_eq!(ground_region_grown(&map, &content, 2.0, whole(&map), &Alone, &|_| 0).3, tufts);
        // a tall terrain growing nothing: the blades, and no props
        let plain = meadow(Growth::default());
        let (_, _, blades, none) = ground_region_grown(&field(), &plain, 2.0, whole(&map), &Alone, &|_| 0);
        assert!(!blades.vertices.is_empty() && none.is_empty());
    }

    #[test]
    fn patchy_ground_thins_out_in_places() {
        // 30 x 30 of tall grass, eight to a cell: as thick everywhere, or thinning in patches
        let count = |patchy: f64| {
            let c = meadow(grows(8.0, patchy));
            let map = WorldMap::new("wide", "Wide", 30, 30, "tall");
            let tufts = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &|_| 0).3;
            let mut by: HashMap<(i32, i32), usize> = HashMap::new();
            for t in &tufts {
                *by.entry((t.at.x.floor() as i32, t.at.z.floor() as i32)).or_default() += 1;
            }
            let cells: Vec<usize> = (0..30).flat_map(|x| (0..30).map(move |z| (x, z))).map(|c| by.get(&c).copied().unwrap_or(0)).collect();
            (tufts.len(), *cells.iter().min().unwrap(), *cells.iter().max().unwrap())
        };
        let ((all, least, most), (thinned, bare, thickest)) = (count(0.0), count(1.0));
        assert_eq!((least, most), (8, 8), "as thick everywhere");
        assert!(thinned < all * 7 / 10 && bare == 0 && thickest == 8, "{thinned} of {all}, the barest cell {bare}, the thickest {thickest}");
        // half as patchy: thinner in places, bare nowhere
        let (half, least_half, _) = count(0.5);
        assert!(half > thinned && half < all && least_half >= 4, "{half}, the barest {least_half}");
    }

    #[test]
    fn grass_made_to_fill_its_cells_tiles_them_each_once_lined_up() {
        // one a cell: on each cell's middle, quarter turns, as big as made
        let c = tiles(&[("sod", 1.0)]);
        let map = WorldMap::new("wide", "Wide", 8, 8, "tall");
        let tufts = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &|_| 0).3;
        assert_eq!(tufts.len(), 64);
        for t in &tufts {
            let middle = (t.at.x - t.at.x.floor() - 0.5).abs() < 1e-5 && (t.at.z - t.at.z.floor() - 0.5).abs() < 1e-5;
            assert!(middle && [0.0, 90.0, 180.0, 270.0].contains(&t.turn) && t.scale == 1.0, "{t:?}");
            assert!(t.at.y <= 1e-5 && t.at.y >= -CHAMFER - 1e-4, "on its ground: {t:?}");
        }
        let inside: Vec<&Tuft> = tufts.iter().filter(|t| (2.0..6.0).contains(&t.at.x) && (2.0..6.0).contains(&t.at.z)).collect();
        assert!(inside.iter().all(|t| t.at.y.abs() < 1e-5), "level ground: on it");
        assert!(tufts.iter().any(|t| t.turn != tufts[0].turn), "each turned its own way");
        // over 2 x 2: one to each block of four, on the corner they share
        let c = tiles(&[("mat", 1.0)]);
        let tufts = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &|_| 0).3;
        assert_eq!(tufts.len(), 16);
        assert!(tufts.iter().all(|t| t.at.x as i32 % 2 == 1 && t.at.z as i32 % 2 == 1 && t.at.x.fract() == 0.0), "lined up");
        assert!(covered(&tufts, &c).values().all(|&n| n == 1) && covered(&tufts, &c).len() == 64);
        // the three, picked by weight a block at a time, and a column of short grass (x 3)
        // breaking the copies over it: every tall cell under one exactly (a cell-sized one where
        // a bigger one breaks), the short grass under none
        let c = tiles(&[("sod", 1.0), ("mat", 1.0), ("strip", 1.0)]);
        let mut map = WorldMap::new("wide", "Wide", 16, 16, "tall");
        let grass = map.terrain_index("grass");
        for z in 0..16 {
            map.terrain[z * 16 + 3] = grass;
        }
        let tufts = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &|_| 0).3;
        let cov = covered(&tufts, &c);
        for x in 0..16 {
            for z in 0..16 {
                assert_eq!(cov.get(&(x, z)).copied().unwrap_or(0), usize::from(x != 3), "{x}, {z}");
            }
        }
        for p in ["sod", "mat", "strip"] {
            assert!(tufts.iter().any(|t| t.prop == p), "{p} grows");
        }
        // longer than wide: half turns only, so it still lies over its cells
        assert!(tufts.iter().filter(|t| t.prop == "strip").all(|t| t.turn == 0.0 || t.turn == 180.0));
        // the same every time
        assert_eq!(ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &|_| 0).3, tufts);
    }

    #[test]
    fn grass_too_heavy_to_grow_leaves_the_engine_s_blades() {
        // over 2 x 2 at 4,400 vertices: 1,100 a cell, more than the most: the blades, no props
        let c = tiles(&[("mat", 1.0)]);
        let map = WorldMap::new("wide", "Wide", 8, 8, "tall");
        let heavy = |p: &Prop| if p.id == "mat" { 4_400 } else { 10 };
        let (_, _, blades, tufts) = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &heavy);
        assert!(tufts.is_empty() && !blades.vertices.is_empty());
        // at 4,000: 1,000 a cell, light enough
        let (_, _, blades, tufts) = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &|p| if p.id == "mat" { 4_000 } else { 10 });
        assert!(tufts.len() == 16 && blades.vertices.is_empty());
        // with a light one too: only that one grows, a cell at a time
        let c = tiles(&[("mat", 1.0), ("sod", 1.0)]);
        let tufts = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &heavy).3;
        assert!(tufts.len() == 64 && tufts.iter().all(|t| t.prop == "sod"));
        // scattered four to a cell, a 300-vertex tuft costs 1,200 a cell: too heavy too
        let content = meadow(grows(4.0, 0.0));
        assert_eq!(grown_cost(&grows(4.0, 0.0), content.props.get("tuft").unwrap(), 300), 1_200);
        let (_, _, blades, tufts) = ground_region_grown(&field(), &content, 2.0, whole(&field()), &Alone, &|_| 300);
        assert!(tufts.is_empty() && !blades.vertices.is_empty());
        // and the weight read from a prop: its stand-in's until its model comes
        let tuft = content.props.get("tuft").unwrap();
        assert_eq!(prop_vertices(tuft, &Models::new()), prop_model(tuft).vertices.len());
    }

    #[test]
    fn tiles_lie_on_one_level_never_on_a_ramp_down_a_rim_never_over_it() {
        // the field (a plateau a level up north of z 3, short grass along x 0) and a ramp's cell
        // at 8, 8
        let c = tiles(&[("mat", 1.0), ("sod", 1.0)]);
        let mut map = field();
        map.ramps.push(content::Ramp { at: [8, 8], size: [1, 1], up: "e".into(), ..Default::default() });
        let (_, _, blades, tufts) = ground_region_grown(&map, &c, 2.0, whole(&map), &Alone, &|_| 0);
        let cov = covered(&tufts, &c);
        assert!(cov.values().all(|&n| n == 1), "no cell under two");
        assert!(!cov.contains_key(&(8, 8)) && !blades.vertices.is_empty(), "the ramp's cell: the blades");
        for t in &tufts {
            let f = c.props.get(&t.prop).unwrap().footprint.map(|n| n as i32);
            let (x0, z0) = ((t.at.x - f[0] as f32 / 2.0).round() as i32, (t.at.z - f[1] as f32 / 2.0).round() as i32);
            let level = map.level_at(x0, z0).unwrap();
            assert!((x0..x0 + f[0]).all(|x| (z0..z0 + f[1]).all(|z| map.level_at(x, z) == Some(level))), "on one level: {t:?}");
            let top = level as f32 * 2.0;
            assert!(t.at.y <= top + 1e-5 && t.at.y >= top - CHAMFER - 1e-4, "on its ground: {t:?}");
        }
        // along the plateau's rim (z 2, its edge to the south): down its bevel
        let rim: Vec<&Tuft> = tufts.iter().filter(|t| cov_of(t, &c).iter().any(|&(x, z)| z == 2 && (3..7).contains(&x))).collect();
        assert!(!rim.is_empty() && rim.iter().all(|t| t.at.y < 2.0 - 1e-3), "{rim:?}");
    }

    /// The cells a tuft lies over.
    fn cov_of(t: &Tuft, c: &Content) -> Vec<(i32, i32)> {
        covered(std::slice::from_ref(t), c).into_keys().collect()
    }

    #[test]
    fn grown_props_stand_where_their_tufts_are() {
        let content = meadow(grows(2.0, 0.0));
        let map = field();
        let tufts = ground_region_grown(&map, &content, 2.0, whole(&map), &Alone, &|_| 0).3;
        let scene = grown(&tufts, &content, &Models::new());
        let each = prop_model(content.props.get("tuft").unwrap()).vertices.len();
        assert_eq!(scene.plain.vertices.len(), tufts.len() * each, "each tuft its prop's stand-in");
        // the first tuft's model stands on its foot
        let lowest = scene.plain.vertices[..each].iter().map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        assert!((lowest - tufts[0].at.y).abs() < 0.05, "{lowest} {:?}", tufts[0]);
        // a prop not there any more: left out
        let gone = vec![Tuft { prop: "nothing".into(), ..tufts[0].clone() }];
        assert!(grown(&gone, &content, &Models::new()).is_empty());
    }

    /// The field, its tall grass growing a meadow (a blade, a flower, a grass prop's model) and
    /// its short grass a lawn of its own.
    fn meadows() -> Content {
        let mut c = meadow(Growth { meadow: content::Meadow { patchy: 0.0, plants: vec![content::Plant::default(), content::Plant { shape: "flower".into(), weight: 0.2, ..Default::default() }, content::Plant { shape: "model".into(), prop: "clover".into(), weight: 0.1, ..Default::default() }], ..Default::default() }, ..Default::default() });
        let lawn = content::Meadow { density: 16.0, patchy: 0.0, plants: vec![content::Plant { height: [0.08, 0.15], ..Default::default() }], ..Default::default() };
        c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), growth: Growth { meadow: lawn, ..Default::default() }, ..Default::default() }, Space::Content);
        c
    }

    #[test]
    fn meadows_grow_their_blades_in_place_of_the_tufts_never_under_a_building_or_a_floor() {
        let content = meadows();
        let mut map = field();
        let g = ground_region_all(&map, &content, 2.0, whole(&map), &Alone, &|_| 0);
        assert!(g.grass.vertices.is_empty(), "no tufts of the engine's own where a meadow grows");
        let kinds = crate::meadow::Kinds::of(&content);
        let (lawn, tall) = (kinds.first("grass").unwrap(), kinds.first("tall").unwrap());
        // each kind on its own ground, as thick as it says, on the ground's top
        let on = |k: u32| g.blades.iter().filter(|b| b.kind == k).count();
        let grass = map.terrain_index("grass");
        for b in &g.blades {
            let (x, z) = (b.at.x.floor() as usize, b.at.z.floor() as usize);
            assert_eq!(map.terrain[z * 10 + x] == grass, b.kind == lawn, "{b:?}");
            let top = if z < 3 && (2..8).contains(&x) { 2.0 } else { 0.0 };
            assert!((b.at.y - top).abs() <= 0.25, "on its ground (down a rim's bevel, up a cliff's foot): {b:?}");
        }
        assert!((on(lawn) as f32 / 10.0 - 16.0).abs() < 2.0, "{} on the lawn", on(lawn));
        assert!(on(tall) > 90 * 30 && on(tall + 1) > 90 * 4, "{} blades, {} flowers", on(tall), on(tall + 1));
        assert!(g.tufts.iter().all(|t| t.prop == "clover" && t.far) && g.tufts.len() > 90, "{} clover", g.tufts.len());
        // a building on the field and a floor laid out of doors: nothing grows on their cells
        map.buildings.push(content::Building { id: "hut".into(), at: [4, 5], cells: vec!["##".into(), "##".into()], ..Default::default() });
        map.floors.push(content::CellTile { cell: [0, 8], tile: "planks".into(), ..Default::default() });
        let g = ground_region_all(&map, &content, 2.0, whole(&map), &Alone, &|_| 0);
        let cell = |b: &crate::meadow::Blade| (b.at.x.floor() as i32, b.at.z.floor() as i32);
        assert!(g.blades.iter().all(|b| !matches!(cell(b), (4..=5, 5..=6) | (0, 8))), "none under the hut or on the planks");
        assert!(g.tufts.iter().all(|t| !matches!((t.at.x.floor() as i32, t.at.z.floor() as i32), (4..=5, 5..=6))));
        // the same every time
        assert_eq!(ground_region_all(&map, &content, 2.0, whole(&map), &Alone, &|_| 0).blades, g.blades);
    }
}

#[cfg(test)]
mod jump_tests {
    use content::{Content, Jump, Space, Terrain};

    use super::*;

    /// A field on level 1 (2 high) with a pit a level down at 3, 3 (the cell a jump goes over).
    fn pit() -> (WorldMap, Content) {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        let mut map = WorldMap::new("pit", "Pit", 8, 8, "grass");
        map.level.iter_mut().for_each(|l| *l = 1);
        map.level[3 * 8 + 3] = 0;
        (map, c)
    }

    fn tops(map: &WorldMap, c: &Content) -> Mesh {
        ground_region(map, c, 2.0, whole(map), &Alone).0
    }

    /// The little ramp's vertices: the ones `with` has that `plain` hasn't (pushed one after
    /// another where the cell's own go).
    fn added(plain: &Mesh, with: &Mesh) -> Vec<Vertex> {
        let n = with.vertices.len() - plain.vertices.len();
        let k = plain.vertices.iter().zip(&with.vertices).position(|(a, b)| a.pos != b.pos).unwrap_or(plain.vertices.len());
        with.vertices[k..k + n].to_vec()
    }

    /// The highest points of the ground: the little ramps' tops where their lips' bevels start.
    fn crests(map: &WorldMap, c: &Content) -> Vec<Vec3> {
        tops(map, c).vertices.iter().map(|v| Vec3::from(v.pos)).filter(|p| p.y > 2.0 + KICK_RISE).collect()
    }

    #[test]
    fn a_jump_s_ends_have_little_ramps_poking_out_towards_each_other() {
        let (mut map, c) = pit();
        let plain = tops(&map, &c).vertices.len();
        assert!(crests(&map, &c).is_empty(), "nothing rises above the ground without a jump");
        // over the pit from 2, 3 to 4, 3: a little ramp at each end's edge, highest just past
        // its own cell's edge over the pit, as wide as its top there
        map.jumps.push(Jump { from: [2, 3], to: [4, 3], one_way: true });
        let one = tops(&map, &c).vertices.len() - plain;
        map.jumps[0].one_way = false;
        assert_eq!(tops(&map, &c).vertices.len() - plain, 2 * one, "one at each end");
        let crest = KICK_OUT - KICK_BEVEL;
        let on = |p: &Vec3, x: f32| (p.x - x).abs() < 1e-4 && (p.z - 3.5).abs() <= KICK_HALF + 1e-4;
        let both = crests(&map, &c);
        assert!(both.iter().all(|p| on(p, 3.0 + crest) || on(p, 4.0 - crest)), "{both:?}");
        assert!(both.iter().any(|p| on(p, 3.0 + crest)) && both.iter().any(|p| on(p, 4.0 - crest)), "{both:?}");
        // one way: at the end it's jumped from only
        map.jumps[0].one_way = true;
        assert!(crests(&map, &c).iter().all(|p| on(p, 3.0 + crest)));
        // along z, the other way round: past the north edge of 3, 4
        map.jumps[0] = Jump { from: [3, 4], to: [3, 2], one_way: true };
        let north = crests(&map, &c);
        assert!(!north.is_empty() && north.iter().all(|p| (p.z - (4.0 - crest)).abs() < 1e-4 && (p.x - 3.5).abs() <= KICK_HALF + 1e-4), "{north:?}");
    }

    #[test]
    fn a_little_ramp_is_its_cell_s_ground_bevelled_as_its_edges_are() {
        let (mut map, c) = pit();
        let plain = tops(&map, &c);
        map.jumps.push(Jump { from: [2, 3], to: [4, 3], one_way: true });
        let ramp = added(&plain, &tops(&map, &c));
        let at = |v: &Vertex| Vec3::from(v.pos);
        let normal = |v: &Vertex| Vec3::from(v.normal);
        let crest = KICK_OUT - KICK_BEVEL;
        // its cell's ground (the terrain of the cell whose middle its uv is), its top and its
        // bevel no wider than they are
        assert!(ramp.iter().all(|v| v.uv == [2.5, 3.5] && (at(v).z - 3.5).abs() <= KICK_HALF + KICK_BEVEL + 1e-4));
        // the cell's top there (bevelled down to the pit east of it), and what the ramp's
        // bevels come down to: it, or a little below the level where it falls away
        let drop = |p: Vec3| (CHAMFER - (1.0 - (p.x - 2.0).clamp(0.0, 1.0))).clamp(0.0, CHAMFER);
        let bed = |p: Vec3| (2.0 - drop(p)).max(2.0 - KICK_DIP);
        let faces_up: Vec<&Vertex> = ramp.iter().filter(|v| v.normal[1] > 0.3).collect();
        // flush with the top at its back; never below its bed
        let back: Vec<&&Vertex> = faces_up.iter().filter(|v| (at(v).x - (3.0 - KICK_BACK)).abs() < 1e-4).collect();
        assert!(!back.is_empty() && back.iter().all(|v| (at(v).y - 2.004).abs() < 1e-4));
        assert!(faces_up.iter().all(|v| at(v).y >= bed(at(v)) + 0.004 - 1e-4));
        // its top: one slope up to where its lip's bevel starts, all of it the terrain
        let slope = Vec3::new(-KICK_RISE, KICK_BACK + crest, 0.0).normalize();
        let top: Vec<&&Vertex> = faces_up.iter().filter(|v| normal(v).distance(slope) < 1e-3).collect();
        assert!(top.len() > 20 && top.iter().all(|v| v.color[3] == 0.0), "{}", top.len());
        assert!(top.iter().any(|v| (at(v).y - (2.004 + KICK_RISE)).abs() < 1e-4 && (at(v).x - (3.0 + crest)).abs() < 1e-4));
        // its lip and its sides bevelled at 45 degrees, as the cell's edges are
        let lip = Vec3::new(1.0, 1.0, 0.0).normalize();
        assert!(faces_up.iter().any(|v| normal(v).distance(lip) < 1e-3), "its lip's bevel");
        let sides = faces_up.iter().filter(|v| v.normal[2].abs() > 0.5 && (v.normal[2].abs() - v.normal[1]).abs() < 1e-3);
        assert!(sides.count() > 0, "its sides' bevels");
        // on the ground, the ground's paint (on the level, the terrain); at its bevel's foot past
        // the edge (the ground far below), all rock, as at a cell's bevel's foot
        assert!(faces_up.iter().filter(|v| drop(at(v)) == 0.0 && (at(v).y - 2.004).abs() < 1e-4).all(|v| v.color[3] == 0.0));
        let lip_foot: Vec<&&Vertex> = faces_up.iter().filter(|v| at(v).x > 3.0 && (at(v).y - (2.004 + KICK_RISE - KICK_BEVEL)).abs() < 1e-4).collect();
        assert!(!lip_foot.is_empty() && lip_foot.iter().all(|v| v.color[3] > 0.999), "{:?}", lip_foot.iter().map(|v| v.color[3]).collect::<Vec<_>>());
        // below its bevel, straight down as a cliff goes: its lip's end facing the other end,
        // down past the cell's bevel's foot, its sides, and under it past the edge
        let foot = 2.0 - CHAMFER - 0.1;
        let front: Vec<&Vertex> = ramp.iter().filter(|v| v.normal == [1.0, 0.0, 0.0]).collect();
        assert!(!front.is_empty() && front.iter().all(|v| (at(v).x - (3.0 + KICK_OUT)).abs() < 1e-4));
        assert!(front.iter().filter(|v| at(v).y < 2.0 - CHAMFER).all(|v| v.color[3] == 1.0 && (at(v).y - foot).abs() < 1e-4));
        let sides: Vec<&Vertex> = ramp.iter().filter(|v| v.normal[1].abs() < 1e-3 && v.normal[2].abs() > 0.99).collect();
        assert!(sides.iter().any(|v| at(v).y < 2.0 - KICK_DIP) && sides.iter().all(|v| (at(v).z - 3.5).abs() > KICK_HALF + KICK_BEVEL - 1e-4), "its sides");
        let under: Vec<&Vertex> = ramp.iter().filter(|v| v.normal == [0.0, -1.0, 0.0]).collect();
        assert!(under.len() == 6 && under.iter().all(|v| (at(v).y - foot).abs() < 1e-4 && at(v).x >= 3.0 - 1e-4), "{}", under.len());
    }

    /// Columns of ground on -20, -1, 0, the Abyss, 0 and 0, three cells deep: each top on its
    /// level, the faces round the Abyss going down into it and a flat top closing it where they
    /// stop (no floor of its own), and every face going down from its top, never up (the map's
    /// edge under 0 too).
    #[test]
    fn ground_below_0_stands_on_its_level_and_the_abyss_has_no_floor() {
        let lh = 2.0;
        let columns: [Level; 6] = [-20, -1, 0, content::ABYSS, 0, 0];
        let mut map = WorldMap::new("deep", "Deep", 6, 3, "grass");
        for z in 0..3 {
            for (x, &l) in columns.iter().enumerate() {
                map.level[z * 6 + x] = l;
            }
        }
        let (tops, cliffs, _) = ground_region(&map, &Content::default(), lh, whole(&map), &Alone);
        // the tops' points well inside each column (past the bevels), on the middle row
        let inside = |m: &Mesh, x: usize| -> Vec<f32> {
            let (lo, hi) = (x as f32 + CHAMFER - 1e-3, x as f32 + 1.0 - CHAMFER + 1e-3);
            m.vertices.iter().filter(|v| v.pos[0] > lo && v.pos[0] < hi && v.pos[2] > 1.0 + CHAMFER - 1e-3 && v.pos[2] < 2.0 - CHAMFER + 1e-3).map(|v| v.pos[1]).collect()
        };
        for x in [0, 1, 2, 4, 5] {
            let ys = inside(&tops, x);
            let want = columns[x] as f32 * lh;
            assert!(!ys.is_empty() && ys.iter().all(|&y| (y - want).abs() < 1e-4), "column {x} (level {}): {ys:?}", columns[x]);
        }
        // the Abyss: no floor; closed where the faces round it stop (below), one flat quad a
        // cell, facing up, no rock, its corners the cell's, and nothing over it (nothing to
        // shade the floors next to it from the sun)
        let foot = -(20.0 + ABYSS_DEPTH) * lh;
        let over: Vec<&Vertex> = tops.vertices.iter().filter(|v| v.pos[0] > 3.0 - 1e-3 && v.pos[0] < 4.0 + 1e-3 && v.uv[0] == 3.5).collect();
        assert_eq!(over.len(), 3 * 4, "a quad a cell");
        assert!(over.iter().all(|v| (v.pos[1] - foot).abs() < 1e-3 && v.normal == [0.0, 1.0, 0.0] && v.color[3] == 0.0 && (v.pos[0] == 3.0 || v.pos[0] == 4.0)), "{over:?}");
        assert!(!tops.vertices.iter().any(|v| v.pos[0] > 3.0 + 1e-3 && v.pos[0] < 4.0 - 1e-3), "nothing inside it but its corners");
        // the faces either side of it go down ABYSS_DEPTH levels under the lowest ground
        let face = |at: f32, east: bool| -> Vec<f32> { cliffs.vertices.iter().filter(|v| (v.pos[0] - at).abs() < 1e-4 && (v.normal[0] > 0.5) == east && v.normal[0].abs() > 0.5).map(|v| v.pos[1]).collect() };
        for (at, east) in [(3.0, true), (4.0, false)] {
            let ys = face(at, east);
            let low = ys.iter().copied().fold(f32::MAX, f32::min);
            assert!((low + (20.0 + ABYSS_DEPTH) * lh).abs() < 1e-3, "into the Abyss at x {at}: down to {low}");
        }
        // the cliff from 0 down to -1: one level
        let ys = face(2.0, false);
        let (low, high) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
        assert!((low + lh).abs() < 1e-3 && high <= 1e-3 && high > -CHAMFER - 1e-3, "0 down to -1: {low} to {high}");
        // the cliff from -1 down to -20
        let low = face(1.0, false).into_iter().fold(f32::MAX, f32::min);
        assert!((low + 20.0 * lh).abs() < 1e-3, "-1 down to -20: {low}");
        // the map's west edge, on -20: its skirt goes down from there, not up to the old one
        let edge = face(0.0, false);
        assert!(!edge.is_empty() && edge.iter().all(|&y| y <= -20.0 * lh + 1e-3), "{edge:?}");
        assert!(edge.iter().any(|&y| (y - (-20.0 * lh + SKIRT)).abs() < 1e-3));
        // the cells texture holds the levels as signed bytes
        let cells = cells_texture(&map, &Content::default(), &Alone);
        let texel = |x: i32| cells[cell_texel(&map, x, 1).unwrap() * 4 + 1];
        assert_eq!([texel(0), texel(1), texel(2), texel(3)], [(-20i8) as u8, 255, 0, 128]);
        // seen from afar too: the Abyss's corners go down into it, the rest on their levels
        let (far, _) = far_region(&map, &Content::default(), lh, whole(&map));
        assert!(far.vertices.iter().any(|v| v.pos[0] == 0.0 && v.pos[1] == -20.0 * lh));
        assert!(far.vertices.iter().all(|v| v.pos[1] >= -20.0 * lh - ABYSS_DEPTH * lh - 1e-3));
    }

    /// A map on 0 to 2 and the same a level lower: every point of its tops the same, a level
    /// down, and its faces as high (the rock's lumps go by where they are, so not point for
    /// point).
    #[test]
    fn a_map_a_level_lower_is_the_same_ground_a_level_down() {
        let lh = 2.0;
        let rows = ["0000000", "0122100", "0121100", "0111000", "0000000"];
        let mut map = WorldMap::new("t", "t", 7, 5, "grass");
        for (z, row) in rows.iter().enumerate() {
            for (x, c) in row.bytes().enumerate() {
                map.level[z * 7 + x] = (c - b'0') as Level;
            }
        }
        map.ramps.push(content::Ramp { at: [2, 3], size: [2, 1], up: "n".into(), rough: 0.5, seed: 3, floor: None });
        let mut low = map.clone();
        for l in &mut low.level {
            *l -= 1;
        }
        let a = ground_region(&map, &Content::default(), lh, whole(&map), &Alone);
        let b = ground_region(&low, &Content::default(), lh, whole(&low), &Alone);
        assert_eq!((a.0.vertices.len(), a.0.indices.len()), (b.0.vertices.len(), b.0.indices.len()));
        for (u, v) in a.0.vertices.iter().zip(&b.0.vertices) {
            assert!(u.pos[0] == v.pos[0] && u.pos[2] == v.pos[2] && (u.pos[1] - lh - v.pos[1]).abs() < 1e-4, "{:?} and {:?}", u.pos, v.pos);
        }
        let span = |m: &Mesh| m.vertices.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v.pos[1]), hi.max(v.pos[1])));
        let ((alo, ahi), (blo, bhi)) = (span(&a.1), span(&b.1));
        assert!((alo - lh - blo).abs() < 1e-3 && (ahi - lh - bhi).abs() < 0.05, "faces from {alo} to {ahi}, a level lower from {blo} to {bhi}");
    }
}

#[cfg(test)]
mod void_tests {
    use super::*;

    /// High ground at 4 with ground at 1 to its west, and a tunnel 2 levels high dug at 1 into
    /// the cell next to it, (1, 1): its mouth on the west.
    fn tunnel() -> (WorldMap, WorldMap) {
        let mut m = WorldMap::new("t", "Test", 5, 3, "grass");
        for (i, l) in m.level.iter_mut().enumerate() {
            *l = if i % 5 == 0 { 1 } else { 4 };
        }
        let plain = m.clone();
        m.voids.push(content::Void { at: [1, 1], from: 1, to: 3 });
        (m, plain)
    }

    #[test]
    fn a_void_has_a_floor_a_ceiling_walls_and_a_mouth() {
        let (m, plain) = tunnel();
        let (tops, cliffs, _) = ground_region(&m, &Content::default(), 1.0, whole(&m), &Alone);
        let inside = |v: &Vertex, lo: f32, hi: f32| (1.0..=2.0).contains(&v.pos[0]) && (1.0..=2.0).contains(&v.pos[2]) && (lo..=hi).contains(&v.pos[1]);
        let facing = |v: &Vertex, n: [f32; 3]| Vec3::from(v.normal).distance(Vec3::from(n)) < 1e-4;
        // its floor at 1 facing up, its ceiling at 3 facing down
        assert_eq!(cliffs.vertices.iter().filter(|v| facing(v, [0.0, 1.0, 0.0]) && inside(v, 1.0, 1.0)).count(), 4);
        assert_eq!(cliffs.vertices.iter().filter(|v| facing(v, [0.0, -1.0, 0.0]) && inside(v, 3.0, 3.0)).count(), 4);
        // walls into it on its north, south and east, the whole way up
        for (n, (axis, at)) in [([0.0, 0.0, 1.0], (2, 1.0)), ([0.0, 0.0, -1.0], (2, 2.0)), ([-1.0, 0.0, 0.0], (0, 2.0))] {
            let ys: Vec<f32> = cliffs.vertices.iter().filter(|v| facing(v, n) && (v.pos[axis] - at).abs() < 1e-4 && inside(v, 1.0, 3.0)).map(|v| v.pos[1]).collect();
            assert!(ys.iter().any(|&y| y < 1.01) && ys.iter().any(|&y| y > 2.99), "{n:?}: {ys:?}");
        }
        // on the west, its mouth: no wall into it but the lip up to the ground outside's rim
        // (raised a bevel at the cliff's foot), and the cliff above it open from 1 to 3
        assert!(cliffs.vertices.iter().filter(|v| facing(v, [1.0, 0.0, 0.0]) && inside(v, 1.0, 3.0)).all(|v| v.pos[1] <= 1.0 + CHAMFER + 1e-4));
        let west = |v: &&Vertex| facing(v, [-1.0, 0.0, 0.0]) && v.pos[2] > 1.01 && v.pos[2] < 1.99 && v.pos[0] < 1.0 + RELIEF;
        assert!(!cliffs.vertices.iter().filter(west).any(|v| v.pos[1] > 1.0 + CHAMFER + 1e-3 && v.pos[1] < 3.0 - 1e-3), "the cliff face over the mouth");
        assert!(cliffs.vertices.iter().filter(west).any(|v| v.pos[1] > 3.5), "the cliff face above the mouth");
        // its top as it was, and a map with no voids drawn as it always was (no lids, no walls)
        let (plain_tops, plain_cliffs, _) = ground_region(&plain, &Content::default(), 1.0, whole(&plain), &Alone);
        assert_eq!(tops.vertices.iter().map(|v| v.pos).collect::<Vec<_>>(), plain_tops.vertices.iter().map(|v| v.pos).collect::<Vec<_>>());
        assert!(!plain_cliffs.vertices.iter().any(|v| v.normal[1].abs() > 0.5));
        assert!(cliffs.vertices.len() > plain_cliffs.vertices.len());
    }

    #[test]
    fn voids_side_by_side_open_onto_each_other() {
        let (mut m, _) = tunnel();
        // the tunnel on east, a level higher in its next cell: between them only the slabs one
        // has and the other hasn't
        m.voids.push(content::Void { at: [2, 1], from: 2, to: 4 });
        let i = m.index(2, 1).unwrap();
        m.level[i] = 5;
        m.normalize_voids();
        let (_, cliffs, _) = ground_region(&m, &Content::default(), 1.0, whole(&m), &Alone);
        // (under 4: above it, the cliff from (2, 1)'s top down to (1, 1)'s)
        let on_seam = |v: &&Vertex| (v.pos[0] - 2.0).abs() < 1e-4 && v.pos[2] > 1.01 && v.pos[2] < 1.99 && v.pos[1] < 4.01 && v.normal[1].abs() < 0.5;
        let ys = |nx: f32| cliffs.vertices.iter().filter(on_seam).filter(|v| (v.normal[0] - nx).abs() < 1e-4).map(|v| v.pos[1]).fold((f32::MAX, f32::MIN), |(lo, hi), y| (lo.min(y), hi.max(y)));
        // (1, 1)'s wall facing west into it, from 1 to 2 (under (2, 1)'s floor); (2, 1)'s wall
        // facing east into its own, from 3 to 4 (over (1, 1)'s ceiling); nothing from 2 to 3
        assert_eq!(ys(-1.0), (1.0, 2.0));
        assert_eq!(ys(1.0), (3.0, 4.0));
    }
}

#[cfg(test)]
mod water_tests {
    use content::{Content, Space, Terrain};

    use super::*;

    const LH: f32 = 2.0;

    fn content() -> Content {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        c.terrains.put(Terrain { id: "pond".into(), pattern: "water".into(), walk: "water".into(), ..Default::default() }, Space::Content);
        c
    }

    /// Paints cells as pond water on `level`.
    fn paint(map: &mut WorldMap, cells: impl IntoIterator<Item = (i32, i32)>, level: Level) {
        let t = map.terrain_index("pond");
        for (x, z) in cells {
            let i = map.index(x, z).unwrap();
            map.terrain[i] = t;
            map.level[i] = level;
        }
    }

    fn grown(map: &WorldMap, c: &Content) -> Grown {
        ground_region_all(map, c, LH, whole(map), &Alone, &|_| 0)
    }

    /// The height of a mesh's triangles over a point (the highest), if any lies over it.
    fn over(m: &Mesh, px: f32, pz: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for t in m.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(m.vertices[i as usize].pos));
            let d = (b.z - c.z) * (a.x - c.x) + (c.x - b.x) * (a.z - c.z);
            if d.abs() < 1e-9 {
                continue;
            }
            let l1 = ((b.z - c.z) * (px - c.x) + (c.x - b.x) * (pz - c.z)) / d;
            let l2 = ((c.z - a.z) * (px - c.x) + (a.x - c.x) * (pz - c.z)) / d;
            let l3 = 1.0 - l1 - l2;
            if l1 >= -1e-5 && l2 >= -1e-5 && l3 >= -1e-5 {
                let y = l1 * a.y + l2 * b.y + l3 * c.y;
                best = Some(best.map_or(y, |o: f32| o.max(y)));
            }
        }
        best
    }

    /// A field at 0 with the sea to the west (-2, the Abyss in it), a pond at 0 with a deeper
    /// cell at -1, and a hill at 2 to the east with a pond on it.
    fn coast() -> (WorldMap, Content) {
        let c = content();
        let mut map = WorldMap::new("coast", "Coast", 12, 6, "grass");
        for z in 0..6 {
            map.set_level(0, z, -2);
            map.set_level(1, z, -2);
        }
        map.set_level(0, 2, content::ABYSS);
        paint(&mut map, [(4, 1), (5, 1), (4, 2)], 0);
        paint(&mut map, [(5, 2)], -1);
        for z in 0..6 {
            for x in 8..12 {
                map.set_level(x, z, 2);
            }
        }
        paint(&mut map, [(9, 2), (10, 2)], 2);
        (map, c)
    }

    #[test]
    fn the_water_lies_over_the_sea_and_the_water_cells_and_never_over_dry_land() {
        let (map, c) = coast();
        let g = grown(&map, &c);
        let s = map.water_surfaces(&c);
        for z in 0..6 {
            for x in 0..12 {
                let want = s[map.index(x, z).unwrap()].map(|l| l as f32 * LH);
                assert_eq!(over(&g.water, x as f32 + 0.5, z as f32 + 0.5), want, "the water over {x}, {z}");
            }
        }
        assert_eq!(over(&g.water, 0.5, 2.5), Some(0.0), "over the Abyss too");
        assert_eq!(over(&g.water, 9.5, 2.5), Some(2.0 * LH), "the hill's pond on its own level");
        assert_eq!(over(&g.water, 3.5, 3.5), None, "the field");
        // all of it flat, facing up
        assert!(g.water.vertices.iter().all(|v| v.normal == [0.0, 1.0, 0.0]));
        // a map with no water has none
        let dry = WorldMap::new("dry", "Dry", 4, 4, "grass");
        assert!(grown(&dry, &c).water.indices.is_empty());
    }

    #[test]
    fn a_water_cell_at_its_surface_has_its_floor_a_hair_under_it_and_a_deeper_one_keeps_its_floor() {
        let (map, c) = coast();
        let g = grown(&map, &c);
        let own = |x: i32, z: i32| g.tops.vertices.iter().any(|v| v.uv == [x as f32 + 0.5, z as f32 + 0.5]);
        assert!(own(4, 1) && own(5, 1) && own(9, 2), "a floor under the surface");
        assert_eq!(over(&g.tops, 4.5, 1.5), Some(-BED_SINK), "a hair under it");
        assert_eq!(over(&g.tops, 9.5, 2.5), Some(2.0 * LH - BED_SINK), "the hill's pond's too");
        assert!(own(5, 2) && own(1, 1) && own(3, 3), "a floor under the water, the land");
        assert_eq!(over(&g.tops, 5.5, 2.5), Some(-LH), "its floor a level down");
    }

    #[test]
    fn the_water_meets_the_shore_with_no_ground_under_it_showing() {
        let (map, c) = coast();
        let g = grown(&map, &c);
        // wherever the ground is under the water's level, the water is over it (the sea's
        // shore's bevel too, the pond's deeper cell); not the land's bevel down at the map's
        // edge, dry
        let mut checked = 0;
        for i in 0..160 {
            for k in 0..120 {
                let (px, pz) = (0.013 + i as f32 * 0.05, 0.017 + k as f32 * 0.05);
                if (pz < CHAMFER || pz > 6.0 - CHAMFER) && px > 2.0 {
                    continue;
                }
                if let Some(top) = over(&g.tops, px, pz).filter(|&t| t < -1e-4) {
                    checked += 1;
                    assert_eq!(over(&g.water, px, pz), Some(0.0), "ground at {top} under the sea at {px}, {pz}");
                }
            }
        }
        assert!(checked > 1000, "{checked}");
        // the hill's pond, reaching the map's edge: flat to it where the next map's water goes
        // on, bevelled down it as the hill is where no map is
        let mut hill = map.clone();
        paint(&mut hill, [(11, 2)], 2);
        struct Sea;
        impl Beyond for Sea {
            fn level(&self, x: i32, _: i32) -> Option<Level> {
                (x >= 12).then_some(2)
            }
            fn terrain(&self, x: i32, _: i32) -> Option<u8> {
                (x >= 12).then_some(1)
            }
        }
        let edge = |beyond: &dyn Beyond| -> Vec<f32> {
            let g = ground_region_all(&hill, &c, LH, whole(&hill), beyond, &|_| 0);
            g.water.vertices.iter().filter(|v| (v.pos[0] - 12.0).abs() < 1e-4).map(|v| v.pos[1]).collect()
        };
        let next = edge(&Sea);
        assert!(!next.is_empty() && next.iter().all(|&y| y == 2.0 * LH), "{next:?}");
        let alone = edge(&Alone);
        assert!(!alone.is_empty() && alone.iter().all(|&y| (y - (2.0 * LH - CHAMFER)).abs() < 1e-4), "{alone:?}");
    }

    #[test]
    fn a_lake_dug_on_a_plateau_fills_to_its_rim_and_its_bevel_meets_the_cliff_down() {
        let c = content();
        let mut map = WorldMap::new("lake", "Lake", 9, 7, "grass");
        map.level.iter_mut().for_each(|l| *l = 3);
        paint(&mut map, (1..6).flat_map(|z| (1..6).map(move |x| (x, z))), 3);
        for z in 2..5 {
            for x in 2..5 {
                map.set_level(x, z, 1);
            }
        }
        // a cliff down to 0 east of its rim
        for z in 0..7 {
            for x in 6..9 {
                map.set_level(x, z, 0);
            }
        }
        let g = grown(&map, &c);
        for z in 1..6 {
            for x in 1..6 {
                assert_eq!(over(&g.water, x as f32 + 0.5, z as f32 + 0.5), Some(3.0 * LH), "{x}, {z}");
            }
        }
        assert_eq!(over(&g.tops, 3.5, 3.5), Some(LH), "the dug floor under it");
        // its east rim bevels down as the plateau would, to the cliff's top: no gap between
        let at_edge: Vec<f32> = g.water.vertices.iter().filter(|v| (v.pos[0] - 6.0).abs() < 1e-4).map(|v| v.pos[1]).collect();
        assert!(!at_edge.is_empty() && at_edge.iter().all(|&y| (y - (3.0 * LH - CHAMFER)).abs() < 1e-4), "{at_edge:?}");
        let cliff = g.cliffs.vertices.iter().filter(|v| (v.pos[0] - 6.0).abs() < 1e-4 && v.pos[2] > 1.5 && v.pos[2] < 5.5).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!((cliff - (3.0 * LH - CHAMFER)).abs() < 1e-4, "{cliff}");
    }

    /// A lake at 0 going down a stair of cells to the east (-1 to -4), as a map-maker paints
    /// shallows: its cells at their surface stepping out unevenly, row by row.
    fn stair() -> (WorldMap, Content) {
        let c = content();
        let mut map = WorldMap::new("stair", "Stair", 12, 10, "grass");
        paint(&mut map, (1..9).flat_map(|z| (1..11).map(move |x| (x, z))), 0);
        for z in 1..9 {
            let edge = 3 + (z / 2) % 3;
            for x in edge..11 {
                map.set_level(x, z, (-1 - ((x - edge) / 2).min(3)) as Level);
            }
        }
        (map, c)
    }

    #[test]
    fn a_cell_at_its_surface_closes_down_to_deeper_water_with_no_slit_under_it() {
        let (map, c) = stair();
        let g = grown(&map, &c);
        let s = map.water_surfaces(&c);
        let mut sides = 0;
        for z in 0..10 {
            for x in 0..12 {
                let i = map.index(x, z).unwrap();
                if map.level[i] != 0 || s[i] != Some(0) {
                    continue;
                }
                for (dx, dz) in SIDES {
                    if map.level_at(x + dx, z + dz).is_none_or(|l| l >= 0) {
                        continue;
                    }
                    sides += 1;
                    // the face down along that side: its top a bevel down from the surface, at
                    // its floor's bevel's foot, as a deeper cell's is; none of it over that (to
                    // stand over the bevel, a second edge seen from the shore)
                    let along = |v: &Vertex| {
                        let [px, _, pz] = v.pos;
                        if dx != 0 {
                            (px - (x + dx.max(0)) as f32).abs() < 1e-4 && (z as f32 - 1e-4..=z as f32 + 1.0 + 1e-4).contains(&pz)
                        } else {
                            (pz - (z + dz.max(0)) as f32).abs() < 1e-4 && (x as f32 - 1e-4..=x as f32 + 1.0 + 1e-4).contains(&px)
                        }
                    };
                    let tops: Vec<f32> = g.cliffs.vertices.iter().filter(|v| along(v) && (v.pos[1] + CHAMFER).abs() < 1e-4).map(|v| if dx != 0 { v.pos[2] - z as f32 } else { v.pos[0] - x as f32 }).collect();
                    assert!(tops.iter().any(|&u| (u - 0.5).abs() < 1e-4), "{x}, {z} down to {dx}, {dz}: its face's top a bevel down ({tops:?})");
                    assert!(g.cliffs.vertices.iter().filter(|v| along(v)).all(|v| v.pos[1] <= -CHAMFER + 1e-4), "{x}, {z}: nothing of the face over the bevel's foot");
                    // and its floor's bevel comes down to that top (no slit open into the cell
                    // between them): at it, or under it by the hair the floor is under the surface
                    let (bx, bz) = if dx != 0 { ((x + dx.max(0)) as f32 - dx as f32 * 1e-3, z as f32 + 0.5) } else { (x as f32 + 0.5, (z + dz.max(0)) as f32 - dz as f32 * 1e-3) };
                    let foot = over(&g.tops, bx, bz).expect("its floor at the side");
                    assert!((-CHAMFER - BED_SINK - 1e-3..=-CHAMFER + 1e-3).contains(&foot), "{x}, {z} down to {dx}, {dz}: its floor's bevel at {foot}, the face's top at {}", -CHAMFER);
                }
            }
        }
        assert!(sides >= 12, "{sides}");
        // the surface whole over every cell under it, as ever
        for z in 0..10 {
            for x in 0..12 {
                let i = map.index(x, z).unwrap();
                if s[i].is_some_and(|sf| map.level[i] <= sf) {
                    for (u, v) in [(0.01, 0.01), (0.99, 0.01), (0.01, 0.99), (0.99, 0.99), (0.5, 0.5)] {
                        assert_eq!(over(&g.water, x as f32 + u, z as f32 + v), Some(0.0), "{x}, {z} at {u}, {v}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_cell_at_its_surface_has_a_floor_bevelled_down_to_deeper_water_as_deeper_cells_do() {
        let (map, c) = stair();
        let g = grown(&map, &c);
        let s = map.water_surfaces(&c);
        // (2, 1) at 0, at its surface, with (3, 1) at -1 east of it; (4, 1) at -1 with (5, 1)
        // at -2 east of it
        assert_eq!((map.level_at(2, 1), s[map.index(2, 1).unwrap()], map.level_at(3, 1)), (Some(0), Some(0), Some(-1)));
        assert_eq!((map.level_at(4, 1), map.level_at(5, 1)), (Some(-1), Some(-2)));
        // the deeper cell's floor: level in its middle, a bevel's height down at its edge
        let deep_mid = over(&g.tops, 4.5, 1.5).expect("the -1 cell's floor");
        let deep_edge = over(&g.tops, 4.98, 1.5).expect("the -1 cell's floor at its edge");
        assert!((deep_mid - deep_edge - (CHAMFER - 0.02)).abs() < 1e-3, "{deep_mid} {deep_edge}");
        // the cell at its surface: a floor of its own under the surface, never over it, going
        // down as much at its edge to the deeper water
        let mid = over(&g.tops, 2.5, 1.5).expect("a floor under the cell at its surface");
        let edge = over(&g.tops, 2.98, 1.5).expect("its floor at its edge to the deeper water");
        assert!(mid <= 1e-4, "under the surface: {mid}");
        assert!((mid - edge - (deep_mid - deep_edge)).abs() < 1e-3, "bevelled as the deeper cell's: {mid} {edge}, against {deep_mid} {deep_edge}");
    }

    /// A pond at 0 at the map's north-west corner (3 by 2 cells, at its surface), grass at 0
    /// south of it and east of it, nothing past the map's edge.
    fn corner_pond() -> (WorldMap, Content) {
        let c = content();
        let mut map = WorldMap::new("corner_pond", "Corner pond", 6, 4, "grass");
        paint(&mut map, (0..2).flat_map(|z| (0..3).map(move |x| (x, z))), 0);
        (map, c)
    }

    #[test]
    fn a_cell_at_its_surface_on_the_maps_edge_is_bevelled_as_the_land_beside_it_with_no_gap() {
        let (map, c) = corner_pond();
        let g = grown(&map, &c);
        let s = map.water_surfaces(&c);
        assert_eq!((s[map.index(0, 1).unwrap()], map.level_at(0, 2)), (Some(0), Some(0)));
        // the land on the map's west edge: bevelled down to it
        let land = over(&g.tops, 0.02, 2.5).expect("the land's top");
        assert!((land + (CHAMFER - 0.02)).abs() < 1e-3, "the land bevelled at the map's edge: {land}");
        // the water at its surface beside it on the same edge: bevelled the same
        let water = over(&g.water, 0.02, 1.5).expect("the surface");
        assert!((water - land).abs() < 1e-3, "the surface bevelled as the land at the map's edge: {water} against {land}");
        // their seam, across the bevel: the surface's edge and the land's meet
        for u in [0.02, 0.1, 0.2] {
            let w = over(&g.water, u, 2.0 - 1e-3).expect("the surface at the seam");
            let l = over(&g.tops, u, 2.0 + 1e-3).expect("the land at the seam");
            assert!((w - l).abs() < 1e-2, "no gap at the seam {u} from the map's edge: the surface at {w}, the land at {l}");
        }
        // and the face down the map's edge comes down from where the surface ends
        let face_top = g.cliffs.vertices.iter().filter(|v| v.pos[0].abs() < 1e-4 && (1.4..=1.6).contains(&v.pos[2])).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!((face_top + CHAMFER).abs() < 1e-3, "the face's top at the surface's bevel: {face_top}");
    }

    #[test]
    fn the_far_water_lies_over_the_same_cells() {
        let (map, c) = coast();
        let s = map.water_surfaces(&c);
        let far = far_water(&map, LH, whole(&map), &s);
        for z in 0..6 {
            for x in 0..12 {
                assert_eq!(over(&far, x as f32 + 0.5, z as f32 + 0.5), s[map.index(x, z).unwrap()].map(|l| l as f32 * LH));
            }
        }
    }

    /// The sea (oceanic) west of a sand shore at 0: floors at -1 to -4 and the Abyss, one sea
    /// cell at its surface, a ramp down into it, a pond (inland) a level down inland.
    fn sea() -> (WorldMap, Content) {
        let mut c = content();
        c.terrains.put(Terrain { id: "ocean".into(), pattern: "water".into(), walk: "water".into(), water: "oceanic".into(), ..Default::default() }, Space::Content);
        let mut map = WorldMap::new("sea", "Sea", 16, 12, "grass");
        let ocean = map.terrain_index("ocean");
        for z in 0..12 {
            for x in 0..10 {
                let i = map.index(x, z).unwrap();
                map.terrain[i] = ocean;
                map.level[i] = [-4, -4, -3, -2, -2, -1, -1, -1, -1, -1][x as usize];
            }
        }
        map.set_level(2, 6, content::ABYSS);
        map.set_level(4, 3, 0);
        map.ramps.push(content::Ramp { at: [7, 9], size: [1, 1], up: "e".into(), ..Default::default() });
        paint(&mut map, [(13, 3), (14, 3), (13, 4), (14, 4)], -1);
        (map, c)
    }

    /// The sea's waves move the water only where it's deep enough for them: never by more than
    /// WAVE_ROOM of the depth under any cell they move (a trough 0.61 of it over its floor at
    /// the least), not at all at a shore, a cell at its surface, a ramp, inland water or the
    /// map's edge; near squares in 2 x 2 where they move it, and the same room either side of
    /// a square's seam.
    #[test]
    fn the_sea_s_waves_move_the_water_only_where_it_s_deep_enough() {
        let (map, c) = sea();
        let s = map.water_surfaces(&c);
        let g = grown(&map, &c);
        let room_at = |p: [f32; 3]| wave_room(&map, &c, &s, LH, (p[0] * 2.0).round() as i32, (p[2] * 2.0).round() as i32);
        // every vertex as baked: its room, rounded down
        for v in &g.water.vertices {
            assert!(v.wind[0] == room_byte(room_at(v.pos)), "{:?}", v.pos);
            assert!(v.wind[0] as f32 / 255.0 * WATER_RISE <= room_at(v.pos) + 1e-6);
        }
        // touching a cell that's dry, at its surface, a ramp or inland water, or the map's
        // edge: exactly 0
        let still = |x: i32, z: i32| {
            let i = map.index(x, z).unwrap();
            let level = map.level[i];
            s[i].is_none_or(|s| level != content::ABYSS && level >= s) || map.ramps.iter().any(|r| r.has(x, z)) || (13..15).contains(&x)
        };
        let mut moved = 0;
        for v in &g.water.vertices {
            let (x2, z2) = ((v.pos[0] * 2.0).round() as i32, (v.pos[2] * 2.0).round() as i32);
            let cells: Vec<(i32, i32)> = [(x2 - 1).div_euclid(2), x2.div_euclid(2)].into_iter().flat_map(|x| [(z2 - 1).div_euclid(2), z2.div_euclid(2)].map(|z| (x, z))).filter(|&(x, z)| x as f32 <= v.pos[0] && v.pos[0] <= x as f32 + 1.0 && z as f32 <= v.pos[2] && v.pos[2] <= z as f32 + 1.0).collect();
            if cells.iter().any(|&(x, z)| !map.inside(x, z) || still(x, z)) || v.pos[0] == 0.0 || v.pos[2] == 0.0 || v.pos[2] == 12.0 {
                assert_eq!(v.wind[0], 0, "{:?} touches the shore, a cell at its surface, a ramp, a pond or the edge", v.pos);
            } else if v.wind[0] > 0 {
                moved += 1;
            }
        }
        assert!(moved > 100, "the open sea moves ({moved} vertices)");
        // sampled all over each cell: as low as a trough of its room takes it, never under 0.61
        // of the depth over its floor (the highest of the vertices round it bounds what's
        // between them)
        for z in 0..12 {
            for x in 0..10 {
                let i = map.index(x, z).unwrap();
                if map.level[i] == content::ABYSS {
                    continue;
                }
                let depth = (0 - map.level[i] as i32) as f32 * LH;
                for k in 0..16 {
                    let (px, pz) = (x as f32 + (k % 4) as f32 * 0.25, z as f32 + (k / 4) as f32 * 0.25);
                    let (x2, z2) = ((px * 2.0).floor() as i32, (pz * 2.0).floor() as i32);
                    let most = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|&(a, b)| wave_room(&map, &c, &s, LH, x2 + a, z2 + b)).fold(0.0f32, f32::max);
                    let low = -most;
                    assert!(low - (-depth) >= 0.61 * depth - 1e-5, "({px}, {pz}): a trough {most} down over a floor {depth} down");
                }
            }
        }
        // the open sea, 4 down: all of WATER_RISE; a level of 1 down: 0.39 of it
        assert_eq!(wave_room(&map, &c, &s, LH, 4, 8), WATER_RISE);
        assert!((wave_room(&map, &c, &s, 1.0, 15, 8) - WAVE_ROOM).abs() < 1e-6);
        // tapered to the edge: half its room a cell in
        assert!((wave_room(&map, &c, &s, LH, 2, 8) - WATER_RISE / 2.0).abs() < 1e-6);
        // the cell at its surface: its own nine points and none round it moves
        assert_eq!(wave_room(&map, &c, &s, LH, 9, 7), 0.0);
        assert_eq!(wave_room(&map, &c, &s, LH, 10, 8), 0.0);
        // a cell where nothing moves: one quad; where something does: four
        let halves = |x: f32, z: f32| g.water.vertices.iter().filter(|v| v.uv == [x + 0.5, z + 0.5] && (v.pos[0] == x + 0.5 || v.pos[2] == z + 0.5)).count();
        assert_eq!(halves(4.0, 6.0), 12, "in 2 x 2");
        assert_eq!(halves(13.0, 3.0), 0, "the pond: one quad");
        // the same room from the squares either side of a seam (built square by square)
        let half = |r: [i32; 4]| ground_region_surfaced(&map, &c, LH, r, &Alone, &|_| 0, &s).water;
        let (west, east) = (half([0, 0, 5, 12]), half([5, 0, 16, 12]));
        for v in west.vertices.iter().filter(|v| v.pos[0] == 5.0 && v.wind[0] > 0) {
            assert!(east.vertices.iter().any(|e| e.pos == v.pos && e.wind[0] == v.wind[0]), "{:?} on the seam", v.pos);
        }
        // far squares: flat, still
        assert!(far_water(&map, LH, whole(&map), &s).vertices.iter().all(|v| v.wind == [0; 4]));
    }
}

#[cfg(test)]
mod toon_tests {
    use content::{Creature, Prop};

    use super::*;

    /// Every prop is drawn toon, whatever its record says: one without `toon`, one from
    /// before that says it isn't and one that says it is all come out toon, read alike, and
    /// none of them writes `toon` back. Creatures read it the same way.
    #[test]
    fn every_prop_and_creature_is_toon_and_the_old_tag_is_ignored() {
        let read = |toon: &str| serde_json::from_str::<Prop>(&format!(r##"{{ "id": "crate", "name": "Crate", "category": "decoration", "footprint": [1, 1], "parts": [{{ "shape": "box", "size": [0.7, 0.7, 0.7], "at": [0.0, 0.0, 0.0], "color": "#8a5a34" }}]{toon} }}"##)).unwrap();
        let (unsaid, off, on) = (read(""), read(r#", "toon": false"#), read(r#", "toon": true"#));
        assert!(unsaid == off && off == on, "an old record's toon: read as if it weren't there");
        for p in [&unsaid, &off, &on] {
            assert!(!content::to_text(p).contains("toon"), "not written back");
            let s = prop_scene(p, &Models::new());
            let vertices: Vec<&Vertex> = s.plain.vertices.iter().chain(s.textured.values().flat_map(|m| m.vertices.iter())).collect();
            assert!(!vertices.is_empty() && vertices.iter().all(|v| v.toon == 1.0), "drawn toon");
        }
        let creature = |toon: &str| serde_json::from_str::<Creature>(&format!(r#"{{ "id": "toad", "name": "Toad"{toon} }}"#)).unwrap();
        let (unsaid, off) = (creature(""), creature(r#", "toon": false"#));
        assert!(unsaid == off && !content::to_text(&off).contains("toon"), "a creature's old toon: ignored, not written");
    }
}
