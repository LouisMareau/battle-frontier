//! Floors laid by wave function collapse on the shared solver (`crate::wfc`): a set's tiles
//! (props of category "floor" whose `floor` names the set: `content::FloorTile`) on the cells
//! given, each cell one of them, turned when it may be, every two side by side agreeing on the
//! edge between them (the same word on both). The cells are a 4-neighbour grid, each way a
//! tile lies a variant (weighted in integers: `int_weight`), and the solver decides them from
//! a seed: the same floor every time. Cells laid already (`fixed`) hold, binding those next to
//! them when they're of the set (pins, not cells to lay). Past the cells given (the floor's
//! edge, a hole, another flooring) only what may end there faces out: with a tile whose edge is
//! "rim", rims, and those face nothing else (a border all round); else the words a tile has on
//! all four edges (the joints between plain flagstones: never half a slab that goes on past
//! the floor's edge), or anything when no tile has the same all round. When nothing fits, or
//! the solver gives up, nothing is laid: the `Unlaid` says where, and which cells were asked.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

use content::{Building, Content};

use crate::wfc::local::{self, Growth, LayerSeed, Whole};
use crate::wfc::{self, Budgets, Compat, Graph, Window, MAX_VARIANT_WEIGHT, WEIGHT_SCALE};

/// The steps to the cells north, east, south and west (the order a tile's edges go round).
pub const SIDES: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// The word an edge says to face out of the cells laid, when the set has it.
pub const RIM: &str = "rim";

/// What one laying of a window may spend: the solver's measured default. A whole-set lay
/// (`lay`) spends `Budgets::for_cells` of its cells instead, the same up to 3,125 cells.
pub const BUDGETS: Budgets = Budgets::DEFAULT;

/// A tile laid on a cell: the prop, its quarter turns clockwise (seen from above), and
/// whether it's mirrored before it's turned (only ever by hand: the laying never mirrors).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Laid {
    pub tile: String,
    pub turn: u8,
    pub flip: bool,
}

/// Why a solve laid nothing: the solver's conflict, or a problem it refused to take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Conflict(Box<wfc::Conflict>),
    Build(wfc::BuildError),
}

/// A set's floor that couldn't be laid: nothing of it was. `at`: the cell the solver emptied
/// last, when it says; `cells`: every cell asked, sorted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unlaid {
    pub set: String,
    pub why: Why,
    pub at: Option<(i32, i32)>,
    pub cells: Vec<(i32, i32)>,
}

impl fmt::Display for Unlaid {
    /// "The flagstones can't fit at 3,4: no way of their tiles agrees with what's round it"
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let set = self.set.replace('_', " ");
        let at = self.at.map(|(x, z)| format!(" at {x},{z}")).unwrap_or_default();
        match &self.why {
            Why::Conflict(c) if c.is_proof() => write!(f, "The {set} can't fit{at}: no way of their tiles agrees with what's round it"),
            Why::Conflict(c) => write!(f, "The {set} gave up{at} after {} steps", c.stats.steps),
            Why::Build(e) => write!(f, "The {set} can't be laid here ({e:?})"),
        }
    }
}

/// An authored weight as the solver takes it: scaled by `WEIGHT_SCALE`, rounded, then shared
/// among `share` (a tile's turns), never below 1. The floats stop here: the same integers on
/// every target.
pub(crate) fn int_weight(w: f64, share: u32) -> u32 {
    let q = if w.is_nan() || w <= 0.0 { 1 } else { (w * WEIGHT_SCALE as f64).round().clamp(1.0, MAX_VARIANT_WEIGHT as f64) as u32 };
    (q / share.max(1)).max(1)
}

/// One way a set's tile lies: the tile, its turn, its edges as it lies (north, east, south,
/// west), how likely.
#[derive(Clone, Debug)]
struct Way {
    tile: String,
    turn: u8,
    edges: [String; 4],
    weight: u32,
}

/// Every way a set's tiles lie, the tiles by id: each unturned, and turned the three other
/// ways when it may be (its weight shared among its turns, so turning doesn't make it
/// likelier).
fn ways(content: &Content, set: &str) -> Vec<Way> {
    let mut tiles = content.floor_sets().remove(set).unwrap_or_default();
    tiles.sort_by(|a, b| a.id.cmp(&b.id));
    let mut out = vec![];
    for p in tiles {
        let Some(f) = &p.floor else { continue };
        let turns: u8 = if f.turns { 4 } else { 1 };
        for t in 0..turns {
            out.push(Way { tile: p.id.clone(), turn: t, edges: std::array::from_fn(|s| f.edge(t, s).to_string()), weight: int_weight(f.weight, turns as u32) });
        }
    }
    out
}

/// The set a floor tile is of, if it's of one.
pub fn set_of<'a>(content: &'a Content, tile: &str) -> Option<&'a str> {
    content.props.get(tile).and_then(|p| p.floor.as_ref()).map(|f| f.set.as_str())
}

/// A set's floor on `cells` (sorted, each once) as the solver's whole problem: a 4-neighbour
/// grid, two ways side by side agreeing on the word between them (never a rim between two
/// laid), and each cell pinned to the ways that fit what binds it past the cells laid (a cell
/// of the set laid already in `fixed`: its own word there; else what may face out).
fn whole_of(content: &Content, set: &str, ways: &[Way], cells: &[(i32, i32)], fixed: &HashMap<(i32, i32), Laid>) -> Result<Whole, wfc::BuildError> {
    let index: BTreeMap<(i32, i32), u32> = cells.iter().enumerate().map(|(i, &c)| (c, i as u32)).collect();
    let rims = ways.iter().any(|w| w.edges.iter().any(|e| e == RIM));
    // what may face out: rims; else what some tile has all round; else anything (none)
    let fillers: BTreeSet<&str> = ways.iter().filter(|w| w.edges.iter().all(|e| *e == w.edges[0])).map(|w| w.edges[0].as_str()).collect();
    let outside: Option<Vec<&str>> = if rims {
        Some(vec![RIM])
    } else if !fillers.is_empty() {
        Some(fillers.into_iter().collect())
    } else {
        None
    };
    // the grid: an edge each way between two cells being laid, through the side it's on
    let mut graph = Graph::builder(cells.len() as u32, 4);
    for (i, &(x, z)) in cells.iter().enumerate() {
        for (s, (dx, dz)) in SIDES.iter().enumerate() {
            if let Some(&j) = index.get(&(x + dx, z + dz)) {
                graph.edge(i as u32, j, s as u8);
            }
        }
    }
    let m = ways.len() as u32;
    let mut compat = Compat::builder(m, 4);
    for s in 0..4 {
        for (a, wa) in ways.iter().enumerate() {
            if rims && wa.edges[s] == RIM {
                continue;
            }
            for (b, wb) in ways.iter().enumerate() {
                if wa.edges[s] == wb.edges[(s + 2) % 4] {
                    compat.allow(s as u8, a as u32, b as u32);
                }
            }
        }
    }
    let mut pins = vec![];
    for (i, &(x, z)) in cells.iter().enumerate() {
        let binds: [Option<Vec<&str>>; 4] = std::array::from_fn(|s| {
            let n = (x + SIDES[s].0, z + SIDES[s].1);
            if index.contains_key(&n) {
                return None;
            }
            let held = fixed.get(&n).and_then(|l| {
                let f = content.props.get(&l.tile)?.floor.as_ref().filter(|f| f.set == set)?;
                Some(f.edge_as(l.turn, l.flip, (s + 2) % 4))
            });
            match held {
                Some(word) => Some(vec![word]),
                None => outside.clone(),
            }
        });
        if binds.iter().all(Option::is_none) {
            continue;
        }
        let fits: Vec<u32> = (0..m).filter(|&w| (0..4).all(|s| binds[s].as_ref().is_none_or(|words| words.contains(&ways[w as usize].edges[s].as_str())))).collect();
        pins.push((i as u32, fits));
    }
    Ok(Whole { graph: graph.build()?, compat: compat.build()?, weights: ways.iter().map(|w| w.weight).collect(), pins, globals: vec![], fallback: vec![] })
}

/// `cells` laid with `set`'s tiles (each one once, in any order), `fixed` the cells laid
/// already round them; the same seed, the same floor. A set with no tiles, or no cells, lays
/// nothing (`Ok`, empty). When no floor fits, or the solver gives up: `Unlaid`, nothing laid.
/// Its budgets grow with the cells (`Budgets::for_cells`), so a large floor lays whole.
pub fn lay(content: &Content, set: &str, cells: &[(i32, i32)], fixed: &HashMap<(i32, i32), Laid>, seed: u64) -> Result<BTreeMap<(i32, i32), Laid>, Unlaid> {
    let ways = ways(content, set);
    let cells: Vec<(i32, i32)> = cells.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
    if ways.is_empty() || cells.is_empty() {
        return Ok(BTreeMap::new());
    }
    crate::solves::FLOORS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let unlaid = |why: Why, at: Option<u32>| Unlaid { set: set.to_string(), why, at: at.map(|n| cells[n as usize]), cells: cells.clone() };
    let solved = whole_of(content, set, &ways, &cells, fixed).and_then(|w| wfc::solve(w.problem()?, seed, Budgets::for_cells(cells.len())));
    match solved {
        Err(e) => Err(unlaid(Why::Build(e), None)),
        Ok(Err(c)) => {
            let at = c.node;
            Err(unlaid(Why::Conflict(Box::new(c)), at))
        }
        Ok(Ok(solution)) => Ok(cells.iter().zip(&solution.variants).map(|(&c, &v)| (c, laid(&ways[v as usize]))).collect()),
    }
}

/// How a window round an edit grows (`wfc::local`): 2 cells round it, then 4, 6, ... up to
/// 12 (a 25 by 25 window round a click lays in about 2 ms: docs/research/wfc-benchmark.md),
/// each laid under `BUDGETS`.
pub const GROWTH: Growth = Growth { r: 2, step: 2, r_max: 12, budgets: BUDGETS };

/// A set's floor laid again round an edit, the rest standing (`wfc::local::resolve`): `cells`
/// the set's cells laid to fit (not those put by hand), `laid` what they have now, `edit` the
/// cells the edit lays or unsettles (laid with the set too). The window is the edit's cells
/// and those at most `r` cells from one of them (a square round each), of `cells`; the cells
/// just outside it hold as laid, and `fixed` (what's round, put by hand or of another
/// flooring) binds as in `lay`. A cell whose tile isn't one of the set's ways (none yet, a
/// tile gone from the set) joins the edit. The cells of the window laid again (all of them,
/// changed or not), or `Unlaid` with the widest window's cells: nothing laid. The seed is
/// `seed` (the layer's), the window's origin and `content::WFC_VERSION`: the same edit on the
/// same floor, the same tiles.
pub fn relay_window(content: &Content, set: &str, cells: &[(i32, i32)], laid: &HashMap<(i32, i32), Laid>, edit: &[(i32, i32)], fixed: &HashMap<(i32, i32), Laid>, seed: u64) -> Result<BTreeMap<(i32, i32), Laid>, Unlaid> {
    let ways = ways(content, set);
    let nodes: Vec<(i32, i32)> = cells.iter().chain(edit).copied().collect::<BTreeSet<_>>().into_iter().collect();
    if ways.is_empty() || edit.is_empty() {
        return Ok(BTreeMap::new());
    }
    crate::solves::FLOORS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let index: BTreeMap<(i32, i32), u32> = nodes.iter().enumerate().map(|(i, &c)| (c, i as u32)).collect();
    // each cell's way as laid (a cell with none joins the edit)
    let baked: Vec<Option<u32>> = nodes.iter().map(|c| laid.get(c).filter(|l| !l.flip).and_then(|l| ways.iter().position(|w| w.tile == l.tile && w.turn == l.turn)).map(|v| v as u32)).collect();
    let mut edits: BTreeSet<u32> = edit.iter().map(|c| index[c]).collect();
    edits.extend((0..nodes.len() as u32).filter(|&i| baked[i as usize].is_none()));
    let edits: Vec<u32> = edits.into_iter().collect();
    let baked: Vec<u32> = baked.iter().map(|v| v.unwrap_or(0)).collect();
    let whole = whole_of(content, set, &ways, &nodes, fixed);
    let unlaid = |why: Why, inside: &[u32], at: Option<(i32, i32)>| Unlaid { set: set.to_string(), why, at, cells: inside.iter().map(|&i| nodes[i as usize]).collect() };
    let whole = match whole {
        Ok(w) => w,
        Err(e) => return Err(unlaid(Why::Build(e), &edits, None)),
    };
    // the window at r: the cells of the floor at most r from an edit's, either way
    let dilate = |from: &[u32], r: u32| -> Vec<u32> {
        let r = r as i32;
        (0..nodes.len() as u32).filter(|&i| from.iter().any(|&e| (nodes[i as usize].0 - nodes[e as usize].0).abs() <= r && (nodes[i as usize].1 - nodes[e as usize].1).abs() <= r)).collect()
    };
    let layer = LayerSeed { layer: seed, version: content::WFC_VERSION };
    match local::resolve(&whole, &baked, &edits, layer, &GROWTH, &dilate) {
        Err(e) => Err(unlaid(Why::Build(e), &edits, None)),
        Ok(Ok(patch)) => Ok(patch.inside.iter().zip(&patch.variants).map(|(&i, &v)| (nodes[i as usize], self::laid(&ways[v as usize]))).collect()),
        Ok(Err(failed)) => {
            let at = match &failed.why {
                local::Why::Conflict(c) => c.node.map(|l| nodes[Window::new(&whole.graph, &failed.inside).nodes()[l as usize] as usize]),
                local::Why::NoSummary => None,
            };
            let why = match failed.why {
                local::Why::Conflict(c) => Why::Conflict(Box::new(c)),
                // (floors have no global constraint to summarise)
                local::Why::NoSummary => Why::Build(wfc::BuildError::Watches),
            };
            Err(unlaid(why, &failed.inside, at))
        }
    }
}

fn laid(w: &Way) -> Laid {
    Laid { tile: w.tile.clone(), turn: w.turn, flip: false }
}

/// How a design put down by hand is put again round a centre (a mosaic, a church floor's
/// symmetric design): each tile put also where the symmetry takes it, mirrored and turned as
/// it takes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Symmetry {
    #[default]
    None,
    /// mirrored left to right, across the line from north to south through the centre
    MirrorX,
    /// mirrored top to bottom, across the line from east to west through it
    MirrorZ,
    /// mirrored both ways: four of each
    MirrorBoth,
    /// a half turn round it: two of each
    Turn2,
    /// quarter turns round it: four of each
    Turn4,
    /// quarter turns, and mirrored across both lines and both diagonals: eight of each
    All8,
}

impl Symmetry {
    pub const ALL: [Symmetry; 7] = [Symmetry::None, Symmetry::MirrorX, Symmetry::MirrorZ, Symmetry::MirrorBoth, Symmetry::Turn2, Symmetry::Turn4, Symmetry::All8];

    /// Its name for the checks and the panels' marks.
    pub fn key(self) -> &'static str {
        match self {
            Symmetry::None => "none",
            Symmetry::MirrorX => "mirror_x",
            Symmetry::MirrorZ => "mirror_z",
            Symmetry::MirrorBoth => "mirror_both",
            Symmetry::Turn2 => "turn2",
            Symmetry::Turn4 => "turn4",
            Symmetry::All8 => "all8",
        }
    }

    /// What it does to a tile, each way it puts one: quarter turns clockwise round the centre,
    /// mirrored across the line from north to south first or not; the tile as it was put first.
    fn moves(self) -> &'static [(u8, bool)] {
        match self {
            Symmetry::None => &[(0, false)],
            Symmetry::MirrorX => &[(0, false), (0, true)],
            Symmetry::MirrorZ => &[(0, false), (2, true)],
            Symmetry::MirrorBoth => &[(0, false), (0, true), (2, true), (2, false)],
            Symmetry::Turn2 => &[(0, false), (2, false)],
            Symmetry::Turn4 => &[(0, false), (1, false), (2, false), (3, false)],
            Symmetry::All8 => &[(0, false), (1, false), (2, false), (3, false), (0, true), (1, true), (2, true), (3, true)],
        }
    }

    /// Whether it turns a quarter round its centre (which must then be a cell's middle or a
    /// corner: round any other, a quarter turn lands between cells).
    pub fn quarter_turns(self) -> bool {
        matches!(self, Symmetry::Turn4 | Symmetry::All8)
    }

    /// The lines it mirrors across, through the centre: north to south, east to west, and
    /// the diagonals.
    pub fn lines(self) -> (bool, bool, bool) {
        match self {
            Symmetry::MirrorX => (true, false, false),
            Symmetry::MirrorZ => (false, true, false),
            Symmetry::MirrorBoth => (true, true, false),
            Symmetry::All8 => (true, true, true),
            _ => (false, false, false),
        }
    }
}

/// Where a tile put on `cell`, lying `turn` quarter turns (mirrored first or not), is put by
/// `symmetry` round `centre`, in half cells (a cell's middle is odd both ways, a corner even
/// both ways, an edge's middle one of each): each place once, as the tile lies there, the cell
/// itself first (a cell the symmetry takes onto itself keeps the tile as it was put). A quarter
/// turn round the middle of an edge lands between cells: those are left out.
pub fn symmetric(symmetry: Symmetry, centre: (i32, i32), cell: (i32, i32), turn: u8, flip: bool) -> Vec<((i32, i32), u8, bool)> {
    let mut out: Vec<((i32, i32), u8, bool)> = vec![];
    // the cell's middle from the centre, in half cells
    let (dx, dz) = (2 * cell.0 + 1 - centre.0, 2 * cell.1 + 1 - centre.1);
    for &(r, m) in symmetry.moves() {
        let (mut x, mut z) = if m { (-dx, dz) } else { (dx, dz) };
        for _ in 0..r {
            // a quarter turn clockwise seen from above: north to east, east to south
            (x, z) = (-z, x);
        }
        let (px, pz) = (centre.0 + x, centre.1 + z);
        if px.rem_euclid(2) != 1 || pz.rem_euclid(2) != 1 {
            continue;
        }
        let at = ((px - 1).div_euclid(2), (pz - 1).div_euclid(2));
        if out.iter().any(|(c, ..)| *c == at) {
            continue;
        }
        // mirrored, the tile turns the other way round
        let t = if m { (r + 4 - turn % 4) % 4 } else { (r + turn) % 4 };
        out.push((at, t, flip ^ m));
    }
    out
}

/// A building's floor `f` as it's laid on `cells` (those with flooring: not its holes nor the
/// stairs' way up): each cell laid by itself as it was (a tile and its turn), the others with
/// the floor's own; when that's a tile of a set, laid with the set's tiles to fit (with those
/// round them), from a seed of the building's and the floor's. When the set's tiles can't be
/// laid: `Unlaid` (its cells those of the floor's own, none laid).
pub fn floor_laid(b: &Building, f: usize, content: &Content, cells: &[(i32, i32)]) -> Result<HashMap<(i32, i32), Laid>, Unlaid> {
    let floor = &b.floors[f];
    let mut out: HashMap<(i32, i32), Laid> = HashMap::new();
    let mut own = vec![];
    for &(x, z) in cells {
        match floor.laid(x, z) {
            Some(t) => {
                out.insert((x, z), Laid { tile: t.tile.clone(), turn: t.turn, flip: t.flip });
            }
            None => own.push((x, z)),
        }
    }
    match set_of(content, &floor.tile) {
        Some(set) => {
            let seed = b.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3)) ^ (f as u64).wrapping_mul(0x9e37_79b9) ^ 0xf100;
            let laid = lay(content, set, &own, &out, seed)?;
            out.extend(laid);
        }
        None => {
            out.extend(own.into_iter().map(|c| (c, Laid { tile: floor.tile.clone(), turn: 0, flip: false })));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{FloorTile, Prop, Space};

    fn tile(id: &str, set: &str, edges: [&str; 4], weight: f64, turns: bool) -> Prop {
        Prop { id: id.into(), name: id.into(), category: "floor".into(), footprint: [1, 1], height: 0.05, floor: Some(FloorTile { set: set.into(), edges: edges.map(String::from), weight, turns }), ..Default::default() }
    }

    /// Flagstones: small ones, a slab, and a long slab over two cells (its halves meet along
    /// "long"), which may lie either way.
    fn flags() -> Content {
        let mut c = Content::default();
        c.props.put(tile("small", "flags", ["joint"; 4], 2.0, false), Space::Content);
        c.props.put(tile("slab", "flags", ["joint"; 4], 1.0, false), Space::Content);
        c.props.put(tile("long_a", "flags", ["joint", "long", "joint", "joint"], 3.0, true), Space::Content);
        c.props.put(tile("long_b", "flags", ["joint", "joint", "joint", "long"], 3.0, true), Space::Content);
        c
    }

    fn edge(c: &Content, l: &Laid, side: usize) -> String {
        c.props.get(&l.tile).unwrap().floor.as_ref().unwrap().edge_as(l.turn, l.flip, side).to_string()
    }

    /// Every two cells side by side agree on the edge between them.
    fn agree(c: &Content, laid: &BTreeMap<(i32, i32), Laid>) -> bool {
        laid.iter().all(|(&(x, z), l)| {
            (0..4).all(|s| laid.get(&(x + SIDES[s].0, z + SIDES[s].1)).is_none_or(|n| edge(c, l, s) == edge(c, n, (s + 2) % 4)))
        })
    }

    fn area(w: i32, h: i32) -> Vec<(i32, i32)> {
        (0..h).flat_map(|z| (0..w).map(move |x| (x, z))).collect()
    }

    #[test]
    fn a_turned_tiles_edges_go_round_with_it() {
        let f = FloorTile { set: "s".into(), edges: ["n", "e", "s", "w"].map(String::from), weight: 1.0, turns: true };
        assert_eq!((0..4).map(|s| f.edge(1, s)).collect::<Vec<_>>(), ["w", "n", "e", "s"], "a quarter turn clockwise: its north edge faces east");
        assert_eq!((0..4).map(|s| f.edge(2, s)).collect::<Vec<_>>(), ["s", "w", "n", "e"]);
    }

    #[test]
    fn every_two_tiles_side_by_side_agree_the_same_way_every_time() {
        let c = flags();
        let laid = lay(&c, "flags", &area(9, 7), &HashMap::new(), 7).unwrap();
        assert_eq!(laid.len(), 63);
        assert!(agree(&c, &laid), "each long slab's halves together");
        let longs = laid.values().filter(|l| l.tile.starts_with("long")).count();
        assert!(longs >= 8 && longs % 2 == 0, "long slabs, both halves each (none half past the edge): {longs}");
        assert!(laid.iter().all(|(&(x, z), l)| (0..4).all(|s| laid.contains_key(&(x + SIDES[s].0, z + SIDES[s].1)) || edge(&c, l, s) == "joint")), "joints all round");
        assert!(laid.values().any(|l| l.tile.starts_with("long") && l.turn % 2 == 1), "some lying the other way");
        assert_eq!(laid, lay(&c, "flags", &area(9, 7), &HashMap::new(), 7).unwrap(), "the same seed, the same floor");
        assert_ne!(laid, lay(&c, "flags", &area(9, 7), &HashMap::new(), 8).unwrap(), "another seed, another");
    }

    #[test]
    fn the_cells_laid_already_bind_those_next_to_them() {
        let c = flags();
        // a long slab's first half laid east of the cells, its long edge facing them (west)
        let fixed = HashMap::from([((3, 0), Laid { tile: "long_a".into(), turn: 2, flip: false })]);
        for seed in 0..12 {
            let laid = lay(&c, "flags", &area(3, 2), &fixed, seed).unwrap();
            let next = &laid[&(2, 0)];
            assert_eq!(edge(&c, next, 1), "long", "seed {seed}: the other half next to it: {next:?}");
            assert!(agree(&c, &laid));
        }
        // one of another set binds nothing
        let mut other = flags();
        other.props.put(tile("rug", "rugs", ["fringe"; 4], 1.0, false), Space::Content);
        let laid = lay(&other, "flags", &area(3, 2), &HashMap::from([((3, 0), Laid { tile: "rug".into(), turn: 0, flip: false })]), 3).unwrap();
        assert_eq!(laid.len(), 6);
    }

    #[test]
    fn a_set_with_rims_has_them_all_round() {
        let mut c = Content::default();
        c.props.put(tile("middle", "marble", ["inlay"; 4], 2.0, false), Space::Content);
        c.props.put(tile("side", "marble", ["rim", "border", "inlay", "border"], 1.0, true), Space::Content);
        c.props.put(tile("corner", "marble", ["rim", "rim", "border", "border"], 1.0, true), Space::Content);
        let cells = area(6, 4);
        let laid = lay(&c, "marble", &cells, &HashMap::new(), 2).unwrap();
        assert!(agree(&c, &laid));
        for (&(x, z), l) in &laid {
            for (s, d) in SIDES.iter().enumerate() {
                let n = (x + d.0, z + d.1);
                if !laid.contains_key(&n) {
                    assert_eq!(edge(&c, l, s), RIM, "{x},{z} side {s}: a rim facing out ({l:?})");
                }
            }
        }
        assert!(laid.values().any(|l| l.tile == "middle"), "the middle inlaid");
    }

    #[test]
    fn a_set_that_cant_fit_lays_nothing_and_says_where() {
        // a tile whose four edges match none of its own: no two side by side ever agree
        let mut c = Content::default();
        c.props.put(tile("odd", "odd", ["a", "b", "c", "d"], 1.0, false), Space::Content);
        let e = lay(&c, "odd", &area(3, 3), &HashMap::new(), 1).unwrap_err();
        assert!(matches!(&e.why, Why::Conflict(k) if k.is_proof()), "a proof, not a budget: {e:?}");
        assert_eq!(e.set, "odd");
        assert_eq!(e.cells, area(3, 3).into_iter().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>(), "every cell asked, sorted");
        assert!(e.at.is_some_and(|a| e.cells.contains(&a)), "the cell it emptied: {:?}", e.at);
        assert!(e.to_string().starts_with("The odd can't fit at "), "{e}");
        assert_eq!(lay(&c, "odd", &area(3, 3), &HashMap::new(), 1).unwrap_err(), e, "the same every time");
        // a rim set on one cell: its tiles have rims on two sides, the cell needs four
        let mut rims = Content::default();
        rims.props.put(tile("corner", "marble", ["rim", "rim", "b", "b"], 1.0, true), Space::Content);
        rims.props.put(tile("field", "marble", ["m"; 4], 1.0, true), Space::Content);
        let e = lay(&rims, "marble", &[(4, 4)], &HashMap::new(), 3).unwrap_err();
        assert_eq!((e.at, e.cells.clone()), (Some((4, 4)), vec![(4, 4)]));
        assert!(matches!(&e.why, Why::Conflict(k) if k.kind == wfc::ConflictKind::Initial), "{e:?}");
        // no such set, or no cells: nothing to lay, and nothing wrong
        assert!(lay(&c, "none", &area(3, 3), &HashMap::new(), 1).unwrap().is_empty(), "no such set: nothing");
        assert!(lay(&c, "odd", &[], &HashMap::new(), 1).unwrap().is_empty(), "no cells: nothing");
        // a building floor of it: nothing laid, the floor's cells named
        let b = Building { id: "hall".into(), cells: vec!["##".into()], floors: vec![content::Floor { tile: "odd".into(), ..Default::default() }], ..Default::default() };
        assert_eq!(floor_laid(&b, 0, &c, &b.cells()).unwrap_err().cells, vec![(0, 0), (1, 0)]);
    }

    #[test]
    fn whole_lays_keep_their_budgets_small_and_grow_them_large() {
        // up to 3,125 cells (windows, the golden cases, every committed floor) nothing moves
        for cells in [0, 1, 9 * 7, 25 * 25, 64 * 48, 3_125] {
            assert_eq!(Budgets::for_cells(cells), Budgets::DEFAULT, "{cells} cells");
        }
        assert_eq!(BUDGETS, Budgets::DEFAULT, "windows keep the default");
        assert_eq!(GROWTH.budgets, Budgets::DEFAULT);
        // past it, 32 steps a cell; backtracks and restarts as ever
        assert_eq!(Budgets::for_cells(3_126), Budgets { steps: 100_032, ..Budgets::DEFAULT });
        assert_eq!(Budgets::for_cells(256 * 256), Budgets { steps: 2_097_152, ..Budgets::DEFAULT });
        assert_eq!(Budgets::for_cells(usize::MAX).steps, u64::MAX, "saturates");
    }

    #[test]
    fn authored_weights_become_the_same_integers_shared_among_turns() {
        assert_eq!([1.0, 1.5, 2.0, 3.0, 4.0].map(|w| int_weight(w, 1)), [840, 1260, 1680, 2520, 3360]);
        assert_eq!([1.0, 1.5, 2.0, 3.0, 4.0].map(|w| int_weight(w, 4)), [210, 315, 420, 630, 840]);
        assert_eq!(int_weight(0.0, 1), 1, "never 0");
        assert_eq!(int_weight(f64::NAN, 4), 1);
        assert_eq!(int_weight(1e12, 1), MAX_VARIANT_WEIGHT, "past the most: the most");
        assert_eq!(int_weight(0.0001, 4), 1, "never below 1 once shared");
    }

    #[test]
    fn a_mirrored_tiles_edges_swap_east_and_west_before_it_turns() {
        let f = FloorTile { set: "s".into(), edges: ["n", "e", "s", "w"].map(String::from), weight: 1.0, turns: true };
        assert_eq!((0..4).map(|s| f.edge_as(0, true, s)).collect::<Vec<_>>(), ["n", "w", "s", "e"]);
        assert_eq!((0..4).map(|s| f.edge_as(1, true, s)).collect::<Vec<_>>(), ["e", "n", "w", "s"], "then turned: its north faces east still");
        assert_eq!((0..4).map(|s| f.edge_as(3, false, s)).collect::<Vec<_>>(), (0..4).map(|s| f.edge(3, s)).collect::<Vec<_>>());
    }

    #[test]
    fn a_tile_laid_mirrored_by_hand_binds_those_next_to_it() {
        let c = flags();
        // a long slab's first half mirrored: its long edge west, facing the cells
        let fixed = HashMap::from([((3, 0), Laid { tile: "long_a".into(), turn: 0, flip: true })]);
        for seed in 0..8 {
            let laid = lay(&c, "flags", &area(3, 2), &fixed, seed).unwrap();
            assert_eq!(edge(&c, &laid[&(2, 0)], 1), "long", "seed {seed}: the other half against it: {:?}", laid[&(2, 0)]);
        }
    }

    /// The edges of a tile of four different ones, as it lies.
    fn sides(turn: u8, flip: bool) -> Vec<String> {
        let f = FloorTile { set: "s".into(), edges: ["n", "e", "s", "w"].map(String::from), weight: 1.0, turns: true };
        (0..4).map(|s| f.edge_as(turn, flip, s).to_string()).collect()
    }

    #[test]
    fn symmetric_copies_lie_as_the_symmetry_takes_the_tile() {
        // mirrored left to right across x = 2 (a corner's line): the cell west of it east of it,
        // its edges mirrored (what faced east faces west)
        let copies = symmetric(Symmetry::MirrorX, (4, 0), (1, 0), 1, false);
        assert_eq!(copies, vec![((1, 0), 1, false), ((2, 0), 3, true)]);
        let (a, b) = (sides(1, false), sides(3, true));
        assert_eq!((a[1].as_str(), a[3].as_str(), a[0].as_str()), (b[3].as_str(), b[1].as_str(), b[0].as_str()));
        // every symmetry, every way a tile lies: each copy's edges are the tile's, gone round
        // with the cells (what faced a side faces where the symmetry takes that side)
        for symmetry in Symmetry::ALL {
            for (centre, cell) in [((5, 5), (1, 0)), ((4, 6), (0, 1)), ((6, 4), (4, 3))] {
                for turn in 0..4 {
                    for flip in [false, true] {
                        let copies = symmetric(symmetry, centre, cell, turn, flip);
                        assert_eq!(copies[0], (cell, turn, flip), "the tile as it was put first");
                        for (&(r, m), &(at, t, f)) in symmetry.moves().iter().zip(&copies) {
                            let mine = sides(turn, flip);
                            let theirs = sides(t, f);
                            for (s, side) in mine.iter().enumerate() {
                                let to = (if m { (4 - s) % 4 } else { s } + r as usize) % 4;
                                assert_eq!(side, &theirs[to], "{symmetry:?} round {centre:?}: {cell:?} to {at:?}, side {s}");
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn symmetric_copies_land_where_the_symmetry_takes_the_cell() {
        let cells = |s: Symmetry, centre: (i32, i32), cell: (i32, i32)| symmetric(s, centre, cell, 0, false).into_iter().map(|(c, ..)| c).collect::<Vec<_>>();
        // quarter turns round cell (2, 2)'s middle
        assert_eq!(cells(Symmetry::Turn4, (5, 5), (2, 0)), [(2, 0), (4, 2), (2, 4), (0, 2)]);
        // round a corner: the four cells round it
        assert_eq!(cells(Symmetry::Turn4, (4, 4), (1, 1)), [(1, 1), (2, 1), (2, 2), (1, 2)]);
        // round an edge's middle only the half turn lands on cells
        assert_eq!(cells(Symmetry::Turn4, (4, 5), (0, 0)), [(0, 0), (3, 4)]);
        // mirrored both ways round a corner
        assert_eq!(cells(Symmetry::MirrorBoth, (6, 4), (0, 0)), [(0, 0), (5, 0), (0, 3), (5, 3)]);
        // a cell on the mirror line is its own copy: put once, as it was
        assert_eq!(symmetric(Symmetry::MirrorX, (5, 0), (2, 3), 1, false), [((2, 3), 1, false)]);
        // eight round a corner; four for a cell on a diagonal
        assert_eq!(cells(Symmetry::All8, (4, 4), (0, 1)).len(), 8);
        assert_eq!(cells(Symmetry::All8, (4, 4), (0, 0)).len(), 4);
        assert_eq!(cells(Symmetry::None, (4, 4), (7, 7)), [(7, 7)]);
    }

    #[test]
    fn a_floor_of_a_set_is_laid_round_what_was_laid_by_hand() {
        let c = flags();
        let mut b = Building { id: "hall".into(), cells: vec!["####".into(), "####".into()], floors: vec![content::Floor { tile: "small".into(), ..Default::default() }], ..Default::default() };
        b.floors[0].set_laid(0, 0, "long_a", 0);
        let cells: Vec<(i32, i32)> = b.cells();
        let laid = floor_laid(&b, 0, &c, &cells).unwrap();
        assert_eq!(laid.len(), 8);
        assert_eq!(laid[&(0, 0)], Laid { tile: "long_a".into(), turn: 0, flip: false }, "as laid by hand");
        assert_eq!(edge(&c, &laid[&(1, 0)], 3), "long", "its other half next to it: {:?}", laid[&(1, 0)]);
        assert_eq!(laid, floor_laid(&b, 0, &c, &cells).unwrap(), "the same every time");
        // a floor of a tile of no set: that tile everywhere else
        let mut plain = c.clone();
        plain.props.put(Prop { id: "boards".into(), name: "Boards".into(), category: "floor".into(), footprint: [1, 1], height: 0.05, ..Default::default() }, Space::Content);
        b.floors[0].tile = "boards".into();
        let laid = floor_laid(&b, 0, &plain, &cells).unwrap();
        assert_eq!(laid.values().filter(|l| l.tile == "boards").count(), 7);
    }

    /// The cells at most `r` from `c`, a square round it.
    fn near(c: (i32, i32), at: (i32, i32), r: i32) -> bool {
        (c.0 - at.0).abs() <= r && (c.1 - at.1).abs() <= r
    }

    #[test]
    fn a_window_lays_again_only_round_its_edit_and_still_fits() {
        let c = flags();
        let mut cells = area(12, 10);
        let mut floor: BTreeMap<(i32, i32), Laid> = lay(&c, "flags", &cells, &HashMap::new(), 5).unwrap();
        // edits on random cells and new ones beside the floor: each lays again only its window,
        // the whole floor still fits, the same edit and seed the same tiles
        let mut dice = wfc::Dice::new(11);
        let mut grown = 0;
        let (first, widest) = (GROWTH.r as i32, GROWTH.r_max as i32);
        for k in 0..300 {
            let at = ((dice.below(14) as i32) - 1, (dice.below(12) as i32) - 1);
            let laid: HashMap<(i32, i32), Laid> = floor.clone().into_iter().collect();
            let out = relay_window(&c, "flags", &cells, &laid, &[at], &HashMap::new(), k).unwrap();
            assert_eq!(out, relay_window(&c, "flags", &cells, &laid, &[at], &HashMap::new(), k).unwrap(), "edit {k}: the same every time");
            let r = if out.keys().all(|&o| near(o, at, first)) { first } else { widest };
            grown += (r > first) as u32;
            assert!(out.contains_key(&at) && out.keys().all(|&o| near(o, at, r)), "edit {k} at {at:?}: {:?}", out.keys().collect::<Vec<_>>());
            if r == first {
                assert_eq!(out.len(), cells.iter().chain([&at]).filter(|&&o| near(o, at, first)).collect::<BTreeSet<_>>().len(), "edit {k}: the whole square, clipped to the floor");
            }
            let before = floor.clone();
            floor.extend(out.clone());
            assert!(floor.iter().all(|(o, l)| out.contains_key(o) || before.get(o) == Some(l)), "edit {k}: nothing outside its window changed");
            assert!(agree(&c, &floor), "edit {k}: the floor still fits");
            if !cells.contains(&at) {
                cells.push(at);
            }
        }
        assert!(grown < 30, "the first window nearly always lays: {grown} grew");
        // a cell with a tile not of the set, or none: laid with the window
        let mut laid: HashMap<(i32, i32), Laid> = floor.clone().into_iter().collect();
        laid.insert((3, 3), Laid { tile: "gone".into(), turn: 0, flip: false });
        let out = relay_window(&c, "flags", &cells, &laid, &[(9, 8)], &HashMap::new(), 1).unwrap();
        assert!(out.contains_key(&(3, 3)) && out.contains_key(&(9, 8)));
    }

    #[test]
    fn a_window_that_cant_fit_lays_nothing_and_names_its_cells() {
        let mut c = Content::default();
        c.props.put(tile("middle", "marble", ["inlay"; 4], 2.0, false), Space::Content);
        c.props.put(tile("side", "marble", ["rim", "border", "inlay", "border"], 1.0, true), Space::Content);
        c.props.put(tile("corner", "marble", ["rim", "rim", "border", "border"], 1.0, true), Space::Content);
        let cells = area(6, 4);
        let laid: HashMap<(i32, i32), Laid> = lay(&c, "marble", &cells, &HashMap::new(), 2).unwrap().into_iter().collect();
        // a cell east of its middle row: no tile has rims on three sides
        let e = relay_window(&c, "marble", &cells, &laid, &[(6, 1)], &HashMap::new(), 3).unwrap_err();
        assert!(matches!(&e.why, Why::Conflict(k) if k.is_proof()), "{e:?}");
        let mut all = cells.clone();
        all.push((6, 1));
        all.sort();
        assert_eq!(e.cells, all, "the widest window: the whole floor here");
        assert!(e.at.is_some_and(|a| all.contains(&a)), "{:?}", e.at);
        // nothing to edit, or no such set: nothing laid
        assert!(relay_window(&c, "marble", &cells, &laid, &[], &HashMap::new(), 3).unwrap().is_empty());
        assert!(relay_window(&c, "none", &cells, &laid, &[(1, 1)], &HashMap::new(), 3).unwrap().is_empty());
    }
}
