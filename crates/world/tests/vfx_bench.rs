//! The VFX runtime's budget (`world::vfx_sim`): the scenario of `tests/fixtures/vfx_bench.json`,
//! eight systems at the Many level's frame cap, a few thousand particles with every update
//! module and an event per death. Its cost as deterministic counts (particle-steps, update-module
//! evaluations, events, the most alive) is held to the limits in `fixtures/vfx_thresholds.json`;
//! its wall time is measured by the ignored bench, run in release, and read, never asserted:
//!     cargo test --release -p engine-world --test vfx_bench -- --ignored --nocapture
//! The numbers it gave are in docs/research/vfx-niagara-mapping.md (Uncertainties, part 3).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use content::{VfxEmitter, VfxSystem};
use glam::Vec3;
use serde_json::Value;
use world::vfx_sim::*;

fn scenario() -> Value {
    serde_json::from_str(include_str!("fixtures/vfx_bench.json")).unwrap()
}

/// The scenario's systems playing, at its level, the camera on the ring's middle.
fn effects(s: &Value) -> Effects {
    let none = |_: &str| -> Option<VfxEmitter> { None };
    let system: VfxSystem = serde_json::from_value(s["system"].clone()).unwrap();
    let program = Arc::new(Program::new(&system, &none).unwrap_or_else(|e| panic!("{e}")));
    assert_eq!(s["quality"], "many");
    let mut fx = Effects::new([program], Quality::MANY);
    for p in s["plays"].as_array().unwrap() {
        let at: Vec<f32> = p["at"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect();
        fx.play(&system.id, &BTreeMap::new(), p["seed"].as_u64().unwrap(), Anchor::at(Vec3::new(at[0], at[1], at[2]))).expect("it plays");
    }
    fx.set_focus(Vec3::ZERO);
    fx
}

/// What a step cost, counted: particles alive after it, update modules run (each live particle
/// once per module of its emitter's particle_update lane), events raised.
fn cost(fx: &Effects) -> (u64, u64, u64) {
    let (mut alive, mut evals, mut events) = (0, 0, 0);
    for (_, i) in fx.instances() {
        events += i.events().len() as u64;
        for e in i.emitters() {
            alive += e.particles.len() as u64;
            evals += (e.particles.len() * e.program.particle_update.len()) as u64;
        }
    }
    (alive, evals, events)
}

/// The committed limits, by name: (the most, or none; the least, or none).
fn limits() -> BTreeMap<String, (Option<u64>, Option<u64>)> {
    let v: Value = serde_json::from_str(include_str!("fixtures/vfx_thresholds.json")).unwrap();
    v["limits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let name = l["name"].as_str().unwrap().to_string();
            assert!(l["why"].as_str().is_some_and(|w| !w.is_empty()), "{name}: a limit needs its why");
            (name, (l["max"].as_u64(), l["min"].as_u64()))
        })
        .collect()
}

#[test]
fn a_few_thousand_particles_cost_what_is_pinned() {
    let s = scenario();
    let mut fx = effects(&s);
    let ground = Flat(0.0);
    let steps = s["warm"].as_u64().unwrap() + s["steps"].as_u64().unwrap();
    let (mut particle_steps, mut evals, mut events, mut peak) = (0u64, 0u64, 0u64, 0u64);
    for _ in 0..steps {
        fx.step(&ground);
        let (a, m, e) = cost(&fx);
        particle_steps += a;
        evals += m;
        events += e;
        peak = peak.max(a);
        assert!(a <= Quality::MANY.frame_cap() as u64, "the frame cap holds: {a}");
    }
    println!("{steps} steps: {particle_steps} particle-steps, {evals} update evaluations, {events} events, peak {peak} alive, {} systems", fx.len());
    assert_eq!(fx.len(), 8, "the eight systems play on (no duration)");
    // a second run counts the same: the counts are the runtime's, not the machine's
    let mut again = effects(&s);
    again.run(steps, &ground);
    assert_eq!(cost(&again), cost(&fx));
    let limits = limits();
    let mut wrong = vec![];
    for (name, n) in [("particle_steps", particle_steps), ("update_evals", evals), ("events", events), ("peak_alive", peak)] {
        let key = format!("budget.{name}");
        let (max, min) = limits.get(&key).copied().unwrap_or_else(|| panic!("{key}: no limit in the thresholds file"));
        if max.is_some_and(|m| n > m) || min.is_some_and(|m| n < m) {
            wrong.push(format!("{key}: {n}, limits {max:?} at most, {min:?} at least"));
        }
    }
    assert!(wrong.is_empty(), "past the committed limits:\n{}", wrong.join("\n"));
}

/// Wall time a step, natively, once the scenario is full: read it, never assert it.
#[test]
#[ignore]
fn benchmark() {
    let s = scenario();
    let mut fx = effects(&s);
    let ground = Flat(0.0);
    fx.run(s["warm"].as_u64().unwrap(), &ground);
    let mut ms = vec![];
    let mut alive = 0;
    for _ in 0..s["steps"].as_u64().unwrap() {
        let start = Instant::now();
        fx.step(&ground);
        ms.push(start.elapsed().as_secs_f64() * 1000.0);
        alive += fx.alive();
    }
    let n = ms.len();
    let mean = ms.iter().sum::<f64>() / n as f64;
    ms.sort_by(f64::total_cmp);
    let p99 = ms[(n * 99 / 100).min(n - 1)];
    println!("| steps | particles (mean) | ms mean | ms p99 | ms max | ns per particle-step |");
    println!("| ---: | ---: | ---: | ---: | ---: | ---: |");
    println!("| {n} | {} | {mean:.3} | {p99:.3} | {:.3} | {:.0} |", alive / n, ms[n - 1], mean * 1e6 / (alive as f64 / n as f64));
}
