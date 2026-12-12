//! The solver's benchmark natively (ignored: run it in release and read what it prints):
//!     cargo test --release -p engine-world --test wfc_bench -- --ignored --nocapture
//! Each spec of `tests/fixtures/wfc_bench.json` (`world::wfc_bench`) solved from its seeds,
//! timed by `Instant`; `tools/wfcbench.mjs` runs the same specs in the built site.

use std::time::Instant;

#[test]
#[ignore]
fn benchmark() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/wfc_bench.json")).unwrap();
    let specs: serde_json::Value = serde_json::from_str(&text).unwrap();
    let start = Instant::now();
    let now = || start.elapsed().as_secs_f64() * 1000.0;
    println!("| spec | runs | solved | contradiction | budget | ms mean | ms max | steps | backtracks | restarts | ns/step |");
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    for spec in specs["specs"].as_array().unwrap() {
        let r = world::wfc_bench::run(spec, &now).unwrap();
        println!(
            "| {} | {} | {} | {} | {} | {:.2} | {:.2} | {} | {} | {} | {:.0} |",
            r["name"].as_str().unwrap(), r["runs"], r["solved"], r["contradiction"], r["budget"], r["ms_mean"].as_f64().unwrap(), r["ms_max"].as_f64().unwrap(), r["steps"], r["backtracks"], r["restarts"], r["ns_per_step"].as_f64().unwrap()
        );
    }
}
