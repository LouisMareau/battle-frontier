//! What's laid for a building once, in the editor, and kept in its record for the game to
//! read: a floor of a set's tiles laid to fit (`floors`: each cell's tile in `Floor::tiles`),
//! and its holes' railings put together from their style's pieces (`railings`: each piece in
//! `Floor::railings`). The game never lays or puts together: `buildings` draws what's kept
//! (a cell of a set's floor not laid yet gets the floor's own tile unturned, a hole whose
//! railing isn't put together yet none), and the content check names what isn't laid yet
//! (`Building::unbaked`). Laid again from the same record, the same comes out: the seeds are
//! the building's and the floor's, as they were when the game laid them itself.

use content::{Building, Content, RailingPut};
use glam::Vec3;

use crate::buildings::WALL;
use crate::{floors, railings};

/// A floor's cells as they're drawn (from the building's `at`).
pub struct FloorCells {
    /// those with flooring: not its holes nor the stairs' way up
    pub floored: Vec<(i32, i32)>,
    /// open down to the floor below: never the ground floor's, nor the stairs' way up
    pub open: Vec<(i32, i32)>,
    /// the stairs' way up from the floor below
    pub wells: Vec<(i32, i32)>,
}

pub fn floor_cells(b: &Building, f: usize, content: &Content) -> FloorCells {
    let floor = &b.floors[f];
    let stairs = |id: &str| content.props.get(id).filter(|p| p.category == "stairs").map(|p| p.footprint);
    let wells = b.stairwells(f, &stairs);
    let open: Vec<(i32, i32)> = if f > 0 { floor.holes.iter().map(|h| (h.cell[0], h.cell[1])).filter(|c| !wells.contains(c)).collect() } else { vec![] };
    let floored: Vec<(i32, i32)> = b.cells().into_iter().filter(|c| !wells.contains(c) && !open.contains(c)).collect();
    FloorCells { floored, open, wells }
}

/// The edges of a floor's holes that get a railing: along each hole's edges where the floor
/// goes on (not where another hole or the stairs' opening is, nor along the outside wall),
/// of the hole's style; none on the ground floor.
pub fn railed_edges(b: &Building, f: usize, open: &[(i32, i32)], wells: &[(i32, i32)]) -> Vec<railings::Edge> {
    let floor = &b.floors[f];
    let mut edges = vec![];
    for h in floor.holes.iter().filter(|h| f > 0 && !h.railing.is_empty()) {
        let (x, z) = (h.cell[0], h.cell[1]);
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (x + dx, z + dz);
            if open.contains(&n) || wells.contains(&n) || !b.has(n.0, n.1) || wells.contains(&(x, z)) {
                continue;
            }
            let (a, c) = match (dx, dz) {
                (1, 0) => ((x + 1, z), (x + 1, z + 1)),
                (-1, 0) => ((x, z), (x, z + 1)),
                (0, 1) => ((x, z + 1), (x + 1, z + 1)),
                _ => ((x, z), (x + 1, z)),
            };
            edges.push(railings::Edge { a, b: c, style: h.railing.clone() });
        }
    }
    edges
}

/// Is a grid point (from the building's `at`) on its outline: railings that end there end
/// against the outside wall.
pub fn at_wall(b: &Building, (px, pz): (i32, i32)) -> bool {
    let inside = [(px - 1, pz - 1), (px, pz - 1), (px - 1, pz), (px, pz)].iter().filter(|c| b.has(c.0, c.1)).count();
    inside > 0 && inside < 4
}

/// The seed a floor's railings are put together from: the building's and the floor's.
pub fn railing_seed(b: &Building, f: usize) -> u64 {
    b.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3)) ^ (f as u64).wrapping_mul(0x9e37_79b9)
}

/// The step a piece's +x points along, from its turn (`railings::turn_of` the other way).
fn step_of(turn: u16) -> (i32, i32) {
    match turn % 360 {
        0 => (1, 0),
        90 => (0, 1),
        180 => (-1, 0),
        _ => (0, -1),
    }
}

/// Whether a piece is a post (a span otherwise).
fn is_post(content: &Content, prop: &str) -> bool {
    content.props.get(prop).and_then(|p| p.railing.as_ref()).is_some_and(|r| !r.is_span())
}

/// A piece as put together, kept: its foot in half cells (a span's middle, a post's point).
/// A post ending a railing against the outside wall stands off it by the wall's thickness,
/// which half cells can't hold: the point is kept, and `pieces` puts it off again.
fn kept(p: &railings::Put) -> RailingPut {
    RailingPut { prop: p.prop.clone(), at: [(p.at.x * 2.0).round() as i32, (p.at.z * 2.0).round() as i32], turn: p.turn.round() as u16 }
}

/// A floor's railing pieces as kept, where they go (as `railings::assemble` put them): a
/// post on a point of the outline that ends a railing (one span or none at its point) off the
/// wall by its thickness, along its turn.
pub fn pieces(b: &Building, kept: &[RailingPut], content: &Content) -> Vec<railings::Put> {
    let ends_at = |r: &RailingPut, p: [i32; 2]| {
        let (dx, dz) = step_of(r.turn);
        [r.at[0] + dx, r.at[1] + dz] == p || [r.at[0] - dx, r.at[1] - dz] == p
    };
    kept.iter()
        .map(|r| {
            let mut at = Vec3::new(r.at[0] as f32 / 2.0, 0.0, r.at[1] as f32 / 2.0);
            if is_post(content, &r.prop) && at_wall(b, (r.at[0] / 2, r.at[1] / 2)) && kept.iter().filter(|s| !is_post(content, &s.prop) && ends_at(s, r.at)).count() <= 1 {
                let (dx, dz) = step_of(r.turn);
                at += Vec3::new(dx as f32, 0.0, dz as f32) * WALL;
            }
            railings::Put { prop: r.prop.clone(), at, turn: r.turn as f32 }
        })
        .collect()
}

/// The edges of a floor's holes whose style no span piece is of: drawn plainly.
pub fn plain_edges(edges: &[railings::Edge], content: &Content) -> Vec<railings::Edge> {
    let styles = content.railing_styles();
    edges.iter().filter(|e| !styles.contains(&e.style)).cloned().collect()
}

/// Lays what isn't laid yet for a building and keeps it in its record: on each floor, every
/// cell with flooring whose floor's own tile is a set's and that has no tile of its own gets
/// the one laid to fit round it (`floors::floor_laid`, what's there already holding), and its
/// holes' railings are put together again (`railings::assemble`) and kept if they changed.
/// True when the record changed. Laid again, nothing changes.
pub fn bake_building(b: &mut Building, content: &Content) -> bool {
    let mut changed = false;
    for f in 0..b.floors.len() {
        let FloorCells { floored, open, wells } = floor_cells(b, f, content);
        if floors::set_of(content, &b.floors[f].tile).is_some() {
            let bare: Vec<(i32, i32)> = floored.iter().copied().filter(|&(x, z)| b.floors[f].laid(x, z).is_none()).collect();
            if !bare.is_empty() {
                let laid = floors::floor_laid(b, f, content, &floored);
                let floor = &mut b.floors[f];
                for (x, z) in bare {
                    if let Some(l) = laid.get(&(x, z)) {
                        floor.set_baked(x, z, &l.tile, l.turn, l.flip);
                        changed = true;
                    }
                }
            }
        }
        let edges = railed_edges(b, f, &open, &wells);
        let wall = |p: (i32, i32)| at_wall(b, p);
        let (puts, _) = railings::assemble(&edges, content, &wall, WALL, railing_seed(b, f));
        let mut railings: Vec<RailingPut> = puts.iter().map(kept).collect();
        railings.sort();
        if railings != b.floors[f].railings {
            b.floors[f].set_railings(railings);
            changed = true;
        }
    }
    changed
}

/// Every building on a map laid: true when any record changed.
pub fn bake_buildings(buildings: &mut [Building], content: &Content) -> bool {
    let mut changed = false;
    for b in buildings.iter_mut() {
        changed |= bake_building(b, content);
    }
    changed
}
