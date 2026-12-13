//! The solver's benchmark: synthetic 6-direction grids (random tables of a kit's size, maybe a
//! `MaxRun` along every row and a `Connected` over the ground layer) and the floors facade on
//! a set's tiles, each solved from a few seeds, timed by a clock the caller gives (natively
//! `Instant`, in the built site `performance.now()`), with the solver's own counts. The same
//! code natively (tests/wfc_bench.rs, ignored) and in WebAssembly (the app's `wfcbench:`
//! command, tools/wfcbench.mjs), so steps can be calibrated to milliseconds on both. Outside
//! `wfc` on purpose: it reads a clock, which the solver never does.
//!
//! A spec (JSON): `{ "name", "kind": "grid", "w", "d", "h", "variants", "density" (percent of
//! pairs allowed), "maxrun": bool, "connected": bool, "seeds", "budgets": [steps, backtracks,
//! restarts] }` or `{ "name", "kind": "floors", "case": <a golden case>, "seeds" }`.

use serde_json::{json, Value};

use crate::wfc::{Budgets, Compat, Connected, Dice, Graph, MaxRun, Problem, Sockets, Solver, Status};

/// The six directions: +x, -x, +z, -z, +y, -y; each one's opposite is `d ^ 1`.
pub const DIRS: u8 = 6;

/// A grid of `w` by `d` cells, `h` high, every cell joined to its six neighbours both ways;
/// node `x + w * (z + d * y)`.
pub fn grid(w: u32, d: u32, h: u32) -> Graph {
    let at = |x: u32, z: u32, y: u32| x + w * (z + d * y);
    let mut g = Graph::builder(w * d * h, DIRS);
    for y in 0..h {
        for z in 0..d {
            for x in 0..w {
                let a = at(x, z, y);
                if x + 1 < w {
                    g.edge(a, at(x + 1, z, y), 0).edge(at(x + 1, z, y), a, 1);
                }
                if z + 1 < d {
                    g.edge(a, at(x, z + 1, y), 2).edge(at(x, z + 1, y), a, 3);
                }
                if y + 1 < h {
                    g.edge(a, at(x, z, y + 1), 4).edge(at(x, z, y + 1), a, 5);
                }
            }
        }
    }
    g.build().expect("a grid fits")
}

/// A random kit's tables: each pair allowed along a direction with `density` percent (and the
/// same pair the other way round along the opposite direction), every variant beside itself
/// (so some solution always exists); weights 1 to 8, scaled.
pub fn kit(variants: u32, density: u64, seed: u64) -> (Compat, Vec<u32>) {
    let mut dice = Dice::new(seed);
    let mut c = Compat::builder(variants, DIRS);
    for d in [0u8, 2, 4] {
        for a in 0..variants {
            for b in 0..variants {
                if a == b || dice.below(100) < density {
                    c.allow(d, a, b).allow(d + 1, b, a);
                }
            }
        }
    }
    let weights = (0..variants).map(|_| (1 + dice.below(8) as u32) * crate::wfc::WEIGHT_SCALE).collect();
    (c.build().expect("a kit fits"), weights)
}

/// The most cells a grid spec may ask for, and the most variants (the solver's own cap).
pub const MAX_CELLS: u64 = 1 << 24;
pub const MAX_VARIANTS: u64 = 4096;

/// The grid problem of a spec; sizes out of range are an error, never a panic.
pub fn grid_problem(spec: &Value) -> Result<Problem, String> {
    let n = |k: &str, max: u64| match spec[k].as_u64() {
        Some(v) if (1..=max).contains(&v) => Ok(v as u32),
        Some(v) => Err(format!("{k}: {v} is not between 1 and {max}")),
        None => Err(format!("{k}: not a whole number")),
    };
    let (w, d, h, m) = (n("w", MAX_CELLS)?, n("d", MAX_CELLS)?, n("h", MAX_CELLS)?, n("variants", MAX_VARIANTS)?);
    if (w as u64).checked_mul(d as u64).and_then(|c| c.checked_mul(h as u64)).is_none_or(|c| c > MAX_CELLS) {
        return Err(format!("{w} x {d} x {h}: more than {MAX_CELLS} cells"));
    }
    let graph = grid(w, d, h);
    let (compat, weights) = kit(m, spec["density"].as_u64().unwrap_or(50), spec["table_seed"].as_u64().unwrap_or(1));
    let mut p = Problem::new(graph.clone(), compat, weights).map_err(|e| format!("{e:?}"))?;
    let at = |x: u32, z: u32, y: u32| x + w * (z + d * y);
    if spec["maxrun"].as_bool().unwrap_or(false) {
        // no more than 2 of the kit's first quarter in a row, along every row
        let set: Vec<u32> = (0..m.div_ceil(4)).collect();
        for y in 0..h {
            for z in 0..d {
                p.with(Box::new(MaxRun::line((0..w).map(|x| at(x, z, y)).collect(), &set, 2))).map_err(|e| format!("{e:?}"))?;
            }
        }
    }
    if spec["connected"].as_bool().unwrap_or(false) {
        // the ground layer's walkable cells (the kit's first half, open every way) in one
        // piece, its two far corners walkable
        let member: Vec<u32> = (0..m.div_ceil(2)).collect();
        let mut sockets = Sockets::new(vec![1, 0, 3, 2, 5, 4]);
        for &v in &member {
            sockets.open(v, &[0, 1, 2, 3, 4, 5]);
        }
        let scope: Vec<u32> = (0..w * d).collect();
        p.with(Box::new(Connected::new(&graph, scope, &member, sockets).anchors(&[0, w * d - 1]))).map_err(|e| format!("{e:?}"))?;
    }
    Ok(p)
}

/// What a spec's runs did, as JSON: how many solved, failed by contradiction or by budget,
/// the time (ms: total, mean, max), the solver's counts summed, and nanoseconds a step.
pub fn run(spec: &Value, now: &dyn Fn() -> f64) -> Result<Value, String> {
    let seeds = spec["seeds"].as_u64().unwrap_or(5);
    let budgets = match spec["budgets"].as_array() {
        _ if spec["budgets"] == "default" => Budgets::DEFAULT,
        Some(b) if b.len() == 3 => Budgets { steps: b[0].as_u64().unwrap_or(u64::MAX), backtracks: b[1].as_u64().unwrap_or(u64::MAX), restarts: b[2].as_u64().unwrap_or(0) as u32 },
        _ => Budgets { steps: 50_000_000, backtracks: 100_000, restarts: 5 },
    };
    let kind = spec["kind"].as_str().unwrap_or("grid");
    let (mut solved, mut contradiction, mut budget) = (0u64, 0u64, 0u64);
    let (mut total, mut max) = (0.0f64, 0.0f64);
    let (mut steps, mut decisions, mut backtracks, mut restarts, mut propagations) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for s in 0..seeds {
        let seed = 0x5eed_0000 + s;
        let ms = match kind {
            "floors" => {
                let mut case = spec["case"].clone();
                case["seed"] = json!(seed);
                let t = now();
                let lines = crate::golden::lay(&case)?;
                let ms = now() - t;
                if lines.first().is_some_and(|l| l.starts_with("unlaid")) {
                    contradiction += 1;
                } else {
                    solved += 1;
                }
                ms
            }
            _ => {
                let p = grid_problem(spec)?;
                let t = now();
                let mut solver = Solver::new(p, seed, budgets).map_err(|e| format!("{e:?}"))?;
                let status = solver.run(u64::MAX);
                let ms = now() - t;
                let st = solver.stats();
                (steps, decisions, backtracks, restarts, propagations) = (steps + st.steps, decisions + st.decisions, backtracks + st.backtracks, restarts + st.restarts as u64, propagations + st.propagations);
                match (status, solver.conflict()) {
                    (Status::Solved, _) => solved += 1,
                    (_, Some(c)) if c.is_proof() => contradiction += 1,
                    _ => budget += 1,
                }
                ms
            }
        };
        total += ms;
        max = max.max(ms);
    }
    let ns_per_step = if steps > 0 { total * 1e6 / steps as f64 } else { 0.0 };
    Ok(json!({
        "name": spec["name"], "runs": seeds, "solved": solved, "contradiction": contradiction, "budget": budget,
        "ms_total": total, "ms_mean": total / seeds.max(1) as f64, "ms_max": max,
        "steps": steps, "decisions": decisions, "backtracks": backtracks, "restarts": restarts, "propagations": propagations,
        "ns_per_step": ns_per_step,
    }))
}

/// A spec given as JSON text, its report as one text: `name|{report}` or `name|error: ...`
/// (the app's `wfcbench:` command puts it in the `wfcbench` hook).
pub fn answer(text: &str, now: &dyn Fn() -> f64) -> String {
    match serde_json::from_str::<Value>(text) {
        Err(e) => format!("?|error: {e}"),
        Ok(spec) => {
            let name = spec["name"].as_str().unwrap_or("?").to_string();
            match run(&spec, now) {
                Ok(r) => format!("{name}|{r}"),
                Err(e) => format!("{name}|error: {e}"),
            }
        }
    }
}
