# WFC solver core: the contracts to code against

Dated 2026-12-12. Card F-226 (item st_9ee8aa5f), by Quill Marsh. Pins sections 1, 2 and 9.1 of the vault note `Knowledge/WFC engine design` (cited as WD) for the engineers of items st_e0149077 (core), st_d7a5ba52 (Count, MaxRun, pins) and st_f94c7196 (Connected, walkability, window summaries). Design only, no code was written or run. Labels: **[F]** fact read in a file or note, **[I]** a decision of this note (each reversible, say so on the card if you change one), **[?]** unmeasured or unconfirmed.

## Question

What exact public API, propagator interface, fixed-point table, overflow bounds and oracle shape must the `wfc` module have, so that three engineers can build the core and the global constraints one after the other without redesigning, and F-227 and E-359 can consume it later?

## Answer in one paragraph

A new directory module `crates/world/src/wfc/` (registered in `lib.rs` as `pub mod wfc;` after `water`, no new dependency, no map type) holds: a CSR directed `Graph`, flat `u64` bitset domains, per-direction `Compat` bitset tables, one integer `Store` (domain words, per-node size, entropy sums and every propagator's counters) with a single undo trail, a FIFO arc-consistency queue, a depth-first search with value banning, a seeded splitmix64 `Dice`, a committed 256-entry Q16 log table, `Budgets` counted in exact steps, a `Conflict` result, and a resumable `Solver::run(slice)`. Global constraints implement one `Propagator` trait whose rule is: *all mutable state lives in the store, so the trail undoes it*; each constraint also has an exact declarative `holds(assignment)` that doubles as its final check, and each is tested against an independent brute-force predicate. Fixed cells and window rings are root *pins* of the problem, not propagators. At 65,535 weight (scaled by 840) and 4,096 variants every sum fits `u64` with 4 bits to spare (bounds in section 5).

## Findings

1. **[F]** `lib.rs` lists its modules as `pub mod anim; … pub mod trees; pub mod water;` and the package is `engine-world` with library name `world`; dependencies are `engine-content`, `glam`, `bytemuck`, `serde_json`, `gltf`, `image`. So `wfc` needs `pub mod wfc;` and nothing in Cargo.toml; tests run with `cargo test -p engine-world wfc`. <!-- checked: 9ef11d0 | crates/world/src/lib.rs, crates/world/Cargo.toml -->
2. **[F]** The existing `Dice` (splitmix64, constants `0x9e37_79b9_7f4a_7c15`, `0xbf58_476d_1ce4_e5b9`, `0x94d0_49bb_1331_11eb`) is private to `floors.rs` and `railings.rs` and returns an `f64`; the new `Dice` keeps the same state update and returns the raw `u64` (no float). It stays private to `wfc`; the old copies are untouched until card 4. <!-- checked: 9ef11d0 | crates/world/src/floors.rs, crates/world/src/railings.rs -->
3. **[F, WD §1 §2 §9.1, as read]** The design fixes: bitset AC-3, trail with chronological backtracking and banning, entropy `H = L(S) - T/S` in Q16, weights ≤ 65,535 scaled by 840, ≤ 4,096 variants, one `Dice`, budgets in steps, `Conflict`, resumable solver, propagators `init/propagate` run after each fixpoint, constraints Fixed, Count, MaxRun, Connected, walkability, window summaries, and an oracle of ≤ 3×3 nodes and ≤ 4 modules. The vault reader cuts WD after card 5 of its build list; sections 1, 2 and 9.1 were complete.
4. **[I]** Everything below is the pinned form of those. Where it departs from WD or the card wording it says so (**Differences**, last section).

## 1. Public API

Module layout (one concern per file; the grep test of section 7 lists them): `mod.rs` (docs, constants, re-exports), `bits.rs`, `graph.rs`, `compat.rs`, `dice.rs`, `logtab.rs`, `store.rs` (store, trail, entropy), `solver.rs` (queue, search, budgets, conflict), `propagator.rs` (trait, context), `count.rs`, `maxrun.rs`, `connected.rs`, `summary.rs`, and `oracle.rs` + `tests.rs` under `#[cfg(test)]`.

Types and limits (all `pub` from `wfc`): `Node = u32`, `Variant = u32`, `Dir = u8`; `MAX_VARIANTS = 4096`; `MAX_WEIGHT = 65_535` (an authored weight, enforced by the content validator in card 3); `WEIGHT_SCALE = 840`; `MAX_VARIANT_WEIGHT = MAX_WEIGHT * WEIGHT_SCALE = 55_049_400` (what the solver accepts per variant, at least 1).

- **Bits** (the domain). A domain is a `&[u64]` of `W = ceil(M / 64)` words (`1 ≤ W ≤ 64`); bit `v` is variant `v`; bits at or above `M` are always 0. Free functions in `bits`: `words(m)`, `contains`, `count`, `ones` (ascending iterator), `and_not`, `is_subset`, `intersects`, `first_one`. No heap type of its own: all domains of a solve live in one flat `Vec<u64>` in the store (`node * W + word`).
- **Graph.** `Graph::builder(nodes: u32, dirs: u8)`, `.edge(from, to, dir)`, `.build() -> Result<Graph, BuildError>`. The edge `(a, b, d)` means "b's domain must stay inside the support of a's domain through table `d`". Edges are directed and the graph never assumes symmetry (a layer adds the opposite edge itself). `build` sorts by `(from, dir, to)`, removes duplicates, rejects `dir ≥ dirs` or `node ≥ nodes`, and stores CSR (`start: Vec<u32>`, `edges: Vec<Edge { to: u32, dir: u8 }>`). Accessors: `nodes()`, `dirs()`, `out(a) -> &[Edge]`. Self-loops and parallel edges with different dirs are legal.
- **Compat.** `Compat::builder(variants: u32, dirs: u8)`, `.allow(dir, m, other)`, `.allow_row(dir, m, &[other])`, `.build() -> Result<Compat, BuildError>`; `compat.allowed(dir, m) -> &[u64]` is the bitset of variants the neighbour may be, given `m` here. The table is a flat `Vec<u64>` indexed `(dir * M + m) * W`; bitsets are sorted by construction, so builders cannot introduce order dependence. A builder is fed in any order and gives the same table. At the limits (6 dirs × 4,096 × 512 bytes) it is about 12.6 MB **[?]** acceptable for an editor-side table; to measure in card 8.
- **Problem** (everything a solve needs, immutable once the solver owns it): `Problem::new(graph, compat, weights: Vec<u32>) -> Result<Problem, BuildError>` (errors: `weights.len() != M`, any weight 0 or above `MAX_VARIANT_WEIGHT`, `M > MAX_VARIANTS`, `nodes * (W + 3) > u32::MAX`); `.pin(node, &[Variant])` and `.pin_mask(node, &[u64])` (root restriction, repeatable, intersects); `.with(Box<dyn Propagator>) -> usize` (returns the constraint's index, in registration order).
- **Dice.** `Dice::new(seed: u64)`, `.next_u64()` (splitmix64: `state += 0x9e37_79b9_7f4a_7c15`, then the two xor-shift-multiply rounds, then `z ^ (z >> 31)`, the full 64 bits), `.below(n: u64) -> u64 = ((next_u64() as u128 * n as u128) >> 64) as u64`, `Dice::run(seed, k) = Dice::new(seed ^ (k as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))` (restart `k`; run 0 is `seed` itself). No float method exists. Seeds are made by the caller (FNV-1a recipe of WD §1).
- **Budgets.** `Budgets { steps: u64, backtracks: u64, restarts: u32 }`: `steps` is the total for the whole solve (all runs), `backtracks` is the cap *per run* that triggers a restart, `restarts` the number of extra runs allowed. `Default` = `{ steps: 1_000_000, backtracks: 1_000, restarts: 2 }`, placeholders until the benchmark card.
- **Step** (the one unit, exact, so slicing cannot change results): the root step (apply pins, queue every node in index order, wake every propagator with all its watched nodes); one **propagation step** (pop one node, revise all its out-edges); one **decision step**; one **backtrack step** (pop a frame, undo, ban, queue); one **propagator step** (one `propagate` or one `check_final` call). `Stats { steps, decisions, backtracks, restarts, propagations }`, all `u64` except `restarts: u32`.
- **Conflict.** `Conflict { kind: ConflictKind, node: Option<Node>, constraint: Option<usize>, decisions: Vec<(Node, Variant)> (the last at most 8, oldest first), stats: Stats }`. `ConflictKind::Contradiction` = the search space was exhausted in a run that was never cut: **proof that no solution exists**; `Initial` = the root propagation failed (pins and tables alone are inconsistent; also a proof); `Budget(BudgetKind::{Steps, Backtracks})` = gave up, nothing proven. `Conflict::is_proof()` is true for the first two. A conflict never carries a partial assignment (WD: "not a half result").
- **Solver and resume.** `Solver::new(problem, seed, budgets) -> Result<Solver, BuildError>` does no solving. `Solver::run(&mut self, slice: u64) -> Status` performs at most `slice` steps and returns `Status::{Paused, Solved, Failed}`; the total `budgets.steps` is checked first (when exhausted: `Failed` with `Budget(Steps)`). After `Solved` or `Failed`, `run` returns the same status with no work. `Solver::solution() -> Option<&Solution>`, `Solver::conflict() -> Option<&Conflict>`, `Solver::stats()`, read-only views `domain(node) -> &[u64]`, `size(node)`, `entropy(node) -> u64` (Q16), `audit() -> Result<(), String>` (recomputes size, S, T from the words, for tests). Convenience: `solve(problem, seed, budgets) -> Result<Solution, Conflict>` = new + `run(u64::MAX)`. `Solution { variants: Vec<Variant> (one per node, index order), stats: Stats }`. **Resume contract:** for any sequence of slices, `Status`, `Solution`, `Conflict` and `Stats` equal those of a single `run(u64::MAX)`; tested with slices 1, 2, 7 and `MAX`. Paused state (queue, pending wake lists, frames, dice) lives in the solver; none of it is shared or thread-bound.

## 2. Store, trail and search (what the engineer builds)

- **Store.** One `Vec<u64>` laid out `[domain words: n·W][size: n][S: n][T: n][propagator slots…]`. The only mutating method is `set(i, value)`, which pushes `(i: u32, old: u64)` on the **one trail** when the value changes. `mark() -> usize` is the trail length; `undo_to(mark)` restores in reverse. Propagators reserve slots at `init` (`ctx.alloc(len) -> Slot`) and write them only through `set`, so their counters are undone with the domains. This is what "on the same trail" means.
- **Node state.** `size = popcount`, `S = Σ w_v`, `T = Σ w_v · L(w_v)` over the bits in the domain, kept incrementally when bits are removed (`w_v · L(w_v)` is precomputed per variant once in `Problem`).
- **Queue.** FIFO of nodes with an in-queue flag, not trailed, emptied on every conflict and on every undo. Revising node `a` computes, per distinct `dir` among its out-edges (sorted, so grouped), `allowed = OR of compat[dir][m] for m in dom(a)` once, then for each target `dom(b) &= allowed`; a changed `b` goes to the queue, wakes the propagators that watch it, and an empty `b` is the conflict `(node b)`.
- **Propagators wake after the queue is empty.** The solver runs woken propagators in registration order, each with the sorted, de-duplicated list of watched nodes that changed since it last ran (a per-propagator pending list; solver state, not trailed, cleared with the queue on conflict). A propagator's own writes wake it (and others) again, so the loop ends only at the joint fixpoint; domains only shrink, so it ends.
- **Pick.** Among nodes with `size > 1`, the minimum of the key `(H >> 6, noise, index)` where `H = L(S) - T / S` (Q16, `u64`) and `noise` is a `u32` drawn from the run's `Dice` for every node, in index order, at the start of the run (so restarts re-break ties). `H >> 6` is the committed "near-tie" quantum (about 2^-10 bit). **Contract:** the chosen node is exactly this argmin; v1 may scan all nodes, a later heap or frontier must give the identical choice, so it cannot change an output.
- **Value.** `target = Dice::below(S)`; walk the set bits of the node's domain ascending, subtracting weights, take the first variant whose weight exceeds the remainder. One `Dice` call per decision, none elsewhere (the draw order is part of the output: noise at run start, then one per decision).
- **Decision and backtrack.** A frame is `(node, variant, trail_mark_before)`. Decide: push frame, set the domain to `{variant}`, queue the node. On a conflict (queue conflict, propagator `Err`, or a `check_final` `Err` when all nodes are singletons): pop frame, `undo_to(mark)`, **remove `variant` from `node` at the parent's level** (this write is on the trail beneath the parent, so it is undone when the parent pops), queue; if that empties the node or propagation fails again, pop the next frame. An empty stack means exhaustion: `Contradiction`. Every popped frame is one backtrack. When `backtracks` of this run exceed the cap: with restarts left, undo to the root mark and start run `k + 1` (the queue is empty, pins stay, noise and `Dice` are redrawn); without, `Failed(Budget(Backtracks))`.
- **Completeness argument (what the tests exercise).** Propagation never removes a variant that occurs in a solution (soundness of AC and of each propagator); the final check is exact; banning removes only a variant whose whole subtree was refuted; so a finished, uncut run proves unsatisfiability and a returned assignment satisfies everything.

## 3. The propagator trait

```
pub trait Propagator {
    fn watches(&self) -> &[Node];                                   // sorted, unique, fixed at construction
    fn init(&mut self, ctx: &mut InitCtx) -> Result<(), Fail>;      // alloc slots, read compat/weights, may restrict nothing yet
    fn propagate(&self, st: &mut State, changed: &[Node]) -> Result<(), Fail>;
    fn holds(&self, assignment: &[Variant]) -> bool;                // exact, declarative, no search state
    fn check_final(&self, st: &State) -> Result<(), Fail> { /* default: holds(all singletons) */ }
}
```

Rules (the contract a review checks):

1. **No mutable search state in the struct.** `propagate` takes `&self`; everything it remembers is in its slots (`st.get(slot, i)`, `st.set(slot, i, v)`). Fields are fixed after `init`. Test: after any solve, `undo_to(root)` makes the whole store equal to a snapshot taken after the root step.
2. **Effects only through `State`:** `restrict(node, &mask) -> Result<bool, Fail>`, `remove(node, v)`, `remove_set(node, &mask)`. Each writes through the trail, updates size, S, T, queues the node, wakes watchers, and returns `Err(Fail { node })` if the domain empties. Read access: `domain(node)`, `size(node)`, `fixed(node) -> Option<Variant>`.
3. **Sound, maybe weak.** `propagate` may leave violations undetected but must never remove a variant that appears in some assignment satisfying `holds` (and the graph and pins).
4. **`check_final` is exact:** `Ok` iff `holds` on the singleton assignment. It runs once per all-singleton state, before `Solved`; an `Err` is a conflict at the last decision (that decision's variant is banned and search goes on). A propagator that is strong enough to detect every violated full assignment in `propagate` still keeps the default.
5. **Cost is one step per call**, so a heavy propagator shows in `Stats`.
6. The solver wraps `Fail` into `Conflict { constraint: Some(index) }`.

Constraint shapes pinned for the next two items (fields, semantics `holds`, propagation sketch):

- **Pins** (not a propagator; WD calls fixed cells "domain intersection before the solve"): `Problem::pin`. User paint, `by_hand` cells and a window's ring are pins. Applied in the root step, kept by restarts, an empty result is `Initial`.
- **`Count { nodes: Vec<Node> (sorted), set: Vec<u64> (variant mask), min: u32, max: u32, offset: u32 }`.** `holds`: `min ≤ offset + #{i : a[i] ∈ set} ≤ max`. Each watched node is class IN (domain ⊆ set), OUT (disjoint) or MAYBE, the class and the counters `n_in`, `n_maybe` in slots, updated for the `changed` nodes only. `offset + n_in > max` is a conflict; `= max` removes `set` from every MAYBE node; `offset + n_in + n_maybe < min` is a conflict; `= min` restricts every MAYBE node to `set`. `offset` is the window summary's outside count.
- **`MaxRun { chain: Vec<Node> (ordered), set, max_len: u32, head: u32, tail: u32, cyclic: bool }`.** `holds`: no run of consecutive chain nodes with `a ∈ set` longer than `max_len`, where a run touching the first node gets `head` extra length and one touching the last gets `tail` (the summary of what continues outside a window); `cyclic` joins the ends and requires `head = tail = 0`. Propagation: for each window of `max_len + 1` consecutive nodes with all IN, conflict; with all IN but one MAYBE, remove `set` from it (recompute over the windows touching `changed`).
- **`Connected`** (item st_f94c7196): `{ scope: Vec<Node>, member: Vec<u64> (variants that are walkable cells), open: Vec<u32> (per variant: bit `d` set if the variant is open on direction `d`), opp: Vec<Dir>, anchors: Vec<Node>, summary: Summary }`. Edge `(a, b, d)` of the solver's graph is **traversable** when `a` and `b` are both members, `open[a]` has `d` and `open[b]` has `opp[d]` (that is the *walkability socket*; the pairwise legality of steps and level offsets stays in `Compat`, WD §2). `holds`: anchors are members and the members of `scope`, joined by traversable edges and by `summary.links`, form at most one component, and `summary.extra == 0` or no member is in scope. **Phase 1, `propagate`** at fixpoint: a node is *surely member* (domain ⊆ member) or *maybe member* (intersects); a graph edge is *possibly traversable* if some variant in each end's domain makes it so; over the possibly-traversable graph of maybe-members (plus `links`): two surely-member nodes (or an anchor) in different components is a conflict, and when at least one surely-member node exists, a maybe-only node in a component with no surely-member node has `member` removed. **Phase 2, `check_final`:** BFS on the exact assignment. The articulation-forcing step of WD §2 is left out on purpose (the card says prune, verify, ban); add it later only if the benchmark wants it.
- **`Summary`** (window input, frozen, built outside the solver by `Summary::from_baked(...)` helpers that card st_f94c7196 adds as test-visible code): `links: Vec<(Node, Node)>` (a spanning chain, sorted, between ring nodes whose outside cells are one component), `extra: u32` (outside components touching no ring node), and the `offset`, `head`, `tail` numbers of Count and MaxRun. **Acceptance statement, to test on random small graphs:** for a full instance `F`, a window `X`, and a full solution `s`, the set of window assignments the summarised window problem accepts (ring pinned to `s`'s ring) equals the set of assignments of `X` that, glued to `s` outside `X`, satisfy `F`. Soundness and completeness of the summary are exactly this equality.

## 4. The fixed-point log table

- **Function.** `L(x)` for `x: u64 ≥ 1` is `log2(x)` in Q16: let `k = 63 - x.leading_zeros()`, `m` = the 8 bits after the leading one, that is `(x >> (k - 8)) & 0xFF` when `k ≥ 8` and `(x << (8 - k)) & 0xFF` otherwise, then `L(x) = (k << 16) + FRAC[m]`. `FRAC[m] = round(65536 · log2(1 + m / 256))` for `m` in `0..256`, so `FRAC[0] = 0` and `FRAC[255] = 65351` (to verify, hand estimate: 65536 · log2(1.99609375) ≈ 65351). `L` is non-decreasing, a step function with error under 2^-7 bit (the mantissa is cut, not interpolated), which is irrelevant for a heuristic and must only be identical everywhere.
- **Size.** 256 `u32` entries = 1 KB. No second table: `L` of a weight is computed once per variant in `Problem::new`.
- **Committed.** `logtab.rs` holds `pub const FRAC: [u32; 256]` as a literal, with a header naming the generator `tools/wfc_log_table.py` (reads nothing, uses `decimal` at 40 digits, rounds half up, prints the array; run by hand, never by a build) and the FNV-1a hash of the 256 values. No build script, no math call at solve time on any target.
- **Checked** (tests in `logtab.rs`, the only test code allowed to use `f64`, kept in a separate `#[cfg(test)]` module the grep test skips): (a) the array hashes to the committed hash; (b) `FRAC[0] = 0`, strictly increasing, last entry below 65,536; (c) every entry is within 1 of `round(65536 · log2(1 + m/256))` recomputed in `f64` (the ±1 absorbs library rounding; the committed value is authoritative); (d) `FRAC[128]` is 38336 (hand computed, `65536 · log2(1.5) = 38336.1`); (e) `L(2^j) = j << 16` and `L(x · 2^j) = L(x) + (j << 16)` for `x ≥ 256`, `j` up to the largest that fits; (f) monotone: `L(x) ≤ L(x+1)` over 0..70,000 and random larger `x`; (g) `H ≥ 0` (below).
- **Entropy.** `H = L(S) - T / S` with integer division. Because `w_i ≤ S` and `L` is non-decreasing, `T = Σ w_i L(w_i) ≤ S · L(S)`, so `H ≥ 0` with no underflow; for a single variant `T / S = L(w)` exactly and `H = 0`. With `n` equal weights `w`, `S = n w` and for `n = 2^j` (`w ≥ 256`) `H = j << 16` exactly, a useful exact test (4,096 variants of equal weight give `786,432`).

## 5. Integer bounds at 65,535 weight and 4,096 variants

| quantity | bound | fits |
| --- | --- | --- |
| variant weight `w` (65,535 × 840) | 55,049,400 < 2^26 | `u32` |
| node sum `S` (4,096 × w) | 225,482,342,400 < 2^38 | `u64` |
| `L(x)` for `x < 2^38` | < 38 · 65,536 = 2,490,368 < 2^22 | `u32` |
| `w · L(w)` | < 55,049,400 × 1,703,936 ≈ 9.4 × 10^13 < 2^47 | `u64` |
| `T` (4,096 terms) | < 3.9 × 10^17 < 2^59 | `u64` and `i64` |
| `H`, `T / S` | ≤ `L(S)` < 2^22 | `u32` |
| pick `r · S` | < 2^64 · 2^38 = 2^102 | `u128` |
| key `(H >> 6, noise, index)` | `u32`, `u32`, `u32` | no arithmetic |
| trail and slot indexes | `n · (W + 3) + slots ≤ u32::MAX`, else `BuildError::TooLarge` | `u32` |
| step and decision counters | `u64` | not reachable |

The solver uses plain `u64` arithmetic in release and relies on the dev profile's overflow checks in tests; no `wrapping_` in decision code except `Dice`. **Tests** (item st_e0149077): (1) one node, 4,096 variants, every weight `MAX_VARIANT_WEIGHT`: `S`, `T`, `H` equal a `u128` reference and `H = 786,432`; (2) 4,096 nodes with 4,096 variants each, no edges, solved to the end (every pick and update at the limit); (3) 200 random weight vectors at the limit versus the `u128` reference, including all `w = 1` and a mixed 1 / `MAX` vector; (4) removing and restoring (undo) every bit keeps `audit()` true; (5) `BuildError` for weight 0, weight `MAX + 1`, 4,097 variants.

## 6. The brute-force oracle's shape

Test-only (`oracle.rs`), with its own predicates written independently of the code under test.

- `Instance { n, dirs, m, edges, compat rows, weights, pins, constraints: Vec<Spec> }`; `Spec` is a plain-data enum (`Count`, `MaxRun`, `Connected`, each with an independent `fn holds(&self, a: &[u32]) -> bool` using a naive BFS, a counting loop, a run scan).
- `enumerate(&Instance) -> Vec<Vec<u32>>`: all assignments in lexicographic order, a DFS that prunes on pins and on edge compatibility as it goes and tests the specs on complete assignments.
- `random_instance(&mut Dice, class)` with classes: **tiny** (n 1..=6, m 1..=4, dirs 1..=3, random digraph with edge density 30 to 90 %, random table density), **grid** (3×3 nodes, 4 directions, m ≤ 3), **wide** (n 1..=3 with m 65..=70, and n = 2 with m = 130, to cross the 64-bit word boundary), plus pins on a random subset, random weights from `1..=5` or at the limit. A run is `ORACLE_CASES` instances (default 3,000 per class and per constraint kind; the `WFC_ORACLE_CASES` environment variable raises it in a deep run); each failure prints the instance seed. Budget: the whole oracle suite under about 20 s in the dev profile.
- **Checks per instance** (S = oracle's solution set):
  1. *Completeness:* with `Budgets::unlimited()` the solver returns `Ok` iff `S` is non-empty, and an `Err` is `Contradiction` or `Initial` (never `Budget`) with `is_proof()`.
  2. *Soundness:* every returned assignment is in `S`, for ten seeds per instance.
  3. *No lost value:* after the root step alone, every value that appears in some member of `S` is still in its node's domain (propagation soundness; run per propagator on its own and combined).
  4. *Reachability and exclusion:* pin all nodes to a random member of `S` → `Ok` with exactly that assignment; pin all nodes to a random assignment outside `S` → proof of conflict; pin a random half of the nodes to a member of `S` → `Ok`.
  5. *Determinism:* same seed gives equal `Solution` and `Stats`; resumption by slices 1, 2, 7 equals one call; `audit()` passes after every `run(1)` in a sampled subset.
  6. *Constraint agreement:* for every constraint, its `holds` equals the oracle's independent predicate on every assignment of the instance (three-way: the code's `holds`, the oracle's predicate, the solver's verdict).
  7. *Undo:* after a solve, undo to the root mark gives the root store (snapshot equality).
- **Constraint suites** (items st_d7a5ba52, st_f94c7196) reuse the same harness with one kind turned on, then two kinds together, then with random pins; the window suite builds a full instance, solves it, picks a window, derives the summary, and tests the equality of section 3 over every window assignment.

## 7. Determinism rules (to paste as the module doc comment) and the grep test

1. No `HashMap` or `HashSet` anywhere in `wfc` (not even for lookups): ordered `Vec`s and `BTreeMap` only, and nothing is iterated in hash order.
2. Every table is built in sorted order from total keys (`sort`, never an unstable sort on a partial key); builders accept any call order and yield the same table; callers sort module and variant lists by id, then turn, then flip before they get here.
3. Integers only in every decision: weights, entropy, tie-break, value pick, budgets. No `f32` or `f64`, no `ln`, `log2`, `exp`, `sqrt`, `powf`; the log comes from the committed table.
4. One generator, splitmix64, all 64 bits used, draw order fixed (noise for each node at run start, then one draw per decision).
5. No clock, no thread, no environment read, no address-dependent order in `wfc` (`Instant`, `SystemTime`, `std::time`, `std::thread`, `std::env`, `rand`); budgets count steps.
6. The result depends only on `(graph, compat, weights, pins, propagators, seed, budgets)`, the same on desktop and wasm; a slice size never changes it.
7. Propagators keep no mutable state outside the store.

**Grep test:** `include_str!` of each file of the decision path (every file of `wfc/` except `oracle.rs`, `tests.rs`), cut at the first `#[cfg(test)]`, then fail on any of `f32`, `f64`, `HashMap`, `HashSet`, `Instant`, `SystemTime`, `std::time`, `std::thread`, `std::env`, `rand::`, `.ln(`, `.log2(`, `.sqrt(`, `.powf(`, `.exp(`. A second test lists `src/wfc/*.rs` with `read_dir`, sorts, and fails if a file is missing from the checked list, so a new file cannot dodge the grep.

## Uncertainties

- Default budgets, the 16 ms and 100 ms targets, and the memory of 12.6 MB tables at the limits are unmeasured (card 8). **[?]**
- `FRAC[255] = 65351` and `FRAC[128] = 38336` are hand computations; the generator and test (c) settle them.
- `Fixed` is a root pin here, not a propagator; Connected's articulation step is deferred; a per-edge table (instead of per-direction) is not supported. Say on the card if any of these must change.
- The tail of WD (build cards 5 to 16, risks list after card 4) could not be read in full through the vault reader; only card 5's text was reached by search. Nothing in this note depends on it.
- Whether `Solver` may be made `Clone` (for speculative re-solves in the editor) is left out: it holds `Box<dyn Propagator>`; add `clone_box` only when a consumer needs it.

## Recommendations (each fits an item or a follow-up)

1. Item st_e0149077: build sections 1, 2, 4, 5 and 7 and the oracle harness of section 6 with no constraint; commit `logtab.rs` generated once with `tools/wfc_log_table.py`; add `pub mod wfc;` after `water` in `lib.rs`.
2. Item st_d7a5ba52: `Problem::pin` tests, `Count`, `MaxRun` per section 3, each with the oracle suites of section 6 alone and combined.
3. Item st_f94c7196: `Connected`, `Summary`, walkability bits per section 3; the window-equality test is the acceptance test, not a unit smoke test.
4. Item st_d2ada732: paste sections 7 and 1 into the module docs; name `solve`, `Solver::run`, `Problem::{pin, with}`, `Summary` as the entry points for F-227 (builds `Compat` and weights from modules) and E-359 (builds graphs and pins).
5. Item st_16eb07d7: check the Differences list below against the code.

## Differences from WD and from the card text

- **Fixed cells are pins** (root domain intersection), not a `Propagator`; the card's wording lists them among propagators.
- **`H >> 6` near-tie quantum**, noise drawn per node per run: WD says "ties and near-ties"; the quantum is new and committed.
- **`Count` has `offset`, `MaxRun` has `head`/`tail`** for window summaries; WD only says "offset".
- **`check_final` and `holds`** are new in the trait (WD names only `init` and `propagate`).
- **Stats and budgets:** the step is defined exactly (section 1); WD only says "propagation pops plus decisions".
- **`Conflict::Budget` splits into steps and backtracks**, and `Initial` is separate from `Contradiction`; WD has one `Conflict::Budget` and one result.
- **No articulation forcing** in `Connected` (WD §2 mentions it; the card does not).

## Changes

- 2026-12-12: first version.
