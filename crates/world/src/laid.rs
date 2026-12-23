//! Laid modules drawn: the solver's answer as the map keeps it (`Map::modules`), each module's
//! model at its node, mirrored then turned as laid. Drawing never solves: what's laid is drawn,
//! and the `wfc` header's version is a marker nobody reads here. Where there's no model to draw
//! (a module whose id no module has any more, or whose model isn't loaded), plain boxes stand
//! for the blocks it fills, so a stale map is drawn plainly rather than not at all. Every piece
//! laid, whatever its layer (volume, stroke, detail), models and boxes alike, is drawn toon, as
//! every prop and building is (the editor's ghosts build their own scenes).
//!
//! The node `[x, z]` is the corner shared by cells `x - 1` and `x` along x, `z - 1` and `z`
//! along z; a module laid there fills the cube from its blocks' middles to their middles: one
//! cell wide, one level high, its middle `slab + 1` levels up.
//!
//! A door or window on a wall face (`Map::wall_openings`) is not a piece: drawing cuts its box
//! out of the pieces it reaches, each in world space (`clip_mesh`), and draws the prop in the
//! hole with a reveal (`hole_scene`), so the solver never sees it and a re-roll cannot lose it.

use glam::{Mat4, Vec3};

use content::socket::{mirror_code, occupancy_code, turn_code};
use content::{Content, ModuleLayer, ModulePut};

use crate::mesh::{tile_placement, Mesh, Models, Scene, Vertex};
use crate::WorldMap;

/// The plain boxes' colour: stone grey.
const PLAIN: [f32; 4] = [0.62, 0.6, 0.56, 1.0];

/// The key a module's model is kept under in `Models` (props' are under their own ids).
pub fn model_key(module: &str) -> String {
    format!("module:{module}")
}

/// Where a laid module stands: its node's middle.
pub fn node_centre(p: &ModulePut, level_height: f32) -> Vec3 {
    Vec3::new(
        p.at[0] as f32,
        (p.slab as f32 + 1.0) * level_height,
        p.at[1] as f32,
    )
}

/// Where a laid stroke module stands: its cell's middle (`at` is the cell), on the cell's
/// ground as the map has it now (read when drawing: the ground under a stroke can change).
pub fn cell_centre(map: &WorldMap, p: &ModulePut, level_height: f32) -> Vec3 {
    let level = map.ground_at(p.at[0], p.at[1]).unwrap_or(0);
    Vec3::new(p.at[0] as f32 + 0.5, level as f32 * level_height, p.at[1] as f32 + 0.5)
}

/// How a laid module is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// its model (`model_key`)
    Model,
    /// plain boxes for these blocks (an occupancy as `socket` has it: bit `slab * 4 + place`,
    /// places nw, ne, sw, se), as laid
    Boxes(u8),
    /// nothing: a module filling nothing or everything, or one off the volume layer with no
    /// model
    Nothing,
}

/// The blocks a module's occupancy fills once laid mirrored (`flip`) and turned.
pub fn laid_code(code: u8, turn: u8, flip: bool) -> u8 {
    let mut c = if flip { mirror_code(code) } else { code };
    for _ in 0..turn % 4 {
        c = turn_code(c);
    }
    c
}

/// The map's own blocks round a volume node: what a module laid there would fill.
pub fn blocks_code(map: &WorldMap, p: &ModulePut) -> u8 {
    let [x, z] = p.at;
    let cells = [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)];
    let mut code = 0;
    for (s, slab) in [p.slab, p.slab.saturating_add(1)].into_iter().enumerate() {
        for (place, &(cx, cz)) in cells.iter().enumerate() {
            if map
                .blocks
                .iter()
                .any(|b| b.at == [cx, cz] && b.slab == slab)
            {
                code |= 1 << (s * 4 + place);
            }
        }
    }
    code
}

/// How a laid module is drawn: its model when it's loaded; else boxes for what it fills; and
/// for an id no module has (a stale map), boxes for the map's blocks round its node.
pub fn look(map: &WorldMap, content: &Content, p: &ModulePut, models: &Models) -> Look {
    match content.modules.get(&p.module) {
        Some(m) if models.contains_key(&model_key(&m.id)) => Look::Model,
        Some(m) if m.mesh.is_empty() => Look::Nothing,
        Some(m) => match occupancy_code(m) {
            Some(code) if m.layer == ModuleLayer::Volume => {
                Look::Boxes(laid_code(code, p.turn, p.flip))
            }
            _ => Look::Nothing,
        },
        None if p.layer == ModuleLayer::Volume => Look::Boxes(blocks_code(map, p)),
        None => Look::Nothing,
    }
}

/// Plain boxes for the blocks of `code` round a node's middle: each half a cell across and half
/// a level high, in its eighth of the node's cube.
pub fn boxes(code: u8, centre: Vec3, level_height: f32) -> Mesh {
    let mut m = Mesh::default();
    let half = level_height / 2.0;
    for bit in (0..8).filter(|b| code >> b & 1 == 1) {
        let (slab, place) = (bit / 4, bit % 4);
        let x = if place % 2 == 0 { -0.5 } else { 0.0 };
        let z = if place < 2 { -0.5 } else { 0.0 };
        let y = if slab == 0 { -half } else { 0.0 };
        let lo = centre + Vec3::new(x, y, z);
        crate::buildings::aabb(&mut m, lo, lo + Vec3::new(0.5, half, 0.5), PLAIN);
    }
    m
}

/// Every module laid on the map, drawn.
pub fn modules(map: &WorldMap, content: &Content, level_height: f32, models: &Models) -> Scene {
    modules_region(map, content, level_height, models, crate::mesh::whole(map))
}

/// The cell a node is drawn with: its south-east one, kept on the map (a chunk file's own).
pub fn node_cell(map: &WorldMap, at: [i32; 2]) -> (i32, i32) {
    (at[0].clamp(0, map.width as i32 - 1), at[1].clamp(0, map.height as i32 - 1))
}

/// The modules laid in a region (`[x0, z0, x1, z1]` of cells, by `node_cell`), drawn; a volume
/// piece an opening's box reaches is drawn with the box cut out of it, and each opening whose
/// cell is in the region is drawn in its hole (`hole_scene`); all of it toon.
pub fn modules_region(map: &WorldMap, content: &Content, level_height: f32, models: &Models, region: [i32; 4]) -> Scene {
    let mut out = Scene::default();
    let inside = |(x, z): (i32, i32)| x >= region[0] && z >= region[1] && x < region[2] && z < region[3];
    let holes = holes(map, content, level_height);
    // (a stroke piece's `at` is its cell, which `node_cell` keeps)
    for p in map.modules.iter().filter(|p| inside(node_cell(map, p.at))) {
        let centre = match p.layer {
            ModuleLayer::Stroke => cell_centre(map, p, level_height),
            _ => node_centre(p, level_height),
        };
        // the holes this piece's cube meets: none, and it's drawn straight in as ever
        let near: Vec<&Hole> = match p.layer {
            ModuleLayer::Volume => holes.iter().filter(|h| h.meets(piece_cube(p, level_height))).collect(),
            _ => vec![],
        };
        let mut piece = Scene::default();
        let to = if near.is_empty() { &mut out } else { &mut piece };
        match look(map, content, p, models) {
            Look::Model => {
                if let Some(model) = models.get(&model_key(&p.module)) {
                    to.append(&model.scene, tile_placement(centre, p.turn % 4, p.flip));
                }
            }
            Look::Boxes(code) => to
                .plain
                .append(&boxes(code, centre, level_height), Mat4::IDENTITY),
            Look::Nothing => {}
        }
        if !near.is_empty() {
            out.append(&clip_scene(&piece, &near), Mat4::IDENTITY);
        }
    }
    for h in holes.iter().filter(|h| inside((h.cell[0], h.cell[1]))) {
        out.append(&hole_scene(h, content, models), Mat4::IDENTITY);
    }
    out.make_toon();
    out
}

// ---------------------------------------------------------------- wall openings

/// How far into the wall an opening's box cuts, from the face (cells): past the kit's insets
/// (a window's glass 0.08, a recessed storey 0.25 to 0.4) and short of the block's far face.
pub const REACH: f32 = 0.45;
/// How far out of the face the box starts (cells): whatever a piece has a hair proud of its
/// face inside the hole goes too.
pub const OUT: f32 = 0.05;
/// The reveal's depth (cells): the hole's sides, timber as the kit's insets, then its back;
/// as thick as the old buildings' walls (`buildings::WALL`), which the door and window props
/// are made to stand in.
pub const REVEAL: f32 = crate::buildings::WALL;
/// The reveal's sides: the kit's timber (`make_block_kit.py` COLOURS, as the game reads it).
const TIMBER: [f32; 4] = [0.42, 0.28, 0.17, 1.0];
/// The reveal's back, behind the door or the window: the dark of a room.
const BACK: [f32; 4] = [0.1, 0.08, 0.07, 1.0];
/// Points within this of a box's side count as outside it (kept), so a face on the box's
/// edge (a block's top, a corner's side) is never cut.
const EPS: f32 = 1e-4;
/// The kit's window piece and its plain twin (the same occupancy).
pub const WINDOW_PIECE: &str = "house_window";
pub const WALL_PIECE: &str = "house_wall";

/// An opening (`WallOpening`) in the world: the box cut out of the pieces round it, and the
/// rectangle on its face where its door or window stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Hole {
    /// the opening's cell (the square it is drawn with)
    pub cell: [i32; 2],
    /// its side, "n", "e", "s" or "w"
    pub side: String,
    /// its kind: the door or window prop
    pub kind: String,
    /// the box cut out (world): the rectangle, from `OUT` outside the face to `REACH` in
    pub lo: Vec3,
    pub hi: Vec3,
    /// the face's outward normal
    pub out: Vec3,
    /// the rectangle's bottom middle, on the face
    pub foot: Vec3,
    /// its width along the face and its height (world)
    pub width: f32,
    pub height: f32,
    /// the prop drawn stretched by this much across and up (its own size changed: `w`, `h`)
    pub stretch: [f32; 2],
    /// a door through its wall (`goes_through`): the box cut on through the whole block, and
    /// the reveal's sides running to its far face with no back (`hole_scene`)
    pub through: bool,
}

impl Hole {
    /// The hole an opening makes, levels `level_height` high (none: not a side, or no size).
    pub fn of(o: &content::WallOpening, content: &Content, level_height: f32) -> Option<Hole> {
        let prop = content.props.get(&o.kind);
        let (w, h) = o.size(prop);
        let (line, along, up) = o.span((w, h))?;
        if w <= 0 || h <= 0 {
            return None;
        }
        let out = Vec3::from(match o.side.as_str() {
            "n" => [0.0, 0.0, -1.0],
            "s" => [0.0, 0.0, 1.0],
            "e" => [1.0, 0.0, 0.0],
            _ => [-1.0, 0.0, 0.0],
        });
        let (a0, a1) = (along[0] as f32 / 32.0, along[1] as f32 / 32.0);
        let (y0, y1) = (up[0] as f32 / 16.0 * level_height, up[1] as f32 / 16.0 * level_height);
        let line = line as f32;
        // across the face: from `OUT` outside it to `REACH` in
        let sign = out.x + out.z;
        let (p, q) = (line + sign * OUT, line - sign * REACH);
        let (d0, d1) = (p.min(q), p.max(q));
        let ns = matches!(o.side.as_str(), "n" | "s");
        let (lo, hi) = if ns { (Vec3::new(a0, y0, d0), Vec3::new(a1, y1, d1)) } else { (Vec3::new(d0, y0, a0), Vec3::new(d1, y1, a1)) };
        let mid = (a0 + a1) / 2.0;
        let foot = if ns { Vec3::new(mid, y0, line) } else { Vec3::new(line, y0, mid) };
        let (dw, dh) = content::WallOpening { w: 0, h: 0, ..o.clone() }.size(prop);
        let stretch = [if dw > 0 { w as f32 / dw as f32 } else { 1.0 }, if dh > 0 { h as f32 / dh as f32 } else { 1.0 }];
        Some(Hole { cell: o.at, side: o.side.clone(), kind: o.kind.clone(), lo, hi, out, foot, width: (a1 - a0), height: y1 - y0, stretch, through: false })
    }

    /// The same hole as a door through its wall (a wall one block thick): its box cut on to
    /// `OUT` past the block's far face, so nothing of the wall is left between the two faces,
    /// and drawn open (`through`).
    pub fn go_through(mut self) -> Hole {
        let far = self.foot - self.out * (1.0 + OUT);
        // (`far` is the foot moved straight in: only the box's inner side moves)
        (self.lo, self.hi, self.through) = (self.lo.min(far), self.hi.max(far), true);
        self
    }

    /// Does its box reach into the box `lo`..`hi` (more than touching it)?
    pub fn meets(&self, (lo, hi): (Vec3, Vec3)) -> bool {
        self.lo.cmplt(hi - EPS).all() && self.hi.cmpgt(lo + EPS).all()
    }
}

/// Every opening on the map as a hole (those of an unknown kind or no size left out: the
/// check reports them).
pub fn holes(map: &WorldMap, content: &Content, level_height: f32) -> Vec<Hole> {
    map.wall_openings
        .iter()
        .filter_map(|o| {
            let h = Hole::of(o, content, level_height)?;
            Some(if goes_through(map, content, o) { h.go_through() } else { h })
        })
        .collect()
}

/// Is `o` a door through its wall: a door (category "door") on a face of a block that opens a
/// way through it for the walker (`WorldMap::door_through`: a door on each of two opposite
/// faces, on the floor, across the middle) with a door on the block's opposite face too? A
/// window, a door on one face only (a niche), or one on a block whose way through runs the
/// other way, is not.
pub fn goes_through(map: &WorldMap, content: &Content, o: &content::WallOpening) -> bool {
    let door = |o: &content::WallOpening| content.props.get(&o.kind).is_some_and(|p| p.category == "door");
    let Some(side) = o.side_index().filter(|_| door(o)) else { return false };
    let other = content::WallOpening::SIDES[(side + 2) % 4];
    let size = o.size(content.props.get(&o.kind));
    let Some((_, _, up)) = o.span(size) else { return false };
    let floor = up[0].div_euclid(16);
    o.faces(size).into_iter().filter(|&(_, s)| s == floor).any(|(c, s)| {
        let opposite = |p: &content::WallOpening| p.side == other && door(p) && p.faces(p.size(content.props.get(&p.kind))).contains(&(c, s));
        content::Level::try_from(s).is_ok_and(|s| map.door_through(c[0], c[1], s).is_some()) && map.wall_openings.iter().any(opposite)
    })
}

/// The cube a volume piece fills (world): one cell across, one level high, round its node.
pub fn piece_cube(p: &ModulePut, level_height: f32) -> (Vec3, Vec3) {
    let c = node_centre(p, level_height);
    let half = Vec3::new(0.5, level_height / 2.0, 0.5);
    (c - half, c + half)
}

/// The solver's window pieces an opening's box cuts into (indexes in `map.modules`): the place
/// step writes a `by_hand` plain wall over each (`pin_walls`) in the opening's own undo step,
/// so the piece's glass does not show in the hole.
pub fn windows_under(map: &WorldMap, hole: &Hole, level_height: f32) -> Vec<usize> {
    map.modules
        .iter()
        .enumerate()
        .filter(|(_, p)| p.layer == ModuleLayer::Volume && p.module == WINDOW_PIECE && hole.meets(piece_cube(p, level_height)))
        .map(|(i, _)| i)
        .collect()
}

/// Writes a `by_hand` plain wall over every window piece the hole cuts into, turned and
/// mirrored as it was (the two have the same blocks); how many.
pub fn pin_walls(map: &mut WorldMap, hole: &Hole, level_height: f32) -> usize {
    let under = windows_under(map, hole, level_height);
    for &i in &under {
        let p = &mut map.modules[i];
        p.module = WALL_PIECE.into();
        p.by_hand = true;
    }
    under.len()
}

/// A scene with the holes' boxes cut out of every mesh of it (world space, as drawn).
pub fn clip_scene(s: &Scene, holes: &[&Hole]) -> Scene {
    let cut = |m: &Mesh| holes.iter().fold(m.clone(), |m, h| clip_mesh(&m, h.lo, h.hi));
    Scene { plain: cut(&s.plain), textured: s.textured.iter().map(|(k, m)| (k.clone(), cut(m))).collect() }
}

/// What's left of a mesh once the box `lo`..`hi` is cut out of it: a triangle clear of the box
/// is kept as it is, one wholly inside dropped, one crossing a side cut there (its normals,
/// texture coordinates, colours and wind weights interpolated) and only its part outside kept.
/// Two triangles sharing an edge cut it at the same point, so the cut opens no crack.
pub fn clip_mesh(m: &Mesh, lo: Vec3, hi: Vec3) -> Mesh {
    let mut out = Mesh { vertices: m.vertices.clone(), indices: Vec::with_capacity(m.indices.len()) };
    // each side of the box: (axis, bound, sign), outside where sign * (p - bound) > 0
    let sides = [(0, lo.x, -1.0), (0, hi.x, 1.0), (1, lo.y, -1.0), (1, hi.y, 1.0), (2, lo.z, -1.0), (2, hi.z, 1.0)];
    for t in m.indices.as_chunks::<3>().0 {
        let vs = [m.vertices[t[0] as usize], m.vertices[t[1] as usize], m.vertices[t[2] as usize]];
        let (tlo, thi) = vs.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), v| (a.min(v.pos.into()), b.max(v.pos.into())));
        if !(tlo.cmplt(hi - EPS).all() && thi.cmpgt(lo + EPS).all()) {
            out.indices.extend_from_slice(t);
            continue;
        }
        let mut rest: Vec<Vertex> = vs.to_vec();
        for &(axis, bound, sign) in &sides {
            // how far out of this side (within `EPS`: on it, so on both)
            let g = |v: &Vertex| sign * (v.pos[axis] - bound);
            let gs: Vec<f32> = rest.iter().map(g).collect();
            if gs.iter().all(|&d| d >= -EPS) {
                // none of it in: kept whole (one lying on the side too)
                let base = out.vertices.len() as u32;
                out.vertices.extend_from_slice(&rest);
                for k in 1..rest.len() as u32 - 1 {
                    out.indices.extend_from_slice(&[base, base + k, base + k + 1]);
                }
                rest.clear();
                break;
            }
            if gs.iter().all(|&d| d <= EPS) {
                continue;
            }
            let (mut kept, mut inner) = (vec![], vec![]);
            for i in 0..rest.len() {
                let j = (i + 1) % rest.len();
                let (a, b, ga, gb) = (rest[i], rest[j], gs[i], gs[j]);
                if ga >= -EPS {
                    kept.push(a);
                }
                if ga <= EPS {
                    inner.push(a);
                }
                if (ga > EPS && gb < -EPS) || (ga < -EPS && gb > EPS) {
                    let x = cross(&a, ga, &b, gb);
                    kept.push(x);
                    inner.push(x);
                }
            }
            if kept.len() >= 3 {
                let base = out.vertices.len() as u32;
                out.vertices.extend_from_slice(&kept);
                for k in 1..kept.len() as u32 - 1 {
                    out.indices.extend_from_slice(&[base, base + k, base + k + 1]);
                }
            }
            rest = inner;
            if rest.len() < 3 {
                break;
            }
        }
        // what's left is inside the box: dropped
    }
    out
}

/// Where the edge from `a` to `b` crosses a side (`ga`, `gb`: their distances out of it),
/// worked out from the lesser end whichever way the edge is gone round, so the triangles on
/// both sides of an edge get the same point.
fn cross(a: &Vertex, ga: f32, b: &Vertex, gb: f32) -> Vertex {
    let (a, ga, b, gb) = if a.pos.partial_cmp(&b.pos) == Some(std::cmp::Ordering::Greater) { (b, gb, a, ga) } else { (a, ga, b, gb) };
    let t = ga / (ga - gb);
    let mix = |p: f32, q: f32| p + (q - p) * t;
    let n = Vec3::from(a.normal).lerp(Vec3::from(b.normal), t).normalize_or(Vec3::from(a.normal));
    Vertex {
        pos: std::array::from_fn(|i| mix(a.pos[i], b.pos[i])),
        normal: n.to_array(),
        uv: std::array::from_fn(|i| mix(a.uv[i], b.uv[i])),
        color: std::array::from_fn(|i| mix(a.color[i], b.color[i])),
        toon: mix(a.toon, b.toon),
        wind: std::array::from_fn(|i| mix(a.wind[i] as f32, b.wind[i] as f32).round() as u8),
    }
}

/// What's drawn in a hole: its reveal (the four sides, timber, `REVEAL` deep, and the dark back
/// that closes it) and its door or window prop standing on the face as the old buildings put
/// theirs (`buildings.rs`), stretched to the opening's own size; all toon, as the pieces round
/// it are (`modules_region`). A door through its
/// wall (`Hole::through`) has its sides run the whole block to its far face, and no back: the
/// way through is open.
pub fn hole_scene(h: &Hole, content: &Content, models: &Models) -> Scene {
    let mut m = Mesh::default();
    let ns = matches!(h.side.as_str(), "n" | "s");
    let across = if ns { Vec3::X } else { Vec3::Z };
    let half = across * h.width / 2.0;
    let up = Vec3::Y * h.height;
    let back = -h.out * if h.through { 1.0 } else { REVEAL };
    // the rectangle's corners on the face: bottom left, bottom right, top right, top left
    let c = [h.foot - half, h.foot + half, h.foot + half + up, h.foot - half + up];
    let middle = h.foot + up / 2.0;
    for i in 0..4 {
        let (p, q) = (c[i], c[(i + 1) % 4]);
        let side_mid = (p + q) / 2.0 + back / 2.0;
        quad_toward(&mut m, [p, q, q + back, p + back], middle + back / 2.0 - side_mid, TIMBER);
    }
    if !h.through {
        quad_toward(&mut m, [c[0] + back, c[1] + back, c[2] + back, c[3] + back], h.out, BACK);
    }
    let mut s = Scene::from(m);
    if let Some(prop) = content.props.get(&h.kind) {
        let turn = content::side_turn(&h.side) as f32;
        let t = crate::mesh::placement(h.foot, turn, 1.0) * Mat4::from_scale(Vec3::new(h.stretch[0], h.stretch[1], 1.0));
        s.append(&crate::mesh::prop_scene(prop, models), t);
    }
    s.make_toon();
    s
}

/// A flat quad wound to face `toward`.
fn quad_toward(m: &mut Mesh, mut c: [Vec3; 4], toward: Vec3, color: [f32; 4]) {
    if (c[1] - c[0]).cross(c[2] - c[0]).dot(toward) < 0.0 {
        c.reverse();
    }
    m.quad(c, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gltf_in::Model;
    use content::{Block, Map, Module, Occupancy, Space, Wfc};
    use std::collections::BTreeSet;

    fn corner() -> Module {
        Module {
            id: "wall_outer_corner".into(),
            mesh: "models/wall_outer_corner.glb".into(),
            weight: 2,
            mirror: true,
            occupancy: Some(Occupancy {
                low: "0001".into(),
                high: "0000".into(),
            }),
            ..Default::default()
        }
    }

    fn put(module: &str, at: [i32; 2], slab: i8, turn: u8, flip: bool) -> ModulePut {
        ModulePut {
            layer: ModuleLayer::Volume,
            at,
            slab,
            module: module.into(),
            turn,
            flip,
            by_hand: false,
        }
    }

    /// A 4 x 3 map with a block south-east of node (2, 1) on slab 0, and a corner laid there.
    fn map(module: &str) -> Map {
        let mut m = Map {
            id: "yard".into(),
            width: 4,
            height: 3,
            ..Default::default()
        };
        m.legend.insert("g".into(), "grass".into());
        m.terrain = vec!["gggg".into(); 3];
        m.levels = vec!["0000".into(); 3];
        m.blocks = vec![Block {
            at: [2, 1],
            slab: 0,
            style: String::new(),
        }];
        m.modules = vec![put(module, [2, 1], 0, 0, false)];
        m.wfc.insert("volume".into(), Wfc { seed: 7, v: 1 });
        m
    }

    fn content() -> Content {
        let mut c = Content::default();
        c.modules.put(corner(), Space::Content);
        c
    }

    /// The vertices' positions, to compare two drawings.
    fn positions(s: &Scene) -> Vec<[f32; 3]> {
        s.plain
            .vertices
            .iter()
            .chain(s.textured.values().flat_map(|m| m.vertices.iter()))
            .map(|v| v.pos)
            .collect()
    }

    #[test]
    fn a_stale_module_is_drawn_as_boxes_for_the_maps_blocks() {
        let w = WorldMap::from_record(&map("wall_gone"));
        let p = &w.modules[0];
        // the block at cell (2, 1) is the node's south-east one, low slab
        assert_eq!(
            look(&w, &content(), p, &Models::new()),
            Look::Boxes(0b0000_1000)
        );
        let scene = modules(&w, &content(), 1.0, &Models::new());
        assert_eq!(scene.plain.vertices.len(), 24, "one box, six faces");
        let (lo, hi) = scene.plain.vertices.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), v| (lo.min(v.pos.into()), hi.max(v.pos.into())),
        );
        // the cube's south-east low eighth: x 2 to 2.5, z 1 to 1.5, y 0.5 to 1
        assert_eq!(
            (lo, hi),
            (Vec3::new(2.0, 0.5, 1.0), Vec3::new(2.5, 1.0, 1.5))
        );
        // no block round the node: nothing to draw, still no crash
        let mut bare = map("wall_gone");
        bare.blocks.clear();
        bare.wfc.clear();
        assert!(modules(
            &WorldMap::from_record(&bare),
            &content(),
            1.0,
            &Models::new()
        )
        .is_empty());
        // off the volume layer a stale id draws nothing
        let mut rail = map("rail_gone");
        rail.modules[0].layer = ModuleLayer::Stroke;
        assert!(modules(
            &WorldMap::from_record(&rail),
            &content(),
            1.0,
            &Models::new()
        )
        .is_empty());
    }

    #[test]
    fn a_module_without_its_model_is_drawn_as_boxes_as_laid() {
        let w = WorldMap::from_record(&map("wall_outer_corner"));
        assert_eq!(
            look(&w, &content(), &w.modules[0], &Models::new()),
            Look::Boxes(0b0000_1000)
        );
        // turned once, the south-east block is the south-west one; mirrored first (to the
        // south-west), then turned, the north-west one
        assert_eq!(
            look(
                &w,
                &content(),
                &put("wall_outer_corner", [2, 1], 0, 1, false),
                &Models::new()
            ),
            Look::Boxes(0b0000_0100)
        );
        assert_eq!(
            look(
                &w,
                &content(),
                &put("wall_outer_corner", [2, 1], 0, 1, true),
                &Models::new()
            ),
            Look::Boxes(0b0000_0001)
        );
        // air and solid draw nothing
        let mut c = content();
        c.modules.put(
            Module {
                id: "air".into(),
                mesh: String::new(),
                occupancy: Some(Occupancy {
                    low: "0000".into(),
                    high: "0000".into(),
                }),
                ..Default::default()
            },
            Space::Content,
        );
        assert_eq!(
            look(&w, &c, &put("air", [1, 1], 0, 0, false), &Models::new()),
            Look::Nothing
        );
    }

    #[test]
    fn a_module_with_its_model_is_drawn_turned_and_mirrored_at_its_node() {
        let w = WorldMap::from_record(&map("wall_outer_corner"));
        let mut part = Mesh::default();
        // a marker a quarter cell east of the model's middle
        part.tri(
            Vec3::new(0.25, 0.0, 0.0),
            Vec3::new(0.25, 0.1, 0.0),
            Vec3::new(0.25, 0.0, 0.1),
            PLAIN,
        );
        let mut models = Models::new();
        models.insert(
            model_key("wall_outer_corner"),
            Model {
                scene: part.into(),
                ..Default::default()
            },
        );
        assert_eq!(look(&w, &content(), &w.modules[0], &models), Look::Model);
        let at = |turn: u8, flip: bool| {
            let mut w = w.clone();
            w.modules = vec![put("wall_outer_corner", [2, 1], 0, turn, flip)];
            let s = modules(&w, &content(), 2.0, &models);
            let p = s.plain.vertices[0].pos;
            (
                (p[0] * 100.0).round() / 100.0,
                p[1],
                (p[2] * 100.0).round() / 100.0,
            )
        };
        // the node's middle is (2, 2, 1) with levels 2 high; east of it, then turned clockwise to
        // the south, and mirrored to the west
        assert_eq!(at(0, false), (2.25, 2.0, 1.0));
        assert_eq!(at(1, false), (2.0, 2.0, 1.25));
        assert_eq!(at(0, true), (1.75, 2.0, 1.0));
    }

    /// `v` is a marker: a map laid with another solver version reads and draws the same, and
    /// keeps the number it had.
    #[test]
    fn the_wfc_version_changes_nothing_on_load() {
        let one = map("wall_outer_corner");
        let mut seven = one.clone();
        seven.wfc.insert("volume".into(), Wfc { seed: 7, v: 7 });
        let (a, b) = (WorldMap::from_record(&one), WorldMap::from_record(&seven));
        assert_eq!(a.modules, b.modules);
        assert_eq!(
            positions(&modules(&a, &content(), 1.0, &Models::new())),
            positions(&modules(&b, &content(), 1.0, &Models::new()))
        );
        assert_eq!(b.to_record().wfc["volume"], Wfc { seed: 7, v: 7 });
    }

    /// The editor's map keeps the lists: read and saved, as rows and as chunks, the same text.
    #[test]
    fn a_map_read_and_saved_again_keeps_its_lists() {
        let mut m = map("wall_outer_corner");
        m.strokes = vec![content::Stroke {
            style: "path".into(),
            points: vec![[1, 1], [7, 1]],
            ..Default::default()
        }];
        m.wfc.insert("stroke".into(), Wfc { seed: 3, v: 1 });
        let rows = m.with_rows(&m.cells(&[]));
        let w = WorldMap::from_record(&rows);
        assert_eq!(content::to_text(&w.to_record()), content::to_text(&rows));
        let (header, chunks) = Map {
            chunk: 8,
            ..rows.clone()
        }
        .with_chunks(&rows.cells(&[]));
        let w = WorldMap::from_chunks(&header, &chunks);
        let (h2, c2) = w.records();
        assert_eq!(
            (
                content::to_text(&h2),
                c2.iter().map(content::to_text).collect::<Vec<_>>()
            ),
            (
                content::to_text(&header),
                chunks.iter().map(content::to_text).collect::<Vec<_>>()
            )
        );
        assert_eq!(
            (w.blocks.len(), w.strokes.len(), w.modules.len(), h2.format),
            (1, 1, 1, content::WFC_FORMAT)
        );
    }

    /// The kit's meshes (`tools/blender/make_block_kit.py`) load, each inside its node's cube:
    /// on the cube's walls only where its blocks are (so it meets any neighbour, whose piece
    /// carries the same blocks on), inside its blocks everywhere else but clear of the walls (a
    /// chimney rising from a roof), and no face on a wall (the block's inner faces merged, not a
    /// box per block), within a triangle budget. A piece with an `overhang` may stand that far
    /// out of its blocks, walls included (a pent roof over a terrace, met by its own kind).
    #[test]
    fn the_kits_meshes_load_inside_their_blocks() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let content = content::disk::load(root);
        let half = content.world().level_height() as f32 / 2.0;
        let size = Vec3::new(0.5, half, 0.5);
        let eps = 1e-4;
        let mut seen = 0;
        for m in content.modules.iter().filter(|m| !m.mesh.is_empty() && m.layer == ModuleLayer::Volume) {
            let bytes = std::fs::read(root.join("content/assets").join(&m.mesh)).unwrap();
            let model = crate::gltf_in::load_model(&bytes, &model_key(&m.id)).unwrap();
            let code = occupancy_code(m).unwrap();
            // the filled blocks' low corners: bit `slab * 4 + place`, places nw, ne, sw, se
            let filled: Vec<Vec3> = (0..8)
                .filter(|b| code >> b & 1 == 1)
                .map(|b| Vec3::new(if b % 2 == 0 { -0.5 } else { 0.0 }, if b < 4 { -half } else { 0.0 }, if b % 4 < 2 { -0.5 } else { 0.0 }))
                .collect();
            // in a filled block, or within the piece's overhang of one
            let in_blocks = |p: Vec3| filled.iter().any(|&lo| p.distance(p.clamp(lo, lo + size)) <= m.overhang as f32 + eps);
            let on_wall = |p: Vec3| (p.abs() - size).abs().min_element() < eps;
            let mut tris = 0;
            for mesh in std::iter::once(&model.scene.plain).chain(model.scene.textured.values()) {
                for v in &mesh.vertices {
                    let p = Vec3::from(v.pos);
                    assert!(p.abs().cmple(size + eps).all(), "{}: {p} out of its cube", m.id);
                    if on_wall(p) {
                        assert!(in_blocks(p), "{}: {p} on a wall, off its blocks", m.id);
                    } else {
                        assert!(in_blocks(p) || (p.abs() - size).abs().min_element() > 0.1, "{}: {p} off its blocks, near a wall", m.id);
                    }
                }
                for t in mesh.indices.chunks(3) {
                    let ps: Vec<Vec3> = t.iter().map(|&i| Vec3::from(mesh.vertices[i as usize].pos)).collect();
                    let flat_on_wall = (0..3).any(|a| ps.iter().all(|p| (p[a].abs() - size[a]).abs() < eps) && ps.iter().all(|p| (p[a] - ps[0][a]).abs() < eps));
                    assert!(!flat_on_wall, "{}: a face on its cube's wall {ps:?}", m.id);
                    tris += 1;
                }
            }
            assert!(tris > 0 && tris <= 1500, "{}: {tris} triangles", m.id);
            seen += 1;
        }
        // the sample kit's 7 and the starter house kit's 56 (48 plain, 8 house pieces)
        assert!(seen >= 63, "the kit's meshes: {seen}");
    }

    // ------------------------------------------------------------ wall openings

    /// The triangles of a mesh: corners, and the normal their winding gives.
    fn tris(m: &Mesh) -> Vec<[Vec3; 3]> {
        m.indices.chunks(3).map(|t| std::array::from_fn(|i| Vec3::from(m.vertices[t[i] as usize].pos))).collect()
    }

    fn area(t: &[Vec3; 3]) -> f32 {
        (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0
    }

    /// Is the point (x, y) on the plane z = `z` covered by one of the triangles lying on it?
    fn covered(ts: &[[Vec3; 3]], z: f32, x: f32, y: f32) -> bool {
        ts.iter().filter(|t| t.iter().all(|p| (p.z - z).abs() < 1e-4)).any(|t| {
            let d = |a: Vec3, b: Vec3| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
            let (d0, d1, d2) = (d(t[0], t[1]), d(t[1], t[2]), d(t[2], t[0]));
            (d0 >= -1e-6 && d1 >= -1e-6 && d2 >= -1e-6) || (d0 <= 1e-6 && d1 <= 1e-6 && d2 <= 1e-6)
        })
    }

    /// The hole's box seen on the face z = `z`: covered all round just outside it, open just
    /// inside it and in its middle, and covered everywhere else on the face (`face`: x0, x1,
    /// y0, y1).
    fn assert_holed(ts: &[[Vec3; 3]], z: f32, (x0, x1, y0, y1): (f32, f32, f32, f32), face: (f32, f32, f32, f32)) {
        let k = 40;
        for i in 0..=k {
            let f = i as f32 / k as f32;
            let (x, y) = (x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
            for (px, py, open) in [(x, y0 - 0.003, false), (x, y1 + 0.003, false), (x0 - 0.003, y, false), (x1 + 0.003, y, false), (x, y0 + 0.003, true), (x, y1 - 0.003, true), (x0 + 0.003, y, true), (x1 - 0.003, y, true)] {
                let inside_face = px > face.0 + 1e-3 && px < face.1 - 1e-3 && py > face.2 + 1e-3 && py < face.3 - 1e-3;
                let inside_hole = px > x0 + 1e-3 && px < x1 - 1e-3 && py > y0 + 1e-3 && py < y1 - 1e-3;
                if inside_face && !(open && !inside_hole) {
                    assert_eq!(covered(ts, z, px, py), !open, "({px}, {py}) on z = {z}: {}", if open { "not cut" } else { "a crack" });
                }
            }
        }
        for i in 0..=k {
            for j in 0..=k {
                let (px, py) = (face.0 + (face.1 - face.0) * (i as f32 + 0.5) / (k + 1) as f32, face.2 + (face.3 - face.2) * (j as f32 + 0.5) / (k + 1) as f32);
                let in_hole = px > x0 - 1e-3 && px < x1 + 1e-3 && py > y0 - 1e-3 && py < y1 + 1e-3;
                if !in_hole {
                    assert!(covered(ts, z, px, py), "({px}, {py}) on z = {z}: lost outside the hole");
                }
            }
        }
    }

    /// A flat face (x 0 to 2, y 0 to 1 at z = 0, looking north) in many triangles with a
    /// texture's coordinates and colours running across it: the box cut out closes, with no
    /// crack, and what's cut keeps its coordinates where they were.
    #[test]
    fn a_box_cut_out_of_a_face_leaves_a_clean_hole() {
        let mut m = Mesh::default();
        let n = 6;
        for i in 0..n {
            for j in 0..n {
                let p = |a: usize, b: usize| Vec3::new(2.0 * a as f32 / n as f32, b as f32 / n as f32, 0.0);
                let base = m.vertices.len() as u32;
                for (a, b) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)] {
                    let q = p(a, b);
                    m.vertices.push(Vertex { pos: q.to_array(), normal: [0.0, 0.0, -1.0], uv: [q.x / 2.0, q.y], color: [q.x / 2.0, q.y, 0.5, 1.0], toon: 1.0, wind: [0; 4] });
                }
                m.indices.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
            }
        }
        let (lo, hi) = (Vec3::new(0.55, 0.2, -OUT), Vec3::new(1.3, 0.85, REACH));
        let cut = clip_mesh(&m, lo, hi);
        let ts = tris(&cut);
        let before: f32 = tris(&m).iter().map(area).sum();
        let after: f32 = ts.iter().map(area).sum();
        assert!((before - after - 0.75 * 0.65).abs() < 1e-4, "{before} - {after}");
        assert_holed(&ts, 0.0, (0.55, 1.3, 0.2, 0.85), (0.0, 2.0, 0.0, 1.0));
        // every vertex used keeps the face's own coordinates and colours for where it is
        for &i in &cut.indices {
            let v = cut.vertices[i as usize];
            assert!((v.uv[0] - v.pos[0] / 2.0).abs() < 1e-5 && (v.uv[1] - v.pos[1]).abs() < 1e-5, "{v:?}");
            assert!((v.color[0] - v.pos[0] / 2.0).abs() < 1e-5 && (v.color[1] - v.pos[1]).abs() < 1e-5 && v.toon == 1.0);
            assert_eq!(v.normal, [0.0, 0.0, -1.0]);
        }
        // wound as it was: every triangle still looks north
        for t in &ts {
            assert!((t[1] - t[0]).cross(t[2] - t[0]).z < 0.0 || area(t) < 1e-7);
        }
        assert!(ts.len() <= tris(&m).len() + 40, "{} triangles", ts.len());
        // a box clear of the face, or one only touching it, cuts nothing
        assert_eq!(clip_mesh(&m, Vec3::new(0.5, 0.2, 0.01), Vec3::new(1.0, 0.8, 0.5)).indices, m.indices);
        assert_eq!(clip_mesh(&m, Vec3::new(2.0, 0.2, -0.1), Vec3::new(3.0, 0.8, 0.5)).indices, m.indices);
    }

    /// The content of the project, its kit and props as committed.
    fn kit() -> (Content, f32, std::path::PathBuf) {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).to_path_buf();
        let content = content::disk::load(&root);
        let lh = content.world().level_height() as f32;
        (content, lh, root)
    }

    fn kit_model(content: &Content, root: &std::path::Path, id: &str) -> Model {
        let m = content.modules.get(id).unwrap();
        let bytes = std::fs::read(root.join("content/assets").join(&m.mesh)).unwrap();
        crate::gltf_in::load_model(&bytes, &model_key(id)).unwrap()
    }

    /// A wall of the kit's `house_wall` along the north face of cells 1 to 4 of row 2, two
    /// storeys of nodes high, and the opening on it.
    fn kit_wall(opening: content::WallOpening) -> WorldMap {
        let mut m = map("house_wall");
        m.width = 6;
        m.height = 4;
        m.terrain = vec!["gggggg".into(); 4];
        m.levels = vec!["000000".into(); 4];
        m.blocks = (1..=4).flat_map(|x| (0..2).map(move |s| Block { at: [x, 2], slab: s, style: String::new() })).collect();
        m.modules = (2..=4).flat_map(|x| (-1..=1).map(move |s| put("house_wall", [x, 2], s, 0, false))).collect();
        m.wall_openings = vec![opening];
        WorldMap::from_record(&m)
    }

    fn window(u: i32, w: u16) -> content::WallOpening {
        content::WallOpening { kind: "small_window".into(), at: [2, 2], side: "n".into(), slab: 0, u, v: 6, w, h: 0 }
    }

    /// The kit's own wall pieces, an opening put off the grid across two of them and a wide one
    /// across three: the hole is cut out of each piece where the box crosses it, closed all
    /// round, with the reveal and the window drawn in it, and the pieces stay under the budget.
    #[test]
    fn an_opening_cuts_the_kits_wall_pieces_it_spans() {
        let (content, lh, root) = kit();
        let mut models = Models::new();
        models.insert(model_key("house_wall"), kit_model(&content, &root, "house_wall"));
        let pieces = |w: &WorldMap| {
            let mut s = Scene::default();
            for p in &w.modules {
                s.append(&models[&model_key("house_wall")].scene, tile_placement(node_centre(p, lh), 0, false));
            }
            s
        };
        // u 2 from the east end of cell 2's north face: centre x 2.875, 13 wide, so x 2.469 to
        // 3.281 over the nodes at x 2 and 3; a 40 wide one (2.5 cells) at x 3 over 2, 3 and 4
        for (o, spans) in [(window(2, 0), 2), (window(0, 40), 3)] {
            let w = kit_wall(o.clone());
            let hole = Hole::of(&o, &content, lh).unwrap();
            let met: BTreeSet<i32> = w.modules.iter().filter(|p| hole.meets(piece_cube(p, lh))).map(|p| p.at[0]).collect();
            assert_eq!(met.len(), spans, "{o:?}: {met:?}");
            let drawn = modules(&w, &content, lh, &models);
            let whole = pieces(&w);
            // what's on the face's plane, z = 2, from x 1.5 to 4.5 (the nodes' cubes)
            let face = |s: &Scene| tris(&s.plain).into_iter().chain(s.textured.values().flat_map(tris)).filter(|t| t.iter().all(|p| (p.z - 2.0).abs() < 1e-4)).collect::<Vec<_>>();
            let (x0, x1) = (hole.lo.x, hole.hi.x);
            let (y0, y1) = (hole.lo.y, hole.hi.y);
            let cut_face: Vec<_> = face(&drawn);
            let lost: f32 = face(&whole).iter().map(area).sum::<f32>() - cut_face.iter().map(area).sum::<f32>();
            assert!((lost - (x1 - x0) * (y1 - y0)).abs() < 2e-3, "{o:?}: {lost}");
            // (the sill band and the bevels: checked off the pieces' ends and the storeys' tops)
            assert_holed(&cut_face, 2.0, (x0, x1, y0, y1), (1.6, 4.4, 0.1, 1.9));
            // the reveal closes it: four timber sides REVEAL deep and the dark back
            let back: Vec<_> = tris(&drawn.plain).into_iter().filter(|t| t.iter().all(|p| (p.z - (2.0 + REVEAL)).abs() < 1e-4)).collect();
            assert!((back.iter().map(area).sum::<f32>() - (x1 - x0) * (y1 - y0)).abs() < 1e-4);
            // the window stands in it (the prop's own model, or its stand-in of shapes)
            assert!(drawn.plain.vertices.iter().chain(drawn.textured.values().flat_map(|m| m.vertices.iter())).any(|v| v.toon == 1.0 && v.pos[2] < 2.0 - 1e-3 && v.pos[0] > x0 && v.pos[0] < x1));
            // the budget: a cut piece stays under the kit's 1500 triangles a piece, and grows by
            // a few dozen at most
            let count = |s: &Scene| s.plain.indices.len() / 3 + s.textured.values().map(|m| m.indices.len() / 3).sum::<usize>();
            for p in w.modules.iter().filter(|p| hole.meets(piece_cube(p, lh))) {
                let mut one = Scene::default();
                one.append(&models[&model_key("house_wall")].scene, tile_placement(node_centre(p, lh), 0, false));
                let (a, b) = (count(&one), count(&clip_scene(&one, &[&hole])));
                assert!(b <= 1500 && b <= a + 60, "{p:?}: {a} -> {b}");
            }
        }
    }

    /// Every piece of the kit, cut through its middle plane by a box looking north: nothing of it
    /// is left inside the box, it stays under budget, and none takes long.
    #[test]
    fn every_kit_piece_can_be_cut() {
        let (content, lh, root) = kit();
        let half = lh / 2.0;
        let (lo, hi) = (Vec3::new(-0.3, -half * 0.6, -OUT), Vec3::new(0.3, half * 0.6, REACH));
        let mut seen = 0;
        for m in content.modules.iter().filter(|m| !m.mesh.is_empty() && m.layer == ModuleLayer::Volume) {
            let s = kit_model(&content, &root, &m.id).scene;
            let cut = clip_scene(&s, &[&hole_at(lo, hi)]);
            for t in std::iter::once(&cut.plain).chain(cut.textured.values()).flat_map(tris) {
                let c = (t[0] + t[1] + t[2]) / 3.0;
                assert!(!(c.cmpgt(lo + 1e-3).all() && c.cmplt(hi - 1e-3).all()) || area(&t) < 1e-6, "{}: {t:?} left in the box", m.id);
            }
            let n = cut.plain.indices.len() / 3 + cut.textured.values().map(|m| m.indices.len() / 3).sum::<usize>();
            assert!(n <= 1500, "{}: {n} triangles", m.id);
            seen += 1;
        }
        assert!(seen >= 63, "{seen}");
    }

    /// A hole with only its box (for cutting by hand).
    fn hole_at(lo: Vec3, hi: Vec3) -> Hole {
        Hole { cell: [0, 0], side: "n".into(), kind: String::new(), lo, hi, out: Vec3::NEG_Z, foot: Vec3::ZERO, width: 0.0, height: 0.0, stretch: [1.0, 1.0], through: false }
    }

    /// A wall one block thick along row 2 (cells 1 to 4, two slabs high), with its pieces on
    /// both faces and `openings` on it, the doors known (`know_doors`). Drawn without models,
    /// its pieces are boxes, whose sides on the node cubes' middle plane (z 2.5) stand inside
    /// the wall.
    fn thick_wall(content: &Content, openings: Vec<content::WallOpening>) -> WorldMap {
        let mut m = map("house_wall");
        (m.width, m.height) = (6, 5);
        m.terrain = vec!["gggggg".into(); 5];
        m.levels = vec!["000000".into(); 5];
        m.blocks = (1..=4).flat_map(|x| (0..2).map(move |s| Block { at: [x, 2], slab: s, style: String::new() })).collect();
        m.modules = (1..=5).flat_map(|x| [(2, 0), (3, 2)].into_iter().flat_map(move |(z, turn)| (-1..=1).map(move |s| put("house_wall", [x, z], s, turn, false)))).collect();
        m.wall_openings = openings;
        let mut w = WorldMap::from_record(&m);
        w.know_doors(content);
        w
    }

    /// A door on each face of a wall one block thick (the walker's way through it): the hole is
    /// cut through the whole block, with no dark back, nothing of the wall left between the two
    /// faces, and the reveal's timber running from one face to the other. A door on one face
    /// only is a niche, closed by its back as before, and its middle plane stays.
    #[test]
    fn a_door_through_a_wall_is_cut_through_and_drawn_open() {
        let (content, lh, _) = kit();
        let door = |side: &str| content::WallOpening { kind: "glass_door".into(), at: [2, 2], side: side.into(), slab: 0, u: 8, v: 0, w: 0, h: 0 };
        let all = |s: &Scene| tris(&s.plain).into_iter().chain(s.textured.values().flat_map(tris)).collect::<Vec<_>>();
        let has = |s: &Scene, rgba: [f32; 4], z: Option<f32>| s.plain.vertices.iter().any(|v| v.color == rgba && z.is_none_or(|z| (v.pos[2] - z).abs() < 1e-4));
        let hole = Hole::of(&door("s"), &content, lh).unwrap();
        // inside the door's rectangle, between the faces (z 2 and 3) and clear of the props on them
        let between = |t: &[Vec3; 3]| {
            let c = (t[0] + t[1] + t[2]) / 3.0;
            c.x > hole.lo.x + 1e-3 && c.x < hole.hi.x - 1e-3 && c.y > hole.lo.y + 1e-3 && c.y < hole.hi.y - 1e-3 && c.z > 2.2 && c.z < 2.8
        };
        let niche = thick_wall(&content, vec![door("s")]);
        assert_eq!(niche.door_through(2, 2, 0), None);
        assert!(!goes_through(&niche, &content, &door("s")));
        let drawn = modules(&niche, &content, lh, &Models::new());
        assert!(has(&drawn, BACK, Some(3.0 - REVEAL)), "a niche keeps its back");
        assert!(all(&drawn).iter().any(between), "and the wall's middle stays behind it");

        let w = thick_wall(&content, vec![door("n"), door("s")]);
        assert_eq!(w.door_through(2, 2, 0), Some(2));
        assert!(w.wall_openings.iter().all(|o| goes_through(&w, &content, o)));
        let h = holes(&w, &content, lh);
        assert!(h.iter().all(|h| h.through && h.lo.z < 2.0 - OUT + 1e-4 && h.hi.z > 3.0 + OUT - 1e-4), "{h:?}");
        let drawn = modules(&w, &content, lh, &Models::new());
        assert!(!has(&drawn, BACK, None), "no back");
        let left: Vec<_> = all(&drawn).into_iter().filter(between).collect();
        assert!(left.is_empty(), "{left:?}");
        assert!(has(&drawn, TIMBER, Some(2.0)) && has(&drawn, TIMBER, Some(3.0)), "the reveal runs face to face");
        // a window on each face: no way through, each closed by its back
        let window = |side: &str| content::WallOpening { kind: "small_window".into(), v: 6, ..door(side) };
        let windows = thick_wall(&content, vec![window("n"), window("s")]);
        assert!(holes(&windows, &content, lh).iter().all(|h| !h.through));
        assert!(has(&modules(&windows, &content, lh, &Models::new()), BACK, None));
    }

    /// A half-timbered-style piece made here (the K-section kit is not in content yet): a
    /// plaster face in a fine grid and timber beams sunk into it (posts, rails and a brace,
    /// each a box, as the style's "relief is a recess"), cut by a window across beams. Measures
    /// the cost (printed with `--nocapture`) and checks that what's cut is closed by the
    /// reveal: every cut end of a beam lies on the hole's sides, inside the reveal's depth.
    #[test]
    fn a_half_timbered_piece_is_cut_cheaply_and_its_beams_end_in_the_reveal() {
        let mut m = Mesh::default();
        let plaster = [0.86, 0.8, 0.68, 1.0];
        // the face, x and y -0.5 to 0.5 at z = 0, looking north, in 24 by 24 quads
        let n = 24;
        for i in 0..n {
            for j in 0..n {
                let p = |a: usize, b: usize| Vec3::new(a as f32 / n as f32 - 0.5, b as f32 / n as f32 - 0.5, 0.0);
                quad_toward(&mut m, [p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1)], Vec3::NEG_Z, plaster);
            }
        }
        // beams sunk 0.03 to 0.0: two posts, two rails, a stepped brace of eight blocks
        let mut beams = vec![(Vec3::new(-0.45, -0.5, 0.0), Vec3::new(-0.35, 0.5, 0.03)), (Vec3::new(0.3, -0.5, 0.0), Vec3::new(0.4, 0.5, 0.03))];
        beams.push((Vec3::new(-0.5, -0.1, 0.0), Vec3::new(0.5, -0.02, 0.03)));
        beams.push((Vec3::new(-0.5, 0.3, 0.0), Vec3::new(0.5, 0.38, 0.03)));
        for k in 0..8 {
            let x = -0.35 + k as f32 * 0.08;
            let y = -0.45 + k as f32 * 0.1;
            beams.push((Vec3::new(x, y, 0.0), Vec3::new(x + 0.09, y + 0.11, 0.03)));
        }
        for &(lo, hi) in &beams {
            // (the beam's face a hair out of the plaster's, toward the street: drawn over it)
            crate::buildings::aabb(&mut m, lo - Vec3::Z * 0.002, hi, [0.42, 0.28, 0.17, 1.0]);
        }
        let s = Scene::from(m);
        let before = s.plain.indices.len() / 3;
        let (lo, hi) = (Vec3::new(-0.2, -0.25, -OUT), Vec3::new(0.2, 0.35, REACH));
        let hole = hole_at(lo, hi);
        let start = std::time::Instant::now();
        let runs = 50;
        let mut cut = Scene::default();
        for _ in 0..runs {
            cut = clip_scene(&s, &[&hole]);
        }
        let each = start.elapsed().as_secs_f64() * 1000.0 / runs as f64;
        let after = cut.plain.indices.len() / 3;
        println!("half-timbered piece: {before} triangles -> {after} after the cut, {each:.3} ms a cut");
        assert!(after <= 1500 && after <= before + 120, "{before} -> {after}");
        // the cut ends of the beams: every new vertex lies on the box's sides, from the face to
        // the beams' depth, which is inside the reveal's (so the reveal's sides close them)
        let old: BTreeSet<[u32; 3]> = s.plain.vertices.iter().map(|v| v.pos.map(f32::to_bits)).collect();
        for v in cut.plain.vertices.iter().filter(|v| !old.contains(&v.pos.map(f32::to_bits))) {
            let p = Vec3::from(v.pos);
            let on_side = (p.x - lo.x).abs() < 1e-4 || (p.x - hi.x).abs() < 1e-4 || (p.y - lo.y).abs() < 1e-4 || (p.y - hi.y).abs() < 1e-4;
            assert!(on_side && p.z >= -0.0021 && p.z <= REVEAL, "{p}");
        }
        assert!(each < 5.0, "{each} ms a cut");
    }

    /// A map without openings draws its pieces exactly as before; one with an opening of a kind
    /// that is no prop draws nothing for it and cuts nothing (the check reports it).
    #[test]
    fn no_openings_no_cut() {
        let (content, lh, root) = kit();
        let mut models = Models::new();
        models.insert(model_key("house_wall"), kit_model(&content, &root, "house_wall"));
        let mut w = kit_wall(window(2, 0));
        w.wall_openings.clear();
        let mut plain = Scene::default();
        for p in &w.modules {
            plain.append(&models[&model_key("house_wall")].scene, tile_placement(node_centre(p, lh), 0, false));
        }
        assert_eq!(positions(&modules(&w, &content, lh, &models)), positions(&plain));
        w.wall_openings = vec![content::WallOpening { kind: "no_such_prop".into(), ..window(2, 0) }];
        assert_eq!(positions(&modules(&w, &content, lh, &models)), positions(&plain));
    }

    /// Every piece laid is drawn toon, as every prop and building is: the kit's model pieces,
    /// the plain boxes of a piece whose id no module has, the pieces a window cuts and the
    /// window in its hole, plain and textured meshes alike.
    #[test]
    fn every_laid_piece_is_toon() {
        let (content, lh, root) = kit();
        let mut models = Models::new();
        models.insert(model_key("house_wall"), kit_model(&content, &root, "house_wall"));
        let mut w = kit_wall(window(2, 0));
        // a stale piece at the wall's west end, drawn as boxes for the blocks of cell (1, 2)
        w.modules.push(put("wall_gone", [1, 2], 0, 0, false));
        assert_eq!(look(&w, &content, &w.modules[w.modules.len() - 1], &models), Look::Boxes(0b1000_1000));
        let drawn = modules(&w, &content, lh, &models);
        let all: Vec<&Vertex> = drawn.plain.vertices.iter().chain(drawn.textured.values().flat_map(|m| m.vertices.iter())).collect();
        let off: Vec<_> = all.iter().filter(|v| v.toon != 1.0).collect();
        assert!(off.is_empty(), "{} of {} vertices not toon, e.g. {:?}", off.len(), all.len(), off.first());
        // the boxes are there (west of the walls' nodes), and a model piece the window misses
        // (the node at x 4: its cube x 3.5 to 4.5, clear of the hole and the boxes)
        assert!(drawn.plain.vertices.iter().any(|v| v.color == PLAIN && v.pos[0] < 1.5 + 1e-4));
        assert!(all.iter().any(|v| v.pos[0] > 3.5 + 1e-3));
    }

    /// The hole on each side: its box on the face's line from `OUT` out to `REACH` in, its
    /// rectangle where the record says (`WallOpening::span`), the prop stretched to a size of
    /// its own.
    #[test]
    fn a_hole_stands_on_its_face() {
        let (content, lh, _) = kit();
        let door = |side: &str, w: u16| content::WallOpening { kind: "glass_door".into(), at: [3, 5], side: side.into(), slab: 1, u: 8, v: 0, w, h: 0 };
        let h = Hole::of(&door("s", 0), &content, lh).unwrap();
        // the south face of cell (3, 5) is at z 6, its middle at x 3.5; 13 wide, 27 high
        assert_eq!(h.out, Vec3::Z);
        assert!((h.foot - Vec3::new(3.5, lh, 6.0)).length() < 1e-5, "{:?}", h.foot);
        assert!((h.width - 13.0 / 16.0).abs() < 1e-5 && (h.height - 27.0 / 16.0 * lh).abs() < 1e-5);
        assert!((h.lo.z - (6.0 - REACH)).abs() < 1e-5 && (h.hi.z - (6.0 + OUT)).abs() < 1e-5);
        let h = Hole::of(&door("w", 26), &content, lh).unwrap();
        assert_eq!(h.out, Vec3::NEG_X);
        assert!((h.foot - Vec3::new(3.0, lh, 5.5)).length() < 1e-5, "{:?}", h.foot);
        assert!((h.lo.x - (3.0 - OUT)).abs() < 1e-5 && (h.hi.x - (3.0 + REACH)).abs() < 1e-5);
        assert_eq!(h.stretch, [2.0, 1.0]);
        let e = Hole::of(&door("e", 0), &content, lh).unwrap();
        assert!((e.lo.x - (4.0 - REACH)).abs() < 1e-5 && (e.hi.x - (4.0 + OUT)).abs() < 1e-5);
        assert!(Hole::of(&door("up", 0), &content, lh).is_none());
        // its reveal: four sides and the back, each looking into the hole
        let s = hole_scene(&Hole::of(&door("s", 0), &content, lh).unwrap(), &Content::default(), &Models::new());
        assert_eq!(s.plain.indices.len() / 3, 10);
        assert!(s.plain.vertices.iter().all(|v| v.toon == 1.0));
        let middle = Vec3::new(3.5, lh + 27.0 / 32.0 * lh, 6.0 - REVEAL / 2.0);
        for t in tris(&s.plain) {
            let c = (t[0] + t[1] + t[2]) / 3.0;
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            assert!(n.dot(middle - c) > 0.0 || (c.z - (6.0 - REVEAL)).abs() < 1e-5 && n.z > 0.0, "{t:?}");
        }
    }

    /// The helper the place step pins with: a solver's window piece the box cuts into becomes a
    /// plain wall pinned by hand, turned and mirrored as it was; pieces the box misses stay.
    #[test]
    fn the_window_pieces_under_an_opening_are_pinned_plain() {
        let (content, lh, _) = kit();
        let mut w = kit_wall(window(2, 0));
        for p in w.modules.iter_mut() {
            p.module = WINDOW_PIECE.into();
            p.turn = 2;
            p.flip = true;
        }
        let hole = Hole::of(&w.wall_openings[0], &content, lh).unwrap();
        let under = windows_under(&w, &hole, lh);
        assert_eq!(under.iter().map(|&i| (w.modules[i].at[0], w.modules[i].slab)).collect::<Vec<_>>(), vec![(2, -1), (2, 0), (3, -1), (3, 0)]);
        assert_eq!(pin_walls(&mut w, &hole, lh), 4);
        for (i, p) in w.modules.iter().enumerate() {
            let pinned = under.contains(&i);
            assert_eq!((p.module.as_str(), p.by_hand, p.turn, p.flip), (if pinned { WALL_PIECE } else { WINDOW_PIECE }, pinned, 2, true));
        }
        assert!(windows_under(&w, &hole, lh).is_empty());
    }

    /// Drawing what's laid lays nothing: no solver, no kit, here or where a map is read.
    #[test]
    fn drawing_and_reading_a_map_never_solve() {
        // (the names pieced together, or this test would find itself)
        let names = [
            ["wfc", "::"].concat(),
            ["kit", "::"].concat(),
            ["Problem", "::"].concat(),
            [".sol", "ve("].concat(),
        ];
        for (file, text) in [
            ("laid.rs", include_str!("laid.rs")),
            ("lib.rs", include_str!("lib.rs")),
            // the game's play path: drawing the stream, loading models, walking
            ("stream.rs", include_str!("../../game/src/mapedit/stream.rs")),
            ("models.rs", include_str!("../../game/src/mapedit/models.rs")),
            ("walk.rs", include_str!("../../game/src/mapedit/walk.rs")),
            ("mesh.rs", include_str!("mesh.rs")),
        ] {
            let body = text.split("#[cfg(test)]").next().unwrap();
            for name in &names {
                assert!(!body.contains(name.as_str()), "{file} calls {name}");
            }
        }
    }
}
