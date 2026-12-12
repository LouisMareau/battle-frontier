//! What a layer's failed solve tells the user (docs/research/wfc-feedback-and-harness.md,
//! D-1): one value for the volume, curves and detail layers, built from the solver's
//! `Conflict` and the window it was solving, in places the editor shows (cells, slabs) and
//! names it can read (the kit's module ids, the constraint said in words). Its `Display` is
//! the message, plain words, never a debug dump; the fields are there for the editor to draw
//! (the culprit ringed, the cells marked) and to choose what it offers (`rerolls`).

use std::fmt;

use content::Level;

use crate::wfc::local::{Global, Why};
use crate::wfc::{BudgetKind, Conflict, ConflictKind, Node, Variant, Window};

/// A place a report names: a cell (`at`, in cells or, for detail, half cells) and its slab
/// when the layer has slabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub at: [i32; 2],
    pub slab: Option<Level>,
    /// `at` counts half cells (the detail layer's slots)
    pub half: bool,
}

impl Place {
    pub fn cell(x: i32, z: i32) -> Place {
        Place { at: [x, z], slab: None, half: false }
    }

    pub fn node(x: i32, z: i32, slab: Level) -> Place {
        Place { at: [x, z], slab: Some(slab), half: false }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let coord = |v: i32| if !self.half { v.to_string() } else if v.rem_euclid(2) == 0 { (v / 2).to_string() } else { format!("{}.5", v.div_euclid(2)) };
        write!(f, "{}, {}", coord(self.at[0]), coord(self.at[1]))?;
        match self.slab {
            Some(s) => write!(f, " level {s}"),
            None => Ok(()),
        }
    }
}

/// What kind of failure it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// no piece of the kit has the shape a place needs (a hole in the kit): a proof
    NoFit,
    /// the pieces that fit can't be put together under the rules: a proof
    NoArrangement,
    /// the solver gave up before it knew: another seed may lay it
    GaveUp { budget: BudgetKind, steps: u64 },
    /// a run constraint couldn't be cut at the window's edge, however wide it grew
    NoSummary,
}

/// A failed solve, said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SolveReport {
    /// what was being laid: `volume`, a stroke style's name, or `detail`
    pub layer: String,
    pub kind: Kind,
    /// the window's places that hold pieces, the culprit first, then in order
    pub cells: Vec<Place>,
    /// the place the solver emptied last, or the one no piece fits
    pub culprit: Option<Place>,
    /// the global constraint that failed last, in words
    pub constraint: Option<String>,
    /// the last pieces the solver tried (at most 3, oldest first), as `module turn t at place`
    pub last: Vec<String>,
    /// the widest window tried
    pub r: u32,
}

/// How many cells a message lists before it says how many more.
pub const LISTED: usize = 6;

impl SolveReport {
    /// A report from a window's failure: `w` the window the last solve was cut as (its local
    /// nodes are what `Conflict` names), `inside` its nodes holding pieces (the graph's), `place`
    /// a graph node's place, `piece` a variant's `module turn t` and `globals` the layer's
    /// constraints (a `Conflict::constraint` indexes them).
    #[allow(clippy::too_many_arguments)]
    pub fn of(layer: &str, why: &Why, r: u32, w: &Window, inside: &[Node], place: &dyn Fn(Node) -> Place, piece: &dyn Fn(Variant) -> String, globals: &[Global]) -> SolveReport {
        let (kind, culprit, constraint, last) = match why {
            Why::NoSummary => (Kind::NoSummary, None, None, vec![]),
            Why::Conflict(c) => {
                let global = |l: Node| w.nodes().get(l as usize).copied();
                let culprit = c.node.and_then(global).map(place);
                let constraint = c.constraint.and_then(|i| globals.get(i)).map(|g| said(g, piece));
                let skip = c.decisions.len().saturating_sub(3);
                let last = c.decisions[skip..].iter().filter_map(|&(l, v)| Some(format!("{} at {}", piece(v), place(global(l)?)))).collect();
                (kind_of(c), culprit, constraint, last)
            }
        };
        SolveReport { layer: layer.into(), kind, cells: culprit_first(culprit, inside.iter().map(|&x| place(x)).collect()), culprit, constraint, last, r }
    }

    /// No piece of the kit fits `at`: the window wasn't solved.
    pub fn no_fit(layer: &str, at: Place, mut cells: Vec<Place>, r: u32) -> SolveReport {
        cells.sort();
        SolveReport { layer: layer.into(), kind: Kind::NoFit, cells: culprit_first(Some(at), cells), culprit: Some(at), constraint: None, last: vec![], r }
    }

    /// Whether another seed could lay it: never after a proof.
    pub fn rerolls(&self) -> bool {
        matches!(self.kind, Kind::GaveUp { .. } | Kind::NoSummary)
    }

    /// The first line alone, for a status line: what went wrong where, and what may help.
    pub fn headline(&self) -> String {
        let stuck = self.culprit.map_or(String::new(), |p| format!(", first stuck at {p}"));
        let n = self.cells.len();
        let round = format!("round {n} place{}", if n == 1 { "" } else { "s" });
        let layer = &self.layer;
        match (&self.kind, &self.constraint) {
            (Kind::NoFit, _) => {
                let at = self.culprit.or(self.cells.first().copied()).map_or(String::new(), |p| format!(" at {p}"));
                format!("the kit has no {layer} piece for the shape{at}: change the blocks or the kit")
            }
            (Kind::NoArrangement, Some(c)) => format!("the {layer} pieces {round} can't be laid, the rule \"{c}\" can't be kept{stuck}: change the blocks or the kit"),
            (Kind::NoArrangement, None) => format!("the {layer} pieces {round} can't be laid, no pieces of the kit mate there{stuck}: change the blocks or the kit"),
            (Kind::GaveUp { budget, steps }, _) => {
                let what = match budget {
                    BudgetKind::Steps => "steps",
                    BudgetKind::Backtracks => "steps, out of backtracks",
                };
                format!("the {layer} pieces {round} weren't found, the solver gave up after {steps} {what}{stuck}: Re-roll tries another seed")
            }
            (Kind::NoSummary, _) => format!("the {layer} pieces {round} can't be laid, a run of pieces crosses the window's edge twice: Re-roll or an edit nearer tries again"),
        }
    }
}

impl fmt::Display for SolveReport {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.headline())?;
        if !self.cells.is_empty() {
            let listed: Vec<String> = self.cells.iter().take(LISTED).map(Place::to_string).collect();
            write!(f, ". Places: {}", listed.join("; "))?;
            if self.cells.len() > LISTED {
                write!(f, " ...and {} more", self.cells.len() - LISTED)?;
            }
        }
        if !self.last.is_empty() {
            write!(f, ". Last tried: {}", self.last.join("; "))?;
        }
        Ok(())
    }
}

fn kind_of(c: &Conflict) -> Kind {
    match c.kind {
        ConflictKind::Initial | ConflictKind::Contradiction => Kind::NoArrangement,
        ConflictKind::Budget(budget) => Kind::GaveUp { budget, steps: c.stats.steps },
    }
}

/// `cells` sorted, `culprit` moved first.
fn culprit_first(culprit: Option<Place>, mut cells: Vec<Place>) -> Vec<Place> {
    cells.sort();
    cells.dedup();
    if let Some(c) = culprit {
        cells.retain(|&p| p != c);
        cells.insert(0, c);
    }
    cells
}

/// The modules of a set of variants, each once, in order, at most four named.
fn modules(set: &[Variant], piece: &dyn Fn(Variant) -> String) -> String {
    let mut ids: Vec<String> = set.iter().map(|&v| piece(v).split(' ').next().unwrap_or_default().to_string()).collect();
    ids.sort();
    ids.dedup();
    match ids.len() {
        0 => "pieces".into(),
        1..=4 => ids.join(", "),
        n => format!("{} and {} more", ids[..3].join(", "), n - 3),
    }
}

/// A global constraint in words (D-1): made from its data, so no kit needs to name them.
pub fn said(g: &Global, piece: &dyn Fn(Variant) -> String) -> String {
    match g {
        Global::Count { nodes, set, min, max, .. } => {
            let n = nodes.len();
            let bound = match (*min > 0, (*max as usize) < n) {
                (true, true) => format!("at least {min} and at most {max}"),
                (true, false) => format!("at least {min}"),
                (false, true) => format!("at most {max}"),
                (false, false) => "any number".into(),
            };
            format!("{bound} of {} among these {n} places", modules(set, piece))
        }
        Global::MaxRun { set, max_len, .. } => format!("no more than {max_len} of {} in a row", modules(set, piece)),
        Global::Connected { anchors, .. } => format!("the walkable places in one piece (anchors: {})", anchors.len()),
    }
}

/// A piece in words: `module turn t`, `flipped` when it is.
pub fn piece_name(module: &str, turn: u8, flip: bool) -> String {
    format!("{module} turn {turn}{}", if flip { " flipped" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wfc::{Graph, Sockets, Stats};

    fn piece(v: Variant) -> String {
        piece_name(["wall", "door", "post", "run", "gate"][v as usize], v as u8 % 4, v == 1)
    }

    #[test]
    fn places_are_cells_and_levels_half_cells_for_detail() {
        assert_eq!(Place::node(3, -4, 2).to_string(), "3, -4 level 2");
        assert_eq!(Place::cell(3, 4).to_string(), "3, 4");
        assert_eq!(Place { at: [7, 8], slab: Some(1), half: true }.to_string(), "3.5, 4 level 1");
        assert_eq!(Place { at: [-1, 0], slab: None, half: true }.to_string(), "-1.5, 0");
    }

    #[test]
    fn each_rule_is_said_from_its_data() {
        let count = |min, max| Global::Count { nodes: vec![0, 1, 2, 3], set: vec![0, 1], min, max, offset: 0 };
        assert_eq!(said(&count(1, 2), &piece), "at least 1 and at most 2 of door, wall among these 4 places");
        assert_eq!(said(&count(1, 4), &piece), "at least 1 of door, wall among these 4 places");
        assert_eq!(said(&count(0, 2), &piece), "at most 2 of door, wall among these 4 places");
        let run = Global::MaxRun { chain: vec![0, 1], set: vec![0, 1, 2, 3, 4], max_len: 3, head: 0, tail: 0, ring: false };
        assert_eq!(said(&run, &piece), "no more than 3 of door, gate, post and 2 more in a row");
        let joined = Global::Connected { scope: vec![0, 1], member: vec![0], sockets: Sockets::new(vec![1, 0]), anchors: vec![0, 1] };
        assert_eq!(said(&joined, &piece), "the walkable places in one piece (anchors: 2)");
    }

    /// The conflict's local nodes are the window's: the culprit and the last tries are put back
    /// in the graph's places, the culprit first among the cells, and a long list is cut.
    #[test]
    fn a_conflict_is_said_in_the_windows_places() {
        let mut g = Graph::builder(10, 2);
        for x in 0..9 {
            g.edge(x, x + 1, 0);
            g.edge(x + 1, x, 1);
        }
        let graph = g.build().unwrap();
        let inside: Vec<Node> = (2..10).collect();
        let w = Window::new(&graph, &inside);
        let local = |x: Node| w.local(x).unwrap();
        let c = Conflict { kind: ConflictKind::Contradiction, node: Some(local(7)), constraint: Some(0), decisions: vec![(local(2), 0), (local(3), 1), (local(4), 2), (local(5), 3)], stats: Stats::default() };
        let rule = Global::Count { nodes: inside.clone(), set: vec![2], min: 9, max: 9, offset: 0 };
        let r = SolveReport::of("fence", &Why::Conflict(c), 4, &w, &inside, &|x| Place::cell(x as i32, 0), &piece, &[rule]);
        assert_eq!(r.culprit, Some(Place::cell(7, 0)));
        assert_eq!(r.cells[0], Place::cell(7, 0));
        assert_eq!(r.cells.len(), 8);
        assert_eq!(r.last, ["door turn 1 flipped at 3, 0", "post turn 2 at 4, 0", "run turn 3 at 5, 0"]);
        assert_eq!(
            r.to_string(),
            "the fence pieces round 8 places can't be laid, the rule \"at least 9 of post among these 8 places\" can't be kept, first stuck at 7, 0: change the blocks or the kit. \
             Places: 7, 0; 2, 0; 3, 0; 4, 0; 5, 0; 6, 0 ...and 2 more. Last tried: door turn 1 flipped at 3, 0; post turn 2 at 4, 0; run turn 3 at 5, 0"
        );
        let gave_up = Conflict { kind: ConflictKind::Budget(BudgetKind::Steps), node: None, constraint: None, decisions: vec![], stats: Stats { steps: 100_000, ..Stats::default() } };
        let r = SolveReport::of("volume", &Why::Conflict(gave_up), 8, &w, &inside, &|x| Place::cell(x as i32, 0), &piece, &[]);
        assert!(r.rerolls());
        assert!(r.headline().contains("gave up after 100000 steps") && r.headline().ends_with("Re-roll tries another seed"), "{}", r.headline());
    }
}
