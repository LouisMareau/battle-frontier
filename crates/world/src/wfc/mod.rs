//! A wave-function-collapse solver that knows nothing about maps: nodes joined by directed
//! edges, each node a set of variants (a bitset domain), each edge through a direction's
//! table of what may stand next to what. It keeps the edges arc consistent, wakes global
//! constraints (`Propagator`s) at each fixpoint, decides the lowest-entropy node by a
//! weighted draw, and backs up depth first, banning what it refuted. Layers above build the
//! graph, the tables and the weights from cells and modules; nothing here reads a map.
//!
//! Entry points: `Graph::builder`, `Compat::builder`, `Problem::new` (then `pin`, `with`),
//! `solve` for one call, or `Solver::new` and `Solver::run(slice)` to spread a solve over
//! frames (the result does not depend on the slices). Design and contracts:
//! docs/research/wfc-solver-core-design.md.
//!
//! Limits: at most `MAX_VARIANTS` (4,096) variants, weights 1 to `MAX_VARIANT_WEIGHT` (an
//! authored weight up to 65,535 times `WEIGHT_SCALE`). There every sum fits: `S < 2^38`,
//! `T < 2^59` in `u64`, the log under 2^22.
//!
//! Determinism rules (a solve gives the same answer on every target, every time):
//! 1. No `HashMap` or `HashSet` in this module, not even for lookups: `Vec`s and `BTreeMap`.
//! 2. Every table is built in sorted order from total keys; builders give the same table
//!    whatever order they are fed in. Callers sort modules and variants by id first.
//! 3. Integers only in every decision (weights, entropy, tie-breaks, the draw, budgets): no
//!    `f32`, `f64`, `ln`, `log2`, `exp`, `sqrt`, `powf`; the log comes from `logtab::FRAC`.
//! 4. One generator, splitmix64 (`Dice`), every bit used, draws in a fixed order: a
//!    tie-break per node at the start of each run, then one per decision.
//! 5. No clock, thread, environment or address-dependent order (`Instant`, `SystemTime`,
//!    `std::time`, `std::thread`, `std::env`, `rand`): budgets count steps.
//! 6. The result depends only on graph, tables, weights, fall-backs, pins, propagators, seed
//!    and budgets, never on how `Solver::run` is sliced.
//! 7. Propagators keep no search state outside the store (see `propagator`).
//!
//! The tests check rules 1, 3 and 5 by reading this module's files.
//!
//! # Building a solve
//!
//! 1. `Graph::builder(nodes, dirs)`, then `.edge(from, to, dir)` for each directed edge, then
//!    `.build()`. Edges are never assumed symmetric: add the opposite edge yourself.
//! 2. `Compat::builder(variants, dirs)`, then `.allow(dir, m, other)` (or `allow_row`) for each
//!    pair that may stand along an edge of that direction, then `.build()`.
//! 3. `Problem::new(graph, compat, weights)`: one integer weight per variant, 1 to
//!    `MAX_VARIANT_WEIGHT`. `pin` / `pin_mask` keep a node to some variants from the start
//!    (fixed cells: restarts keep them). `with(Box<dyn Propagator>)` adds a global
//!    constraint and returns its index. `fall_back` marks variants a decision draws only when
//!    nothing else is left in the node's domain (the volume kit's plain modules).
//! 4. `solve(problem, seed, budgets)` for one call, or `Solver::new` then `run(slice)` until
//!    the status is `Solved` or `Failed`, then `solution()` or `conflict()`. Slicing never
//!    changes the result, so a layer can spend a few thousand steps per frame.
//!
//! # Budgets and conflicts
//!
//! Budgets count steps, never time. A step is the root step, one node's edges revised, one
//! decision, one backtrack, or one propagator call (`propagate` or `check_final`).
//! `Budgets::steps` caps the whole solve, `backtracks` caps each run (past it the run
//! restarts from the root, keeping pins), and `restarts` is how many runs are allowed after
//! the first. `Budgets::unlimited()` is one run searched to the end, so its failure is always
//! a proof. `Budgets::default()` (`Budgets::DEFAULT`) is as measured in docs/research/wfc-benchmark.md.
//!
//! A failed solve is a `Conflict`, never a half result and never a rule-breaking fallback:
//! - `ConflictKind::Initial`: the pins, tables and constraints fail before any decision.
//! - `ConflictKind::Contradiction`: a run searched everything and found no solution.
//! - `ConflictKind::Budget(Steps | Backtracks)`: it gave up, and nothing is proven.
//!
//! `Conflict::is_proof()` tells the first two from the third. `node` is the node emptied last,
//! `constraint` the index (in `Problem::with` order) of the propagator that failed last, and
//! `decisions` the last eight decisions, oldest first. What a layer does with a conflict
//! (show it, fall back, grow a window) is its own policy.
//!
//! # Adding a propagator
//!
//! Implement `Propagator` (see `propagator.rs`; `count.rs` is the shortest with state,
//! `maxrun.rs` the shortest without):
//! 1. `watches`: the sorted, unique nodes whose changes wake it.
//! 2. `init`: reserve store slots with `InitCtx::alloc` and seed them with `put`. Return
//!    `Err` if the constraint cannot hold whatever the domains are.
//! 3. `propagate(&self, st, changed)`: only `&self`. Anything it remembers goes in its slots
//!    through `State::set`, so a backtrack undoes it. Change domains only through
//!    `restrict`, `remove` and `remove_set`. It must be sound (never remove a variant that
//!    some satisfying assignment needs) but may be weak.
//! 4. `holds(assignment)`: the exact, declarative test on one variant per node. It also
//!    gives `check_final`, which runs once every node has one variant.
//! 5. Register it in `oracle.rs` as a `Spec` with its own naive predicate and a `Class`, so
//!    the brute-force harness checks it for soundness and completeness (alone and with the
//!    base solver). Add the new file to the grep list in `tests.rs`.
//!
//! Shipped: `Count` (min/max of a value set over nodes, with an `offset`), `MaxRun` (longest
//! run along a line or ring, with `ends(head, tail)`), and `Connected` (members in one
//! piece: pruning first, then the exact check at the end, with `Sockets` saying which edges
//! can be walked). Fixed cells are pins, not a propagator.
//!
//! # Local re-solves
//!
//! `Window::new(&graph, &inside)` cuts a window out of a solved graph. Its ring (the outside
//! nodes that share an edge with it) is pinned to what a baked solution holds
//! (`ring_pins`), and what lies beyond is frozen into inputs: `Connected::summary` gives a
//! `Summary` for `Connected::outside`, `Window::count_outside` gives `Count::offset`, and
//! `Window::run` gives a `RunPart` for `MaxRun::ends`. `run` returns `None` where no frozen
//! summary is exact (a chain entering the window twice, or a ring whose outside part is all
//! in the set); the caller then widens the window.

pub mod bits;
pub mod compat;
pub mod connected;
pub mod count;
pub mod dice;
pub mod graph;
pub mod local;
pub mod logtab;
pub mod maxrun;
pub mod propagator;
pub mod solver;
mod store;
pub mod summary;

pub use compat::{Compat, CompatBuilder};
pub use connected::{Connected, Sockets};
pub use count::Count;
pub use dice::Dice;
pub use graph::{Edge, Graph, GraphBuilder};
pub use maxrun::MaxRun;
pub use propagator::{Fail, InitCtx, Propagator, Slot, State};
pub use solver::{solve, BudgetKind, Budgets, Conflict, ConflictKind, Problem, Solution, Solver, Stats, Status};
pub use summary::{RunPart, Summary, Window};

pub type Node = u32;
pub type Variant = u32;
pub type Dir = u8;

pub const MAX_VARIANTS: u32 = 4096;
/// The most an author may weigh a variant (the content validator holds them to it).
pub const MAX_WEIGHT: u32 = 65_535;
/// What authored weights are scaled by, so a variant's turns can share its weight evenly.
pub const WEIGHT_SCALE: u32 = 840;
/// The most the solver takes for one variant.
pub const MAX_VARIANT_WEIGHT: u32 = MAX_WEIGHT * WEIGHT_SCALE;

/// Why a graph, tables or problem were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// a node past the graph's
    Node(Node),
    /// a direction past the tables'
    Dir(Dir),
    /// a variant past the tables'
    Variant(Variant),
    NoVariants,
    /// more than `MAX_VARIANTS`
    Variants(u32),
    /// not one weight per variant (how many were given)
    Weights(usize),
    /// a weight of 0 or above `MAX_VARIANT_WEIGHT` (whose)
    Weight(Variant),
    /// a mask of the wrong length
    Words(usize),
    /// a propagator's watched nodes not sorted and unique
    Watches,
    /// the store would need indexes past `u32`
    TooLarge,
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            BuildError::Node(n) => write!(f, "the solver was given node {n}, past its graph's"),
            BuildError::Dir(d) => write!(f, "the solver was given direction {d}, past its tables'"),
            BuildError::Variant(v) => write!(f, "the solver was given piece {v}, past the kit's"),
            BuildError::NoVariants => write!(f, "the kit has no pieces"),
            BuildError::Variants(n) => write!(f, "the kit has {n} pieces turned and flipped, more than the {MAX_VARIANTS} the solver takes"),
            BuildError::Weights(n) => write!(f, "the kit's weights are {n}, not one a piece"),
            BuildError::Weight(v) => write!(f, "piece {v} of the kit weighs 0 or more than the solver takes"),
            BuildError::Words(n) => write!(f, "the solver was given {n} words for a set of pieces, the wrong length"),
            BuildError::Watches => write!(f, "a constraint's places aren't sorted and each once"),
            BuildError::TooLarge => write!(f, "the window is too large to solve"),
        }
    }
}

#[cfg(test)]
mod ac4;
#[cfg(test)]
mod oracle;
#[cfg(test)]
mod tests;
