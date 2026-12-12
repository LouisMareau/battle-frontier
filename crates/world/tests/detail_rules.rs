//! The auto-detail layer's piece rules (`world::detail_rules`, design note
//! `docs/research/auto-detail.md`, acceptance 15 to 18): a piece stands only where its slot
//! kind, style and needs match, `none` always may, and the solver's answers on small groups
//! are exactly the assignments a naive reading of the rules allows (brute force); `not_next_to`
//! across ties and along lines, `max_run` and `count`; the same seed the same pieces; a window
//! solved again leaves the rest as it was.

use std::collections::BTreeSet;
use std::path::Path;

use content::{Content, DetailCount, Faces, Map, Module, ModuleLayer, Space};
use world::auto_detail::{self, Slot, SlotKind};
use world::detail_rules::{group, Group, Rules, NONE};
use world::wfc::local::{hops, resolve, Growth, LayerSeed};
use world::wfc::{Budgets, Dice, Variant};
use world::WorldMap;

fn piece(id: &str, slot: &str, style: &str, needs: &[&str], sockets: &[(&str, &str)], weight: u32) -> Module {
    Module {
        id: id.into(),
        layer: ModuleLayer::Detail,
        slot: slot.into(),
        mesh: format!("models/{id}.glb"),
        weight,
        style: style.into(),
        needs: needs.iter().map(|s| s.to_string()).collect(),
        sockets: Faces(sockets.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
        ..Default::default()
    }
}

fn slot(kind: SlotKind, at: [i32; 2], style: &str, tags: &[&str]) -> Slot {
    let tags: BTreeSet<String> = tags.iter().map(|t| t.to_string()).collect();
    Slot { kind, at, slab: 0, dir: 0, source: "test".into(), style: style.into(), tags: tags.into_iter().collect() }
}

/// The edge slot between two grid points next to each other, the vertex slot of a point.
fn edge(a: (i32, i32), b: (i32, i32), style: &str, tags: &[&str]) -> Slot {
    slot(SlotKind::Edge, [a.0 + b.0, a.1 + b.1], style, tags)
}

fn vertex(p: (i32, i32), style: &str, tags: &[&str]) -> Slot {
    slot(SlotKind::Vertex, [2 * p.0, 2 * p.1], style, tags)
}

fn content() -> Content {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut content = Content::default();
    for (path, value) in content::disk::read_space(&root.join(Space::Content.dir())).unwrap() {
        content.add(Space::Content, &path, value).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    content.sort();
    content
}

#[test]
fn a_piece_stands_only_where_its_tags_match() {
    let cliff = piece("cliff_rail", "edge", "", &["cliff_top"], &[("start", "rail|none"), ("end", "rail|none")], 1);
    let iron = piece("iron_span", "edge", "iron", &["hole_edge"], &[("start", "rail"), ("end", "rail")], 1);
    let post = piece("iron_post", "vertex", "iron", &[], &[("join", "rail")], 1);
    let rules = Rules::new([&cliff, &iron, &post]);
    let v = |id: &str| rules.index_of(id, 0).unwrap();
    let names = |s: &Slot| rules.domain(s).iter().map(|&x| rules.key(x).map_or("none", |k| k.0)).collect::<Vec<_>>();
    assert_eq!(names(&edge((0, 0), (1, 0), "", &["cliff_top"])), ["none", "cliff_rail"]);
    assert_eq!(names(&edge((0, 0), (1, 0), "", &["block_top", "cliff_top"])), ["none", "cliff_rail"], "more tags than it needs");
    assert_eq!(names(&edge((0, 0), (1, 0), "", &["hole_edge"])), ["none"], "a hole's edge is no cliff top");
    assert_eq!(names(&edge((0, 0), (1, 0), "iron", &["cliff_top"])), ["none"], "another style");
    assert_eq!(names(&edge((0, 0), (1, 0), "iron", &["hole_edge"])), ["none", "iron_span"]);
    assert_eq!(names(&vertex((0, 0), "iron", &["corner"])), ["none", "iron_post"], "no needs: every slot of its kind and style");
    assert_eq!(names(&slot(SlotKind::Cell, [1, 1], "iron", &["hole_edge"])), ["none"], "another kind");
    // on every slot of the committed maps and the fixture house: the cliff piece exactly where
    // an unstyled edge is a cliff top, never on a hole's edge; none everywhere
    let content = content();
    let mut maps: Vec<WorldMap> = content.maps.iter().map(WorldMap::from_record).collect();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps/railed_house.json");
    maps.push(WorldMap::from_record(&serde_json::from_str::<Map>(&std::fs::read_to_string(&path).unwrap()).unwrap()));
    let mut holes = 0;
    for map in &maps {
        for s in auto_detail::slots(map, &content) {
            let d = rules.domain(&s);
            assert_eq!(d[0], NONE, "{s:?}");
            let want = s.kind == SlotKind::Edge && s.style.is_empty() && s.has("cliff_top");
            assert_eq!(d.contains(&v("cliff_rail")), want, "{s:?}");
            if s.has("hole_edge") {
                holes += 1;
                assert!(!d.contains(&v("cliff_rail")));
            }
        }
    }
    assert!(holes > 0, "the maps have hole edges");
}

/// A random small group: up to five slots of one of a few shapes, up to three pieces.
struct Case {
    modules: Vec<Module>,
    slots: Vec<Slot>,
    required: Vec<bool>,
}

/// A shape's edges (between grid points) and the points with a vertex slot.
type Shape = (Vec<((i32, i32), (i32, i32))>, Vec<(i32, i32)>);

fn random_case(dice: &mut Dice) -> Case {
    let mut pick = |n: u64| dice.below(n) as usize;
    let tags = ["t", "u"];
    let words = ["a", "b", "none"];
    let style = if pick(4) == 0 { "s" } else { "" };
    let tagged = |pick: &mut dyn FnMut(u64) -> usize| -> Vec<&'static str> { tags.iter().copied().filter(|_| pick(2) == 0).collect() };
    let shape = pick(5);
    let mut slots = vec![];
    let (edges, points): Shape = match shape {
        0 => (vec![((0, 0), (1, 0))], vec![(0, 0), (1, 0)]),
        1 => (vec![((0, 0), (1, 0)), ((1, 0), (2, 0))], vec![(1, 0)]),
        2 => (vec![((0, 0), (1, 0)), ((1, 0), (1, 1))], vec![(1, 0)]),
        3 => (vec![((0, 0), (1, 0)), ((1, 0), (2, 0)), ((2, 0), (3, 0))], vec![]),
        _ => (vec![((0, 0), (1, 0))], vec![(1, 0)]),
    };
    for (a, b) in edges {
        let t = tagged(&mut pick);
        slots.push(edge(a, b, style, &t));
    }
    for p in points {
        let t = tagged(&mut pick);
        slots.push(vertex(p, style, &t));
    }
    if shape == 4 {
        let t = tagged(&mut pick);
        slots.push(slot(SlotKind::Cell, [1, 1], style, &t));
    }
    let ids = ["p0", "p1", "p2"];
    let n = 1 + pick(3);
    let mut modules = vec![];
    for id in &ids[..n] {
        let kind = ["edge", "edge", "vertex", "cell"][pick(4)];
        let set = |pick: &mut dyn FnMut(u64) -> usize| -> String {
            let mut w: Vec<&str> = words.iter().copied().filter(|_| pick(2) == 0).collect();
            if w.is_empty() {
                w.push(words[pick(3)]);
            }
            w.join("|")
        };
        let sockets: Vec<(&str, String)> = match kind {
            "edge" => vec![("start", set(&mut pick)), ("end", set(&mut pick))],
            "vertex" => vec![("join", set(&mut pick))],
            _ => vec![],
        };
        let sockets: Vec<(&str, &str)> = sockets.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let needs = tagged(&mut pick);
        let mut m = piece(id, kind, if pick(5) == 0 { "x" } else { style }, &needs, &sockets, 1 + pick(3) as u32);
        if pick(3) == 0 {
            m.not_next_to = vec![ids[pick(n as u64)].to_string()].into_iter().filter(|o| o != id).collect();
        }
        if kind == "edge" && pick(3) == 0 {
            m.max_run = 1 + pick(2) as u32;
        }
        if pick(4) == 0 {
            let min = (pick(2) == 0).then(|| pick(2) as u32);
            let max = (pick(2) == 0).then(|| (pick(3) as u32).max(min.unwrap_or(0)));
            m.count = Some(DetailCount { min, max, scope: "group".into() });
        }
        assert!(m.problems(&|i| ids.contains(&i)).is_empty(), "{:?}", m.problems(&|i| ids.contains(&i)));
        modules.push(m);
    }
    let required = slots.iter().map(|_| pick(4) == 0).collect();
    Case { modules, slots, required }
}

/// The rules read naively, from the modules and the slots' geometry, never from the solver's
/// tables: is this choice (a piece and its turn, or none, per slot) allowed?
fn allowed(case: &Case, pick: &[Option<(usize, u8)>]) -> bool {
    let kind = |s: &Slot| match s.kind {
        SlotKind::Edge => "edge",
        SlotKind::Vertex => "vertex",
        SlotKind::Cell => "cell",
        SlotKind::Face => "face",
    };
    let fits = |m: &Module, s: &Slot| m.slot == kind(s) && m.style == s.style && m.needs.iter().all(|n| s.tags.contains(n));
    let words = |p: Option<(usize, u8)>, face: &str| -> BTreeSet<String> {
        let Some((m, turn)) = p else { return BTreeSet::from(["none".to_string()]) };
        let face = match (face, turn) {
            ("start", 2) => "end",
            ("end", 2) => "start",
            (f, _) => f,
        };
        case.modules[m].sockets.get(face).map(|s| s.split('|').map(String::from).collect()).unwrap_or_default()
    };
    let apart = |a: Option<(usize, u8)>, b: Option<(usize, u8)>| match (a, b) {
        (Some((x, _)), Some((y, _))) => case.modules[x].not_next_to.contains(&case.modules[y].id) || case.modules[y].not_next_to.contains(&case.modules[x].id),
        _ => false,
    };
    // the slots some piece fits; the others are no part of it
    let live: Vec<bool> = case.slots.iter().map(|s| case.modules.iter().any(|m| fits(m, s))).collect();
    for (i, s) in case.slots.iter().enumerate() {
        match pick[i] {
            None if live[i] && case.required[i] => return false,
            Some((m, turn)) => {
                let edge_ends_differ = case.modules[m].sockets.get("start").map(|s| s.split('|').collect::<BTreeSet<_>>()) != case.modules[m].sockets.get("end").map(|s| s.split('|').collect::<BTreeSet<_>>());
                if !fits(&case.modules[m], s) || (turn == 2 && !(case.modules[m].slot == "edge" && edge_ends_differ)) {
                    return false;
                }
            }
            None => {}
        }
    }
    let ends = |s: &Slot| auto_detail::ends(s.at);
    let edges: Vec<usize> = (0..case.slots.len()).filter(|&i| live[i] && case.slots[i].kind == SlotKind::Edge).collect();
    for &e in &edges {
        let (a, b) = ends(&case.slots[e]);
        for (v, s) in case.slots.iter().enumerate().filter(|(v, s)| live[*v] && s.kind == SlotKind::Vertex) {
            let p = (s.at[0] / 2, s.at[1] / 2);
            for (end, q) in [("start", a), ("end", b)] {
                if p == q && (words(pick[e], end).is_disjoint(&words(pick[v], "join")) || apart(pick[e], pick[v])) {
                    return false;
                }
            }
        }
        // along a straight line through a point
        for &f in &edges {
            let (c, d) = ends(&case.slots[f]);
            if b == c && (a.0 == d.0 || a.1 == d.1) && apart(pick[e], pick[f]) {
                return false;
            }
        }
    }
    // runs: edges following on through a point exactly two of them share
    let degree = |p: (i32, i32)| edges.iter().filter(|&&e| ends(&case.slots[e]).0 == p || ends(&case.slots[e]).1 == p).count();
    let joined = |e: usize, f: usize| {
        let ((a, b), (c, d)) = (ends(&case.slots[e]), ends(&case.slots[f]));
        e != f && [a, b].iter().any(|p| (*p == c || *p == d) && degree(*p) == 2)
    };
    for (mi, m) in case.modules.iter().enumerate() {
        let mine: Vec<usize> = (0..case.slots.len()).filter(|&i| live[i] && pick[i].is_some_and(|(x, _)| x == mi)).collect();
        if m.max_run > 0 {
            // the longest path through joined edges of this piece (at most three edges)
            let mut longest = usize::from(!mine.is_empty());
            for &x in &mine {
                for &y in mine.iter().filter(|&&y| joined(x, y)) {
                    longest = longest.max(2);
                    if mine.iter().any(|&z| z != x && joined(y, z)) {
                        longest = 3;
                    }
                }
            }
            if longest > m.max_run as usize {
                return false;
            }
        }
        if let Some(c) = &m.count {
            let n = mine.len() as u32;
            if n < c.min.unwrap_or(0) || n > c.max.unwrap_or(u32::MAX) {
                return false;
            }
        }
    }
    true
}

/// Every choice per slot: none or a piece in a turn, for each slot.
fn every_choice(case: &Case) -> Vec<Vec<Option<(usize, u8)>>> {
    let options: Vec<Option<(usize, u8)>> = std::iter::once(None).chain((0..case.modules.len()).flat_map(|m| [Some((m, 0)), Some((m, 2))])).collect();
    let mut out: Vec<Vec<Option<(usize, u8)>>> = vec![vec![]];
    for _ in &case.slots {
        out = out.into_iter().flat_map(|c| options.iter().map(move |o| [c.clone(), vec![*o]].concat())).collect();
    }
    out
}

fn build(case: &Case) -> (Rules, Group) {
    let rules = Rules::new(&case.modules);
    let required = |s: &Slot| case.required[case.slots.iter().position(|x| x == s).unwrap()];
    let g = group(&rules, &case.slots, &required).unwrap();
    (rules, g)
}

/// The solver's answer as a choice per slot of the case (none for a slot left out).
fn as_choice(case: &Case, rules: &Rules, g: &Group, variants: &[Variant]) -> Vec<Option<(usize, u8)>> {
    case.slots
        .iter()
        .map(|s| {
            let i = g.slots.iter().position(|x| x == s)?;
            let (id, turn) = rules.key(variants[i])?;
            Some((case.modules.iter().position(|m| m.id == id).unwrap(), turn))
        })
        .collect()
}

#[test]
fn small_groups_solve_exactly_as_the_rules_allow() {
    let mut dice = Dice::new(0x00de_7a11);
    let (mut solved, mut refused) = (0, 0);
    for k in 0..600 {
        let case = random_case(&mut dice);
        let allowed_all: Vec<Vec<Option<(usize, u8)>>> = every_choice(&case).into_iter().filter(|c| allowed(&case, c)).collect();
        let (rules, g) = build(&case);
        match g.solve(k, Budgets::unlimited()).unwrap() {
            Ok(v) => {
                let choice = as_choice(&case, &rules, &g, &v);
                assert!(allowed_all.contains(&choice), "case {k}: the solver laid {choice:?}, which the rules refuse\n{:?}\n{:?}", case.modules, case.slots);
                solved += 1;
            }
            Err(c) => {
                assert!(c.is_proof());
                assert!(allowed_all.is_empty(), "case {k}: the solver found nothing, the rules allow {:?}\n{:?}\n{:?}", allowed_all[0], case.modules, case.slots);
                refused += 1;
            }
        }
        // none is always there: with nothing required, leaving every slot empty is allowed
        // unless a count asks for a piece
        let free = Case { required: vec![false; case.slots.len()], ..case };
        let no_min = free.modules.iter().all(|m| m.count.as_ref().is_none_or(|c| c.min.unwrap_or(0) == 0));
        if no_min {
            assert!(allowed(&free, &vec![None; free.slots.len()]));
            assert!(build(&free).1.solve(k, Budgets::unlimited()).unwrap().is_ok(), "case {k}");
        }
    }
    assert!(solved > 100 && refused > 10, "both kinds of case: {solved} solved, {refused} refused");
}

/// A line of `n` edges along x from the origin, with the vertices between them.
fn line(n: i32, style: &str) -> Vec<Slot> {
    let mut out: Vec<Slot> = (0..n).map(|x| edge((x, 0), (x + 1, 0), style, &["hole_edge"])).collect();
    out.extend((0..=n).map(|x| vertex((x, 0), style, &[if x == 0 || x == n { "end" } else { "line" }])));
    out
}

#[test]
fn not_next_to_holds_across_ties_and_along_lines() {
    let ring = piece("ring", "edge", "", &[], &[("start", "rail"), ("end", "rail")], 50);
    let plain = piece("plain", "edge", "", &[], &[("start", "rail"), ("end", "rail")], 1);
    let post = piece("post", "vertex", "", &[], &[("join", "rail|none")], 1);
    let mut lonely = ring.clone();
    lonely.not_next_to = vec!["ring".into()];
    // without a not_next_to naming an edge piece, no along edges
    let slots = line(8, "");
    let rules = Rules::new([&ring, &plain, &post]);
    let g = group(&rules, &slots, &|_| true).unwrap();
    let along = |g: &Group| (0..g.whole.graph.nodes()).map(|x| g.whole.graph.out(x).iter().filter(|e| e.dir >= 4).count()).sum::<usize>();
    assert_eq!(along(&g), 0);
    // a ring never beside a ring along the line, though it weighs fifty plains
    let rules = Rules::new([&lonely, &plain, &post]);
    let g = group(&rules, &slots, &|s| s.kind == SlotKind::Edge).unwrap();
    assert_eq!(along(&g), 2 * 7, "each point between two edges, both ways");
    for seed in 0..30 {
        let v = g.solve(seed, Budgets::DEFAULT).unwrap().unwrap();
        let laid: Vec<&str> = g.pieces(&rules, &v).iter().filter(|p| p.0.kind == SlotKind::Edge).map(|p| p.1).collect();
        assert_eq!(laid.len(), 8);
        assert!(laid.windows(2).all(|w| w != ["ring", "ring"]), "seed {seed}: {laid:?}");
        assert!(laid.contains(&"ring"));
    }
    // across a tie: a post that is never beside a ring leaves the ring's ends to none (a ring
    // here may end free)
    let free_ring = piece("ring", "edge", "", &[], &[("start", "rail|none"), ("end", "rail|none")], 50);
    let mut shy = post.clone();
    shy.not_next_to = vec!["ring".into()];
    let rules = Rules::new([&free_ring, &plain, &shy]);
    let g = group(&rules, &line(3, ""), &|s| s.kind == SlotKind::Edge).unwrap();
    let mut rings = 0;
    for seed in 0..30 {
        let v = g.solve(seed, Budgets::DEFAULT).unwrap().unwrap();
        let pieces = g.pieces(&rules, &v);
        for (s, id, _) in pieces.iter().filter(|p| p.1 == "ring") {
            rings += 1;
            let (a, b) = auto_detail::ends(s.at);
            for p in [a, b] {
                assert!(!pieces.iter().any(|q| q.1 == "post" && q.0.at == [2 * p.0, 2 * p.1]), "seed {seed}: a {id} beside a post");
            }
        }
    }
    assert!(rings > 0);
}

#[test]
fn max_run_and_count_hold_along_runs() {
    let heavy = piece("heavy", "edge", "", &[], &[("start", "rail"), ("end", "rail")], 100);
    let light = piece("light", "edge", "", &[], &[("start", "rail"), ("end", "rail")], 1);
    let post = piece("post", "vertex", "", &[], &[("join", "rail|none")], 1);
    let run2 = Module { max_run: 2, ..heavy.clone() };
    // a line of ten, then a ring of eight: the line one run, the ring one closed run
    let mut slots = line(10, "");
    let square: [(i32, i32); 4] = [(20, 0), (22, 0), (22, 2), (20, 2)];
    for k in 0..4 {
        let (a, b) = (square[k], square[(k + 1) % 4]);
        let step = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        for i in 0..2 {
            let p = (a.0 + step.0 * i, a.1 + step.1 * i);
            slots.push(edge(p, (p.0 + step.0, p.1 + step.1), "", &[]));
        }
    }
    let rules = Rules::new([&run2, &light, &post]);
    let g = group(&rules, &slots, &|s| s.kind == SlotKind::Edge).unwrap();
    assert_eq!(g.runs.iter().map(|(c, ring)| (c.len(), *ring)).collect::<Vec<_>>(), [(10, false), (8, true)]);
    let longest = |laid: &[bool], ring: bool| {
        let n = laid.len();
        let mut best = 0;
        for s in 0..n {
            let len = (0..n).take_while(|&i| (ring || s + i < n) && laid[(s + i) % n]).count();
            best = best.max(len);
        }
        best
    };
    for seed in 0..30 {
        let v = g.solve(seed, Budgets::DEFAULT).unwrap().unwrap();
        for (chain, ring) in &g.runs {
            let laid: Vec<bool> = chain.iter().map(|&x| rules.key(v[x as usize]).unwrap().0 == "heavy").collect();
            assert!(longest(&laid, *ring) <= 2, "seed {seed}: {laid:?}");
            assert!(laid.iter().filter(|&&h| h).count() >= 3, "heavy where it may be: {laid:?}");
        }
    }
    // a count over the group, and over each run
    for (scope, most, runs) in [("group", 3, false), ("run", 2, true)] {
        let counted = Module { count: Some(DetailCount { min: Some(1), max: Some(most), scope: scope.into() }), ..heavy.clone() };
        let rules = Rules::new([&counted, &light, &post]);
        let g = group(&rules, &slots, &|s| s.kind == SlotKind::Edge).unwrap();
        for seed in 0..20 {
            let v = g.solve(seed, Budgets::DEFAULT).unwrap().unwrap();
            let heavy_in = |nodes: &[u32]| nodes.iter().filter(|&&x| rules.key(v[x as usize]).unwrap().0 == "heavy").count() as u32;
            if runs {
                for (chain, _) in &g.runs {
                    assert!((1..=most).contains(&heavy_in(chain)), "{scope} seed {seed}");
                }
            } else {
                let all: Vec<u32> = (0..g.slots.len() as u32).collect();
                assert!((1..=most).contains(&heavy_in(&all)), "{scope} seed {seed}");
            }
        }
    }
    // a minimum no slot can hold is refused, with proof
    let too_many = Module { count: Some(DetailCount { min: Some(19), max: None, scope: "group".into() }), ..heavy };
    let rules = Rules::new([&too_many, &light, &post]);
    let g = group(&rules, &slots, &|_| false).unwrap();
    assert!(g.solve(1, Budgets::unlimited()).unwrap().unwrap_err().is_proof());
}

fn railing() -> (Rules, Vec<Slot>) {
    let plain = piece("plain", "edge", "wood", &["hole_edge"], &[("start", "rail"), ("end", "rail")], 2);
    let panel = piece("panel", "edge", "wood", &["hole_edge"], &[("start", "post"), ("end", "rail")], 2);
    let post = piece("post", "vertex", "wood", &[], &[("join", "rail|post")], 1);
    let joint = piece("joint", "vertex", "wood", &["line"], &[("join", "rail")], 3);
    (Rules::new([&plain, &panel, &post, &joint]), line(24, "wood"))
}

#[test]
fn the_same_seed_lays_the_same_pieces() {
    let (rules, slots) = railing();
    let g = group(&rules, &slots, &|_| true).unwrap();
    let one = g.solve(7, Budgets::DEFAULT).unwrap().unwrap();
    for _ in 0..3 {
        assert_eq!(g.solve(7, Budgets::DEFAULT).unwrap().unwrap(), one);
        // built again, from the slots in another order
        let mut turned = slots.clone();
        turned.reverse();
        assert_eq!(group(&rules, &turned, &|_| true).unwrap().solve(7, Budgets::DEFAULT).unwrap().unwrap(), one);
    }
    assert!((0..20).any(|s| g.solve(s, Budgets::DEFAULT).unwrap().unwrap() != one), "another seed lays otherwise");
    // the panel turns round to put its post end against a post
    let all: Vec<(String, u8)> = (0..20).flat_map(|s| g.pieces(&rules, &g.solve(s, Budgets::DEFAULT).unwrap().unwrap()).into_iter().map(|p| (p.1.to_string(), p.2)).collect::<Vec<_>>()).collect();
    for want in [("panel", 0), ("panel", 2), ("joint", 0), ("post", 0), ("plain", 0)] {
        assert!(all.iter().any(|p| (p.0.as_str(), p.1) == want), "{want:?} somewhere");
    }
    assert!(!all.iter().any(|p| (p.0.as_str(), p.1) == ("plain", 2)), "a plain span is the same either way: one variant");
}

#[test]
fn a_window_solved_again_leaves_the_rest_as_it_was() {
    let (rules, slots) = railing();
    let g = group(&rules, &slots, &|_| true).unwrap();
    let baked = g.solve(3, Budgets::DEFAULT).unwrap().unwrap();
    let edit = [g.slots.iter().position(|s| s.kind == SlotKind::Edge && s.at == [21, 0]).unwrap() as u32];
    let dilate = |from: &[u32], r: u32| hops(&g.whole.graph, from, r);
    let mut changed = false;
    for layer in 0..10 {
        let patch = resolve(&g.whole, &baked, &edit, LayerSeed { layer, version: 1 }, &Growth::default(), &dilate).unwrap().unwrap();
        assert!(patch.inside.len() < g.slots.len(), "a window, not the whole line");
        let mut after = baked.clone();
        patch.apply(&mut after);
        for x in 0..after.len() as u32 {
            if !patch.inside.contains(&x) {
                assert_eq!(after[x as usize], baked[x as usize], "node {x} outside the window");
            }
        }
        // what's laid still holds: each span's ends meet their posts
        for (x, s) in g.slots.iter().enumerate().filter(|(_, s)| s.kind == SlotKind::Edge) {
            let (a, b) = auto_detail::ends(s.at);
            for (end, p) in [(0, a), (1, b)] {
                let v = g.slots.iter().position(|q| q.kind == SlotKind::Vertex && q.at == [2 * p.0, 2 * p.1]).unwrap();
                assert!(rules.meet(after[x], end, after[v]), "{s:?}");
            }
        }
        changed |= after != baked;
    }
    assert!(changed, "some window seed lays it otherwise");
}
