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

/// The app's `wfcbench:` command never panics on a malformed spec: its answer says what's wrong.
#[test]
fn a_malformed_spec_is_an_error_not_a_panic() {
    let now = || 0.0;
    for (spec, says) in [
        ("{", "?|error: "),
        (r#"{"name":"g","w":4,"d":4,"h":1}"#, "g|error: variants: not a whole number"),
        (r#"{"name":"g","w":0,"d":1,"h":1,"variants":2}"#, "g|error: w: 0 is not between 1"),
        (r#"{"name":"g","w":1,"d":1,"h":1,"variants":0}"#, "g|error: variants: 0 is not between 1"),
        (r#"{"name":"g","w":2,"d":2,"h":1,"variants":5000}"#, "g|error: variants: 5000 is not between 1"),
        (r#"{"name":"g","w":4294967296,"d":1,"h":1,"variants":2}"#, "g|error: w: 4294967296 is not between 1"),
        (r#"{"name":"g","w":16777216,"d":16777216,"h":16777216,"variants":2}"#, "g|error: 16777216 x 16777216 x 16777216: more than"),
        (r#"{"name":"g","w":1,"d":1,"h":1,"variants":2,"connected":true,"seeds":1}"#, "g|{"),
    ] {
        let got = world::wfc_bench::answer(spec, &now);
        assert!(got.starts_with(says), "{spec}: {got}");
    }
}
