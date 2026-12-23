//! Local re-solves: after an edit, only a window round it is solved again, the rest of a baked
//! solution standing. The window is the edit's nodes dilated by `r` (the caller says how: in
//! cells, in slabs), its ring (the nodes just outside) pinned to the baked solution, and each
//! global constraint fed what lies beyond as a summary (`Window::count_outside`, `Window::run`,
//! `Connected::summary`). A window that fails, or whose summaries can't be frozen, grows by
//! `step` up to `r_max`; past that the re-solve fails, carrying the conflict and the window's
//! nodes, and the caller keeps its previous bake (decision D2). Nothing outside the window can
//! change: the result is the window's new variants only.
//!
//! The whole problem is given as plain data (`Whole`), not as a `Problem`, because each
//! window needs its constraints built again with their summaries.

use super::connected::{Connected, Sockets};
use super::count::Count;
use super::dice::Dice;
use super::graph::Graph;
use super::maxrun::MaxRun;
use super::solver::{solve, Budgets, Conflict, Problem, Stats};
use super::summary::Window;
use super::{BuildError, Compat, Node, Variant};

/// A global constraint of a whole problem, as data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Global {
    /// `min <= offset + #{x in nodes : its variant in set} <= max`
    Count { nodes: Vec<Node>, set: Vec<Variant>, min: u32, max: u32, offset: u32 },
    /// no run of chain places in `set` longer than `max_len` (a line's ends counting `head`
    /// and `tail` more; a ring joins them)
    MaxRun { chain: Vec<Node>, set: Vec<Variant>, max_len: u32, head: u32, tail: u32, ring: bool },
    /// the walkable nodes of `scope` in one piece, every anchor walkable
    Connected { scope: Vec<Node>, member: Vec<Variant>, sockets: Sockets, anchors: Vec<Node> },
}

/// A whole problem: what `Problem::new`, `fall_back`, `pin` and `with` take, kept so windows
/// can be cut.
#[derive(Clone, Debug)]
pub struct Whole {
    pub graph: Graph,
    pub compat: Compat,
    pub weights: Vec<u32>,
    /// (node, the variants it may take)
    pub pins: Vec<(Node, Vec<Variant>)>,
    pub globals: Vec<Global>,
    /// the variants drawn only when nothing else is left (`Problem::fall_back`)
    pub fallback: Vec<Variant>,
}

/// How a window grows: first `r`, then `r + step`, up to `r_max`; each solve under `budgets`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Growth {
    pub r: u32,
    pub step: u32,
    pub r_max: u32,
    pub budgets: Budgets,
}

impl Default for Growth {
    /// 2, 4, 6, 8 under the solver's default budgets: a 17 by 17 by 3 window round a 3D
    /// edit is about a 16 by 16 by 4 one, 5 to 15 ms (docs/research/wfc-benchmark.md)
    fn default() -> Growth {
        Growth { r: 2, step: 2, r_max: 8, budgets: Budgets::default() }
    }
}

/// What a re-solve's seeds come from: the layer's own seed and its version (bumped when a
/// change could move a result); each window adds its origin, its smallest node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerSeed {
    pub layer: u64,
    pub version: u32,
}

impl LayerSeed {
    /// The seed of the window whose smallest node is `origin`.
    pub fn at(self, origin: Node) -> u64 {
        let mix = Dice::new(((self.version as u64) << 32) | origin as u64).next_u64();
        Dice::new(self.layer ^ mix).next_u64()
    }
}

/// A window solved: its inside nodes (ascending) and their new variants, nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Patch {
    /// the dilation it was solved at
    pub r: u32,
    pub inside: Vec<Node>,
    pub variants: Vec<Variant>,
    pub seed: u64,
    /// the solve of this window
    pub stats: Stats,
    /// the solver's steps over every window tried, the narrower failed ones too
    pub spent: u64,
}

impl Patch {
    /// Puts the window's variants into a solution of every node.
    pub fn apply(&self, a: &mut [Variant]) {
        for (&x, &v) in self.inside.iter().zip(&self.variants) {
            a[x as usize] = v;
        }
    }
}

/// Why the last window failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Conflict(Conflict),
    /// a MaxRun's summary couldn't be frozen (its chain enters the window twice, or a ring's
    /// outside is all in its set): only a wider window could tell
    NoSummary,
}

/// The re-solve failed at `r_max`: nothing changes, and these are the nodes to report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsolved {
    pub r: u32,
    pub inside: Vec<Node>,
    pub why: Why,
    /// the solver's steps over every window tried
    pub spent: u64,
}

impl Whole {
    /// The whole problem, to solve all of it.
    pub fn problem(&self) -> Result<Problem, BuildError> {
        let mut p = Problem::new(self.graph.clone(), self.compat.clone(), self.weights.clone())?;
        p.fall_back(&self.fallback)?;
        for (x, vs) in &self.pins {
            p.pin(*x, vs)?;
        }
        for g in &self.globals {
            let c: Box<dyn super::Propagator> = match g.clone() {
                Global::Count { nodes, set, min, max, offset } => Box::new(Count::new(nodes, &set, min, max).offset(offset)),
                Global::MaxRun { chain, set, max_len, ring: true, .. } => Box::new(MaxRun::ring(chain, &set, max_len)),
                Global::MaxRun { chain, set, max_len, head, tail, .. } => Box::new(MaxRun::line(chain, &set, max_len).ends(head, tail)),
                Global::Connected { scope, member, sockets, anchors } => Box::new(Connected::new(&self.graph, scope, &member, sockets).anchors(&anchors)),
            };
            p.with(c)?;
        }
        Ok(p)
    }

    /// The window problem of `w` with the solution `a` standing outside it: the window's
    /// nodes renumbered (`Window::nodes`), the pins on them, the ring pinned to `a`, each
    /// constraint with its summary. `None` when a MaxRun's can't be frozen.
    pub fn window(&self, w: &Window, a: &[Variant]) -> Result<Option<Problem>, BuildError> {
        let graph = w.graph(&self.graph);
        let mut p = Problem::new(graph.clone(), self.compat.clone(), self.weights.clone())?;
        p.fall_back(&self.fallback)?;
        for (x, vs) in &self.pins {
            if let Some(l) = w.local(*x) {
                p.pin(l, vs)?;
            }
        }
        for (l, v) in w.ring_pins(a) {
            p.pin(l, &[v])?;
        }
        for g in &self.globals {
            let c: Box<dyn super::Propagator> = match g {
                Global::Count { nodes, set, min, max, offset } => Box::new(Count::new(w.locals(nodes), set, *min, *max).offset(offset + w.count_outside(nodes, set, a))),
                Global::MaxRun { chain, set, max_len, head, tail, ring } => {
                    let Some(part) = w.run(chain, set, *head, *tail, *ring, a) else { return Ok(None) };
                    if part.ring {
                        Box::new(MaxRun::ring(part.chain, set, *max_len))
                    } else {
                        Box::new(MaxRun::line(part.chain, set, *max_len).ends(part.head, part.tail))
                    }
                }
                Global::Connected { scope, member, sockets, anchors } => {
                    let summary = Connected::new(&self.graph, scope.clone(), member, sockets.clone()).anchors(anchors).summary(w, a);
                    Box::new(Connected::new(&graph, w.locals(scope), member, sockets.clone()).anchors(&w.locals(anchors)).outside(&summary))
                }
            };
            p.with(c)?;
        }
        Ok(Some(p))
    }
}

/// The nodes at most `r` edges (either way) from one of `from`: the dilation of a graph with
/// no geometry. Layers with cells and slabs dilate in their own units instead.
pub fn hops(graph: &Graph, from: &[Node], r: u32) -> Vec<Node> {
    let n = graph.nodes() as usize;
    let mut near: Vec<Vec<Node>> = vec![vec![]; n];
    for a in 0..n as Node {
        for e in graph.out(a) {
            near[a as usize].push(e.to);
            near[e.to as usize].push(a);
        }
    }
    let mut dist = vec![u32::MAX; n];
    let mut front: Vec<Node> = from.iter().copied().filter(|&x| (x as usize) < n).collect();
    for &x in &front {
        dist[x as usize] = 0;
    }
    for d in 1..=r {
        let mut next = vec![];
        for &x in &front {
            for &y in &near[x as usize] {
                if dist[y as usize] == u32::MAX {
                    dist[y as usize] = d;
                    next.push(y);
                }
            }
        }
        front = next;
    }
    (0..n as Node).filter(|&x| dist[x as usize] != u32::MAX).collect()
}

/// Solves again the window round `edit` in `whole`, `baked` (a variant per node) standing
/// outside it: `dilate(edit, r)` gives the window at each `r` of `growth` (the edit itself is
/// always in it; nodes past the graph are clipped). The new variants of the window's inside
/// only, or the failure of the widest window tried. `baked` is never changed. An empty edit
/// solves nothing.
pub fn resolve(whole: &Whole, baked: &[Variant], edit: &[Node], seed: LayerSeed, growth: &Growth, dilate: &dyn Fn(&[Node], u32) -> Vec<Node>) -> Result<Result<Patch, Unsolved>, BuildError> {
    let n = whole.graph.nodes();
    if baked.len() != n as usize {
        return Err(BuildError::Words(baked.len()));
    }
    if let Some(&x) = edit.iter().find(|&&x| x >= n) {
        return Err(BuildError::Node(x));
    }
    if edit.is_empty() {
        return Ok(Ok(Patch { r: growth.r, inside: vec![], variants: vec![], seed: 0, stats: Stats::default(), spent: 0 }));
    }
    let mut r = growth.r;
    let mut spent = 0;
    loop {
        let mut inside = dilate(edit, r);
        inside.extend_from_slice(edit);
        inside.retain(|&x| x < n);
        inside.sort_unstable();
        inside.dedup();
        let w = Window::new(&whole.graph, &inside);
        let window_seed = seed.at(inside[0]);
        let why = match whole.window(&w, baked)? {
            None => Why::NoSummary,
            Some(p) => match solve(p, window_seed, growth.budgets)? {
                Ok(s) => {
                    let variants = inside.iter().map(|&x| s.variants[w.local(x).unwrap() as usize]).collect();
                    spent += s.stats.steps;
                    return Ok(Ok(Patch { r, inside, variants, seed: window_seed, stats: s.stats, spent }));
                }
                Err(c) => {
                    spent += c.stats.steps;
                    Why::Conflict(c)
                }
            },
        };
        let whole_window = inside.len() == n as usize;
        if whole_window || r >= growth.r_max || growth.step == 0 {
            return Ok(Err(Unsolved { r, inside, why, spent }));
        }
        r = (r + growth.step).min(growth.r_max);
    }
}

#[cfg(test)]
mod tests {
    use super::super::oracle::{random_instance, Class, Instance, Spec};
    use super::super::{ConflictKind, Dice};
    use super::*;

    /// The instance as a whole problem (`None` with a test-only constraint in it).
    fn whole_of(inst: &Instance) -> Option<Whole> {
        let p = inst.problem();
        let globals = inst
            .specs
            .iter()
            .map(|s| match s.clone() {
                Spec::NotEqual { .. } => None,
                Spec::Count { nodes, set, min, max, offset } => Some(Global::Count { nodes, set, min, max, offset }),
                Spec::MaxRun { chain, set, max_len, head, tail, ring } => Some(Global::MaxRun { chain, set, max_len, head, tail, ring }),
                Spec::Connected { scope, member, open, opp, anchors, links, extra, .. } => {
                    assert!(links.is_empty() && extra == 0, "a whole problem has nothing outside");
                    let mut sockets = Sockets::new(opp);
                    for (v, &o) in open.iter().enumerate() {
                        sockets.open(v as u32, &(0..32).filter(|d| (o >> d) & 1 == 1).collect::<Vec<u8>>());
                    }
                    Some(Global::Connected { scope, member, sockets, anchors })
                }
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Whole { graph: p.graph().clone(), compat: p.compat().clone(), weights: p.weights().to_vec(), pins: inst.pins.clone(), globals, fallback: p.fallbacks() })
    }

    /// Naively, from the instance's own data: every edge allowed, every pin kept, every
    /// constraint held.
    fn satisfies(inst: &Instance, a: &[u32]) -> bool {
        inst.edges.iter().all(|&(x, y, d)| inst.allow[d as usize][a[x as usize] as usize][a[y as usize] as usize])
            && inst.pins.iter().all(|(x, vs)| vs.contains(&a[*x as usize]))
            && inst.specs.iter().all(|s| s.holds(a))
    }

    /// A `w` by `h` grid of cells, 4 directions both ways (0 east, 1 west, 2 south, 3 north),
    /// `m` variants, random loose tables, maybe a Count, a MaxRun along a row and a Connected.
    fn grid(d: &mut Dice, w: u32, h: u32, m: u32) -> Instance {
        let mut edges = vec![];
        for z in 0..h {
            for x in 0..w {
                let i = z * w + x;
                if x + 1 < w {
                    edges.extend([(i, i + 1, 0), (i + 1, i, 1)]);
                }
                if z + 1 < h {
                    edges.extend([(i, i + w, 2), (i + w, i, 3)]);
                }
            }
        }
        let n = w * h;
        let allow = (0..4).map(|_| (0..m).map(|_| (0..m).map(|_| d.below(100) < 75).collect()).collect()).collect();
        let weights = (0..m).map(|_| 1 + d.below(5) as u32).collect();
        let mut specs = vec![];
        if d.below(2) == 0 {
            specs.push(Spec::Count { nodes: (0..n).collect(), set: vec![0], min: 0, max: n / 2, offset: 0 });
        }
        if d.below(2) == 0 {
            let row = d.below(h as u64) as u32;
            specs.push(Spec::MaxRun { chain: (0..w).map(|x| row * w + x).collect(), set: vec![m - 1], max_len: 2, head: 0, tail: 0, ring: false });
        }
        if d.below(2) == 0 {
            specs.push(Spec::Connected { scope: (0..n).collect(), member: (1..m).collect(), open: vec![0b1111; m as usize], opp: vec![1, 0, 3, 2], edges: edges.clone(), anchors: vec![0], links: vec![], extra: 0 });
        }
        Instance { n, dirs: 4, m, edges, allow, weights, pins: vec![], specs }
    }

    /// One fuzzed edit: `edit` nodes pinned anew in `inst` (a copy), the re-solve round them
    /// from `baked`; checked against the whole. The patch, when it solved.
    fn fuzz_one(inst: &Instance, baked: &[u32], d: &mut Dice, case: &str) -> Option<Patch> {
        let n = inst.n;
        let mut edited = inst.clone();
        let edit: Vec<u32> = (0..1 + d.below(2)).map(|_| d.below(n as u64) as u32).collect();
        for &x in &edit {
            if d.below(3) > 0 {
                edited.pins.push((x, vec![d.below(inst.m as u64) as u32]));
            }
        }
        let whole = whole_of(&edited).unwrap();
        let growth = Growth { r: d.below(2) as u32, step: 1 + d.below(2) as u32, r_max: 1 + d.below(4) as u32, budgets: Budgets::unlimited() };
        let seed = LayerSeed { layer: d.next_u64(), version: 1 };
        let before = baked.to_vec();
        let out = resolve(&whole, baked, &edit, seed, &growth, &|e, r| hops(&whole.graph, e, r)).unwrap();
        assert_eq!(baked, before.as_slice(), "{case}: the bake was changed");
        // the same edit and seed, the same outcome
        assert_eq!(resolve(&whole, baked, &edit, seed, &growth, &|e, r| hops(&whole.graph, e, r)).unwrap(), out, "{case}: not the same again");
        match &out {
            Ok(patch) => {
                assert_eq!(patch.inside, hops(&whole.graph, &edit, patch.r), "{case}: the window isn't the edit dilated");
                let mut a = baked.to_vec();
                patch.apply(&mut a);
                for x in 0..n {
                    if !patch.inside.contains(&x) {
                        assert_eq!(a[x as usize], baked[x as usize], "{case}: node {x} outside the window changed");
                    }
                }
                assert!(satisfies(&edited, &a), "{case}: the result breaks the whole problem: {a:?} (window {:?})", patch.inside);
            }
            Err(u) => {
                assert!(edit.iter().all(|x| u.inside.contains(x)), "{case}: the failure doesn't hold the edit");
                // unlimited budgets: a conflict is a proof that no window assignment works
                if let Why::Conflict(c) = &u.why {
                    assert!(c.is_proof(), "{case}: {c:?}");
                    // small enough to list: no solution of the whole agrees with the bake
                    // outside the window
                    if n <= 9 {
                        let fits = edited.enumerate().into_iter().find(|s| (0..n).all(|x| u.inside.contains(&x) || s[x as usize] == baked[x as usize]));
                        assert_eq!(fits, None, "{case}: the window {:?} had a solution", u.inside);
                    }
                }
            }
        }
        out.ok()
    }

    /// Thousands of seeded random edits on random small problems: outside the window nothing
    /// changes, every result solves the whole edited problem, a failure is honest, the same
    /// edit and seed give the same outcome.
    #[test]
    fn fuzzed_edits_change_only_their_window_and_solve_the_whole() {
        let (mut solved, mut failed) = (0, 0);
        // the oracle's window instances (any digraph, 3 by 3 grids, all three constraints)
        for i in 0..3000u64 {
            let case_seed = 0x10ca1 ^ i.wrapping_mul(0x2545_f491_4f6c_dd1d);
            let mut d = Dice::new(case_seed);
            let inst = random_instance(&mut d, Class::Window);
            let sols = inst.enumerate();
            if sols.is_empty() {
                continue;
            }
            let baked = sols[d.below(sols.len() as u64) as usize].clone();
            match fuzz_one(&inst, &baked, &mut d, &format!("oracle case {i} (seed {case_seed:#x})")) {
                Some(_) => solved += 1,
                None => failed += 1,
            }
        }
        // bigger grids, solved whole first, then edited again and again from the last bake
        for i in 0..60u64 {
            let mut d = Dice::new(0x6a1d ^ i.wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let (w, h, m) = (5 + d.below(4) as u32, 4 + d.below(4) as u32, 2 + d.below(3) as u32);
            let inst = grid(&mut d, w, h, m);
            let Ok(Ok(s)) = whole_of(&inst).unwrap().problem().map(|p| solve(p, 1, Budgets::unlimited()).unwrap()) else { continue };
            let mut baked = s.variants;
            for k in 0..40 {
                if let Some(patch) = fuzz_one(&inst, &baked, &mut d, &format!("grid {i} edit {k}")) {
                    // the edit's pins go again with the next edit: the bake still solves the
                    // grid without them
                    patch.apply(&mut baked);
                    assert!(satisfies(&inst, &baked), "grid {i} edit {k}");
                    solved += 1;
                } else {
                    failed += 1;
                }
            }
        }
        println!("{solved} edits solved, {failed} failed");
        assert!(solved + failed > 2000 && solved > 1000 && failed > 100, "too few edits, or of one kind, to mean much: {solved} solved, {failed} failed");
    }

    /// A path of `n` cells both ways (0 forward, 1 back), two variants: 0 and 1 anywhere.
    fn path(n: u32) -> Whole {
        let mut g = Graph::builder(n, 2);
        for i in 0..n - 1 {
            g.edge(i, i + 1, 0).edge(i + 1, i, 1);
        }
        let mut c = Compat::builder(2, 2);
        for d in 0..2 {
            for a in 0..2 {
                c.allow_row(d, a, &[0, 1]);
            }
        }
        Whole { graph: g.build().unwrap(), compat: c.build().unwrap(), weights: vec![1, 1], pins: vec![], globals: vec![], fallback: vec![] }
    }

    #[test]
    fn a_window_grows_until_it_solves_and_the_seed_is_the_layers_origin_and_version() {
        // at most two 1s along the line: the edit pins cell 5 to 1; cells 3, 4 and 6, 7 are 1
        // in the bake, so no window but one reaching past them solves
        let mut whole = path(11);
        whole.globals.push(Global::Count { nodes: (0..11).collect(), set: vec![1], min: 0, max: 3, offset: 0 });
        whole.pins.push((5, vec![1]));
        let baked = [0, 0, 0, 1, 1, 0, 1, 1, 0, 0, 0];
        let seed = LayerSeed { layer: 7, version: 1 };
        let growth = Growth { r: 0, step: 1, r_max: 3, budgets: Budgets::unlimited() };
        let patch = resolve(&whole, &baked, &[5], seed, &growth, &|e, r| hops(&whole.graph, e, r)).unwrap().unwrap();
        assert_eq!(patch.r, 1, "r 0 can't: the count is 5 with cell 5 a 1");
        assert_eq!(patch.inside, [4, 5, 6]);
        assert_eq!(patch.seed, seed.at(4), "the window's origin is its smallest node");
        assert_ne!(seed.at(4), LayerSeed { version: 2, ..seed }.at(4));
        assert_ne!(seed.at(4), LayerSeed { layer: 8, ..seed }.at(4));
        assert_ne!(seed.at(4), seed.at(5));
        let mut a = baked.to_vec();
        patch.apply(&mut a);
        assert_eq!(a.iter().filter(|&&v| v == 1).count(), 3);
        assert_eq!(a[5], 1);
        // an empty edit solves nothing
        assert_eq!(resolve(&whole, &baked, &[], seed, &growth, &|e, r| hops(&whole.graph, e, r)).unwrap().unwrap().inside, Vec::<Node>::new());
        // a dilation of the caller's: cells only to the east
        let east = |e: &[Node], r: u32| e.iter().flat_map(|&x| x..=x + r).collect();
        let patch = resolve(&whole, &baked, &[5], seed, &Growth { r: 0, step: 2, r_max: 4, budgets: Budgets::unlimited() }, &east).unwrap().unwrap();
        assert_eq!(patch.inside, [5, 6, 7], "to the east by 2");
    }

    #[test]
    fn a_forced_failure_keeps_the_bake_and_reports_the_window() {
        // cell 5 pinned to 1 and to 0: nothing fits, at any width
        let mut whole = path(11);
        whole.pins.push((5, vec![1]));
        whole.pins.push((5, vec![0]));
        let baked = vec![0; 11];
        let growth = Growth { r: 1, step: 2, r_max: 3, budgets: Budgets::default() };
        let out = resolve(&whole, &baked, &[5], LayerSeed { layer: 1, version: 1 }, &growth, &|e, r| hops(&whole.graph, e, r)).unwrap();
        let u = out.unwrap_err();
        assert_eq!(u.r, 3, "grown to r_max first");
        assert_eq!(u.inside, (2..=8).collect::<Vec<_>>());
        let Why::Conflict(c) = &u.why else { panic!("{:?}", u.why) };
        assert_eq!(c.kind, ConflictKind::Initial);
        assert!(c.is_proof());
        assert_eq!(baked, vec![0; 11]);
        // a window that holds the whole stops growing
        let u = resolve(&whole, &baked, &[5], LayerSeed { layer: 1, version: 1 }, &Growth { r: 6, step: 2, r_max: 20, budgets: Budgets::default() }, &|e, r| hops(&whole.graph, e, r)).unwrap().unwrap_err();
        assert_eq!((u.r, u.inside.len()), (6, 11));
        // bad input is refused, never a panic
        assert_eq!(resolve(&whole, &baked[..10], &[5], LayerSeed { layer: 1, version: 1 }, &growth, &|e, r| hops(&whole.graph, e, r)).err(), Some(BuildError::Words(10)));
        assert_eq!(resolve(&whole, &baked, &[11], LayerSeed { layer: 1, version: 1 }, &growth, &|e, r| hops(&whole.graph, e, r)).err(), Some(BuildError::Node(11)));
    }

    #[test]
    fn a_maxrun_that_cant_be_summarised_widens_the_window() {
        // a ring of 8 cells, all 1 outside cells 2 and 3: its outside is all in the set
        let mut whole = path(8);
        whole.globals.push(Global::MaxRun { chain: (0..8).collect(), set: vec![1], max_len: 7, head: 0, tail: 0, ring: true });
        let baked = [1, 1, 0, 0, 1, 1, 1, 1];
        let growth = Growth { r: 0, step: 4, r_max: 8, budgets: Budgets::unlimited() };
        let out = resolve(&whole, &baked, &[2, 3], LayerSeed { layer: 3, version: 1 }, &growth, &|e, r| hops(&whole.graph, e, r)).unwrap();
        let patch = out.unwrap();
        assert_eq!(patch.r, 4, "r 0 had no summary; r 4 reaches past the run");
        let mut a = baked.to_vec();
        patch.apply(&mut a);
        assert!(a.contains(&0), "not all eight in a run of 1s round the ring: {a:?}");
        // at r_max with no summary: the failure says so
        let u = resolve(&whole, &baked, &[2, 3], LayerSeed { layer: 3, version: 1 }, &Growth { r_max: 0, ..growth }, &|e, r| hops(&whole.graph, e, r)).unwrap().unwrap_err();
        assert_eq!(u.why, Why::NoSummary);
    }

    /// `Connected` has no articulation forcing: it never makes a node walkable because the
    /// walkable ones would fall apart without it, it only fails once they have. In a window
    /// that is a corridor (the ring's two ends joined only through it), every inside node is
    /// such an articulation point. Weighted 50 to 1 against walking, the search decides
    /// "wall" first, fails at the next fixpoint, bans it and goes on: the result is right, at
    /// one backtrack per articulation node decided wrongly. So the missing forcing costs
    /// backtracks, never a wrong or missing answer, as long as the backtrack budget holds a
    /// window's corridor length (default 1,000; windows are tens of cells across). It matters
    /// for budgets, not for correctness.
    #[test]
    fn a_corridor_window_needs_articulation_and_gets_it_by_backtracking() {
        let n = 24;
        let mut whole = path(n);
        whole.weights = vec![50, 1];
        let mut sockets = Sockets::new(vec![1, 0]);
        sockets.open(1, &[0, 1]);
        whole.globals.push(Global::Connected { scope: (0..n).collect(), member: vec![1], sockets, anchors: vec![0, n - 1] });
        let baked = vec![1; n as usize];
        let (mut backtracks, mut seeds) = (0, 0);
        for layer in 0..40 {
            let edit: Vec<Node> = (8..16).collect();
            let patch = resolve(&whole, &baked, &edit, LayerSeed { layer, version: 1 }, &Growth { r: 0, step: 2, r_max: 0, budgets: Budgets::default() }, &|e, r| hops(&whole.graph, e, r)).unwrap().unwrap();
            assert_eq!(patch.variants, vec![1; 8], "the corridor stays walkable");
            backtracks += patch.stats.backtracks;
            seeds += 1;
        }
        println!("corridor of 8: {backtracks} backtracks over {seeds} seeds");
        assert!(backtracks >= seeds, "50 to 1 against walking: some wrong guess, at least once a seed ({backtracks})");
        assert!(backtracks <= seeds * 8, "at most one per corridor node ({backtracks})");
    }
}
