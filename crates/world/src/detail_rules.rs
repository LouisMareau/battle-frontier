//! The auto-detail layer's piece rules: which detail pieces may stand in which slot
//! (`auto_detail::Slot`), and a group of slots as a problem for the shared solver.
//! Contract: `docs/research/auto-detail.md` (findings 15, 18, 20, 21, 25, 27, 31 and 33).
//!
//! - **Domain.** A piece may stand in a slot when it's made for the slot's kind (`slot`), of
//!   its style, and its `needs` are all among the slot's tags (a need `a|b`: one of them).
//!   `none` (nothing there) may
//!   always stand anywhere: it is the solver's variant 0 (`NONE`), weighing `NONE_WEIGHT`;
//!   the caller may require a piece in a slot (`group`'s `required`), which leaves `none`
//!   out of that slot only. A slot no piece fits is left out of the problem, and binds
//!   nothing (as a railing's point no post stands on).
//! - **Ties.** An edge slot is joined to the vertex slot at its first end (its lower point,
//!   direction 0, back 2) and at its second end (1, back 3): the edge's piece's socket at
//!   that end (its `start` at the first, its `end` at the second; the other way round turned)
//!   must share a word with the vertex piece's `join`. `none` says the word `none` on every
//!   face, so an edge piece that may end free says so (`"end": "rail|none"`), and `none` always
//!   meets `none`: a group of slots none of which is required can always be left empty.
//! - **Along.** Two edge slots in a straight line through a point are joined (direction 4 from
//!   the one before the point, 5 back) when a piece that may stand in one names an edge piece
//!   in its `not_next_to`: the two never stand so. Across a tie, `not_next_to` holds too.
//! - **Runs.** Edge slots follow on through a point where exactly two of them meet (a line or
//!   a corner); a run stops at an end and at a junction of three or four, and goes round when
//!   it closes. A piece's `max_run` is a `Global::MaxRun` on each run, its `count` a
//!   `Global::Count` on its scope: `group` and `building` over every slot given (a caller
//!   gives every group of a building at once for `building`), `run` over each run.
//!
//! Nodes are numbered as `railings::one_style` numbers its own: the edge slots by their two
//! end points (x first), then the vertex slots by point, then the cell and face slots by
//! where they are; slabs first. Everything is integer and in sorted order (`wfc/mod.rs`'s
//! determinism rules): the same slots, pieces and seed give the same pieces.

use std::collections::BTreeMap;

use content::socket::{tags_mate, Tag};
use content::{layer_variants, Content, Module, ModuleLayer, ModuleVariant};

use crate::auto_detail::{ends, Slot, SlotKind};
use crate::wfc::local::{Global, Whole};
use crate::wfc::{self, BuildError, Budgets, Compat, Conflict, ConflictKind, Graph, Node, Variant, WEIGHT_SCALE};

/// The solver's variant for nothing there.
pub const NONE: Variant = 0;

/// What `none` weighs: a piece of weight 1.
pub const NONE_WEIGHT: u32 = WEIGHT_SCALE;

/// The directions of a group's graph: an edge slot to the vertex at its first end, at its
/// second, those two back, then along a straight line through a point and back.
pub const DIRS: u8 = 6;

/// The detail layer's pieces as the solver takes them: `none`, then the detail modules'
/// variants in (module id, turn) order.
#[derive(Clone, Debug)]
pub struct Rules {
    modules: Vec<Module>,
    variants: Vec<ModuleVariant>,
    /// each variant's module (an index in `modules`)
    module_of: Vec<usize>,
    none: Tag,
}

impl Rules {
    /// The game's detail pieces.
    pub fn of(content: &Content) -> Rules {
        Rules::new(content.modules.iter())
    }

    /// The pieces of these modules (in any order; only the detail layer's are kept).
    pub fn new<'a>(modules: impl IntoIterator<Item = &'a Module>) -> Rules {
        let mut modules: Vec<Module> = modules.into_iter().filter(|m| m.layer == ModuleLayer::Detail).cloned().collect();
        modules.sort_by(|a, b| a.id.cmp(&b.id));
        let variants = layer_variants(&modules, ModuleLayer::Detail);
        let module_of = variants.iter().map(|v| modules.iter().position(|m| m.id == v.module).unwrap()).collect();
        Rules { modules, variants, module_of, none: Tag { name: "none".into(), sign: None, rot: None } }
    }

    /// How many variants the solver sees, `none` among them.
    pub fn len(&self) -> u32 {
        self.variants.len() as u32 + 1
    }

    pub fn is_empty(&self) -> bool {
        self.variants.is_empty()
    }

    /// The weights, one per variant: `none`'s, then each piece's whole (`module_variants`).
    pub fn weights(&self) -> Vec<u32> {
        std::iter::once(NONE_WEIGHT).chain(self.variants.iter().map(|v| v.weight)).collect()
    }

    /// The piece a variant lays: (module id, turn in quarters: 0 as authored, 2 turned
    /// round); none for `none`.
    pub fn key(&self, v: Variant) -> Option<(&str, u8)> {
        let v = self.variants.get((v as usize).checked_sub(1)?)?;
        Some((&v.module, v.turn))
    }

    /// The variant laying a piece, if the kit has it.
    pub fn index_of(&self, module: &str, turn: u8) -> Option<Variant> {
        self.variants.iter().position(|v| v.module == module && v.turn == turn).map(|i| i as Variant + 1)
    }

    fn module(&self, v: Variant) -> Option<&Module> {
        Some(&self.modules[*self.module_of.get((v as usize).checked_sub(1)?)?])
    }

    /// Whether variant `v` may stand in `slot`: `none` always; a piece made for the slot's
    /// kind, of its style, whose needs are all among its tags.
    pub fn fits(&self, v: Variant, slot: &Slot) -> bool {
        let Some(m) = self.module(v) else { return v == NONE };
        let kind = match slot.kind {
            SlotKind::Edge => "edge",
            SlotKind::Vertex => "vertex",
            SlotKind::Cell => "cell",
            SlotKind::Face => "face",
        };
        m.slot == kind && m.style == slot.style && m.needs.iter().all(|n| n.split('|').any(|t| slot.has(t)))
    }

    /// Each piece's variants weighing what `weight` says of its module (1 to
    /// `MAX_VARIANT_WEIGHT`), in place of `weight * 840`: for pieces whose weight isn't a whole
    /// module weight (a railing prop's, `int_weight`).
    pub fn reweigh(&mut self, weight: &dyn Fn(&str) -> u32) {
        for v in &mut self.variants {
            v.weight = weight(&v.module);
        }
    }

    /// What may stand in a slot: `none`, then every piece that fits it, in variant order.
    pub fn domain(&self, slot: &Slot) -> Vec<Variant> {
        (0..self.len()).filter(|&v| self.fits(v, slot)).collect()
    }

    /// The socket a variant shows on a face (`content::DETAIL_FACES`: 0 start, 1 end, 2 join):
    /// `none` says `none` on each.
    fn socket(&self, v: Variant, face: usize) -> Option<&Tag> {
        match (v as usize).checked_sub(1) {
            None => Some(&self.none),
            Some(i) => self.variants.get(i)?.faces.get(face)?.as_ref(),
        }
    }

    /// Whether either of two variants names the other's module in its `not_next_to`.
    fn apart(&self, a: Variant, b: Variant) -> bool {
        match (self.module(a), self.module(b)) {
            (Some(x), Some(y)) => x.not_next_to.contains(&y.id) || y.not_next_to.contains(&x.id),
            _ => false,
        }
    }

    /// Whether an edge variant `e` and a vertex variant `p` meet at the edge's end `end` (0
    /// its first, 1 its second): the edge's socket there shares a word with the post's join.
    pub fn meet(&self, e: Variant, end: usize, p: Variant) -> bool {
        !self.apart(e, p) && tags_mate(ModuleLayer::Detail, self.socket(e, end), self.socket(p, 2))
    }

    /// The table of what may stand beside what, through each of `DIRS`.
    fn compat(&self) -> Result<Compat, BuildError> {
        let n = self.len();
        let mut table = Compat::builder(n, DIRS);
        for a in 0..n {
            for b in 0..n {
                for end in 0..2u8 {
                    if self.meet(a, end as usize, b) {
                        table.allow(end, a, b).allow(end + 2, b, a);
                    }
                }
                if !self.apart(a, b) {
                    table.allow(4, a, b).allow(5, b, a);
                }
            }
        }
        table.build()
    }
}

/// A grid point (cell corner), from a vertex slot's half cells.
fn point(at: [i32; 2]) -> (i32, i32) {
    (at[0].div_euclid(2), at[1].div_euclid(2))
}

/// Where a slot comes in the node order: slab, then edges by their end points, vertices by
/// point, the others by where they are (x first), then the slot's own order.
fn node_key(s: &Slot) -> (i32, u8, (i32, i32), (i32, i32), u8) {
    match s.kind {
        SlotKind::Edge => (s.slab, 0, ends(s.at).0, ends(s.at).1, s.dir),
        SlotKind::Vertex => (s.slab, 1, point(s.at), (0, 0), s.dir),
        SlotKind::Cell => (s.slab, 2, (s.at[0], s.at[1]), (0, 0), s.dir),
        SlotKind::Face => (s.slab, 3, (s.at[0], s.at[1]), (0, 0), s.dir),
    }
}

/// A group of slots as one problem: its slots in node order (those no piece fits left out)
/// and the problem as data, ready for `solve` or for a window (`wfc::local::resolve`).
#[derive(Clone, Debug)]
pub struct Group {
    pub slots: Vec<Slot>,
    pub whole: Whole,
    /// the runs of edge nodes (each in order, and whether it closes)
    pub runs: Vec<(Vec<Node>, bool)>,
}

/// An edge node, its two end points (the lower first) and its slab.
type EdgeAt = (Node, ((i32, i32), (i32, i32)), i32);

/// The runs of these edge nodes (node, its two end points, its slab): through each point two
/// of them share, round when it closes. In node order of their first node.
fn runs(edges: &[EdgeAt]) -> Vec<(Vec<Node>, bool)> {
    let mut at: BTreeMap<(i32, (i32, i32)), Vec<usize>> = BTreeMap::new();
    for (i, &(_, (a, b), slab)) in edges.iter().enumerate() {
        at.entry((slab, a)).or_default().push(i);
        at.entry((slab, b)).or_default().push(i);
    }
    let through = |i: usize, p: (i32, i32)| -> Option<usize> {
        let here = &at[&(edges[i].2, p)];
        (here.len() == 2).then(|| if here[0] == i { here[1] } else { here[0] })
    };
    let other = |i: usize, p: (i32, i32)| if edges[i].1 .0 == p { edges[i].1 .1 } else { edges[i].1 .0 };
    let mut seen = vec![false; edges.len()];
    let mut out = vec![];
    let walk = |start: usize, from: (i32, i32), seen: &mut Vec<bool>| -> (Vec<Node>, bool) {
        let (mut i, mut p) = (start, from);
        let mut chain = vec![];
        loop {
            seen[i] = true;
            chain.push(edges[i].0);
            p = other(i, p);
            match through(i, p) {
                Some(j) if j == start => return (chain, true),
                Some(j) if !seen[j] => i = j,
                _ => return (chain, false),
            }
        }
    };
    // lines first, each from an end (the first edge of it in node order), then rings
    for i in 0..edges.len() {
        let (a, b) = edges[i].1;
        if seen[i] {
            continue;
        }
        if through(i, a).is_none() {
            out.push(walk(i, a, &mut seen));
        } else if through(i, b).is_none() {
            out.push(walk(i, b, &mut seen));
        }
    }
    for i in 0..edges.len() {
        if !seen[i] {
            let a = edges[i].1 .0;
            out.push(walk(i, a, &mut seen));
        }
    }
    out.sort_by_key(|(c, _)| c[0]);
    out
}

/// The problem of one group of slots (one style of one source, or every group of a building
/// for a `building` count): each slot's domain (`Rules::domain`, without `none` where
/// `required` says a piece must stand), the ties between edges and the vertices at their ends
/// on the same slab, the along edges where some piece asks for them, and each piece's
/// `max_run` and `count`. A slot whose domain is `none` alone is left out.
pub fn group(rules: &Rules, slots: &[Slot], required: &dyn Fn(&Slot) -> bool) -> Result<Group, BuildError> {
    let mut kept: Vec<(Slot, Vec<Variant>)> = vec![];
    for s in slots {
        let mut d = rules.domain(s);
        if d.len() == 1 {
            continue;
        }
        if required(s) {
            d.retain(|&v| v != NONE);
        }
        kept.push((s.clone(), d));
    }
    kept.sort_by(|a, b| (node_key(&a.0), &a.0).cmp(&(node_key(&b.0), &b.0)));
    let n = kept.len() as u32;
    let vertex: BTreeMap<(i32, (i32, i32)), Node> = kept.iter().enumerate().filter(|(_, (s, _))| s.kind == SlotKind::Vertex).map(|(i, (s, _))| ((s.slab, point(s.at)), i as Node)).collect();
    let edges: Vec<EdgeAt> = kept.iter().enumerate().filter(|(_, (s, _))| s.kind == SlotKind::Edge).map(|(i, (s, _))| (i as Node, ends(s.at), s.slab)).collect();
    let mut graph = Graph::builder(n, DIRS);
    for &(e, (a, b), slab) in &edges {
        for (end, p) in [(0u8, a), (1, b)] {
            if let Some(&v) = vertex.get(&(slab, p)) {
                graph.edge(e, v, end).edge(v, e, end + 2);
            }
        }
    }
    // along a straight line through a point, where a piece of an edge's domain names an edge
    // piece it's never beside
    let edge_piece = |id: &str| rules.modules.iter().any(|m| m.id == id && m.slot == "edge");
    let asks = |d: &[Variant]| d.iter().any(|&v| rules.module(v).is_some_and(|m| m.not_next_to.iter().any(|o| edge_piece(o))));
    let mut first_at: BTreeMap<(i32, (i32, i32), bool), Vec<usize>> = BTreeMap::new();
    for (k, &(_, (a, b), slab)) in edges.iter().enumerate() {
        let along_x = a.1 == b.1;
        first_at.entry((slab, a, along_x)).or_default().push(k);
    }
    for &(e, (a, b), slab) in &edges {
        let along_x = a.1 == b.1;
        for &k in first_at.get(&(slab, b, along_x)).into_iter().flatten() {
            let f = edges[k].0;
            if asks(&kept[e as usize].1) || asks(&kept[f as usize].1) {
                graph.edge(e, f, 4).edge(f, e, 5);
            }
        }
    }
    let runs = runs(&edges);
    let mut globals = vec![];
    for (mi, m) in rules.modules.iter().enumerate() {
        let set: Vec<Variant> = (1..rules.len()).filter(|&v| rules.module_of[v as usize - 1] == mi).collect();
        let used = |x: &Node| kept[*x as usize].1.iter().any(|v| set.contains(v));
        if m.max_run > 0 {
            for (chain, ring) in runs.iter().filter(|(c, _)| c.iter().any(used)) {
                globals.push(Global::MaxRun { chain: chain.clone(), set: set.clone(), max_len: m.max_run, head: 0, tail: 0, ring: *ring });
            }
        }
        if let Some(c) = &m.count {
            let (min, max) = (c.min.unwrap_or(0), c.max.unwrap_or(u32::MAX));
            let scopes: Vec<Vec<Node>> = if c.scope == "run" { runs.iter().map(|(c, _)| c.clone()).collect() } else { vec![(0..n).collect()] };
            for nodes in scopes {
                let nodes: Vec<Node> = nodes.into_iter().filter(used).collect();
                if !nodes.is_empty() || min > 0 {
                    globals.push(Global::Count { nodes, set: set.clone(), min, max, offset: 0 });
                }
            }
        }
    }
    let whole = Whole {
        graph: graph.build()?,
        compat: rules.compat()?,
        weights: rules.weights(),
        pins: kept.iter().enumerate().map(|(i, (_, d))| (i as Node, d.clone())).collect(),
        globals,
        fallback: vec![],
    };
    Ok(Group { slots: kept.into_iter().map(|(s, _)| s).collect(), whole, runs })
}

impl Group {
    /// The group solved whole from `seed`: a variant per slot (`NONE` where nothing stands),
    /// or the solver's conflict. With no slot, only a count's minimum can fail it.
    pub fn solve(&self, seed: u64, budgets: Budgets) -> Result<Result<Vec<Variant>, Conflict>, BuildError> {
        if self.slots.is_empty() {
            let short = self.whole.globals.iter().position(|g| matches!(g, Global::Count { min, offset, .. } if min > offset));
            return Ok(match short {
                None => Ok(vec![]),
                Some(i) => Err(Conflict { kind: ConflictKind::Initial, node: None, constraint: Some(i), decisions: vec![], stats: Default::default() }),
            });
        }
        Ok(wfc::solve(self.whole.problem()?, seed, budgets)?.map(|s| s.variants))
    }

    /// What stands where: each slot with a piece and its piece (module id, turn).
    pub fn pieces<'a>(&'a self, rules: &'a Rules, variants: &[Variant]) -> Vec<(&'a Slot, &'a str, u8)> {
        self.slots.iter().zip(variants).filter_map(|(s, &v)| rules.key(v).map(|(m, t)| (s, m, t))).collect()
    }
}
