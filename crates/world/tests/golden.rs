//! The solver's golden cases (`world::golden`), laid natively: each case of
//! `tests/fixtures/wfc_golden.json` gives exactly its `expected` lines. `tools/goldencheck.mjs`
//! lays the same cases in the built site and compares them with the same lines, so a target
//! that lays otherwise fails one check or the other. `WFC_GOLDEN` reads another fixture (a
//! planted one, to see both fail). `WFC_GOLDEN_WRITE=1` fills in the `expected` lines of the
//! cases that have none (a new case), and writes the fixture back; `WFC_GOLDEN_WRITE=<case>`
//! (names, comma-separated) lays those cases again and rewrites their `expected` lines, after a
//! change meant to lay them otherwise. A name that is no case fails the test.

use std::path::PathBuf;

use content::{Content, ModuleLayer};
use serde_json::Value;

fn fixture() -> (PathBuf, Value) {
    let path = std::env::var("WFC_GOLDEN").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wfc_golden.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    (path.clone(), serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

fn content() -> Content {
    content::disk::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

#[test]
fn the_golden_cases_lay_as_pinned() {
    let (path, mut golden) = fixture();
    let content = content();
    // `1`: fill the empty cases; anything else: the cases named, rewritten
    let write = std::env::var("WFC_GOLDEN_WRITE").ok();
    let fill = write.as_deref() == Some("1");
    let named: Vec<&str> = write.as_deref().filter(|w| *w != "1").map(|w| w.split(',').map(str::trim).filter(|n| !n.is_empty()).collect()).unwrap_or_default();
    let mut wrong = vec![];
    for c in golden["cases"].as_array_mut().expect("cases") {
        let name = c["name"].as_str().unwrap().to_string();
        let got = world::golden::lay_with(&c["case"], Some(&content)).unwrap_or_else(|e| panic!("{name}: {e}"));
        if (fill && c["expected"].as_array().is_none_or(Vec::is_empty)) || named.contains(&name.as_str()) {
            c["expected"] = got.iter().map(|l| Value::from(l.as_str())).collect();
        }
        let want: Vec<String> = c["expected"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
        if got != want {
            let first = (0..got.len().max(want.len())).find(|&i| got.get(i) != want.get(i)).unwrap();
            wrong.push(format!("{name}: line {first}: laid {:?}, pinned {:?} ({} lines laid, {} pinned)", got.get(first), want.get(first), got.len(), want.len()));
        }
        // the app's command answers the same
        let text = serde_json::to_string(&c["case"]).unwrap();
        assert_eq!(world::golden::answer_with(&text, Some(&content)), format!("{name}|{}", got.join(";")));
    }
    if write.is_some() {
        let names: Vec<&str> = golden["cases"].as_array().unwrap().iter().filter_map(|c| c["name"].as_str()).collect();
        let unknown: Vec<&&str> = named.iter().filter(|n| !names.contains(n)).collect();
        assert!(unknown.is_empty(), "WFC_GOLDEN_WRITE: no case named {unknown:?} in {}", path.display());
        let text = serde_json::to_string_pretty(&golden).unwrap().replace('\n', "\r\n") + "\r\n";
        std::fs::write(&path, text).unwrap();
    }
    let kinds: Vec<&str> = golden["cases"].as_array().unwrap().iter().map(|c| c["case"]["kind"].as_str().unwrap_or("floors")).collect();
    for kind in ["floors", "volume", "curves", "detail"] {
        assert!(kinds.contains(&kind), "{}: no {kind} case", path.display());
    }
    assert!(wrong.is_empty(), "{}: the golden cases lay otherwise:\n{}", path.display(), wrong.join("\n"));
}

/// The pinned volume and curves lines are valid layers: put back on their map, the harness's
/// own checkers (`wfc_fuzz`) find nothing wrong, so the pins are worth keeping. The pinned
/// detail lines each stand in a slot their piece fits, and the layer leaves them be.
#[test]
fn the_pinned_layers_are_valid() {
    let (_, golden) = fixture();
    let content = content();
    for c in golden["cases"].as_array().unwrap() {
        let case = &c["case"];
        let lines: Vec<&str> = c["expected"].as_array().unwrap().iter().map(|l| l.as_str().unwrap()).collect();
        let put = |at: [i32; 2], slab: i32, rest: &[&str], layer: ModuleLayer| content::ModulePut { layer, at, slab: slab as _, module: rest[0].into(), turn: rest[1].parse().unwrap(), flip: rest[2] == "true", by_hand: false };
        match case["kind"].as_str().unwrap_or("floors") {
            "volume" => {
                let mut m = world::WorldMap::from_record(content.maps.get(case["map"].as_str().unwrap()).unwrap());
                m.modules = lines
                    .iter()
                    .map(|l| {
                        let parts: Vec<&str> = l.split(' ').collect();
                        let n: Vec<i32> = parts[0].split(',').map(|v| v.parse().unwrap()).collect();
                        put([n[0], n[1]], n[2], &parts[1..], ModuleLayer::Volume)
                    })
                    .collect();
                let kit = world::volume::kit(&content).unwrap();
                assert_eq!(world::wfc_fuzz::check_volume(&m, &kit, None), Vec::<String>::new(), "{}", c["name"]);
            }
            "curves" => {
                assert!(!lines[0].starts_with("refused"), "{}: {}", c["name"], lines[0]);
                let mut m = world::WorldMap::new("golden", "Golden", case["width"].as_u64().unwrap() as usize, case["height"].as_u64().unwrap() as usize, "grass");
                m.level.fill(0);
                m.strokes = case["strokes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| content::Stroke {
                        style: s["style"].as_str().unwrap().into(),
                        points: s["points"].as_array().unwrap().iter().map(|p| [p[0].as_i64().unwrap() as i32, p[1].as_i64().unwrap() as i32]).collect(),
                        seed_salt: s["seed_salt"].as_u64().unwrap_or(0) as u32,
                        ..Default::default()
                    })
                    .collect();
                m.strokes.sort();
                m.modules = lines
                    .iter()
                    .map(|l| {
                        let parts: Vec<&str> = l.split(' ').collect();
                        let n: Vec<i32> = parts[0].split(',').map(|v| v.parse().unwrap()).collect();
                        put([n[0], n[1]], 0, &parts[1..], ModuleLayer::Stroke)
                    })
                    .collect();
                assert_eq!(world::wfc_fuzz::check_curves(&m, &content), Vec::<String>::new(), "{}", c["name"]);
            }
            "detail" => {
                assert!(!lines.is_empty() && !lines[0].starts_with("unlaid"), "{}: {:?}", c["name"], lines.first());
                let pieces: Vec<content::Module> = case["pieces"].as_array().unwrap().iter().map(|p| serde_json::from_value(p.clone()).unwrap()).collect();
                let mut kit = content.clone();
                let own: Vec<String> = kit.modules.iter().filter(|m| m.layer == ModuleLayer::Detail).map(|m| m.id.clone()).collect();
                for id in own {
                    kit.modules.remove(&id);
                }
                for p in &pieces {
                    kit.modules.put(p.clone(), content::Space::Content);
                }
                let mut m = world::WorldMap::from_record(content.maps.get(case["map"].as_str().unwrap()).unwrap());
                m.modules.retain(|p| p.layer != ModuleLayer::Detail);
                let slots: Vec<_> = world::auto_detail::slots(&m, &kit).into_iter().filter(|s| !s.source.starts_with("hole:")).collect();
                for l in &lines {
                    let parts: Vec<&str> = l.split(' ').collect();
                    let n: Vec<i32> = parts[0].split(',').map(|v| v.parse().unwrap()).collect();
                    let r = put([n[0], n[1]], n[2], &parts[1..], ModuleLayer::Detail);
                    // read off the pieces as written, not the solver's rules: the slot it stands
                    // in is of its kind and style and has every tag it needs
                    let piece = pieces.iter().find(|p| p.id == r.module).unwrap_or_else(|| panic!("{}: {l}: no such piece", c["name"]));
                    let kind = |s: &world::auto_detail::Slot| format!("{:?}", s.kind).to_lowercase();
                    let fits = slots.iter().any(|s| s.at == r.at && s.slab == r.slab as i32 && kind(s) == piece.slot && s.style == piece.style && piece.needs.iter().all(|need| need.split('|').any(|t| s.has(t))));
                    assert!(fits, "{}: {l}: in no slot it fits", c["name"]);
                    m.modules.push(r);
                }
                // and the layer finds every piece standing: a relay with nothing changed lays nothing
                let relaid = world::detail_layer::relay(&mut m, &kit, &slots).unwrap();
                assert_eq!((relaid.groups, relaid.put, relaid.taken), (0, 0, 0), "{}: a relay of the pinned pieces", c["name"]);
            }
            _ => {}
        }
    }
}

/// The pinned floors are floors: every two cells side by side agree on the edge between them
/// (so the pins are worth keeping), and the impossible case is pinned unlaid.
#[test]
fn the_pinned_floors_fit() {
    let (_, golden) = fixture();
    for c in golden["cases"].as_array().unwrap().iter().filter(|c| c["case"]["kind"].as_str().unwrap_or("floors") == "floors") {
        let case = &c["case"];
        let edges = |id: &str, turn: usize, side: usize| -> String {
            let t = case["tiles"].as_array().unwrap().iter().find(|t| t["id"] == id).unwrap();
            t["edges"][(side + 4 - turn % 4) % 4].as_str().unwrap().to_string()
        };
        let mut laid = std::collections::BTreeMap::new();
        for l in c["expected"].as_array().unwrap() {
            let l = l.as_str().unwrap();
            if l.starts_with("unlaid") {
                continue;
            }
            let mut parts = l.split(' ');
            let (x, z) = parts.next().unwrap().split_once(',').unwrap();
            laid.insert((x.parse::<i32>().unwrap(), z.parse::<i32>().unwrap()), (parts.next().unwrap().to_string(), parts.next().unwrap().parse::<usize>().unwrap()));
        }
        for (&(x, z), (tile, turn)) in &laid {
            for (s, (dx, dz)) in world::floors::SIDES.iter().enumerate() {
                if let Some((t2, r2)) = laid.get(&(x + dx, z + dz)) {
                    assert_eq!(edges(tile, *turn, s), edges(t2, *r2, (s + 2) % 4), "{}: {x},{z} against its side {s}", c["name"]);
                }
            }
        }
    }
}
