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

/// What the detail layer's seed (`WorldMap::detail_seed`) adds to each railing's: nothing at 0
/// (the floors' own seeds, as railings always were), else a number of its own, xored in.
pub fn detail_salt(seed: u32) -> u64 {
    if seed == 0 {
        0
    } else {
        crate::wfc::Dice::new(seed as u64 ^ DETAIL_TAG).next_u64()
    }
}

/// Keeps the detail layer's dice apart from every other's.
pub const DETAIL_TAG: u64 = 0xde7a_11d0_0000_0000;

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

/// A floor's railings for these edges: each style's pieces kept as they are while they still
/// fit its edges (`kept_fits`), put together again otherwise, from the `k`-th style's seed
/// (`railings::style_seed`, `k` among all the floor's styles: another style changing never
/// moves this one's). A kept piece naming no prop puts every style together again. Pieces of
/// a style no edge has any more go.
pub fn railed(b: &Building, f: usize, edges: &[railings::Edge], content: &Content) -> Result<Vec<RailingPut>, railings::Unrailed> {
    railed_with(b, f, edges, content, 0)
}

/// `railed`, each style's seed xored with `salt` (`detail_salt`).
pub fn railed_with(b: &Building, f: usize, edges: &[railings::Edge], content: &Content, salt: u64) -> Result<Vec<RailingPut>, railings::Unrailed> {
    let style_of = |prop: &str| content.props.get(prop).and_then(|p| p.railing.as_ref()).map(|r| r.style.as_str());
    let kept_all = &b.floors[f].railings;
    let lost = kept_all.iter().any(|r| style_of(&r.prop).is_none());
    let wall = |p: (i32, i32)| at_wall(b, p);
    let mut out = vec![];
    for (k, (style, mine)) in railings::by_style(edges).into_iter().enumerate() {
        let theirs: Vec<RailingPut> = kept_all.iter().filter(|r| style_of(&r.prop) == Some(style)).cloned().collect();
        if !lost && kept_fits(style, &mine, &theirs, content, &wall) {
            out.extend(theirs);
            continue;
        }
        if let Some(puts) = railings::one_style(style, &mine, content, &wall, WALL, railings::style_seed(railing_seed(b, f), k) ^ salt)? {
            out.extend(puts.iter().map(kept));
        }
    }
    out.sort();
    Ok(out)
}

/// Whether a style's kept pieces still fit its edges: a span on each edge and none else, a
/// post on each point some post of the style stands on and none else, each standing on its
/// point's kind as it is now.
fn kept_fits(style: &str, edges: &[&railings::Edge], kept: &[RailingPut], content: &Content, wall: &dyn Fn((i32, i32)) -> bool) -> bool {
    let (_, posts) = railings::pieces(content, style);
    let spans = railings::spans(edges);
    let mut want: Vec<[i32; 2]> = spans.iter().map(|&(a, b)| [a.0 + b.0, a.1 + b.1]).collect();
    want.sort();
    let mut have: Vec<[i32; 2]> = kept.iter().filter(|r| !is_post(content, &r.prop)).map(|r| r.at).collect();
    have.sort();
    if want != have {
        return false;
    }
    let kinds = railings::junctions(&spans, wall);
    let stands = |kind: &str| posts.iter().any(|(_, r)| r.at.iter().any(|a| a == kind));
    let mut want: Vec<[i32; 2]> = kinds.iter().filter(|(_, k)| stands(k)).map(|(p, _)| [p.0 * 2, p.1 * 2]).collect();
    want.sort();
    let mut have: Vec<[i32; 2]> = vec![];
    for r in kept.iter().filter(|r| is_post(content, &r.prop)) {
        let kind = kinds.get(&(r.at[0].div_euclid(2), r.at[1].div_euclid(2))).copied().unwrap_or("");
        let on = content.props.get(&r.prop).and_then(|p| p.railing.as_ref()).is_some_and(|p| p.at.iter().any(|a| a == kind));
        if !on {
            return false;
        }
        have.push(r.at);
    }
    have.sort();
    want == have
}

/// What laying a building did: whether its record changed, and what couldn't be laid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Baked {
    pub changed: bool,
    pub failed: Vec<Failed>,
}

/// A floor's part that couldn't be laid (and was left as it was): the floor, why (to say in
/// a status line), and the cells it concerns (from the building's `at`; none when it names
/// no cell).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub floor: usize,
    pub why: String,
    pub cells: Vec<(i32, i32)>,
}

/// Lays what isn't laid yet for a building and keeps it in its record: on each floor, every
/// cell with flooring whose floor's own tile is a set's and that has no tile of its own gets
/// the one laid to fit round it (`floors::floor_laid`, what's there already holding), and its
/// holes' railings are put together again for each style whose kept pieces no longer fit its
/// edges (`railed`). A floor whose set can't be laid keeps its bare cells bare (it stays
/// unbaked), one whose railing can't be put together keeps its railings as they were; both
/// say so in `failed`. Laid again, nothing changes.
pub fn bake_building(b: &mut Building, content: &Content) -> Baked {
    bake_building_with(b, content, 0)
}

/// `bake_building`, the railings from seeds xored with `salt` (`detail_salt`).
pub fn bake_building_with(b: &mut Building, content: &Content, salt: u64) -> Baked {
    let mut changed = false;
    let mut failed = vec![];
    for f in 0..b.floors.len() {
        let FloorCells { floored, open, wells } = floor_cells(b, f, content);
        if floors::set_of(content, &b.floors[f].tile).is_some() {
            let bare: Vec<(i32, i32)> = floored.iter().copied().filter(|&(x, z)| b.floors[f].laid(x, z).is_none()).collect();
            if !bare.is_empty() {
                match floors::floor_laid(b, f, content, &floored) {
                    Ok(laid) => {
                        let floor = &mut b.floors[f];
                        for (x, z) in bare {
                            if let Some(l) = laid.get(&(x, z)) {
                                floor.set_baked(x, z, &l.tile, l.turn, l.flip);
                                changed = true;
                            }
                        }
                    }
                    Err(e) => failed.push(Failed { floor: f, why: e.to_string(), cells: e.cells }),
                }
            }
        }
        let edges = railed_edges(b, f, &open, &wells);
        match railed_with(b, f, &edges, content, salt) {
            Ok(railings) => {
                if railings != b.floors[f].railings {
                    b.floors[f].set_railings(railings);
                    changed = true;
                }
            }
            Err(e) => {
                let cells = b.floors[f].holes.iter().filter(|h| h.railing == e.style).map(|h| (h.cell[0], h.cell[1])).collect();
                failed.push(Failed { floor: f, why: e.to_string(), cells });
            }
        }
    }
    Baked { changed, failed }
}

/// Every building on a map that isn't laid yet (`Building::unbaked`) laid: what changed, and
/// what couldn't be laid (each failure's `why` starting with the building's name). One laid
/// already is left as it is, whatever the solver would lay now.
pub fn bake_buildings(buildings: &mut [Building], content: &Content) -> Baked {
    bake_buildings_with(buildings, content, 0)
}

/// `bake_buildings`, the railings from seeds xored with `salt` (`detail_salt`).
pub fn bake_buildings_with(buildings: &mut [Building], content: &Content, salt: u64) -> Baked {
    let mut all = Baked::default();
    for b in buildings.iter_mut().filter(|b| !b.unbaked(content).is_empty()) {
        let mut baked = bake_building_with(b, content, salt);
        for e in &mut baked.failed {
            e.why = format!("{}, floor {}: {}", b.name, e.floor + 1, e.why);
        }
        all.changed |= baked.changed;
        all.failed.extend(baked.failed);
    }
    all
}

#[cfg(test)]
mod tests {
    use content::{FloorTile, Prop, RailingPiece, Space};

    use super::*;

    /// A hall of 3 by 2 cells floored with a set; `edges` its one tile's.
    fn hall(edges: [&str; 4]) -> (Building, Content) {
        let mut c = Content::default();
        let floor = Some(FloorTile { set: "odd".into(), edges: edges.map(String::from), weight: 1.0, turns: false });
        c.props.put(Prop { id: "odd_tile".into(), name: "Odd".into(), category: "floor".into(), footprint: [1, 1], height: 0.05, floor, ..Default::default() }, Space::Content);
        let b = Building { id: "hall".into(), name: "Hall".into(), cells: vec!["###".into(), "###".into()], floors: vec![content::Floor { tile: "odd_tile".into(), ..Default::default() }], ..Default::default() };
        (b, c)
    }

    #[test]
    fn a_floor_whose_set_cant_fit_stays_bare_and_says_so() {
        let (mut b, c) = hall(["a", "b", "c", "d"]);
        let kept = b.clone();
        let baked = bake_building(&mut b, &c);
        assert!(!baked.changed, "nothing laid");
        assert_eq!(b, kept, "the record as it was");
        assert_eq!(baked.failed.len(), 1, "{:?}", baked.failed);
        let e = &baked.failed[0];
        assert_eq!((e.floor, e.cells.len()), (0, 6), "{e:?}");
        assert!(e.why.starts_with("The odd can't fit"), "{}", e.why);
        assert!(!b.unbaked(&c).is_empty(), "the content check still names it");
        // on a map: the building named first
        let mut all = [b.clone()];
        let baked = bake_buildings(&mut all, &c);
        assert!(baked.failed[0].why.starts_with("Hall, floor 1: The odd can't fit"), "{}", baked.failed[0].why);
        // a set that fits: laid, and nothing failed
        let (mut b, c) = hall(["j"; 4]);
        let baked = bake_building(&mut b, &c);
        assert!(baked.changed && baked.failed.is_empty(), "{baked:?}");
        assert!(b.unbaked(&c).is_empty());
    }

    #[test]
    fn a_railing_that_cant_be_put_together_keeps_what_was_there_and_says_so() {
        // spans ending in "rail", the one post taking only "post": no post fits any point
        let mut c = Content::default();
        let rail = |id: &str, r: RailingPiece| Prop { id: id.into(), name: id.into(), category: "railing".into(), footprint: [1, 1], height: 0.9, railing: Some(r), ..Default::default() };
        c.props.put(rail("t_span", RailingPiece { style: "t".into(), ..Default::default() }), Space::Content);
        c.props.put(rail("t_post", RailingPiece { style: "t".into(), part: "post".into(), ends: vec![], takes: vec!["post".into()], at: content::JUNCTIONS.iter().map(|j| j.to_string()).collect(), weight: 1.0 }), Space::Content);
        let mut b = Building { id: "hall".into(), name: "Hall".into(), cells: vec!["###".into(), "###".into(), "###".into()], floors: vec![content::Floor::default(), content::Floor::default()], ..Default::default() };
        b.floors[1].set_hole(1, 1, Some("t"));
        // what was put there before (by an older railing, say)
        let before = vec![RailingPut { prop: "t_span".into(), at: [3, 2], turn: 0 }];
        b.floors[1].set_railings(before.clone());
        let baked = bake_building(&mut b, &c);
        assert!(!baked.changed, "{baked:?}");
        assert_eq!(b.floors[1].railings, before, "the railings as they were");
        assert_eq!(baked.failed.len(), 1, "{:?}", baked.failed);
        let e = &baked.failed[0];
        assert_eq!((e.floor, e.cells.clone()), (1, vec![(1, 1)]), "{e:?}");
        assert!(e.why.starts_with("The t railing can't be put together at the "), "{}", e.why);
        // a post that takes the spans' ends: put together, and kept
        c.props.put(rail("t_post", RailingPiece { style: "t".into(), part: "post".into(), ends: vec![], takes: vec!["rail".into()], at: content::JUNCTIONS.iter().map(|j| j.to_string()).collect(), weight: 1.0 }), Space::Content);
        let baked = bake_building(&mut b, &c);
        assert!(baked.changed && baked.failed.is_empty(), "{baked:?}");
        assert_eq!(b.floors[1].railings.len(), 4 + 4, "four spans round the hole, four corner posts: {:?}", b.floors[1].railings);
        assert!(!bake_building(&mut b, &c).changed, "laid again, nothing changes");
    }
}
