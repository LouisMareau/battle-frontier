//! The solver against the brute-force oracle, determinism, the integer bounds at the limits,
//! and the grep that keeps floats, hash maps and clocks out of the decision path.

use super::oracle::{random_instance, Class, Instance};
use super::*;

/// Instances per class: `WFC_ORACLE_CASES` raises it for a deep run.
fn cases(default: u64) -> u64 {
    std::env::var("WFC_ORACLE_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(default)
}

/// How a solve ended, whole, to compare two solves.
type Outcome = (Status, Option<Solution>, Option<Conflict>, Stats);

/// A solve run `slice` steps at a time (`audit`: checked after every call).
fn sliced(p: Problem, seed: u64, budgets: Budgets, slice: u64, audit: bool) -> Outcome {
    let mut s = Solver::new(p, seed, budgets).unwrap();
    let status = loop {
        let st = s.run(slice);
        if audit {
            s.audit().unwrap();
        }
        if st != Status::Paused {
            break st;
        }
    };
    assert_eq!(s.run(slice), status, "a finished solve says so again");
    (status, s.solution().cloned(), s.conflict().cloned(), s.stats())
}

fn run(p: Problem, seed: u64, budgets: Budgets) -> Result<Solution, Conflict> {
    solve(p, seed, budgets).unwrap()
}

/// The seven checks of the design note on one instance (`case` names it in failures).
fn check(inst: &Instance, d: &mut Dice, case: &str) {
    let sols = inst.enumerate();
    let found = |a: &[u32]| sols.binary_search_by(|s| s.as_slice().cmp(a)).is_ok();
    let seed = d.next_u64();

    // 1. completeness: unlimited, it solves iff a solution exists; a failure is a proof
    match run(inst.problem(), seed, Budgets::unlimited()) {
        Ok(s) => assert!(found(&s.variants), "{case}: not a solution {:?}", s.variants),
        Err(c) => {
            assert!(sols.is_empty(), "{case}: missed {} solutions ({:?})", sols.len(), c.kind);
            assert!(c.is_proof() && c.stats.restarts == 0, "{case}: {:?}", c.kind);
        }
    }
    // 2. soundness: whatever seed or budgets, what it returns is a solution
    for k in 1..10 {
        let budgets = if k % 3 == 0 { Budgets { steps: u64::MAX, backtracks: k / 3, restarts: 2 } } else { Budgets::unlimited() };
        match run(inst.problem(), seed.wrapping_add(k), budgets) {
            Ok(s) => assert!(found(&s.variants), "{case}: seed +{k} not a solution {:?}", s.variants),
            Err(c) if c.is_proof() => assert!(sols.is_empty(), "{case}: seed +{k} claims a proof ({:?})", c.kind),
            Err(_) => assert!(budgets != Budgets::unlimited(), "{case}: out of budget unlimited"),
        }
    }
    // 3. the root's propagation loses no value of any solution; 7. undo gives the root back
    let mut s = Solver::new(inst.problem(), seed, Budgets::unlimited()).unwrap();
    while s.root_mark.is_none() && s.run(1) == Status::Paused {}
    if let Some(mark) = s.root_mark {
        for sol in &sols {
            for (x, &v) in sol.iter().enumerate() {
                assert!(bits::contains(s.domain(x as u32), v), "{case}: the root took {v} from node {x}");
            }
        }
        let root = s.core.store.data.clone();
        s.run(u64::MAX);
        s.core.undo_to(mark);
        assert!(s.core.store.data == root, "{case}: undoing to the root left the store changed");
    } else {
        assert!(sols.is_empty(), "{case}: the root failed with {} solutions", sols.len());
    }
    // 4. any solution is reached when pinned, half pinned it still solves, a non-solution is refuted
    if !sols.is_empty() {
        let sol = &sols[d.below(sols.len() as u64) as usize];
        let all: Vec<(u32, u32)> = sol.iter().enumerate().map(|(x, &v)| (x as u32, v)).collect();
        assert_eq!(run(inst.problem_pinned(&all), seed, Budgets::unlimited()).map(|s| s.variants).as_ref(), Ok(sol), "{case}: pinned to a solution");
        let half: Vec<(u32, u32)> = all.iter().copied().filter(|_| d.below(2) == 0).collect();
        let got = run(inst.problem_pinned(&half), seed, Budgets::unlimited()).unwrap_or_else(|c| panic!("{case}: half pinned failed {:?}", c.kind));
        assert!(found(&got.variants) && half.iter().all(|&(x, v)| got.variants[x as usize] == v), "{case}: half pinned");
    }
    let any: Vec<u32> = (0..inst.n).map(|_| d.below(inst.m as u64) as u32).collect();
    if !found(&any) {
        let pins: Vec<(u32, u32)> = any.iter().enumerate().map(|(x, &v)| (x as u32, v)).collect();
        let c = run(inst.problem_pinned(&pins), seed, Budgets::unlimited()).expect_err(case);
        assert!(c.is_proof(), "{case}: a non-solution pinned is refuted");
    }
    // 5. determinism: the same seed, the same everything, however it is sliced
    let budgets = Budgets { steps: if d.below(4) == 0 { 1 + d.below(60) } else { u64::MAX }, backtracks: d.below(4), restarts: d.below(3) as u32 };
    let whole = sliced(inst.problem(), seed, budgets, u64::MAX, false);
    assert_eq!(sliced(inst.problem(), seed, budgets, u64::MAX, false), whole, "{case}: same seed");
    for slice in [1, 2, 7] {
        assert_eq!(sliced(inst.problem(), seed, budgets, slice, slice == 1 && d.below(8) == 0), whole, "{case}: sliced by {slice}");
    }
    if let Some(sol) = &whole.1 {
        assert!(found(&sol.variants), "{case}: with restarts, not a solution");
    }
    if let Some(c) = &whole.2 {
        assert!(!c.is_proof() || sols.is_empty(), "{case}: with restarts, a false proof");
    }
    // 6. constraint agreement: each propagator's `holds` is its spec's naive one, on every
    // assignment of a small instance (on the solutions of a bigger one)
    let p = inst.problem();
    let every = (inst.m as u64).checked_pow(inst.n).filter(|&k| k <= 20_000);
    let assignments: Vec<Vec<u32>> = match every {
        Some(k) => (0..k).map(|mut i| (0..inst.n).map(|_| { let v = (i % inst.m as u64) as u32; i /= inst.m as u64; v }).collect()).collect(),
        None => sols.iter().take(50).cloned().collect(),
    };
    for a in &assignments {
        for (c, spec) in p.props.iter().zip(&inst.specs) {
            assert_eq!(c.holds(a), spec.holds(a), "{case}: {spec:?} on {a:?}");
        }
    }
}

fn oracle(class: Class, salt: u64, default: u64) {
    for i in 0..cases(default) {
        let case_seed = salt ^ i.wrapping_mul(0x2545_f491_4f6c_dd1d);
        let mut d = Dice::new(case_seed);
        let inst = random_instance(&mut d, class);
        check(&inst, &mut d, &format!("{class:?} case {i} (seed {case_seed:#x})"));
    }
}

#[test]
fn oracle_tiny() {
    oracle(Class::Tiny, 0x7140, 3000);
}

#[test]
fn oracle_grid() {
    oracle(Class::Grid, 0x6e1d, 3000);
}

#[test]
fn oracle_wide() {
    oracle(Class::Wide, 0x31de, 600);
}

#[test]
fn oracle_with_propagators() {
    oracle(Class::Props, 0x9e09, 3000);
}

#[test]
fn oracle_count() {
    oracle(Class::Count, 0xc0de, 3000);
}

#[test]
fn oracle_max_run() {
    oracle(Class::MaxRun, 0x4a11, 3000);
}

#[test]
fn oracle_counts_runs_and_others_together() {
    oracle(Class::Global, 0x6b0b, 3000);
}

#[test]
fn oracle_connected() {
    oracle(Class::Connected, 0xc044, 3000);
}

#[test]
fn windows_with_their_summaries_accept_what_the_whole_does() {
    let (mut seen, mut compared) = (0, 0);
    for i in 0..cases(3000) {
        let case_seed = 0x3d0f ^ i.wrapping_mul(0x2545_f491_4f6c_dd1d);
        let mut d = Dice::new(case_seed);
        let inst = random_instance(&mut d, Class::Window);
        let sols = inst.enumerate();
        if sols.is_empty() {
            continue;
        }
        seen += 1;
        let s = &sols[d.below(sols.len() as u64) as usize];
        let inside: Vec<u32> = (0..inst.n).filter(|_| d.below(2) == 0).collect();
        let w = Window::new(inst.problem().graph(), &inside);
        let case = format!("Window case {i} (seed {case_seed:#x}), inside {inside:?}");
        let Some(win) = inst.window(&w, s) else { continue };
        compared += 1;
        // the window assignments that, put into s, solve the whole
        let mut want: Vec<Vec<u32>> = sols.iter().filter(|t| (0..inst.n).all(|x| w.inside(x) || t[x as usize] == s[x as usize])).map(|t| w.nodes().iter().map(|&x| t[x as usize]).collect()).collect();
        want.sort();
        assert_eq!(win.enumerate(), want, "{case}: the window with its summaries accepts other assignments than the whole");
        // the solver on the window problem, checked like any instance, and glued back
        check(&win, &mut d, &case);
        let got = run(win.problem(), d.next_u64(), Budgets::unlimited()).unwrap_or_else(|c| panic!("{case}: {:?}", c.kind));
        let mut glued = s.clone();
        for (k, &x) in w.nodes().iter().enumerate() {
            glued[x as usize] = got.variants[k];
        }
        assert!(sols.binary_search(&glued).is_ok(), "{case}: put back, not a solution of the whole");
    }
    assert!(compared * 4 > seen * 3, "only {compared} of {seen} windows could be summarised");
}

/// A path of `n` nodes both ways (dir 0 forward, 1 back), `m` variants, anything beside anything.
fn path(n: u32, m: u32) -> (Graph, Problem) {
    let mut g = Graph::builder(n, 2);
    for x in 1..n {
        g.edge(x - 1, x, 0).edge(x, x - 1, 1);
    }
    let g = g.build().unwrap();
    let mut c = Compat::builder(m, 2);
    for d in 0..2 {
        for a in 0..m {
            c.allow_row(d, a, &(0..m).collect::<Vec<_>>());
        }
    }
    (g.clone(), Problem::new(g, c.build().unwrap(), vec![1; m as usize]).unwrap())
}

/// Variant 0 a floor open both ways, 1 a wall, 2 a floor open only backwards.
fn floors() -> Sockets {
    let mut s = Sockets::new(vec![1, 0]);
    s.open(0, &[0, 1]).open(2, &[1]);
    s
}

/// The domains once the root's propagation is done.
fn root(p: Problem) -> Result<Solver, Conflict> {
    let mut s = Solver::new(p, 1, Budgets::unlimited()).unwrap();
    while s.root_mark.is_none() && s.run(1) == Status::Paused {}
    match s.conflict() {
        Some(c) => Err(c.clone()),
        None => Ok(s),
    }
}

#[test]
fn connected_prunes_what_cannot_be_reached() {
    // a wall in the middle of a path, an anchor at one end: the far side cannot be walked
    let (g, mut p) = path(5, 3);
    p.pin(2, &[1]).unwrap();
    p.with(Box::new(Connected::new(&g, (0..5).collect(), &[0, 2], floors()).anchors(&[0]))).unwrap();
    let s = root(p).unwrap();
    assert_eq!((0..5).map(|x| bits::ones(s.domain(x)).collect::<Vec<_>>()).collect::<Vec<_>>(), vec![vec![0, 2], vec![0, 1, 2], vec![1], vec![1], vec![1]]);
    // anchors on both sides of it: refuted at the root, naming the constraint
    let (g, mut p) = path(5, 3);
    p.pin(2, &[1]).unwrap();
    p.with(Box::new(Connected::new(&g, (0..5).collect(), &[0, 2], floors()).anchors(&[0, 4]))).unwrap();
    let c = root(p).err().unwrap();
    assert_eq!((c.kind, c.constraint), (ConflictKind::Initial, Some(0)));
    // two floors side by side whose sockets do not meet are two pieces
    let (g, mut p) = path(2, 3);
    p.pin(0, &[2]).unwrap();
    p.with(Box::new(Connected::new(&g, vec![0, 1], &[0, 2], floors()).anchors(&[0, 1]))).unwrap();
    assert_eq!(root(p).err().unwrap().kind, ConflictKind::Initial);
    let (g, mut p) = path(2, 3);
    p.pin(1, &[2]).unwrap();
    p.with(Box::new(Connected::new(&g, vec![0, 1], &[0, 2], floors()).anchors(&[0, 1]))).unwrap();
    assert_eq!(run(p, 1, Budgets::unlimited()).unwrap().variants, vec![0, 2], "open forward, then open back: they meet");
    // a piece outside already: nothing in here walks
    let (g, mut p) = path(3, 3);
    p.with(Box::new(Connected::new(&g, vec![0, 1, 2], &[0, 2], floors()).outside(&Summary { links: vec![], extra: 1 }))).unwrap();
    let s = root(p).unwrap();
    assert!((0..3).all(|x| bits::ones(s.domain(x)).eq([1])));
    // the exact check agrees
    let c = Connected::new(&g, vec![0, 1, 2], &[0, 2], floors());
    assert!(c.holds(&[0, 0, 1]) && c.holds(&[0, 0, 0]) && c.holds(&[1, 1, 1]) && !c.holds(&[0, 1, 0]) && !c.holds(&[2, 0, 1]));
    assert!(c.holds(&[0, 2, 1]), "open forward into one open back");
}

#[test]
fn window_summaries_say_what_lies_outside() {
    // a ring of six cells and one cell alone; the window is cell 0, its ring cells 1 and 5
    let mut g = Graph::builder(7, 2);
    for x in 0..6 {
        g.edge(x, (x + 1) % 6, 0).edge((x + 1) % 6, x, 1);
    }
    let g = g.build().unwrap();
    let w = Window::new(&g, &[0]);
    assert_eq!((w.nodes(), w.ring(), w.local(5), w.local(3)), (&[0, 1, 5][..], vec![1, 5], Some(2), None));
    let c = Connected::new(&g, (0..7).collect(), &[0], floors());
    let floor = [0; 7];
    assert_eq!(c.summary(&w, &floor), Summary { links: vec![(1, 2)], extra: 1 }, "1 and 5 joined round the back; cell 6 a piece apart");
    let cut = [0, 0, 0, 1, 0, 0, 1];
    assert_eq!(c.summary(&w, &cut), Summary { links: vec![], extra: 0 });
    // in the window: a wall at 0 leaves 1 and 5 joined only outside
    let local = w.graph(&g);
    let joined = Connected::new(&local, vec![0, 1, 2], &[0], floors()).outside(&Summary { links: vec![(1, 2)], extra: 0 });
    assert!(joined.holds(&[1, 0, 0]) && !Connected::new(&local, vec![0, 1, 2], &[0], floors()).holds(&[1, 0, 0]));
    // counts and runs along a path of seven, the window cells 2 and 3
    let (g, _) = path(7, 2);
    let w = Window::new(&g, &[2, 3]);
    let a = [1, 1, 0, 0, 1, 1, 1];
    assert_eq!(w.count_outside(&[0, 1, 2, 3, 4, 5, 6, 6], &[1], &a), 3, "cells 0, 5 and 6; the ring is the window's");
    assert_eq!(w.run(&(0..7).collect::<Vec<_>>(), &[1], 2, 0, false, &a), Some(RunPart { chain: vec![0, 1, 2, 3], head: 3, tail: 2, ring: false }));
    assert_eq!(w.run(&[5, 6, 0], &[1], 0, 0, false, &a), Some(RunPart { chain: vec![], head: 0, tail: 0, ring: false }), "all outside");
    assert_eq!(w.run(&[1, 0, 2], &[1], 0, 0, false, &a), None, "in, out, in again");
    assert_eq!(w.run(&[0, 1, 2, 6], &[1], 0, 0, true, &a), None, "round the ring all in outside");
    let b = [1, 1, 0, 0, 1, 0, 1];
    assert_eq!(w.run(&[2, 3, 6, 5, 0], &[1], 0, 0, true, &b), Some(RunPart { chain: vec![1, 2], head: 1, tail: 1, ring: false }), "an arc of a ring: a line, cell 0 before it and 6 after");
}

#[test]
fn connected_gives_the_same_answer_for_the_same_seed() {
    let make = walkable_slopes;
    let whole = sliced(make(), 5, Budgets::default(), u64::MAX, false);
    assert_eq!(whole.0, Status::Solved, "{:?}", whole.2.as_ref().map(|c| c.kind));
    for slice in [1, 2, 7] {
        assert_eq!(sliced(make(), 5, Budgets::default(), slice, slice == 7), whole, "sliced by {slice}");
    }
    let p = make();
    assert!(p.props.iter().all(|c| c.holds(&whole.1.as_ref().unwrap().variants)));
    assert_ne!(sliced(make(), 6, Budgets::default(), u64::MAX, false).1, whole.1, "another seed, another answer");
}

#[test]
fn count_and_max_run_say_what_they_mean() {
    let count = |min, max, offset| Count::new(vec![2, 0, 2], &[1, 3], min, max).offset(offset);
    // nodes 0 and 2 counted once each, for variants 1 and 3
    assert!(count(1, 1, 0).holds(&[1, 1, 0]) && !count(1, 1, 0).holds(&[1, 1, 3]) && count(2, 2, 0).holds(&[3, 0, 1]));
    assert!(count(3, 3, 1).holds(&[3, 0, 1]) && !count(0, 2, 1).holds(&[3, 0, 1]));
    let run = |chain: Vec<u32>, max| MaxRun::line(chain, &[1], max);
    assert!(run(vec![0, 1, 2, 3], 2).holds(&[1, 1, 0, 1]) && !run(vec![0, 1, 2, 3], 1).holds(&[1, 1, 0, 1]));
    assert!(!run(vec![0, 1, 2, 3], 2).ends(0, 1).holds(&[1, 0, 1, 1]), "the tail lengthens the last run");
    assert!(run(vec![0, 1, 2, 3], 2).ends(5, 0).holds(&[0, 1, 1, 0]), "a head counts only when the first is in");
    assert!(!run(vec![0, 1, 2, 3], 2).ends(2, 0).holds(&[1, 0, 0, 0]));
    assert!(!MaxRun::ring(vec![0, 1, 2, 3], &[1], 2).holds(&[1, 0, 1, 1]), "round the join");
    assert!(MaxRun::ring(vec![0, 1, 2], &[1], 3).holds(&[1, 1, 1]) && !MaxRun::ring(vec![0, 1, 2], &[1], 2).holds(&[1, 1, 1]));
    assert!(MaxRun::ring(vec![0, 1], &[1], 0).ends(4, 4).holds(&[0, 0]), "a ring has no ends");
}

#[test]
fn count_and_max_run_prune_before_deciding() {
    // five free nodes, no edges: at most 2 of them variant 0 and the run of 1s at most 1
    let free = |n: u32, m: u32| Problem::new(Graph::builder(n, 1).build().unwrap(), Compat::builder(m, 1).build().unwrap(), vec![1; m as usize]).unwrap();
    let mut p = free(5, 2);
    p.pin(0, &[0]).unwrap();
    p.pin(1, &[0]).unwrap();
    p.with(Box::new(Count::new(vec![0, 1, 2, 3, 4], &[0], 0, 2))).unwrap();
    let mut s = Solver::new(p, 1, Budgets::unlimited()).unwrap();
    while s.root_mark.is_none() && s.run(1) == Status::Paused {}
    assert_eq!((2..5).map(|x| bits::first_one(s.domain(x))).collect::<Vec<_>>(), vec![Some(1); 3], "at the most: the rest leave the set");
    let mut p = free(5, 2);
    p.pin(1, &[1]).unwrap();
    p.pin(3, &[1]).unwrap();
    p.with(Box::new(MaxRun::line(vec![0, 1, 2, 3, 4], &[1], 1))).unwrap();
    let mut s = Solver::new(p, 1, Budgets::unlimited()).unwrap();
    while s.root_mark.is_none() && s.run(1) == Status::Paused {}
    assert_eq!([0, 2, 4].map(|x| bits::first_one(s.domain(x)).filter(|_| s.size(x) == 1)), [Some(0); 3], "beside a 1: no other 1");
    // at the least: all that may must
    let mut p = free(3, 3);
    p.pin(0, &[2]).unwrap();
    p.with(Box::new(Count::new(vec![0, 1, 2], &[0, 1], 2, 3))).unwrap();
    let mut s = Solver::new(p, 1, Budgets::unlimited()).unwrap();
    while s.root_mark.is_none() && s.run(1) == Status::Paused {}
    assert_eq!((s.size(1), s.size(2), bits::contains(s.domain(1), 2)), (2, 2, false));
    // a Count that cannot be met whatever the domains fails at the root, naming it
    let mut p = free(2, 2);
    p.with(Box::new(Count::new(vec![0, 1], &[0], 3, 4))).unwrap();
    let c = run(p, 1, Budgets::unlimited()).unwrap_err();
    assert_eq!((c.kind, c.constraint), (ConflictKind::Initial, Some(0)));
}

#[test]
fn fixed_cells_are_pins_that_hold_through_restarts() {
    let mut p = slopes(6, 6, 5);
    p.pin(0, &[0, 4]).unwrap();
    p.pin(0, &[4, 3]).unwrap();
    p.pin_mask(35, &bits::mask(5, &[0])).unwrap();
    p.with(Box::new(MaxRun::line((0..6).collect(), &[4], 2))).unwrap();
    let sol = run(p, 9, Budgets { steps: u64::MAX, backtracks: 1, restarts: 1000 }).unwrap();
    assert_eq!((sol.variants[0], sol.variants[35]), (4, 0), "two pins on a node keep what both allow");
    // pins too far apart for the slopes: refuted at the root
    let mut p = slopes(3, 1, 5);
    p.pin(0, &[0]).unwrap();
    p.pin(2, &[4]).unwrap();
    assert_eq!(run(p, 9, Budgets::default()).unwrap_err().kind, ConflictKind::Initial);
}

#[test]
fn counts_and_runs_give_the_same_answer_for_the_same_seed() {
    let make = counted_slopes;
    let whole = sliced(make(), 5, Budgets::default(), u64::MAX, false);
    assert_eq!(whole.0, Status::Solved, "{:?}", whole.2.as_ref().map(|c| c.kind));
    for slice in [1, 2, 7] {
        assert_eq!(sliced(make(), 5, Budgets::default(), slice, slice == 7), whole, "sliced by {slice}");
    }
    let p = make();
    assert!(p.props.iter().all(|c| c.holds(&whole.1.as_ref().unwrap().variants)));
    assert_ne!(sliced(make(), 6, Budgets::default(), u64::MAX, false).1, whole.1, "another seed, another answer");
}

#[test]
fn the_oracle_finds_what_it_should() {
    // a triangle of "differ" edges over two variants has no solution, over three it has six
    for (m, count) in [(2, 0), (3, 6)] {
        let edges = vec![(0, 1, 0), (1, 2, 0), (2, 0, 0)];
        let allow = vec![(0..m).map(|a| (0..m).map(|b| a != b).collect()).collect()];
        let inst = Instance { n: 3, dirs: 1, m, edges, allow, weights: vec![1; m as usize], pins: vec![], specs: vec![] };
        assert_eq!(inst.enumerate().len(), count);
        let r = run(inst.problem(), 1, Budgets::unlimited());
        assert_eq!(r.is_ok(), count > 0);
        if let Err(c) = r {
            assert_eq!(c.kind, ConflictKind::Contradiction);
            assert!(!c.decisions.is_empty() && c.decisions.len() <= 8 && c.node.is_some());
        }
    }
}

/// A w by h grid, four directions both ways, `m` heights that step at most 1 between cells.
fn slopes(w: u32, h: u32, m: u32) -> Problem {
    let mut g = Graph::builder(w * h, 4);
    for z in 0..h {
        for x in 0..w {
            let i = z * w + x;
            if x + 1 < w {
                g.edge(i, i + 1, 0).edge(i + 1, i, 1);
            }
            if z + 1 < h {
                g.edge(i, i + w, 2).edge(i + w, i, 3);
            }
        }
    }
    let mut c = Compat::builder(m, 4);
    for d in 0..4 {
        for a in 0..m {
            for b in a.saturating_sub(1)..(a + 2).min(m) {
                c.allow(d, a, b);
            }
        }
    }
    Problem::new(g.build().unwrap(), c.build().unwrap(), (1..=m).collect()).unwrap()
}

#[test]
fn the_same_seed_gives_the_same_output() {
    let a = run(slopes(24, 24, 6), 42, Budgets::default()).unwrap();
    let b = run(slopes(24, 24, 6), 42, Budgets::default()).unwrap();
    assert_eq!(a, b);
    let c = run(slopes(24, 24, 6), 43, Budgets::default()).unwrap();
    assert_ne!(a.variants, c.variants, "another seed, another answer");
    for slice in [1, 2, 7, 1000] {
        assert_eq!(sliced(slopes(24, 24, 6), 42, Budgets::default(), slice, false), (Status::Solved, Some(a.clone()), None, a.stats));
    }
    // pinned here so a change of the draws, the table or the pick shows (on every target)
    let fnv = a.variants.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &v| (h ^ v as u64).wrapping_mul(0x0000_0100_0000_01b3));
    assert_eq!((fnv, a.stats.decisions), (GOLDEN.0, GOLDEN.1), "the answer of seed 42 moved");
}

/// The answer's hash and decisions for `slopes(24, 24, 6)`, seed 42.
const GOLDEN: (u64, u64) = (9_100_760_494_398_964_143, 547);

/// 4 nodes all pairwise different over 3 variants: the edges see it only after decisions, so
/// every run backtracks to the end.
fn all_different() -> Problem {
    let mut g = Graph::builder(4, 1);
    let mut cb = Compat::builder(3, 1);
    for a in 0..4 {
        for b in (0..4).filter(|&b| b != a) {
            g.edge(a, b, 0);
            if a < 3 && b < 3 {
                cb.allow(0, a, b);
            }
        }
    }
    Problem::new(g.build().unwrap(), cb.build().unwrap(), vec![1, 1, 1]).unwrap()
}

/// Slopes on 12 by 12 whose low cells walk from corner to corner, 30 to 90 of them.
fn walkable_slopes() -> Problem {
    let mut p = slopes(12, 12, 5);
    let mut sockets = Sockets::new(vec![1, 0, 3, 2]);
    for v in 0..5 {
        sockets.open(v, &[0, 1, 2, 3]);
    }
    let c = Connected::new(p.graph(), (0..144).collect(), &[0, 1], sockets).anchors(&[0, 143]);
    p.with(Box::new(c)).unwrap();
    p.with(Box::new(Count::new((0..144).collect(), &[0, 1], 30, 90))).unwrap();
    p
}

/// Slopes on 12 by 12 with 10 to 20 peaks, short low runs along each row, a ring on the first.
fn counted_slopes() -> Problem {
    let mut p = slopes(12, 12, 5);
    p.with(Box::new(Count::new((0..144).collect(), &[4], 10, 20))).unwrap();
    for r in 0..12 {
        p.with(Box::new(MaxRun::line((0..12).map(|x| r * 12 + x).collect(), &[0, 1], 3))).unwrap();
    }
    p.with(Box::new(MaxRun::ring((0..12).collect(), &[2], 4))).unwrap();
    p
}

/// A random graph of `n` nodes and `edges` edges (both ways) coloured with 3 colours, no two
/// joined alike, weighted 1 to 3: near the threshold, so a search backtracks a lot (salt 1 of
/// 60 nodes solves after hundreds; salt 4 has no solution).
fn colouring(n: u32, edges: u32, salt: u64) -> Problem {
    let mut d = Dice::new(salt);
    let mut g = Graph::builder(n, 1);
    let mut seen = std::collections::BTreeSet::new();
    while seen.len() < edges as usize {
        let (a, b) = (d.below(n as u64) as u32, d.below(n as u64) as u32);
        if a != b && seen.insert((a.min(b), a.max(b))) {
            g.edge(a, b, 0).edge(b, a, 0);
        }
    }
    let mut cb = Compat::builder(3, 1);
    for a in 0..3 {
        for b in (0..3).filter(|&b| b != a) {
            cb.allow(0, a, b);
        }
    }
    Problem::new(g.build().unwrap(), cb.build().unwrap(), vec![1, 2, 3]).unwrap()
}

/// Whether the next step is a decision's: nothing queued, no propagator waiting, no failure.
fn quiet(s: &Solver) -> bool {
    s.core.queue.is_empty() && s.core.pending.iter().all(Vec::is_empty) && s.core.failed.is_none()
}

/// A solve one step at a time, each decision recorded in order (the one node a decision step
/// leaves with a single variant: seen from outside, so it holds however `pick` finds it),
/// until it ends or, at a quiet step, `until` decisions are made.
fn picks(s: &mut Solver, until: u64) -> Vec<(Node, Variant)> {
    let n = s.problem().graph().nodes();
    let mut out = vec![];
    while !(s.stats().decisions >= until && quiet(s)) {
        let before = s.stats().decisions;
        let sizes: Vec<u32> = (0..n).map(|x| s.size(x)).collect();
        let status = s.run(1);
        if s.stats().decisions > before {
            let decided: Vec<Node> = (0..n).filter(|&x| s.size(x) != sizes[x as usize]).collect();
            assert_eq!(decided.len(), 1, "a decision step changes one node, not {decided:?}");
            out.push((decided[0], bits::first_one(s.domain(decided[0])).unwrap()));
        }
        if status != Status::Paused {
            break;
        }
    }
    out
}

/// FNV-1a of a decision sequence, each node then its variant.
fn fnv_of(picks: &[(Node, Variant)]) -> u64 {
    picks.iter().flat_map(|&(x, v)| [x as u64, v as u64]).fold(0xcbf2_9ce4_8422_2325u64, |h, k| (h ^ k).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Undoes the store from outside the search, as a restart does (the one place a test does it
/// to a running solver: a pick structure kept beside the store must hear of it here too).
fn undo(s: &mut Solver, mark: usize) {
    s.core.undo_to(mark);
}

/// A pick-order case: its name, its problem, the seed and the budgets.
type PickCase = (&'static str, fn() -> Problem, u64, Budgets);

/// The pick order, pinned before `pick` stops scanning every node: each case's decisions in
/// order, their count and hash (`fnv_of`), so another way of finding the least `(entropy >>
/// 6, noise, index)` must pick the same node every time, through backtracks, restarts and an
/// undo from outside. A changed hash names the case; its first decisions are printed.
#[test]
fn the_pick_order_is_pinned() {
    let unlimited = Budgets::unlimited();
    let restarting = Budgets { steps: u64::MAX, backtracks: 1, restarts: 2 };
    let cases: [PickCase; 14] = [
        ("slopes 6x6 seed 1", || slopes(6, 6, 5), 1, Budgets::DEFAULT),
        ("slopes 6x6 seed 2", || slopes(6, 6, 5), 2, Budgets::DEFAULT),
        ("slopes 6x6 seed 3", || slopes(6, 6, 5), 3, Budgets::DEFAULT),
        ("slopes 24x24 seed 42", || slopes(24, 24, 6), 42, Budgets::DEFAULT),
        ("slopes 24x24 seed 43", || slopes(24, 24, 6), 43, Budgets::DEFAULT),
        ("slopes 32x32 seed 9", || slopes(32, 32, 8), 9, Budgets::DEFAULT),
        ("walkable slopes seed 5", walkable_slopes, 5, Budgets::DEFAULT),
        ("counted slopes seed 5", counted_slopes, 5, Budgets::DEFAULT),
        ("colouring 60 salt 1, backtracking", || colouring(60, 126, 1), 9, unlimited),
        ("colouring 60 salt 4, searched out", || colouring(60, 126, 4), 9, unlimited),
        ("all different, searched out", all_different, 3, unlimited),
        ("colouring 60 salt 7, restarting", || colouring(60, 126, 7), 9, restarting),
        ("colouring 40 salt 7, restarting", || colouring(40, 84, 7), 9, restarting),
        ("all different, restarting", all_different, 3, restarting),
    ];
    let mut got = vec![];
    for (name, make, seed, budgets) in cases {
        let mut s = Solver::new(make(), seed, budgets).unwrap();
        let p = picks(&mut s, u64::MAX);
        assert_ne!(s.run(1), Status::Paused, "{name}: ended");
        assert_eq!(p.len() as u64, s.stats().decisions, "{name}: every decision seen");
        got.push((name, p, s.stats()));
    }
    // the cases do what they're named for
    let stats = |name: &str| got.iter().find(|g| g.0 == name).unwrap().2;
    assert_eq!(stats("slopes 24x24 seed 42").decisions, GOLDEN.1, "the golden's solve");
    for name in ["colouring 60 salt 1, backtracking", "colouring 60 salt 4, searched out", "all different, searched out"] {
        assert!(stats(name).backtracks > 0 && stats(name).restarts == 0, "{name}: {:?}", stats(name));
    }
    for name in ["colouring 60 salt 7, restarting", "colouring 40 salt 7, restarting", "all different, restarting"] {
        assert!(stats(name).restarts > 0, "{name}: {:?}", stats(name));
    }
    // undone from outside at a quiet step, to a mark mid-search then to the root: the nodes
    // given back their choices are picked again (free slopes never backtrack, so the frames
    // past the mark are never popped)
    let mut s = Solver::new(slopes(16, 16, 5), 7, Budgets::DEFAULT).unwrap();
    let mut p = picks(&mut s, 40);
    let mark = s.core.store.mark();
    p.extend(picks(&mut s, 80));
    undo(&mut s, mark);
    s.audit().unwrap();
    p.extend(picks(&mut s, 120));
    let root = s.root_mark.unwrap();
    undo(&mut s, root);
    s.audit().unwrap();
    p.extend(picks(&mut s, u64::MAX));
    let sol = s.solution().unwrap_or_else(|| panic!("undone: {:?}", s.conflict().map(|c| c.kind)));
    let g = s.problem().graph();
    assert!((0..g.nodes()).all(|a| g.out(a).iter().all(|e| sol.variants[a as usize].abs_diff(sol.variants[e.to as usize]) <= 1)), "undone: not a solution");
    assert!(p.len() > 256 + 80, "undone: decided again ({})", p.len());
    let stats = s.stats();
    got.push(("slopes 16x16 seed 7, undone twice", p, stats));

    let wrong: Vec<String> = got
        .iter()
        .zip(PICK_ORDER)
        .filter(|((name, p, _), want)| (*name, p.len(), fnv_of(p)) != *want)
        .map(|((name, p, st), _)| format!("(\"{name}\", {}, {}), // {:?}, first {:?}", p.len(), fnv_of(p), st, &p[..p.len().min(8)]))
        .collect();
    assert_eq!(got.len(), PICK_ORDER.len());
    assert!(wrong.is_empty(), "the pick order moved:\n{}", wrong.join("\n"));
}

/// Each case's decisions and their hash, as the full scan picks them (backtracks: 291 and
/// 2,770 for the colourings searched, restarts: 2 and 1 for those restarting).
const PICK_ORDER: [(&str, usize, u64); 15] = [
    ("slopes 6x6 seed 1", 34, 5_811_427_374_152_251_767),
    ("slopes 6x6 seed 2", 34, 5_454_105_246_561_198_384),
    ("slopes 6x6 seed 3", 34, 2_492_840_761_885_540_583),
    ("slopes 24x24 seed 42", 547, 14_572_781_140_957_437_093),
    ("slopes 24x24 seed 43", 537, 4_175_052_000_328_949_473),
    ("slopes 32x32 seed 9", 916, 5_210_852_735_553_819_751),
    ("walkable slopes seed 5", 146, 8_785_068_060_487_746_169),
    ("counted slopes seed 5", 126, 14_956_388_790_730_421_507),
    ("colouring 60 salt 1, backtracking", 311, 4_930_095_164_581_402_416),
    ("colouring 60 salt 4, searched out", 2770, 14_755_583_351_656_098_093),
    ("all different, searched out", 5, 10_536_858_700_553_212_350),
    ("colouring 60 salt 7, restarting", 43, 17_765_966_845_510_970_829),
    ("colouring 40 salt 7, restarting", 19, 3_461_941_925_595_954_682),
    ("all different, restarting", 6, 14_429_558_677_323_462_599),
    ("slopes 16x16 seed 7, undone twice", 374, 6_811_531_233_501_994_108),
];

#[test]
fn failures_say_why() {
    // a pin leaving nothing: at the root
    let mut p = slopes(3, 1, 4);
    p.pin(1, &[0]).unwrap();
    p.pin(1, &[3]).unwrap();
    let c = run(p, 1, Budgets::unlimited()).unwrap_err();
    assert_eq!((c.kind, c.node, c.constraint, c.decisions.len()), (ConflictKind::Initial, Some(1), None, 0));
    // pins that step by 2 across a cell: the edges alone refute it, at the root
    let mut p = slopes(3, 1, 4);
    p.pin(0, &[0]).unwrap();
    p.pin(2, &[3]).unwrap();
    assert_eq!(run(p, 1, Budgets::unlimited()).unwrap_err().kind, ConflictKind::Initial);
    // out of steps: nothing proven
    let c = run(slopes(8, 8, 6), 1, Budgets { steps: 10, ..Budgets::default() }).unwrap_err();
    assert_eq!((c.kind, c.stats.steps, c.is_proof()), (ConflictKind::Budget(BudgetKind::Steps), 10, false));
    // a 2-colouring of a triangle: searched out, a proof, after restarts too
    let mut g = Graph::builder(3, 1);
    g.edge(0, 1, 0).edge(1, 2, 0).edge(2, 0, 0).edge(1, 0, 0).edge(2, 1, 0).edge(0, 2, 0);
    let mut cb = Compat::builder(2, 1);
    cb.allow(0, 0, 1).allow(0, 1, 0);
    let p = Problem::new(g.build().unwrap(), cb.build().unwrap(), vec![1, 1]).unwrap();
    let c = run(p, 1, Budgets::unlimited()).unwrap_err();
    assert!(c.is_proof(), "{:?}", c.kind);
}

#[test]
fn backtracking_restarts_then_gives_up() {
    let make = all_different;
    let c = run(make(), 3, Budgets { steps: u64::MAX, backtracks: 0, restarts: 2 }).unwrap_err();
    assert_eq!((c.kind, c.stats.restarts, c.is_proof()), (ConflictKind::Budget(BudgetKind::Backtracks), 2, false));
    assert_eq!(run(make(), 3, Budgets::unlimited()).unwrap_err().kind, ConflictKind::Contradiction);
}

/// The u128 reference of a node's sums and entropy.
fn reference(weights: &[u32], present: impl Iterator<Item = u32>) -> (u128, u128, u128) {
    let (mut s, mut t) = (0u128, 0u128);
    for v in present {
        let w = weights[v as usize] as u128;
        s += w;
        t += w * logtab::log2_q16(w as u64) as u128;
    }
    (s, t, logtab::log2_q16(s as u64) as u128 - t / s)
}

/// One node, no edges, these weights.
fn lone(weights: Vec<u32>) -> Solver {
    let m = weights.len() as u32;
    let p = Problem::new(Graph::builder(1, 1).build().unwrap(), Compat::builder(m, 1).build().unwrap(), weights).unwrap();
    Solver::new(p, 1, Budgets::unlimited()).unwrap()
}

/// A fall-back (`Problem::fall_back`) is drawn only when nothing else is left in the node's
/// domain, however heavy it is: a lone node never takes it while another variant is there.
#[test]
fn a_fall_back_is_drawn_only_when_nothing_else_is_left() {
    let problem = |pins: &[u32]| {
        let mut p = Problem::new(Graph::builder(1, 1).build().unwrap(), Compat::builder(3, 1).build().unwrap(), vec![MAX_VARIANT_WEIGHT, 1, 1]).unwrap();
        p.fall_back(&[0]).unwrap();
        if !pins.is_empty() {
            p.pin(0, pins).unwrap();
        }
        p
    };
    let laid = |pins: &[u32], seed: u64| solve(problem(pins), seed, Budgets::unlimited()).unwrap().unwrap().variants[0];
    let mut seen = [0; 3];
    for seed in 0..64 {
        seen[laid(&[], seed) as usize] += 1;
        assert_eq!(laid(&[0, 2], seed), 2, "seed {seed}");
        assert_eq!(laid(&[0], seed), 0, "seed {seed}");
    }
    assert_eq!(seen[0], 0);
    assert!(seen[1] > 0 && seen[2] > 0, "{seen:?}");
    assert_eq!(problem(&[]).fallbacks(), [0]);
    let mut p = problem(&[]);
    assert_eq!(p.fall_back(&[3]).err(), Some(BuildError::Variant(3)));
}

#[test]
fn entropy_sums_hold_at_the_limits() {
    // (1) 4,096 variants all at the most weight: S, T, H as in u128, H = 12 bits exactly
    let s = lone(vec![MAX_VARIANT_WEIGHT; 4096]);
    let (rs, rt, rh) = reference(s.problem().weights(), 0..4096);
    assert_eq!((s.sums(0).0 as u128, s.sums(0).1 as u128, s.entropy(0) as u128), (rs, rt, rh));
    assert_eq!((rs, s.entropy(0)), (225_482_342_400, 786_432));
    assert!(rs < 1 << 38 && rt < 1 << 59);
    // (3) 200 random weight vectors at 4,096 variants, then half their bits taken and undone
    let mut d = Dice::new(99);
    for k in 0..200 {
        let weights: Vec<u32> = (0..4096)
            .map(|_| match k % 4 {
                0 => 1,
                1 => MAX_VARIANT_WEIGHT,
                2 => if d.below(2) == 0 { 1 } else { MAX_VARIANT_WEIGHT },
                _ => 1 + d.below(MAX_VARIANT_WEIGHT as u64) as u32,
            })
            .collect();
        let mut s = lone(weights);
        let (rs, rt, rh) = reference(s.problem().weights(), 0..4096);
        assert_eq!((s.sums(0).0 as u128, s.sums(0).1 as u128, s.entropy(0) as u128), (rs, rt, rh), "vector {k}");
        let gone: Vec<u32> = (0..4096).filter(|_| d.below(2) == 0).collect();
        let mark = s.core.store.mark();
        let Solver { core, problem, .. } = &mut s;
        core.cut(problem, 0, &bits::mask(4096, &gone), false).unwrap();
        s.audit().unwrap();
        let (rs, rt, rh) = reference(s.problem().weights(), bits::ones(s.domain(0)).collect::<Vec<_>>().into_iter());
        assert_eq!((s.sums(0).0 as u128, s.sums(0).1 as u128, s.entropy(0) as u128), (rs, rt, rh), "vector {k} halved");
        s.core.undo_to(mark);
        s.audit().unwrap();
        assert_eq!(s.size(0), 4096);
    }
}

#[test]
fn four_thousand_nodes_of_four_thousand_variants_solve() {
    // (2) every pick and update at the limit
    let weights: Vec<u32> = (0..4096).map(|v| MAX_VARIANT_WEIGHT - v % 7).collect();
    let p = Problem::new(Graph::builder(4096, 1).build().unwrap(), Compat::builder(4096, 1).build().unwrap(), weights).unwrap();
    let mut s = Solver::new(p, 7, Budgets::unlimited()).unwrap();
    assert_eq!(s.run(u64::MAX), Status::Solved);
    let sol = s.solution().unwrap();
    assert_eq!((sol.variants.len(), sol.stats.decisions, sol.stats.backtracks), (4096, 4096, 0));
    assert!(sol.variants.iter().any(|&v| v != sol.variants[0]), "the draws spread");
    s.audit().unwrap();
}

#[test]
fn taking_and_giving_back_every_bit_keeps_the_sums() {
    // (4) across three words
    let mut s = lone((1..=130).map(|v| v * 1000).collect());
    let mut marks = vec![];
    for v in 0..129 {
        marks.push(s.core.store.mark());
        let Solver { core, problem, .. } = &mut s;
        assert_eq!(core.cut(problem, 0, &bits::mask(130, &[v]), false), Ok(true));
        s.audit().unwrap();
        assert_eq!(s.size(0), 129 - v);
    }
    let Solver { core, problem, .. } = &mut s;
    assert_eq!(core.cut(problem, 0, &bits::mask(130, &[129]), false), Err(Fail { node: Some(0) }), "the last one empties it");
    for m in marks.into_iter().rev() {
        s.core.undo_to(m);
        s.audit().unwrap();
    }
    assert_eq!(s.size(0), 130);
}

#[test]
fn problems_out_of_bounds_are_refused() {
    // (5)
    let g = || Graph::builder(2, 1).build().unwrap();
    let c = || Compat::builder(3, 1).build().unwrap();
    assert_eq!(Problem::new(g(), c(), vec![1, 0, 1]).err(), Some(BuildError::Weight(1)));
    assert_eq!(Problem::new(g(), c(), vec![1, 1, MAX_VARIANT_WEIGHT + 1]).err(), Some(BuildError::Weight(2)));
    assert!(Problem::new(g(), c(), vec![1, 1, MAX_VARIANT_WEIGHT]).is_ok());
    assert_eq!(Problem::new(g(), c(), vec![1, 1]).err(), Some(BuildError::Weights(2)));
    assert_eq!(Compat::builder(4097, 1).build(), Err(BuildError::Variants(4097)));
    assert!(Compat::builder(4096, 1).build().is_ok());
    assert_eq!(Problem::new(Graph::builder(2, 2).build().unwrap(), c(), vec![1; 3]).err(), Some(BuildError::Dir(1)));
    let mut p = Problem::new(g(), c(), vec![1; 3]).unwrap();
    assert_eq!(p.pin(2, &[0]), Err(BuildError::Node(2)));
    assert_eq!(p.pin(0, &[3]), Err(BuildError::Variant(3)));
    assert_eq!(p.pin_mask(0, &[1, 1]), Err(BuildError::Words(2)));
}

/// Every file of the module whose code makes decisions, read at compile time.
const DECISION_PATH: [(&str, &str); 14] = [
    ("bits.rs", include_str!("bits.rs")),
    ("compat.rs", include_str!("compat.rs")),
    ("connected.rs", include_str!("connected.rs")),
    ("count.rs", include_str!("count.rs")),
    ("dice.rs", include_str!("dice.rs")),
    ("graph.rs", include_str!("graph.rs")),
    ("local.rs", include_str!("local.rs")),
    ("logtab.rs", include_str!("logtab.rs")),
    ("maxrun.rs", include_str!("maxrun.rs")),
    ("mod.rs", include_str!("mod.rs")),
    ("propagator.rs", include_str!("propagator.rs")),
    ("solver.rs", include_str!("solver.rs")),
    ("store.rs", include_str!("store.rs")),
    ("summary.rs", include_str!("summary.rs")),
];

/// Test code only, never deciding anything.
const TEST_ONLY: [&str; 3] = ["ac4.rs", "oracle.rs", "tests.rs"];

const BANNED: [&str; 15] = ["f32", "f64", "HashMap", "HashSet", "Instant", "SystemTime", "std::time", "std::thread", "std::env", "rand::", ".ln(", ".log2(", ".sqrt(", ".powf(", ".exp("];

/// A file's code before its tests, comments left out.
fn code(src: &str) -> String {
    let src = src.split("#[cfg(test)]").next().unwrap();
    src.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n")
}

fn banned_in(src: &str) -> Vec<&'static str> {
    let c = code(src);
    BANNED.iter().copied().filter(|b| c.contains(b)).collect()
}

#[test]
fn no_float_hash_map_or_clock_decides_anything() {
    for (name, src) in DECISION_PATH {
        assert_eq!(banned_in(src), Vec::<&str>::new(), "{name}");
    }
    // the grep sees what it should
    assert_eq!(banned_in("let x: f64 = y.sqrt(); // f32\n"), vec!["f64", ".sqrt("]);
    assert!(banned_in("// HashMap\nlet a = 1;\n#[cfg(test)]\nuse std::env;").is_empty());
}

#[test]
fn no_file_of_the_module_dodges_the_grep() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/wfc");
    let mut files: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    files.sort();
    for f in &files {
        assert!(DECISION_PATH.iter().any(|(n, _)| n == f) || TEST_ONLY.contains(&f.as_str()), "{f} is in neither list");
    }
}

