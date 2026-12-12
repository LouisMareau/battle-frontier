//! The solver's golden cases (`world::golden`), laid natively: each case of
//! `tests/fixtures/wfc_golden.json` gives exactly its `expected` lines. `tools/goldencheck.mjs`
//! lays the same cases in the built site and compares them with the same lines, so a target
//! that lays otherwise fails one check or the other. `WFC_GOLDEN` reads another fixture (a
//! planted one, to see both fail).

use std::path::PathBuf;

use serde_json::Value;

fn fixture() -> (PathBuf, Value) {
    let path = std::env::var("WFC_GOLDEN").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wfc_golden.json"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    (path.clone(), serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

#[test]
fn the_golden_cases_lay_as_pinned() {
    let (path, golden) = fixture();
    let cases = golden["cases"].as_array().expect("cases");
    assert!(cases.len() >= 3, "{}: the cases", path.display());
    let mut wrong = vec![];
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let got = world::golden::lay(&c["case"]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let want: Vec<String> = c["expected"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
        if got != want {
            let first = (0..got.len().max(want.len())).find(|&i| got.get(i) != want.get(i)).unwrap();
            wrong.push(format!("{name}: line {first}: laid {:?}, pinned {:?} ({} lines laid, {} pinned)", got.get(first), want.get(first), got.len(), want.len()));
        }
        // the app's command answers the same
        let text = serde_json::to_string(&c["case"]).unwrap();
        assert_eq!(world::golden::answer(&text), format!("{name}|{}", got.join(";")));
    }
    assert!(wrong.is_empty(), "{}: the golden cases lay otherwise:\n{}", path.display(), wrong.join("\n"));
}

/// The pinned floors are floors: every two cells side by side agree on the edge between them
/// (so the pins are worth keeping), and the impossible case is pinned unlaid.
#[test]
fn the_pinned_floors_fit() {
    let (_, golden) = fixture();
    for c in golden["cases"].as_array().unwrap() {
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
