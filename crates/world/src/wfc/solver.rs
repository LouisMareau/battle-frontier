//! The search: arc consistency over the edges, propagators at each fixpoint, the lowest
//! entropy node decided by a weighted draw, chronological backtracking that bans the value
//! refuted, restarts, all counted in steps so a solve can be paused and resumed.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use super::bits;
use super::compat::Compat;
use super::dice::Dice;
use super::graph::Graph;
use super::logtab::{entropy, log2_q16};
use super::propagator::{InitCtx, Propagator, State};
use super::store::{Cause, Core};
use super::{BuildError, Node, Variant, MAX_VARIANTS, MAX_VARIANT_WEIGHT};

/// Everything a solve needs, fixed once a solver has it.
pub struct Problem {
    pub(super) graph: Graph,
    pub(super) compat: Compat,
    pub(super) weights: Vec<u32>,
    /// each variant's `w * L(w)`
    pub(super) wl: Vec<u64>,
    /// root restrictions, by node
    pub(super) pins: BTreeMap<Node, Vec<u64>>,
    pub(super) props: Vec<Box<dyn Propagator>>,
    /// by variant (empty: none): a fall-back, drawn only when nothing else is left (`fall_back`)
    pub(super) fallback: Vec<bool>,
}

impl Problem {
    /// One weight per variant, each 1 to `MAX_VARIANT_WEIGHT`.
    pub fn new(graph: Graph, compat: Compat, weights: Vec<u32>) -> Result<Problem, BuildError> {
        let m = compat.variants();
        if m > MAX_VARIANTS {
            return Err(BuildError::Variants(m));
        }
        if weights.len() != m as usize {
            return Err(BuildError::Weights(weights.len()));
        }
        if let Some(v) = weights.iter().position(|&w| w == 0 || w > MAX_VARIANT_WEIGHT) {
            return Err(BuildError::Weight(v as Variant));
        }
        if graph.dirs() > compat.dirs() {
            return Err(BuildError::Dir(compat.dirs()));
        }
        if graph.nodes() as u64 * (bits::words(m) as u64 + 3) > u32::MAX as u64 {
            return Err(BuildError::TooLarge);
        }
        let wl = weights.iter().map(|&w| w as u64 * log2_q16(w as u64) as u64).collect();
        Ok(Problem { graph, compat, weights, wl, pins: BTreeMap::new(), props: vec![], fallback: vec![] })
    }

    /// Makes these variants fall-backs: a decision draws among the rest of a node's domain by
    /// weight, and among the fall-backs only when nothing else is left there. Propagation and
    /// the pick order don't change, so a fall-back still stands wherever nothing else fits.
    pub fn fall_back(&mut self, variants: &[Variant]) -> Result<(), BuildError> {
        let m = self.compat.variants();
        if let Some(&v) = variants.iter().find(|&&v| v >= m) {
            return Err(BuildError::Variant(v));
        }
        if !variants.is_empty() {
            self.fallback.resize(m as usize, false);
        }
        for &v in variants {
            self.fallback[v as usize] = true;
        }
        Ok(())
    }

    /// The fall-back variants (`fall_back`), ascending.
    pub fn fallbacks(&self) -> Vec<Variant> {
        (0..self.fallback.len() as Variant).filter(|&v| self.fallback[v as usize]).collect()
    }

    /// Keeps `node` to these variants from the start (again: to what both allow). Restarts
    /// keep pins; pins that leave a node nothing fail the solve at its root.
    pub fn pin(&mut self, node: Node, variants: &[Variant]) -> Result<(), BuildError> {
        let m = self.compat.variants();
        if let Some(&v) = variants.iter().find(|&&v| v >= m) {
            return Err(BuildError::Variant(v));
        }
        self.pin_mask(node, &bits::mask(m, variants))
    }

    /// `pin` with a domain's words (`words(M)` of them; bits past the variants are ignored).
    pub fn pin_mask(&mut self, node: Node, mask: &[u64]) -> Result<(), BuildError> {
        let m = self.compat.variants();
        if node >= self.graph.nodes() {
            return Err(BuildError::Node(node));
        }
        if mask.len() != bits::words(m) {
            return Err(BuildError::Words(mask.len()));
        }
        let full = bits::full(m);
        let pin = self.pins.entry(node).or_insert_with(|| full.clone());
        for ((p, &k), &f) in pin.iter_mut().zip(mask).zip(&full) {
            *p &= k & f;
        }
        Ok(())
    }

    /// Adds a constraint; its index (in the order added) names it in a `Conflict`.
    pub fn with(&mut self, p: Box<dyn Propagator>) -> Result<usize, BuildError> {
        let w = p.watches();
        if let Some(&x) = w.iter().find(|&&x| x >= self.graph.nodes()) {
            return Err(BuildError::Node(x));
        }
        if !w.windows(2).all(|p| p[0] < p[1]) {
            return Err(BuildError::Watches);
        }
        self.props.push(p);
        Ok(self.props.len() - 1)
    }

    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn compat(&self) -> &Compat {
        &self.compat
    }

    pub fn weights(&self) -> &[u32] {
        &self.weights
    }
}

/// How much a solve may do. `steps` is for the whole solve, `backtracks` for each run (past
/// it, the run restarts), `restarts` the runs allowed after the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budgets {
    pub steps: u64,
    pub backtracks: u64,
    pub restarts: u32,
}

impl Default for Budgets {
    fn default() -> Budgets {
        Budgets::DEFAULT
    }
}

impl Budgets {
    /// As measured (docs/research/wfc-benchmark.md): 100,000 steps, about 3.5 times what a
    /// 32 by 32 by 4 window takes when nothing backtracks, 0.2 to 0.4 s at the slowest step
    /// measured before giving up; 1,000 backtracks a run (the hardest 16 by 16 by 4 kit
    /// measured needs about 800); two restarts.
    pub const DEFAULT: Budgets = Budgets { steps: 100_000, backtracks: 1_000, restarts: 2 };

    /// Steps a cell a whole-set lay may take. Measured: the bench's flagstones take about 5
    /// a cell (4.96 at 142 by 142, the first square `DEFAULT` stopped) and the benchmark's
    /// hardest kits that don't backtrack 17 to 27 a node, so 32 leaves headroom over both.
    pub const STEPS_PER_CELL: u64 = 32;

    /// A whole-set lay of `cells` cells: `DEFAULT`, its steps raised to `STEPS_PER_CELL` a
    /// cell once that is more. Up to 3,125 cells (every window round an edit, the golden
    /// cases) it is `DEFAULT` exactly; a 256 by 256 floor gets 2,097,152 steps.
    pub const fn for_cells(cells: usize) -> Budgets {
        let steps = Budgets::STEPS_PER_CELL.saturating_mul(cells as u64);
        Budgets { steps: if steps > Budgets::DEFAULT.steps { steps } else { Budgets::DEFAULT.steps }, ..Budgets::DEFAULT }
    }

    /// No limit: one run, searched to the end (a failure is then always a proof).
    pub fn unlimited() -> Budgets {
        Budgets { steps: u64::MAX, backtracks: u64::MAX, restarts: 0 }
    }
}

/// What a solve did. A step is the root step, a propagation step (one node's edges
/// revised), a decision, a backtrack, or one propagator call (`propagate` or `check_final`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub steps: u64,
    pub decisions: u64,
    pub backtracks: u64,
    pub restarts: u32,
    /// propagation steps: nodes whose edges were revised
    pub propagations: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetKind {
    Steps,
    Backtracks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    /// the pins, tables and constraints fail before any decision: no solution
    Initial,
    /// a run searched everything: no solution
    Contradiction,
    /// gave up; nothing is proven
    Budget(BudgetKind),
}

/// Why a solve failed. Never a half result: no assignment comes with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub kind: ConflictKind,
    /// the node emptied last
    pub node: Option<Node>,
    /// the constraint (index in `Problem::with` order) that failed last
    pub constraint: Option<usize>,
    /// the last decisions made (at most 8, oldest first)
    pub decisions: Vec<(Node, Variant)>,
    pub stats: Stats,
}

impl Conflict {
    /// Whether it proves there is no solution.
    pub fn is_proof(&self) -> bool {
        matches!(self.kind, ConflictKind::Initial | ConflictKind::Contradiction)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Solution {
    /// one variant per node
    pub variants: Vec<Variant>,
    pub stats: Stats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Paused,
    Solved,
    Failed,
}

/// A decision: the node, the variant tried, the trail before it.
#[derive(Clone, Copy, Debug)]
struct Frame {
    node: Node,
    variant: Variant,
    mark: usize,
}

const HISTORY: usize = 8;

/// `(entropy >> 6, noise, index)`
type Key = (u64, u32, Node);

/// A solve that can be run a slice of steps at a time; however it is sliced, it ends the
/// same as one `run(u64::MAX)`.
pub struct Solver {
    pub(super) problem: Problem,
    pub(super) core: Core,
    seed: u64,
    budgets: Budgets,
    dice: Dice,
    /// each node's tie-break for this run
    noise: Vec<u32>,
    /// the nodes to pick from, least key first; an entry whose node has since changed or has
    /// no choice left is stale and dropped when it comes up (every node with a choice has one
    /// entry with its current key, or is in `Core::dirty`)
    picks: BinaryHeap<Reverse<Key>>,
    /// the queue must be built again from every node (a new run's noise changes every key)
    rebuild: bool,
    fresh: Vec<Node>,
    frames: Vec<Frame>,
    started: bool,
    /// the restart this is (0: the first run)
    run: u32,
    run_backtracks: u64,
    /// the trail once the root reached its fixpoint: restarts undo to it
    pub(super) root_mark: Option<usize>,
    decided: bool,
    /// the next propagator whose `check_final` runs, once every node has one variant
    final_next: usize,
    history: Vec<(Node, Variant)>,
    cause: Cause,
    init_fail: Option<Cause>,
    stats: Stats,
    outcome: Option<Result<Solution, Conflict>>,
    scratch: Vec<u64>,
}

/// One solve to the end: a new solver run with no slice limit.
pub fn solve(problem: Problem, seed: u64, budgets: Budgets) -> Result<Result<Solution, Conflict>, BuildError> {
    let mut s = Solver::new(problem, seed, budgets)?;
    s.run(u64::MAX);
    Ok(s.outcome.take().unwrap())
}

impl Solver {
    /// Readies a solve (each propagator's `init` runs here); solves nothing yet.
    pub fn new(mut problem: Problem, seed: u64, budgets: Budgets) -> Result<Solver, BuildError> {
        crate::solves::WFC.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut core = Core::new(&problem);
        let mut init_fail = None;
        let Problem { graph, compat, weights, props, .. } = &mut problem;
        for (i, p) in props.iter_mut().enumerate() {
            let r = p.init(&mut InitCtx { store: &mut core.store, graph, compat, weights });
            if let Err(f) = r {
                init_fail.get_or_insert(Cause { node: f.node, constraint: Some(i) });
            }
        }
        if core.store.data.len() > u32::MAX as usize {
            return Err(BuildError::TooLarge);
        }
        let lists: Vec<&[Node]> = problem.props.iter().map(|p| p.watches()).collect();
        core.watchers(&lists);
        let w = core.w;
        Ok(Solver {
            problem,
            core,
            seed,
            budgets,
            dice: Dice::run(seed, 0),
            noise: vec![],
            picks: BinaryHeap::new(),
            rebuild: true,
            fresh: vec![],
            frames: vec![],
            started: false,
            run: 0,
            run_backtracks: 0,
            root_mark: None,
            decided: false,
            final_next: 0,
            history: vec![],
            cause: Cause::default(),
            init_fail,
            stats: Stats::default(),
            outcome: None,
            scratch: vec![0; w],
        })
    }

    /// At most `slice` steps more. Once solved or failed, it says so again and does nothing.
    pub fn run(&mut self, slice: u64) -> Status {
        let mut done = 0;
        loop {
            if let Some(o) = &self.outcome {
                return if o.is_ok() { Status::Solved } else { Status::Failed };
            }
            if self.settle() {
                continue;
            }
            if done == slice {
                return Status::Paused;
            }
            if self.stats.steps >= self.budgets.steps {
                self.give_up(BudgetKind::Steps);
                continue;
            }
            self.step();
            self.stats.steps += 1;
            done += 1;
        }
    }

    pub fn solution(&self) -> Option<&Solution> {
        self.outcome.as_ref()?.as_ref().ok()
    }

    pub fn conflict(&self) -> Option<&Conflict> {
        self.outcome.as_ref()?.as_ref().err()
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    pub fn problem(&self) -> &Problem {
        &self.problem
    }

    pub fn domain(&self, node: Node) -> &[u64] {
        self.core.domain(node)
    }

    pub fn size(&self, node: Node) -> u32 {
        self.core.size(node) as u32
    }

    /// The node's weight sum `S` and `T = sum of w * L(w)` over its domain.
    pub fn sums(&self, node: Node) -> (u64, u64) {
        self.core.sums(node)
    }

    /// The node's entropy in Q16 (0 for an emptied node).
    pub fn entropy(&self, node: Node) -> u64 {
        match self.core.sums(node) {
            (0, _) => 0,
            (s, t) => entropy(s, t),
        }
    }

    /// Recomputes every node's size, `S` and `T` from its words (for tests).
    pub fn audit(&self) -> Result<(), String> {
        let m = self.problem.compat.variants();
        let full = bits::full(m);
        for x in 0..self.core.n as Node {
            let d = self.core.domain(x);
            if !bits::is_subset(d, &full) {
                return Err(format!("node {x} has bits past {m}"));
            }
            let size = bits::count(d) as u64;
            let s: u64 = bits::ones(d).map(|v| self.problem.weights[v as usize] as u64).sum();
            let t: u64 = bits::ones(d).map(|v| self.problem.wl[v as usize]).sum();
            if (size, (s, t)) != (self.core.size(x), self.core.sums(x)) {
                return Err(format!("node {x}: kept {:?}, counted {:?}", (self.core.size(x), self.core.sums(x)), (size, (s, t))));
            }
        }
        Ok(())
    }

    /// What happens next without a step: the root's fixpoint is marked, a finished search is
    /// solved. True when it finished.
    fn settle(&mut self) -> bool {
        if !self.started || self.core.failed.is_some() || !self.core.queue.is_empty() || self.core.pending.iter().any(|l| !l.is_empty()) {
            return false;
        }
        self.root_mark.get_or_insert(self.core.store.mark());
        if (0..self.core.n as Node).any(|x| self.core.size(x) > 1) || self.final_next < self.problem.props.len() {
            return false;
        }
        let variants = (0..self.core.n as Node).map(|x| bits::first_one(self.core.domain(x)).unwrap()).collect();
        self.outcome = Some(Ok(Solution { variants, stats: self.stats }));
        true
    }

    fn step(&mut self) {
        if !self.started {
            self.root();
        } else if self.core.failed.is_some() {
            self.backtrack();
        } else if let Some(a) = self.core.pop() {
            self.revise(a);
        } else if let Some(p) = self.core.pending.iter().position(|l| !l.is_empty()) {
            self.call(p);
        } else if let Some(x) = self.pick() {
            self.decide(x);
        } else {
            self.final_check();
        }
    }

    /// The root step: pins, then every node queued and every propagator woken.
    fn root(&mut self) {
        self.started = true;
        self.redraw();
        if let Some(c) = self.init_fail {
            self.core.fail(c);
            return;
        }
        for (&x, mask) in &self.problem.pins {
            if self.core.cut(&self.problem, x, mask, true).is_err() {
                self.core.fail(Cause { node: Some(x), constraint: None });
                return;
            }
        }
        self.core.clear_work();
        for x in 0..self.core.n as Node {
            self.core.push(x);
        }
        for (p, l) in self.core.pending.iter_mut().enumerate() {
            l.extend_from_slice(self.problem.props[p].watches());
        }
    }

    /// This run's dice and tie-breaks.
    fn redraw(&mut self) {
        self.dice = Dice::run(self.seed, self.run);
        self.noise = (0..self.core.n).map(|_| (self.dice.next_u64() >> 32) as u32).collect();
        self.rebuild = true;
    }

    /// A propagation step: every node `a` points at keeps only what `a` allows.
    fn revise(&mut self, a: Node) {
        self.stats.propagations += 1;
        let (graph, compat) = (&self.problem.graph, &self.problem.compat);
        let edges = graph.out(a);
        let mut i = 0;
        while i < edges.len() {
            let dir = edges[i].dir;
            let j = i + edges[i..].iter().take_while(|e| e.dir == dir).count();
            self.scratch.fill(0);
            for m in bits::ones(self.core.domain(a)) {
                for (s, &c) in self.scratch.iter_mut().zip(compat.allowed(dir, m)) {
                    *s |= c;
                }
            }
            for e in &edges[i..j] {
                if self.core.cut(&self.problem, e.to, &self.scratch, true).is_err() {
                    self.core.fail(Cause { node: Some(e.to), constraint: None });
                    return;
                }
            }
            i = j;
        }
    }

    /// A propagator step: one `propagate` call with the watched nodes changed.
    fn call(&mut self, p: usize) {
        let mut changed = std::mem::take(&mut self.core.pending[p]);
        changed.sort_unstable();
        changed.dedup();
        self.core.emptied = None;
        let r = self.problem.props[p].propagate(&mut State { core: &mut self.core, problem: &self.problem }, &changed);
        match (r, self.core.emptied) {
            (Err(f), e) => self.core.fail(Cause { node: f.node.or(e), constraint: Some(p) }),
            (Ok(()), Some(x)) => self.core.fail(Cause { node: Some(x), constraint: Some(p) }),
            _ => {}
        }
    }

    /// A node's place in the pick order (a total order: the index breaks ties).
    fn key(&self, x: Node) -> Key {
        let (s, t) = self.core.sums(x);
        (entropy(s, t) >> 6, self.noise[x as usize], x)
    }

    /// The node to decide: the least `(entropy >> 6, noise, index)` of those with a choice,
    /// from the queue kept in step with every change instead of a scan of every node.
    fn pick(&mut self) -> Option<Node> {
        let mut fresh = std::mem::take(&mut self.fresh);
        self.core.take_dirty(&mut fresh);
        // stale entries pile up between picks; past a few per node, start again from the nodes
        if self.rebuild || self.picks.len() + fresh.len() > 4 * self.core.n + 64 {
            self.rebuild = false;
            let all: Vec<_> = (0..self.core.n as Node).filter(|&x| self.core.size(x) > 1).map(|x| Reverse(self.key(x))).collect();
            self.picks = BinaryHeap::from(all);
        } else {
            for &x in &fresh {
                if self.core.size(x) > 1 {
                    self.picks.push(Reverse(self.key(x)));
                }
            }
        }
        self.fresh = fresh;
        while let Some(&Reverse(k)) = self.picks.peek() {
            let x = k.2;
            if self.core.size(x) > 1 && self.key(x) == k {
                return Some(x);
            }
            self.picks.pop();
        }
        None
    }

    /// A decision step: one variant drawn by weight, the rest taken away; a fall-back only when
    /// nothing else is left (`Problem::fall_back`).
    fn decide(&mut self, x: Node) {
        let fallback = &self.problem.fallback;
        let first = |v: &Variant| !fallback.get(*v as usize).copied().unwrap_or(false);
        let (mut s, _) = self.core.sums(x);
        let mut tier = false;
        if !fallback.is_empty() {
            let rest: u64 = bits::ones(self.core.domain(x)).filter(first).map(|v| self.problem.weights[v as usize] as u64).sum();
            if rest > 0 {
                (s, tier) = (rest, true);
            }
        }
        let mut r = self.dice.below(s);
        let mut variant = 0;
        for v in bits::ones(self.core.domain(x)).filter(|v| !tier || first(v)) {
            let w = self.problem.weights[v as usize] as u64;
            if r < w {
                variant = v;
                break;
            }
            r -= w;
        }
        self.frames.push(Frame { node: x, variant, mark: self.core.store.mark() });
        self.history.push((x, variant));
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
        self.decided = true;
        self.stats.decisions += 1;
        self.scratch.fill(0);
        bits::insert(&mut self.scratch, variant);
        // the variant is in the domain: keeping it alone never empties it
        let _ = self.core.cut(&self.problem, x, &self.scratch, true);
    }

    /// A propagator's last word on a full assignment.
    fn final_check(&mut self) {
        let p = self.final_next;
        let r = self.problem.props[p].check_final(&State { core: &mut self.core, problem: &self.problem });
        match r {
            Ok(()) => self.final_next += 1,
            Err(f) => self.core.fail(Cause { node: f.node, constraint: Some(p) }),
        }
    }

    /// A backtrack step: the last decision undone and its variant banned one level up.
    fn backtrack(&mut self) {
        self.cause = self.core.failed.take().unwrap();
        self.core.clear_work();
        self.final_next = 0;
        let Some(f) = self.frames.pop() else {
            let kind = if self.decided { ConflictKind::Contradiction } else { ConflictKind::Initial };
            self.finish(kind);
            return;
        };
        self.stats.backtracks += 1;
        self.run_backtracks += 1;
        self.core.undo_to(f.mark);
        if self.run_backtracks > self.budgets.backtracks {
            if self.run < self.budgets.restarts {
                self.restart();
            } else {
                self.give_up(BudgetKind::Backtracks);
            }
            return;
        }
        self.scratch.fill(0);
        bits::insert(&mut self.scratch, f.variant);
        if self.core.cut(&self.problem, f.node, &self.scratch, false).is_err() {
            self.core.fail(Cause { node: Some(f.node), constraint: None });
        }
    }

    /// The next run: back to the root's fixpoint, new dice.
    fn restart(&mut self) {
        self.core.undo_to(self.root_mark.unwrap());
        self.frames.clear();
        self.run += 1;
        self.run_backtracks = 0;
        self.stats.restarts += 1;
        self.redraw();
    }

    fn give_up(&mut self, kind: BudgetKind) {
        self.cause = Cause::default();
        self.finish(ConflictKind::Budget(kind));
    }

    fn finish(&mut self, kind: ConflictKind) {
        self.outcome = Some(Err(Conflict { kind, node: self.cause.node, constraint: self.cause.constraint, decisions: self.history.clone(), stats: self.stats }));
    }
}
