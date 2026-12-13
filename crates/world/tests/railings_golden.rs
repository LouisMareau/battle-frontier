//! The railings of every committed map (`content/data/maps`, the game's own records only) and
//! of the fixture house (`tests/fixtures/maps/railed_house.json`), put together afresh on each
//! floor of each building, pinned in `tests/fixtures/railings_golden.json`: each piece's prop,
//! foot and turn, from the floor's own seed (`bake::railing_seed`) and from a few fixed ones.
//! Railings are the auto-detail layer's first pass: each span an edge slot, put together on
//! that layer by `railings::one_style`. Any change to the layer or to that entry must give
//! exactly these: only `solve` below names it.
//! `RAILINGS_GOLDEN_WRITE=1` writes the fixture from what's put together now (to pin it once,
//! never to make a change pass).

use std::path::{Path, PathBuf};

use content::{Building, Content, Map, Space};
use serde_json::{json, Value};
use world::{bake, railings};

/// The base seeds pinned besides each floor's own.
const SEEDS: [u64; 3] = [0, 1, 0x5eed];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/railings_golden.json")
}

/// The game's own records (never the local `temporary/`, whose props differ from one machine
/// to another).
fn content() -> Content {
    let mut content = Content::default();
    for (path, value) in content::disk::read_space(&root().join(Space::Content.dir())).unwrap() {
        content.add(Space::Content, &path, value).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    content.sort();
    content
}

/// Every map pinned: the committed ones by id, then the fixture house.
fn maps(content: &Content) -> Vec<(String, Map)> {
    let mut out: Vec<(String, Map)> = content.maps.iter().map(|m| (m.id.clone(), m.clone())).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps/railed_house.json");
    let house: Map = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    out.push(("fixture/railed_house".into(), house));
    out
}

/// One floor's railing put together afresh from base seed `seed`, each style from its own
/// (`railings::style_seed`): the pieces as lines, a style that can't be put together as its
/// reason. The one place that names the solver.
fn solve(b: &Building, f: usize, content: &Content, seed: u64) -> Vec<String> {
    let cells = bake::floor_cells(b, f, content);
    let edges = bake::railed_edges(b, f, &cells.open, &cells.wells);
    let wall = |p: (i32, i32)| bake::at_wall(b, p);
    let mut out = vec![];
    for (k, (style, mine)) in railings::by_style(&edges).into_iter().enumerate() {
        match railings::one_style(style, &mine, content, &wall, world::buildings::WALL, railings::style_seed(seed, k)) {
            Ok(Some(puts)) => out.extend(puts.iter().map(|p| line(style, &p.prop, p.at.x, p.at.z, p.turn))),
            Ok(None) => out.push(format!("{style} plain: {} edges", mine.len())),
            Err(e) => out.push(format!("{style} unrailed: {e}")),
        }
    }
    out.sort();
    out
}

/// "<style> <prop> <x>,<z> <turn>": the foot from the building's `at`, in cells to the
/// thousandth (a post against the wall stands off it by its thickness), the turn in degrees.
fn line(style: &str, prop: &str, x: f32, z: f32, turn: f32) -> String {
    format!("{style} {prop} {x:.3},{z:.3} {}", turn.rem_euclid(360.0).round() as i32)
}

/// Every case: one per floor with railing edges and seed ("own" or the base seed's number).
fn cases(content: &Content) -> Vec<(String, Vec<String>)> {
    let mut out = vec![];
    for (id, map) in maps(content) {
        for b in &map.buildings {
            for f in 0..b.floors.len() {
                let cells = bake::floor_cells(b, f, content);
                if bake::railed_edges(b, f, &cells.open, &cells.wells).is_empty() {
                    continue;
                }
                let own = bake::railing_seed(b, f);
                out.push((format!("{id}/{}/floor {}/seed own", b.id, f + 1), solve(b, f, content, own)));
                for s in SEEDS {
                    out.push((format!("{id}/{}/floor {}/seed {s}", b.id, f + 1), solve(b, f, content, s)));
                }
            }
        }
    }
    out
}

#[test]
fn railings_on_the_pinned_maps_come_out_as_pinned() {
    let content = content();
    let got = cases(&content);
    assert!(got.iter().any(|(n, _)| n.starts_with("fixture/railed_house/")), "the fixture house has railings");
    if std::env::var("RAILINGS_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        let cases: Vec<Value> = got.iter().map(|(name, lines)| json!({ "name": name, "lines": lines })).collect();
        let text = serde_json::to_string_pretty(&json!({ "cases": cases })).unwrap() + "\n";
        std::fs::write(fixture(), text).unwrap();
    }
    let text = std::fs::read_to_string(fixture()).unwrap_or_else(|e| panic!("{}: {e}", fixture().display()));
    let pinned: Value = serde_json::from_str(&text).unwrap();
    let pinned: Vec<(String, Vec<String>)> = pinned["cases"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap().to_string(), c["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect())).collect();
    // a committed map whose railings are all gone (its buildings removed upstream) drops out;
    // the fixture house never does
    let map_of = |name: &str| name.split("/floor ").next().unwrap().rsplit_once('/').unwrap().0.to_string();
    let maps_now: Vec<String> = got.iter().map(|(n, _)| map_of(n)).collect();
    let pinned: Vec<(String, Vec<String>)> = pinned.into_iter().filter(|(n, _)| n.starts_with("fixture/") || maps_now.contains(&map_of(n))).collect();
    let names = |v: &[(String, Vec<String>)]| v.iter().map(|c| c.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(&got), names(&pinned), "the cases: floors with railings and their seeds (a new one is pinned with RAILINGS_GOLDEN_WRITE=1)");
    let mut wrong = vec![];
    for ((name, got), (_, want)) in got.iter().zip(&pinned) {
        if got != want {
            let first = (0..got.len().max(want.len())).find(|&i| got.get(i) != want.get(i)).unwrap();
            wrong.push(format!("{name}: line {first}: put {:?}, pinned {:?} ({} lines put, {} pinned)", got.get(first), want.get(first), got.len(), want.len()));
        }
    }
    assert!(wrong.is_empty(), "railings come out otherwise than pinned:\n{}", wrong.join("\n"));
    // the pins are railings: every case put something together
    assert!(pinned.iter().all(|(_, l)| !l.is_empty() && l.iter().all(|l| !l.contains(" unrailed: "))), "a pinned case puts nothing together");
}

/// What the editor bakes from a floor's own seed (`bake::railed`, nothing kept yet) is the
/// railing pinned for it: the golden is what the maps are baked with.
#[test]
fn the_bake_puts_together_the_pinned_railing() {
    let content = content();
    let style_of = |prop: &str| content.props.get(prop).and_then(|p| p.railing.as_ref()).map(|r| r.style.clone()).unwrap();
    for (id, map) in maps(&content) {
        for b in &map.buildings {
            for f in 0..b.floors.len() {
                let cells = bake::floor_cells(b, f, &content);
                let edges = bake::railed_edges(b, f, &cells.open, &cells.wells);
                if edges.is_empty() {
                    continue;
                }
                let mut fresh = b.clone();
                fresh.floors[f].railings.clear();
                let kept = bake::railed(&fresh, f, &edges, &content).unwrap();
                let mut baked: Vec<String> = bake::pieces(&fresh, &kept, &content).iter().map(|p| line(&style_of(&p.prop), &p.prop, p.at.x, p.at.z, p.turn)).collect();
                baked.sort();
                assert_eq!(baked, solve(b, f, &content, bake::railing_seed(b, f)), "{id}/{}/floor {}", b.id, f + 1);
            }
        }
    }
}

/// The same seed puts the same railing together, run after run; another seed may not.
#[test]
fn railings_are_deterministic_for_a_seed() {
    let content = content();
    let all = maps(&content);
    let mut differs = false;
    for (_, map) in &all {
        for b in &map.buildings {
            for f in 0..b.floors.len() {
                for s in SEEDS {
                    let one = solve(b, f, &content, s);
                    for _ in 0..3 {
                        assert_eq!(solve(b, f, &content, s), one, "{}/floor {}/seed {s}", b.id, f + 1);
                    }
                    differs |= solve(b, f, &content, s + 1) != one;
                }
            }
        }
    }
    assert!(differs, "some seed changes some railing");
    // the whole set of cases, twice over
    assert_eq!(cases(&content), cases(&content));
}

/// The railing props as detail modules (`railings::modules`): one per prop, its id the prop's,
/// each a record the content check takes, and each variant weighing what the prop says
/// (`int_weight`), a span turned round as much as unturned.
#[test]
fn the_railing_props_are_a_detail_kit() {
    let content = content();
    let styles = content.railing_styles();
    assert!(styles.len() >= 3, "{styles:?}");
    for style in &styles {
        let mods = railings::modules(&content, style);
        let (spans, posts) = railings::pieces(&content, style);
        let mut ids: Vec<&str> = mods.iter().map(|m| m.id.as_str()).collect();
        let mut want: Vec<&str> = spans.iter().chain(&posts).map(|(id, _)| *id).collect();
        ids.sort();
        want.sort();
        assert_eq!(ids, want, "{style}");
        for m in &mods {
            assert!(m.problems(&|_| true).is_empty(), "{}: {:?}", m.id, m.problems(&|_| true));
        }
        let mut rules = world::detail_rules::Rules::new(&mods);
        let weight = |id: &str| (content.props.get(id).unwrap().railing.as_ref().unwrap().weight * 840.0).round() as u32;
        rules.reweigh(&weight);
        for v in 1..rules.len() {
            let (id, turn) = rules.key(v).unwrap();
            assert_eq!(rules.weights()[v as usize], weight(id), "{id} turned {turn}");
        }
        assert_eq!(rules.len() as usize, 1 + spans.iter().map(|(_, r)| if r.ends.first() != r.ends.get(1) { 2 } else { 1 }).sum::<usize>() + posts.len(), "{style}: none, each span (turned round where its ends differ), each post");
    }
}
