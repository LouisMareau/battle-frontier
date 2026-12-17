//! The VFX runtime's golden cases (`world::vfx_sim`), played natively: each case of
//! `tests/fixtures/vfx_golden.json` plays one of the design's worked examples through `Effects`
//! (so a nested system plays too) and gives exactly its `expected` lines at its sampled steps:
//! per system playing, a line with its state hash (every dice and particle, `Instance::hash`),
//! then a line per live particle, `"<step> <system> <emitter> <i> x y z size r g b a age"`, its
//! place in the world and its colour at 4 decimals and its age in steps. `VFX_GOLDEN` reads
//! another fixture (a planted one, to see the test fail). `VFX_GOLDEN_WRITE=1` fills in the
//! `expected` lines of the cases that have none (a new case) and writes the fixture back;
//! `VFX_GOLDEN_WRITE=<case>` (names, comma-separated) plays those cases again and rewrites their
//! lines, after a change meant to play them otherwise. A name that is no case fails the test.
//!
//! The records are the examples of docs/vfx.md (`fire_burst`) and
//! docs/research/vfx-niagara-mapping.md D4 (`fireflies`, `fireball`), as written there but for
//! `fireball`'s ribbon renderer, which is left out: ribbons come later and the content check
//! refuses one. A renderer draws nothing in the step, so the lines are the same either way.
//! Then four made up for docs/research/vfx-placement.md, an area system for each distribution
//! (`area_random`, `area_grid`, `area_jittered`, `area_edge`), one played at a `size` of its
//! case's own rather than the system's.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use content::{Content, Space, VfxEmitter, VfxSystem};
use glam::Vec3;
use serde_json::Value;
use world::vfx_sim::*;

fn fixture() -> (PathBuf, Value) {
    let path = std::env::var("VFX_GOLDEN").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/vfx_golden.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    (path.clone(), serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

/// The fixture's systems, by id.
fn systems(golden: &Value) -> Vec<VfxSystem> {
    golden["systems"].as_array().expect("systems").iter().map(|s| serde_json::from_value(s.clone()).unwrap_or_else(|e| panic!("{}: {e}", s["id"]))).collect()
}

fn vec3(v: &Value) -> Vec3 {
    let n = |i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    Vec3::new(n(0), n(1), n(2))
}

/// A number as the lines print it: 4 decimals, no minus on a zero.
fn num(x: f32) -> String {
    let s = format!("{x:.4}");
    if s == "-0.0000" { "0.0000".into() } else { s }
}

/// What every system playing holds after `step` steps, as lines.
fn lines(step: u64, fx: &Effects, out: &mut Vec<String>) {
    for (_, i) in fx.instances() {
        let id = &i.program().record.id;
        out.push(format!("{step} {id}#{} hash {:016x}", i.depth(), i.hash()));
        for e in i.emitters() {
            let ps = e.particles;
            for k in 0..ps.len() {
                let p = i.anchor().to_world(ps.position()[k]);
                let c = ps.color()[k];
                let xs = [p.x, p.y, p.z, ps.size()[k], c[0], c[1], c[2], c[3]].map(num).join(" ");
                out.push(format!("{step} {id} {} {k} {xs} {}", e.id(), ps.age()[k]));
            }
        }
    }
}

/// A case played: its system from `systems`, its user parameters, seed and place (and an area
/// system's size, if it gives one), the stage's night and target, the ground flat at its feet;
/// the lines at each of its sampled steps.
fn play(case: &Value, systems: &[VfxSystem]) -> Vec<String> {
    let none = |_: &str| -> Option<VfxEmitter> { None };
    let library = systems.iter().map(|s| Arc::new(Program::new(s, &none).unwrap_or_else(|e| panic!("{}: {e}", s.id))));
    let quality = match case["quality"].as_str().unwrap_or("many") {
        "few" => Quality::FEW,
        "normal" => Quality::NORMAL,
        _ => Quality::MANY,
    };
    let mut fx = Effects::new(library, quality);
    let params: BTreeMap<String, Value> = case["params"].as_object().map(|o| o.clone().into_iter().collect()).unwrap_or_default();
    let at = vec3(&case["at"]);
    let size = case["size"].as_array().map(|s| [0, 1].map(|k| s[k].as_f64().unwrap()));
    let key = fx.play_sized(case["play"].as_str().unwrap(), &params, case["seed"].as_u64().unwrap(), Anchor::at(at), size).expect("it plays");
    let engine = &case["engine"];
    let stage = Engine { night: engine["night"].as_bool().unwrap_or(false), target: vec3(&engine["target"]), ..Engine::default() };
    fx.get_mut(key).unwrap().set_engine(Engine { quality: quality.particles, ..stage });
    fx.set_focus(at);
    let ground = Flat(at.y);
    let (mut out, mut clock) = (vec![], 0);
    for s in case["steps"].as_array().expect("steps") {
        let s = s.as_u64().unwrap();
        assert!(s > clock || (s == 0 && clock == 0), "steps in order: {s} after {clock}");
        fx.run(s - clock, &ground);
        clock = s;
        lines(s, &fx, &mut out);
    }
    out
}

#[test]
fn the_golden_cases_play_as_pinned() {
    let (path, mut golden) = fixture();
    let systems = systems(&golden);
    // `1`: fill the empty cases; anything else: the cases named, rewritten
    let write = std::env::var("VFX_GOLDEN_WRITE").ok();
    let fill = write.as_deref() == Some("1");
    let named: Vec<&str> = write.as_deref().filter(|w| *w != "1").map(|w| w.split(',').map(str::trim).filter(|n| !n.is_empty()).collect()).unwrap_or_default();
    let mut wrong = vec![];
    for c in golden["cases"].as_array_mut().expect("cases") {
        let name = c["name"].as_str().unwrap().to_string();
        let got = play(c, &systems);
        if (fill && c["expected"].as_array().is_none_or(Vec::is_empty)) || named.contains(&name.as_str()) {
            c["expected"] = got.iter().map(|l| Value::from(l.as_str())).collect();
        }
        let want: Vec<String> = c["expected"].as_array().unwrap_or(&vec![]).iter().map(|l| l.as_str().unwrap().to_string()).collect();
        if got != want {
            let first = (0..got.len().max(want.len())).find(|&i| got.get(i) != want.get(i)).unwrap();
            wrong.push(format!("{name}: line {first}: played {:?}, pinned {:?} ({} lines played, {} pinned)", got.get(first), want.get(first), got.len(), want.len()));
        }
        // the same case played again plays the same lines
        assert_eq!(play(c, &systems), got, "{name}: played twice");
    }
    if write.is_some() {
        let names: Vec<&str> = golden["cases"].as_array().unwrap().iter().filter_map(|c| c["name"].as_str()).collect();
        let unknown: Vec<&&str> = named.iter().filter(|n| !names.contains(n)).collect();
        assert!(unknown.is_empty(), "VFX_GOLDEN_WRITE: no case named {unknown:?} in {}", path.display());
        let text = serde_json::to_string_pretty(&golden).unwrap().replace('\n', "\r\n") + "\r\n";
        std::fs::write(&path, text).unwrap();
    }
    assert!(wrong.is_empty(), "{}: the golden cases play otherwise:\n{}", path.display(), wrong.join("\n"));
}

/// The pins are worth keeping: each case shows what it is there for (a burst, an ambience by
/// night, a projectile and the system it nests), and the examples pass the content check.
#[test]
fn the_pinned_cases_show_what_they_are_for() {
    let (_, golden) = fixture();
    let systems = systems(&golden);
    let mut c = Content::default();
    for s in &systems {
        c.vfx.put(s.clone(), Space::Content);
    }
    for s in &systems {
        assert!(Program::from_content(&c, &s.id).is_ok(), "{}: {:?}", s.id, Program::from_content(&c, &s.id).err());
    }
    let case = |name: &str| -> Vec<String> {
        let c = golden["cases"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no case {name}"));
        c["expected"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect()
    };
    let count = |lines: &[String], step: &str, what: &str| lines.iter().filter(|l| l.starts_with(&format!("{step} {what} "))).count();
    let burst = case("fire_burst");
    assert_eq!((count(&burst, "1", "fire_burst sparks"), count(&burst, "1", "fire_burst flash")), (24, 1), "the 24 sparks and the flash");
    let flies = case("fireflies_night");
    assert!(count(&flies, "240", "fireflies flies") > count(&flies, "60", "fireflies flies"), "more fireflies as the night goes on");
    let ball = case("fireball_nests_fire_burst");
    assert!(ball.iter().any(|l| l.contains(" fire_burst#1 hash ")), "the fire burst it nests, one deep");
    assert!(ball.iter().any(|l| l.contains(" fireball head ")) && ball.iter().any(|l| l.contains(" fire_burst sparks ")));
    // each area case's eight motes start over its rect round its place, each within a disc of
    // 0.3 round its point (and a step's drift): anywhere in it, on the grid's lattice 2 apart,
    // over the case's own 6 by 10 cells, on the rect's edge
    let motes = |name: &str, system: &str| -> Vec<(f32, f32)> {
        let lines = case(name);
        let first: Vec<&String> = lines.iter().filter(|l| l.starts_with(&format!("1 {system} motes "))).collect();
        first.iter().map(|l| l.split_whitespace().skip(4).take(3).map(|x| x.parse().unwrap()).collect::<Vec<f32>>()).map(|p| (p[0], p[2])).collect()
    };
    let near = 0.35;
    let random = motes("area_random", "area_random");
    assert!(random.len() == 8 && random.iter().all(|(x, z)| (x - 4.0).abs() <= 6.0 + near && (z + 2.0).abs() <= 4.0 + near), "{random:?}");
    let grid = motes("area_grid", "area_grid");
    let lattice = |v: f32| (v - 2.0 * (v / 2.0).round()).abs() <= near;
    assert!(grid.len() == 8 && grid.iter().all(|(x, z)| lattice(*x) && lattice(*z) && x.abs() <= 6.0 + near && z.abs() <= 4.0 + near), "{grid:?}");
    let sized = motes("area_jittered_sized", "area_jittered");
    assert!(sized.len() == 8 && sized.iter().all(|(x, z)| (x + 3.0).abs() <= 3.0 + near && (z - 5.0).abs() <= 5.0 + near), "{sized:?}");
    assert!(sized.iter().any(|(_, z)| (z - 5.0).abs() > 4.0 + near), "deeper than the system's own 8 cells: {sized:?}");
    let edge = motes("area_edge", "area_edge");
    assert!(edge.len() == 8 && edge.iter().all(|(x, z)| (x.abs() - 6.0).abs() <= near || (z.abs() - 4.0).abs() <= near), "{edge:?}");
}

/// A planted fixture with one number changed fails the test, so the comparison bites.
#[test]
fn a_changed_line_is_found() {
    let (_, golden) = fixture();
    let systems = systems(&golden);
    let c = &golden["cases"][0];
    let mut want: Vec<String> = c["expected"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
    let got = play(c, &systems);
    assert_eq!(got, want);
    let last = want.len() - 1;
    want[last] = want[last].replacen(" 0.", " 1.", 1);
    assert_ne!(got, want, "a line changed is a line found");
    // another seed plays otherwise
    let mut other = c.clone();
    other["seed"] = Value::from(c["seed"].as_u64().unwrap() + 1);
    assert_ne!(play(&other, &systems), got);
}
