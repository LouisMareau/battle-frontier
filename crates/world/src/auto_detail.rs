//! The auto-detail layer's slots: the places a detail piece (a railing's span or post, a trim
//! along a wall's foot, a tuft at a grass border) may stand, worked out from what the volume
//! and curve layers left on a map, each with the tags a piece's `needs` are checked against.
//! Contract: `docs/research/auto-detail.md` (findings 14 to 19, 29).
//!
//! Every position is in half cells from the map's north-west corner (as `RailingPut::at` and
//! `Stroke::points`): a cell corner is even/even (a vertex slot), the middle of a cell's edge
//! one even and one odd (an edge slot), a cell's middle odd/odd (a cell slot, and a block face
//! slot with its face in `dir`). The generators are pure (they read the map and the content,
//! change nothing, never solve), integer only, and give their slots in one total order
//! (`Slot::cmp`): no hash map is iterated, so the same map gives the same slots, whatever order
//! its buildings and strokes are listed in.
//!
//! What each reads: `hole_edges` the buildings' railed holes (exactly `bake::railed_edges`),
//! `cliff_edges` the ground's levels and the blocks' tops, `stroke_edges` and `cell_slots` the
//! strokes' footprints (`stroke_ground::footprint`) and the terrains, `face_slots` the blocks
//! and the up faces' tags of the volume modules laid on them, `vertices` the edge slots of one
//! group. Which tag each rule raises is code for now: a content table of tag rules (design
//! finding 17) can take it over without moving a slot.

use std::collections::{BTreeMap, BTreeSet};

use content::socket::{Dir, Tag};
use content::{Content, Level, FLOOR_LEVELS};

use crate::{bake, railings, stroke_ground, WorldMap};

/// What a slot is, in the slots' order: vertices first, then edges, cells, faces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SlotKind {
    Vertex,
    Edge,
    Cell,
    Face,
}

/// A place a detail piece may stand. `at` in half cells from the map's north-west corner,
/// `slab` the level it stands on, `dir` a direction as `socket::Dir` numbers them (an edge:
/// the side what its tags name lies on, the hole, the drop or the stroke; a face: the face;
/// 0 otherwise). `source` names the group it belongs to with `style` (`hole:<building>:<floor>`,
/// `cliff`, `stroke:<style>`, `block`, `cell`): the pieces of one group are solved together.
/// `tags`: sorted, each once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub kind: SlotKind,
    pub at: [i32; 2],
    pub slab: i32,
    pub dir: u8,
    pub source: String,
    pub style: String,
    pub tags: Vec<String>,
}

impl Slot {
    /// Where it is, in the slots' order: kind, slab, row by row, then the direction.
    pub fn key(&self) -> (SlotKind, i32, i32, i32, u8) {
        (self.kind, self.slab, self.at[1], self.at[0], self.dir)
    }

    pub fn has(&self, tag: &str) -> bool {
        self.tags.binary_search_by(|t| t.as_str().cmp(tag)).is_ok()
    }

    fn new(kind: SlotKind, at: [i32; 2], slab: i32, dir: Dir, source: &str, style: &str, tags: BTreeSet<&str>) -> Slot {
        Slot { kind, at, slab, dir: dir.index() as u8, source: source.into(), style: style.into(), tags: tags.into_iter().map(String::from).collect() }
    }
}

impl PartialOrd for Slot {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The total order: `key`, then (two groups' vertices may share a point) the group and the tags.
impl Ord for Slot {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.key(), &self.source, &self.style, &self.tags).cmp(&(other.key(), &other.source, &other.style, &other.tags))
    }
}

/// The four steps to a cell's neighbours and the direction each goes, north first.
const SIDES: [((i32, i32), Dir); 4] = [((0, -1), Dir::North), ((1, 0), Dir::East), ((0, 1), Dir::South), ((-1, 0), Dir::West)];

/// The edge between cell `c` and its neighbour a step `d` away, in half cells.
fn edge_at(c: (i32, i32), d: (i32, i32)) -> [i32; 2] {
    [2 * c.0 + 1 + d.0, 2 * c.1 + 1 + d.1]
}

/// An edge slot's two end points (grid points, not half cells), the lower first.
pub fn ends(at: [i32; 2]) -> ((i32, i32), (i32, i32)) {
    if at[0].rem_euclid(2) == 0 {
        ((at[0] / 2, (at[1] - 1).div_euclid(2)), (at[0] / 2, (at[1] + 1).div_euclid(2)))
    } else {
        (((at[0] - 1).div_euclid(2), at[1] / 2), ((at[0] + 1).div_euclid(2), at[1] / 2))
    }
}

/// The group name of a building's floor's holes.
fn hole_source(b: &content::Building, f: usize) -> String {
    format!("hole:{}:{f}", b.id)
}

/// Every slot of a map, in their order: the edges of the four generators, the vertices of their
/// groups, the cells and the block faces.
pub fn slots(map: &WorldMap, content: &Content) -> Vec<Slot> {
    let mut edges = hole_edges(map, content);
    edges.extend(cliff_edges(map));
    edges.extend(stroke_edges(map, content));
    let at_wall = |source: &str, p: (i32, i32)| {
        let Some(id) = source.strip_prefix("hole:").and_then(|s| s.rsplit_once(':')).map(|(id, _)| id) else { return false };
        map.buildings.iter().find(|b| b.id == id).is_some_and(|b| bake::at_wall(b, (p.0 - b.at[0], p.1 - b.at[1])))
    };
    let mut out = vertices(&edges, &at_wall);
    out.extend(edges);
    out.extend(cell_slots(map, content));
    out.extend(face_slots(map, content));
    out.sort();
    out
}

/// The edges of the buildings' railed holes (`bake::railed_edges`, edge for edge), each of its
/// hole's railing style, on the floor's slab (`level + floor * FLOOR_LEVELS`), `dir` toward the
/// hole: tagged `hole_edge`.
pub fn hole_edges(map: &WorldMap, content: &Content) -> Vec<Slot> {
    let mut out = vec![];
    for b in &map.buildings {
        for f in 0..b.floors.len() {
            let cells = bake::floor_cells(b, f, content);
            let source = hole_source(b, f);
            let slab = b.level as i32 + f as i32 * FLOOR_LEVELS as i32;
            for e in bake::railed_edges(b, f, &cells.open, &cells.wells) {
                let ((ax, az), (bx, bz)) = (e.a, e.b);
                let at = [ax + bx + 2 * b.at[0], az + bz + 2 * b.at[1]];
                // the hole is the open cell beside it: the one railed_edges came from
                let (c0, c1) = if ax == bx { ((ax - 1, az), (ax, az)) } else { ((ax, az - 1), (ax, az)) };
                let hole = if cells.open.contains(&c1) { c1 } else { c0 };
                let other = if hole == c1 { c0 } else { c1 };
                let dir = SIDES.iter().find(|(d, _)| (other.0 + d.0, other.1 + d.1) == hole).map(|s| s.1).unwrap_or(Dir::North);
                out.push(Slot::new(SlotKind::Edge, at, slab, dir, &source, &e.style, BTreeSet::from(["hole_edge"])));
            }
        }
    }
    out.sort();
    out.dedup_by(|a, b| a.key() == b.key() && a.source == b.source);
    out
}

/// How high a cell's column stands and whether a block is its top: its ground, or the top of
/// its highest block above it. None off the map and on the Abyss.
fn column_top(map: &WorldMap, x: i32, z: i32) -> Option<(i32, bool)> {
    let ground = map.ground_at(x, z)? as i32;
    let block = map.blocks_in(x, z).iter().map(|b| b.slab as i32 + 1).max().filter(|&t| t > ground);
    Some(block.map_or((ground, false), |t| (t, true)))
}

/// The tops of drops: an edge slot between two side-by-side cells whose columns' tops are a
/// level or more apart, on the higher one's top, `dir` toward the lower: tagged `cliff_top`,
/// and `block_top` where the higher top is a block's. None beside the Abyss, the map's edge or
/// a ramp (a slope, no drop), nor where the higher cell is a building's.
pub fn cliff_edges(map: &WorldMap) -> Vec<Slot> {
    let mut out = vec![];
    let in_building = |x: i32, z: i32| map.buildings.iter().any(|b| b.has(x - b.at[0], z - b.at[1]));
    for z in 0..map.height as i32 {
        for x in 0..map.width as i32 {
            for (d, dir) in [((1, 0), Dir::East), ((0, 1), Dir::South)] {
                let n = (x + d.0, z + d.1);
                let (Some(a), Some(b)) = (column_top(map, x, z), column_top(map, n.0, n.1)) else { continue };
                if a.0 == b.0 || map.ramp_at(x, z).is_some() || map.ramp_at(n.0, n.1).is_some() {
                    continue;
                }
                let ((top, block), high, dir) = if a.0 > b.0 { (a, (x, z), dir) } else { (b, n, dir.opposite()) };
                if in_building(high.0, high.1) {
                    continue;
                }
                let mut tags = BTreeSet::from(["cliff_top"]);
                if block {
                    tags.insert("block_top");
                }
                out.push(Slot::new(SlotKind::Edge, edge_at((x, z), d), top, dir, "cliff", "", tags));
            }
        }
    }
    out.sort();
    out
}

/// The tag a stroke's kind raises beside it (`StrokeStyle::kind`).
fn side_tag(kind: &str) -> Option<&'static str> {
    match kind {
        "path" => Some("path_side"),
        "river" => Some("water_side"),
        "wall" => Some("wall_side"),
        "fence" => Some("fence_side"),
        _ => None,
    }
}

/// Each style's footprint on the map, by style (strokes of a style no settings know are left
/// out): one flag a cell, row by row.
fn footprints(map: &WorldMap, content: &Content) -> BTreeMap<String, (String, Vec<bool>)> {
    let styles = content.world().strokes.0;
    let mut out: BTreeMap<String, (String, Vec<bool>)> = BTreeMap::new();
    for s in &map.strokes {
        let Some(style) = styles.get(&s.style) else { continue };
        let (_, on) = out.entry(s.style.clone()).or_insert_with(|| (style.kind.clone(), vec![false; map.width * map.height]));
        for (x, z) in stroke_ground::footprint(s, (map.width, map.height)) {
            on[z as usize * map.width + x as usize] = true;
        }
    }
    out
}

/// The sides of the strokes: an edge slot between a cell of a style's footprint and a neighbour
/// on the map outside it, of the stroke's style, on the outside cell's ground (the inside's
/// where that's the Abyss), `dir` toward the stroke: tagged `path_side`, `water_side`,
/// `wall_side` or `fence_side` by the style's kind. Strokes of one style are one footprint, so
/// two paths crossing have no sides between them.
pub fn stroke_edges(map: &WorldMap, content: &Content) -> Vec<Slot> {
    let mut out = vec![];
    for (style, (kind, on)) in footprints(map, content) {
        let Some(tag) = side_tag(&kind) else { continue };
        let source = format!("stroke:{style}");
        for z in 0..map.height as i32 {
            for x in 0..map.width as i32 {
                if !on[z as usize * map.width + x as usize] {
                    continue;
                }
                for ((dx, dz), dir) in SIDES {
                    let n = (x + dx, z + dz);
                    if !map.inside(n.0, n.1) || on[n.1 as usize * map.width + n.0 as usize] {
                        continue;
                    }
                    let Some(slab) = map.ground_at(n.0, n.1).or(map.ground_at(x, z)) else { continue };
                    out.push(Slot::new(SlotKind::Edge, edge_at((x, z), (dx, dz)), slab as i32, dir.opposite(), &source, &style, BTreeSet::from([tag])));
                }
            }
        }
    }
    out.sort();
    out
}

/// The vertex slots of edge slots: each group's (source, style, slab) points where its edges
/// end, tagged with the point's kind (`railings::junction`: `end`, `line`, `corner`, `tee`,
/// `cross`, or `wall` where at most one edge ends at a point `at_wall` says is on its group's
/// building's outline). Every point gets one: whether some piece stands on its kind is the
/// pieces' to say (a railing's point no post stands on has an empty domain and no node).
pub fn vertices(edges: &[Slot], at_wall: &dyn Fn(&str, (i32, i32)) -> bool) -> Vec<Slot> {
    let mut groups: BTreeMap<(&str, &str, i32), Vec<railings::Span>> = BTreeMap::new();
    for e in edges.iter().filter(|e| e.kind == SlotKind::Edge) {
        groups.entry((&e.source, &e.style, e.slab)).or_default().push(ends(e.at));
    }
    let mut out = vec![];
    for ((source, style, slab), mut spans) in groups {
        spans.sort();
        spans.dedup();
        for (p, kind) in railings::junctions(&spans, &|p| at_wall(source, p)) {
            out.push(Slot::new(SlotKind::Vertex, [2 * p.0, 2 * p.1], slab, Dir::North, source, style, BTreeSet::from([kind])));
        }
    }
    out.sort();
    out
}

/// Is slab `s` of a cell filled: its ground (`WorldMap::solid`) or a block?
fn filled(map: &WorldMap, x: i32, z: i32, s: i32) -> bool {
    let Ok(s) = Level::try_from(s) else { return s < 0 };
    map.solid(x, z, s) || (map.inside(x, z) && map.block_at(x, z, s).is_some())
}

/// The names of the tags on the up faces of the volume modules whose high slab holds block
/// `(x, z, s)` (the four nodes at its corners, a slab lower): what its top says it is (a face
/// tagged `ridge`). An up face stays up however a module is turned or mirrored.
fn up_tags(map: &WorldMap, content: &Content, x: i32, z: i32, s: Level) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(low) = s.checked_sub(1) else { return out };
    for at in [[x, z], [x + 1, z], [x, z + 1], [x + 1, z + 1]] {
        let Some(put) = map.laid_at(at, low) else { continue };
        let Some(m) = content.modules.get(&put.module) else { continue };
        if let Some(tag) = m.tags.get("up").and_then(Tag::parse) {
            out.insert(tag.name);
        }
    }
    out
}

/// The faces of the blocks that show: a face slot on each face of a block with nothing filled
/// beyond it (no block, no ground), at the block's cell, its slab, `dir` the face, of the
/// block's style: tagged `exposed`; `grounded` when the ground fills the slab under the block;
/// a side face `wall_base` when grounded; the up face `roof`, plus the names of the tags on the
/// up faces of the modules laid over it (`up_tags`); the down face `underside`.
pub fn face_slots(map: &WorldMap, content: &Content) -> Vec<Slot> {
    let mut out = vec![];
    for b in map.blocks.iter().filter(|b| map.inside(b.at[0], b.at[1])) {
        let ([x, z], s) = (b.at, b.slab as i32);
        let grounded = map.solid(x, z, b.slab.saturating_sub(1)) && b.slab != Level::MIN;
        for dir in Dir::ALL {
            let beyond = match dir {
                Dir::Up => (x, z, s + 1),
                Dir::Down => (x, z, s - 1),
                side => {
                    let (d, _) = SIDES.iter().find(|(_, sd)| *sd == side).copied().unwrap();
                    (x + d.0, z + d.1, s)
                }
            };
            if filled(map, beyond.0, beyond.1, beyond.2) {
                continue;
            }
            let mut tags: BTreeSet<&str> = BTreeSet::from(["exposed"]);
            if grounded {
                tags.insert("grounded");
            }
            let up = if dir == Dir::Up { up_tags(map, content, x, z, b.slab) } else { BTreeSet::new() };
            match dir {
                Dir::Up => {
                    tags.insert("roof");
                    tags.extend(up.iter().map(String::as_str));
                }
                Dir::Down => {
                    tags.insert("underside");
                }
                _ if grounded => {
                    tags.insert("wall_base");
                }
                _ => {}
            }
            out.push(Slot::new(SlotKind::Face, [2 * x + 1, 2 * z + 1], s, dir, "block", &b.style, tags));
        }
    }
    out.sort();
    out
}

/// Is a terrain grass (drawn as grass, meadow or tall grass)?
fn grassy(content: &Content, id: &str) -> bool {
    content.terrains.get(id).is_some_and(|t| matches!(t.pattern.as_str(), "grass" | "meadow" | "tall"))
}

/// The cells' slots: on each cell with ground (not the Abyss, nor a building's), on its ground,
/// tagged: `grass_border` (grass, on no stroke, beside a path, wall or fence), `path_side`
/// (beside a path, not on one), `wall_base` (beside a wall or fence, not on one, or against a
/// block's side standing on the same ground), `scatter` (grass, on no stroke and under no
/// block), `open` (on no stroke and under no block, and its four neighbours the same: same
/// ground, no stroke, no block). A cell with no tag has no slot.
pub fn cell_slots(map: &WorldMap, content: &Content) -> Vec<Slot> {
    let prints = footprints(map, content);
    let on = |kinds: &[&str], x: i32, z: i32| map.inside(x, z) && prints.values().any(|(k, on)| kinds.contains(&k.as_str()) && on[z as usize * map.width + x as usize]);
    let stroked = |x: i32, z: i32| on(&["path", "river", "wall", "fence"], x, z);
    let blocked = |x: i32, z: i32, g: Level| map.inside(x, z) && map.block_at(x, z, g).is_some();
    let in_building = |x: i32, z: i32| map.buildings.iter().any(|b| b.has(x - b.at[0], z - b.at[1]));
    let mut out = vec![];
    for z in 0..map.height as i32 {
        for x in 0..map.width as i32 {
            let Some(g) = map.ground_at(x, z) else { continue };
            if in_building(x, z) {
                continue;
            }
            let grass = map.terrain_at(x, z).is_some_and(|t| grassy(content, t));
            let near = |kinds: &[&str]| !on(kinds, x, z) && SIDES.iter().any(|((dx, dz), _)| on(kinds, x + dx, z + dz));
            let here_free = !stroked(x, z) && !blocked(x, z, g);
            let mut tags = BTreeSet::new();
            if grass && !stroked(x, z) && SIDES.iter().any(|((dx, dz), _)| on(&["path", "wall", "fence"], x + dx, z + dz)) {
                tags.insert("grass_border");
            }
            if near(&["path"]) {
                tags.insert("path_side");
            }
            if near(&["wall", "fence"]) || (!blocked(x, z, g) && SIDES.iter().any(|((dx, dz), _)| blocked(x + dx, z + dz, g))) {
                tags.insert("wall_base");
            }
            if grass && here_free {
                tags.insert("scatter");
            }
            let same = |(dx, dz): (i32, i32)| {
                let n = (x + dx, z + dz);
                map.ground_at(n.0, n.1) == Some(g) && !stroked(n.0, n.1) && !blocked(n.0, n.1, g)
            };
            if here_free && SIDES.iter().all(|(d, _)| same(*d)) {
                tags.insert("open");
            }
            if !tags.is_empty() {
                out.push(Slot::new(SlotKind::Cell, [2 * x + 1, 2 * z + 1], g as i32, Dir::North, "cell", "", tags));
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use content::{Block, Building, Floor, Space, Stroke, Terrain};

    use super::*;

    /// A map `w` by `h` of grass at level 0, and content that knows grass and dirt.
    fn field(w: usize, h: usize) -> (WorldMap, Content) {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), name: "Grass".into(), pattern: "grass".into(), ..Default::default() }, Space::Content);
        c.terrains.put(Terrain { id: "dirt".into(), name: "Dirt".into(), pattern: "dirt".into(), ..Default::default() }, Space::Content);
        (WorldMap::new("t", "T", w, h, "grass"), c)
    }

    /// A slot's kind, place, slab, direction and tags, to compare in one line.
    fn brief(s: &Slot) -> String {
        format!("{:?} {},{} s{} d{} {}", s.kind, s.at[0], s.at[1], s.slab, s.dir, s.tags.join("+"))
    }

    fn briefs(slots: &[Slot]) -> Vec<String> {
        slots.iter().map(brief).collect()
    }

    #[test]
    fn a_hole_gives_its_railed_edges_and_their_points() {
        // a hall of 3 by 3 at (1, 2), its middle cell open on the upper floor, railed "t"
        let (mut map, c) = field(6, 6);
        let mut b = Building { id: "hall".into(), name: "Hall".into(), at: [1, 2], level: 1, cells: vec!["###".into(), "###".into(), "###".into()], floors: vec![Floor::default(), Floor::default()], ..Default::default() };
        b.floors[1].set_hole(1, 1, Some("t"));
        map.buildings.push(b);
        let edges = hole_edges(&map, &c);
        // the four edges round cell (2, 3), on slab 1 + 2, each looking toward the hole
        assert_eq!(briefs(&edges), ["Edge 5,6 s3 d2 hole_edge", "Edge 4,7 s3 d1 hole_edge", "Edge 6,7 s3 d3 hole_edge", "Edge 5,8 s3 d0 hole_edge"]);
        assert!(edges.iter().all(|e| e.style == "t" && e.source == "hole:hall:1"));
        // its four corners, each a corner of the railing
        let all = slots(&map, &c);
        let points: Vec<String> = all.iter().filter(|s| s.kind == SlotKind::Vertex).map(brief).collect();
        assert_eq!(points, ["Vertex 4,6 s3 d0 corner", "Vertex 6,6 s3 d0 corner", "Vertex 4,8 s3 d0 corner", "Vertex 6,8 s3 d0 corner"]);
        // a hole on the ground floor gets none
        map.buildings[0].floors[1].set_hole(1, 1, None);
        map.buildings[0].floors[0].set_hole(1, 1, Some("t"));
        assert!(hole_edges(&map, &c).is_empty());
    }

    #[test]
    fn a_point_on_the_outline_with_one_edge_is_a_wall_point() {
        // a hall of 2 by 1, its west cell open upstairs: the edge between the two cells
        // runs from the north wall to the south wall
        let (mut map, c) = field(4, 3);
        let mut b = Building { id: "hall".into(), name: "Hall".into(), at: [1, 1], cells: vec!["##".into()], floors: vec![Floor::default(), Floor::default()], ..Default::default() };
        b.floors[1].set_hole(0, 0, Some("t"));
        map.buildings.push(b);
        let points: Vec<String> = slots(&map, &c).iter().filter(|s| s.kind == SlotKind::Vertex).map(brief).collect();
        assert_eq!(points, ["Vertex 4,2 s2 d0 wall", "Vertex 4,4 s2 d0 wall"]);
    }

    #[test]
    fn a_step_up_gives_cliff_tops_and_a_block_a_block_top() {
        // cells x 2-3 of row 1 a level up; a block on (0, 3)
        let (mut map, _) = field(4, 4);
        for x in 2..4 {
            map.level[4 + x] = 1;
        }
        map.blocks.push(Block { at: [0, 3], slab: 0, style: "brick".into() });
        let got = briefs(&cliff_edges(&map));
        assert_eq!(
            got,
            [
                // the raised row's north, west and south edges, looking down
                "Edge 5,2 s1 d0 cliff_top",
                "Edge 7,2 s1 d0 cliff_top",
                "Edge 4,3 s1 d3 cliff_top",
                "Edge 5,4 s1 d2 cliff_top",
                "Edge 7,4 s1 d2 cliff_top",
                // the block's top, a level over its neighbours on the map
                "Edge 1,6 s1 d0 block_top+cliff_top",
                "Edge 2,7 s1 d1 block_top+cliff_top",
            ]
        );
        // a ramp beside a drop, or the Abyss, takes its edges away
        map.ramps.push(content::Ramp { at: [1, 1], size: [1, 1], up: "e".into(), ..Default::default() });
        map.level[3 * 4 + 1] = content::ABYSS;
        let got = briefs(&cliff_edges(&map));
        assert!(!got.contains(&"Edge 4,3 s1 d3 cliff_top".to_string()), "beside the ramp: {got:?}");
        assert!(!got.contains(&"Edge 2,7 s1 d1 block_top+cliff_top".to_string()), "beside the Abyss: {got:?}");
        assert_eq!(got.len(), 5, "{got:?}");
        // a building on the raised cells: no cliff top round its cells
        map.buildings.push(Building { id: "hut".into(), name: "Hut".into(), at: [3, 1], cells: vec!["#".into()], floors: vec![Floor::default()], ..Default::default() });
        let got = briefs(&cliff_edges(&map));
        assert_eq!(got, ["Edge 5,2 s1 d0 cliff_top", "Edge 5,4 s1 d2 cliff_top", "Edge 1,6 s1 d0 block_top+cliff_top"]);
    }

    #[test]
    fn a_path_has_sides_and_a_wall_its_own() {
        // a path down column x 1 of a 4 by 3 map, a wall along row z 2 from x 3
        let (mut map, c) = field(4, 3);
        map.strokes.push(Stroke { style: "path".into(), points: vec![[3, 1], [3, 5]], ..Default::default() });
        let got = stroke_edges(&map, &c);
        assert_eq!(briefs(&got), ["Edge 2,1 s0 d1 path_side", "Edge 4,1 s0 d3 path_side", "Edge 2,3 s0 d1 path_side", "Edge 4,3 s0 d3 path_side", "Edge 2,5 s0 d1 path_side", "Edge 4,5 s0 d3 path_side"]);
        assert!(got.iter().all(|s| s.style == "path" && s.source == "stroke:path"));
        // none on the path's own cells: no edge between two of them
        assert!(got.iter().all(|s| s.at[0] != 3));
        map.strokes.push(Stroke { style: "wall".into(), points: vec![[7, 5]], ..Default::default() });
        map.strokes.push(Stroke { style: "river".into(), points: vec![[7, 1]], ..Default::default() });
        let got = briefs(&stroke_edges(&map, &c));
        for side in ["Edge 6,5 s0 d1 wall_side", "Edge 7,4 s0 d2 wall_side", "Edge 6,1 s0 d1 water_side", "Edge 7,2 s0 d0 water_side"] {
            assert!(got.contains(&side.to_string()), "{side}: {got:?}");
        }
        // a side stands on the ground outside the stroke: a bank two levels up
        map.level[0] = 2;
        assert!(briefs(&stroke_edges(&map, &c)).contains(&"Edge 2,1 s2 d1 path_side".to_string()));
        // no stroke, no sides
        map.strokes.clear();
        assert!(stroke_edges(&map, &c).is_empty());
    }

    #[test]
    fn a_block_shows_its_faces() {
        // two blocks on the ground, one on the other at (1, 1): a column two high
        let (mut map, mut c) = field(3, 3);
        map.blocks.push(Block { at: [1, 1], slab: 0, style: "brick".into() });
        map.blocks.push(Block { at: [1, 1], slab: 1, style: "brick".into() });
        let got = briefs(&face_slots(&map, &c));
        assert_eq!(
            got,
            [
                // the low block: four sides, grounded so wall bases (its top and bottom covered)
                "Face 3,3 s0 d0 exposed+grounded+wall_base",
                "Face 3,3 s0 d1 exposed+grounded+wall_base",
                "Face 3,3 s0 d2 exposed+grounded+wall_base",
                "Face 3,3 s0 d3 exposed+grounded+wall_base",
                // the high one: four sides and the roof
                "Face 3,3 s1 d0 exposed",
                "Face 3,3 s1 d1 exposed",
                "Face 3,3 s1 d2 exposed",
                "Face 3,3 s1 d3 exposed",
                "Face 3,3 s1 d4 exposed+roof",
            ]
        );
        // a module laid over it whose up face is tagged ridge: the roof says so
        let ridge = content::Module { id: "cap".into(), layer: content::ModuleLayer::Volume, tags: content::Faces([("up".to_string(), "ridge".to_string())].into()), ..Default::default() };
        c.modules.put(ridge, Space::Content);
        map.modules.push(content::ModulePut { layer: content::ModuleLayer::Volume, at: [2, 2], slab: 0, module: "cap".into(), turn: 1, flip: false, by_hand: false });
        let got = briefs(&face_slots(&map, &c));
        assert!(got.contains(&"Face 3,3 s1 d4 exposed+ridge+roof".to_string()), "{got:?}");
    }

    #[test]
    fn cells_beside_a_path_and_a_wall() {
        // a path down x 1, a wall cell at (3, 1); dirt at (4, 1)
        let (mut map, c) = field(5, 3);
        let dirt = map.terrain_index("dirt");
        map.terrain[5 + 4] = dirt;
        map.strokes.push(Stroke { style: "path".into(), points: vec![[3, 1], [3, 5]], ..Default::default() });
        map.strokes.push(Stroke { style: "wall".into(), points: vec![[7, 3]], ..Default::default() });
        let got = briefs(&cell_slots(&map, &c));
        assert_eq!(
            got,
            [
                "Cell 1,1 s0 d0 grass_border+path_side+scatter",
                "Cell 5,1 s0 d0 grass_border+path_side+scatter",
                "Cell 7,1 s0 d0 grass_border+scatter+wall_base",
                "Cell 9,1 s0 d0 scatter",
                "Cell 1,3 s0 d0 grass_border+path_side+scatter",
                "Cell 5,3 s0 d0 grass_border+path_side+scatter+wall_base",
                // the dirt beside the wall: a wall's foot, no grass border
                "Cell 9,3 s0 d0 wall_base",
                "Cell 1,5 s0 d0 grass_border+path_side+scatter",
                "Cell 5,5 s0 d0 grass_border+path_side+scatter",
                "Cell 7,5 s0 d0 grass_border+scatter+wall_base",
                "Cell 9,5 s0 d0 scatter",
            ]
        );
        // the path's and the wall's own cells have no slot; an open field is open
        let (map, c) = field(3, 3);
        assert_eq!(briefs(&cell_slots(&map, &c))[4], "Cell 3,3 s0 d0 open+scatter");
        // nor has a building's cell
        let mut map = map;
        map.buildings.push(Building { id: "hut".into(), name: "Hut".into(), at: [1, 1], cells: vec!["#".into()], floors: vec![Floor::default()], ..Default::default() });
        assert!(cell_slots(&map, &c).iter().all(|s| s.at != [3, 3]));
    }

    #[test]
    fn the_order_is_total_and_the_lists_order_changes_nothing() {
        let (mut map, c) = field(6, 6);
        map.level[6 + 4] = 1;
        map.blocks.push(Block { at: [0, 5], slab: 0, style: "brick".into() });
        map.strokes.push(Stroke { style: "path".into(), points: vec![[1, 1], [9, 1]], ..Default::default() });
        map.strokes.push(Stroke { style: "path".into(), points: vec![[5, 1], [5, 9]], ..Default::default() });
        map.strokes.push(Stroke { style: "wall".into(), points: vec![[11, 7], [11, 11]], ..Default::default() });
        let mut hall = Building { id: "hall".into(), name: "Hall".into(), at: [1, 3], cells: vec!["##".into(), "##".into()], floors: vec![Floor::default(), Floor::default()], ..Default::default() };
        hall.floors[1].set_hole(0, 0, Some("t"));
        let mut shed = Building { id: "shed".into(), name: "Shed".into(), at: [3, 3], cells: vec!["##".into(), "##".into()], floors: vec![Floor::default(), Floor::default()], ..Default::default() };
        shed.floors[1].set_hole(1, 1, Some("u"));
        map.buildings = vec![hall, shed];
        let one = slots(&map, &c);
        assert!(one.windows(2).all(|w| w[0] < w[1]), "strictly in order, each once");
        assert!(one.iter().all(|s| s.tags.windows(2).all(|t| t[0] < t[1])), "tags sorted, each once");
        for kind in [SlotKind::Vertex, SlotKind::Edge, SlotKind::Cell, SlotKind::Face] {
            assert!(one.iter().any(|s| s.kind == kind), "{kind:?}");
        }
        map.buildings.reverse();
        map.strokes.reverse();
        assert_eq!(slots(&map, &c), one);
        assert_eq!(slots(&map, &c), slots(&map, &c));
    }

    #[test]
    fn no_hash_map_and_no_float_here() {
        let code = include_str!("auto_detail.rs");
        let code = &code[..code.find("#[cfg(test)]").unwrap()];
        for word in ["Hash", "f32", "f64"] {
            let hits: Vec<&str> = code.lines().filter(|l| l.contains(word) && !l.trim_start().starts_with("//") && !l.contains("derive(")).collect();
            assert!(hits.is_empty(), "{word}: {hits:?}");
        }
        assert!(!code.contains("wfc::"), "no solver here");
    }
}
