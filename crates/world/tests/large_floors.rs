//! A whole-set lay of a large floor: the flagstones of `tests/fixtures/wfc_bench.json` laid
//! by `floors::lay` on 256 by 256 cells, under `Budgets::for_cells` (2,097,152 steps). Under
//! `Budgets::DEFAULT` alone it gave up on steps from 142 by 142 (20,164 cells). When it stops,
//! a bisection of square sides finds the first that does, each with the solver's counts and
//! its time, before the test fails. Its time and the table, in release:
//!     cargo test --release -p engine-world --test large_floors -- --nocapture

use std::collections::HashMap;
use std::time::Instant;

use content::{Content, FloorTile, Prop, Space};
use world::floors::{self, Why};
use world::wfc::Budgets;

/// The bench's flagstones set (its "floors flagstones 64x64" spec) as props.
fn flagstones() -> Content {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/wfc_bench.json")).unwrap();
    let specs: serde_json::Value = serde_json::from_str(&text).unwrap();
    let spec = specs["specs"].as_array().unwrap().iter().find(|s| s["name"] == "floors flagstones 64x64").expect("the bench's flagstones");
    let mut content = Content::default();
    for t in spec["case"]["tiles"].as_array().unwrap() {
        let id = t["id"].as_str().unwrap().to_string();
        let edges: Vec<String> = t["edges"].as_array().unwrap().iter().map(|e| e.as_str().unwrap().to_string()).collect();
        let floor = FloorTile { set: "flagstones".into(), edges: edges.try_into().unwrap(), weight: t["weight"].as_f64().unwrap(), turns: t["turns"].as_bool().unwrap() };
        content.props.put(Prop { id: id.clone(), name: id, category: "floor".into(), footprint: [1, 1], height: 0.05, floor: Some(floor), ..Default::default() }, Space::Content);
    }
    content
}

/// A side by side square laid whole: whether it laid, the solver's counts when it gave up
/// (`None` when it laid), a word on why, and the milliseconds.
fn lay(content: &Content, side: i32) -> (bool, Option<world::wfc::Stats>, String, f64) {
    let cells: Vec<(i32, i32)> = (0..side).flat_map(|z| (0..side).map(move |x| (x, z))).collect();
    let t = Instant::now();
    let r = floors::lay(content, "flagstones", &cells, &HashMap::new(), 0x5eed_0000);
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    match r {
        Ok(laid) => {
            assert_eq!(laid.len(), cells.len(), "every cell laid");
            (true, None, "laid".into(), ms)
        }
        Err(u) => match u.why {
            Why::Conflict(c) => (false, Some(c.stats), format!("{:?}", c.kind), ms),
            Why::Build(e) => (false, None, format!("refused: {e:?}"), ms),
        },
    }
}

fn line(side: i32, (laid, stats, why, ms): &(bool, Option<world::wfc::Stats>, String, f64)) -> String {
    let cells = side * side;
    match stats {
        Some(s) => format!("| {side}x{side} | {cells} | {laid} | {why} | {} | {} | {} | {} | {:.2} | {ms:.0} |", s.steps, s.decisions, s.backtracks, s.restarts, s.steps as f64 / cells as f64),
        None => format!("| {side}x{side} | {cells} | {laid} | {why} | | | | | | {ms:.0} |"),
    }
}

#[test]
fn flagstones_256_by_256_laid_whole() {
    let content = flagstones();
    println!("budgets: {:?}", Budgets::for_cells(256 * 256));
    println!("| floor | cells | laid | why | steps | decisions | backtracks | restarts | steps/cell | ms |");
    println!("| --- | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    let big = lay(&content, 256);
    println!("{}", line(256, &big));
    // the first square side that stops, between one that lays and 256 (when 256 stops)
    if !big.0 {
        let (mut lo, mut hi) = (64, 256);
        let first = lay(&content, lo);
        println!("{}", line(lo, &first));
        assert!(first.0, "64 by 64 lays under the default budget (the bench's spec)");
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            let r = lay(&content, mid);
            println!("{}", line(mid, &r));
            if r.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        println!("largest square laid: {lo}x{lo} ({} cells); first stopped: {hi}x{hi} ({} cells)", lo * lo, hi * hi);
    }
    assert!(big.0, "256 by 256 flagstones lay whole: {}", line(256, &big));
}
