//! Global constraints plug in here, on the solver's one trail.
//!
//! The rules a propagator keeps:
//! 1. No search state in the struct: `propagate` takes `&self`, and whatever it remembers is
//!    in its slots of the store (`State::get`, `State::set`), so an undo puts it back.
//! 2. It changes domains only through `State` (`restrict`, `remove`, `remove_set`).
//! 3. Sound, maybe weak: `propagate` never removes a variant that some assignment satisfying
//!    `holds` (with the graph and the pins) gives that node; it may miss violations.
//! 4. `check_final` is exact: `Ok` iff `holds` on the all-singleton assignment.
//! 5. Each call is one step of the budget.

use super::compat::Compat;
use super::graph::Graph;
use super::store::{Core, Store};
use super::{bits, Node, Problem, Variant};

/// A constraint failed, or emptied a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fail {
    pub node: Option<Node>,
}

/// A propagator's values in the store: `len` of them from `base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    base: u32,
    len: u32,
}

impl Slot {
    pub fn len(&self) -> u32 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn at(&self, i: u32) -> usize {
        assert!(i < self.len, "slot index {i} of {}", self.len);
        (self.base + i) as usize
    }
}

pub trait Propagator {
    /// The nodes whose changes wake it: sorted, unique, fixed once built.
    fn watches(&self) -> &[Node];

    /// Before the search: reserve slots (`InitCtx::alloc`) and read the tables. `Err` means
    /// the constraint cannot hold whatever the domains (the solve fails at its root).
    fn init(&mut self, ctx: &mut InitCtx) -> Result<(), Fail>;

    /// After a fixpoint of the edges, with the watched nodes changed since it last ran
    /// (sorted, unique).
    fn propagate(&self, st: &mut State, changed: &[Node]) -> Result<(), Fail>;

    /// Whether a whole assignment (one variant per node) satisfies it: exact, declarative.
    fn holds(&self, assignment: &[Variant]) -> bool;

    /// The last word, once every node has one variant: exact (`holds` by default).
    fn check_final(&self, st: &State) -> Result<(), Fail> {
        match st.assignment() {
            Some(a) if self.holds(&a) => Ok(()),
            _ => Err(Fail { node: None }),
        }
    }
}

/// What a propagator sees at `init`.
pub struct InitCtx<'a> {
    pub(super) store: &'a mut Store,
    pub(super) graph: &'a Graph,
    pub(super) compat: &'a Compat,
    pub(super) weights: &'a [u32],
}

impl InitCtx<'_> {
    /// `len` values of its own in the store, all 0.
    pub fn alloc(&mut self, len: u32) -> Slot {
        Slot { base: self.store.alloc(len as usize) as u32, len }
    }

    /// A slot value's start (not undone: it is there before the search).
    pub fn put(&mut self, slot: Slot, i: u32, v: u64) {
        self.store.data[slot.at(i)] = v;
    }

    pub fn graph(&self) -> &Graph {
        self.graph
    }

    pub fn compat(&self) -> &Compat {
        self.compat
    }

    pub fn weights(&self) -> &[u32] {
        self.weights
    }
}

/// What a propagator sees and changes during the search.
pub struct State<'a> {
    pub(super) core: &'a mut Core,
    pub(super) problem: &'a Problem,
}

impl State<'_> {
    pub fn nodes(&self) -> u32 {
        self.core.n as u32
    }

    pub fn variants(&self) -> u32 {
        self.problem.compat.variants()
    }

    pub fn words(&self) -> usize {
        self.core.w
    }

    pub fn graph(&self) -> &Graph {
        &self.problem.graph
    }

    pub fn compat(&self) -> &Compat {
        &self.problem.compat
    }

    pub fn domain(&self, node: Node) -> &[u64] {
        self.core.domain(node)
    }

    pub fn size(&self, node: Node) -> u32 {
        self.core.size(node) as u32
    }

    /// The node's one variant, if it has one left.
    pub fn fixed(&self, node: Node) -> Option<Variant> {
        (self.core.size(node) == 1).then(|| bits::first_one(self.core.domain(node)).unwrap())
    }

    /// Every node's one variant, if every node has one left.
    pub fn assignment(&self) -> Option<Vec<Variant>> {
        (0..self.nodes()).map(|x| self.fixed(x)).collect()
    }

    pub fn get(&self, slot: Slot, i: u32) -> u64 {
        self.core.store.get(slot.at(i))
    }

    /// On the trail: undone with the domains.
    pub fn set(&mut self, slot: Slot, i: u32, v: u64) {
        self.core.store.set(slot.at(i), v);
    }

    /// Keeps only the variants in `mask`; `Ok(true)` if something went.
    pub fn restrict(&mut self, node: Node, mask: &[u64]) -> Result<bool, Fail> {
        self.core.cut(self.problem, node, mask, true)
    }

    /// Takes the variants in `mask` away; `Ok(true)` if something went.
    pub fn remove_set(&mut self, node: Node, mask: &[u64]) -> Result<bool, Fail> {
        self.core.cut(self.problem, node, mask, false)
    }

    /// Takes one variant away; `Ok(true)` if it was there.
    pub fn remove(&mut self, node: Node, v: Variant) -> Result<bool, Fail> {
        if v >= self.variants() {
            return Ok(false);
        }
        let mut mask = vec![0; self.core.w];
        bits::insert(&mut mask, v);
        self.remove_set(node, &mask)
    }
}
