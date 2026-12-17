//! The VFX runtime's fuzz harness (`world::vfx_sim`): random systems made from the module
//! catalogue on committed seeds, three to a library nesting each other (cycles included), played
//! together through `Effects` at a particles level that may change halfway, on flat or sloping
//! ground. After every step a checker reads what's playing and holds the runtime to its rules:
//! never over a cap (512 an emitter, 1024 a system, the frame's, 16 systems), no NaN or infinity,
//! no particle past its lifetime, no system deeper than 3, at most 256 events a step. The checker
//! is proven to bite by faults planted in what it reads. The harness's deterministic counts
//! (particle-steps, events, nested systems) are held to the limits in
//! `fixtures/vfx_thresholds.json`, each with its `why`; a run played twice is bit-equal.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use content::{VfxEmitter, VfxPin, VfxSystem, VfxType, VFX_CATALOGUE, VFX_MAX_NESTING, VFX_MAX_PARTICLES_EMITTER, VFX_MAX_PARTICLES_SYSTEM};
use glam::Vec3;
use serde_json::{json, Value};
use world::vfx_sim::*;
use world::wfc::Dice;

/// The committed seeds: each one's library and run.
const SEEDS: u64 = 24;
/// Steps a seed's run lasts: 4 s.
const STEPS: u64 = 240;
/// Systems to a library.
const LIBRARY: usize = 3;

fn unit(d: &mut Dice) -> f64 {
    (d.next_u64() >> 11) as f64 / (1u64 << 53) as f64
}

fn between(d: &mut Dice, lo: f64, hi: f64) -> f64 {
    // rounded to a thousandth, so the records read as they're written
    ((lo + (hi - lo) * unit(d)) * 1000.0).round() / 1000.0
}

fn chance(d: &mut Dice, p: f64) -> bool {
    unit(d) < p
}

fn pick<'a, T>(d: &mut Dice, xs: &'a [T]) -> &'a T {
    &xs[d.below(xs.len() as u64) as usize]
}

/// The numbers a float input is drawn from: its own range where the catalogue bounds it (a
/// lifetime kept short, so a run sees particles die), else one wide enough to reach the extremes.
fn span(module: &str, input: &str, range: Option<[f64; 2]>) -> [f64; 2] {
    match (module, input) {
        ("initial_lifetime", "seconds") => [0.0, 3.0],
        ("spawn_burst", "at") => [0.0, 1.5],
        ("spawn_rate", "per_second") => [0.0, 600.0],
        ("gravity", "accel") => [-30.0, 10.0],
        ("drag", "amount") => [-2.0, 8.0],
        ("curl_noise", "frequency") => [0.0, 4.0],
        ("attractor", "radius") | ("initial_position", "radius") => [0.0, 4.0],
        ("kill_below_ground", "height") => [-1.0, 1.0],
        ("initial_rotation", _) => [-720.0, 720.0],
        _ => range.unwrap_or([-12.0, 12.0]),
    }
}

/// A random value for an input of `pin`.
fn value(d: &mut Dice, module: &str, input: &str, pin: VfxPin, range: Option<[f64; 2]>, events: &[&str]) -> Value {
    match pin {
        VfxPin::Of(VfxType::Float) => {
            let [lo, hi] = span(module, input, range);
            match d.below(6) {
                0 => json!({ "range": [between(d, lo, hi), between(d, lo, hi)] }),
                1 => json!({ "user": "K" }),
                2 => json!({ "curve": [[0, between(d, lo, hi)], [between(d, 0.1, 0.9), between(d, lo, hi)], [1, between(d, lo, hi)]] }),
                _ => json!(between(d, lo, hi)),
            }
        }
        VfxPin::Of(VfxType::Int) => {
            let [lo, hi] = range.unwrap_or([0.0, 64.0]);
            // counts reach past the caps
            let hi = if input == "count" { hi.max(600.0) } else { hi };
            if chance(d, 0.3) {
                let (a, b) = (between(d, lo, hi).round(), between(d, lo, hi).round());
                json!({ "range": [a.min(b), a.max(b)] })
            } else {
                json!(between(d, lo, hi).round() as i64)
            }
        }
        VfxPin::Of(VfxType::Bool) => match d.below(4) {
            0 => json!({ "attr": "Engine.Night" }),
            1 => json!(false),
            _ => json!(true),
        },
        VfxPin::Of(VfxType::Vec3) => {
            let (lo, hi) = if input == "size" { (0.0, 6.0) } else { (-4.0, 4.0) };
            json!([between(d, lo, hi), between(d, lo, hi), between(d, lo, hi)])
        }
        VfxPin::Of(VfxType::Color) => {
            if chance(d, 0.5) {
                json!(format!("#{:06x}", d.below(1 << 24)))
            } else {
                json!([between(d, 0.0, 4.0), between(d, 0.0, 4.0), between(d, 0.0, 4.0), between(d, 0.0, 1.0)])
            }
        }
        VfxPin::Of(VfxType::Vec2 | VfxType::Enum) => json!(0),
        VfxPin::Choice(names) => json!(pick(d, names)),
        VfxPin::Curve => {
            let n = 1 + d.below(4) as usize;
            let mut ages: Vec<f64> = (0..n).map(|_| between(d, 0.0, 1.0)).collect();
            ages.sort_by(f64::total_cmp);
            json!(ages.into_iter().map(|a| json!([a, between(d, -1.0, 3.0)])).collect::<Vec<_>>())
        }
        VfxPin::Attr => json!(pick(d, &["Engine.Target", "Engine.Owner.Position"])),
        VfxPin::Event => json!(pick(d, events)),
    }
}

/// A random module of the catalogue that stands in `lane`, its inputs written or left to their
/// defaults by chance (an event's name always written).
fn module(d: &mut Dice, lane: content::VfxLane, events: &[&str]) -> Option<Value> {
    let fits: Vec<_> = VFX_CATALOGUE.iter().filter(|m| m.lanes.contains(&lane)).collect();
    if fits.is_empty() {
        return None;
    }
    let def = *pick(d, &fits);
    let mut m = json!({ "module": def.name });
    for input in def.inputs {
        if input.pin == VfxPin::Event || chance(d, 0.7) {
            m[input.name] = value(d, def.name, input.name, input.pin, input.range, events);
        }
    }
    Some(m)
}

/// A random system `id` that may nest any of `library` (itself too).
fn random_system(d: &mut Dice, id: &str, library: &[String]) -> Value {
    use content::VfxLane::*;
    let events = ["A", "B"];
    let n = 1 + d.below(4) as usize;
    let mut emitters = vec![];
    let mut raised: BTreeSet<String> = BTreeSet::new();
    for k in 0..n {
        let mut e = json!({ "id": format!("e{k}"), "max_particles": *pick(d, &[0u32, 1, 8, 64, 256, 512]) });
        let lane = |d: &mut Dice, l: content::VfxLane, most: u64| -> Value {
            let count = d.below(most + 1);
            Value::Array((0..count).filter_map(|_| module(d, l, &events)).collect())
        };
        e["spawn"] = lane(d, Spawn, 2);
        e["update"] = lane(d, Update, 1);
        let mut spawn = lane(d, ParticleSpawn, 5);
        // a lifetime first, short, so particles die within a run (a later one may override it)
        spawn.as_array_mut().unwrap().insert(0, json!({ "module": "initial_lifetime", "seconds": { "range": [0.05, between(d, 0.1, 2.5)] } }));
        e["particle_spawn"] = spawn;
        e["particle_update"] = lane(d, ParticleUpdate, 6);
        for l in ["particle_spawn", "particle_update"] {
            for m in e[l].as_array().unwrap() {
                if let Some(name) = m["event"].as_str() {
                    raised.insert(name.to_string());
                }
            }
        }
        emitters.push(e);
    }
    // a handler for each event raised, on an emitter by chance: driving it, or nesting a system
    for name in &raised {
        let k = d.below(n as u64) as usize;
        let action = if chance(d, 0.6) { json!([{ "action": "spawn_system", "system": pick(d, library) }]) } else { json!([]) };
        emitters[k]["on"] = json!([{ "event": name, "do": action }]);
    }
    let duration = *pick(d, &[0.0, 0.25, 0.5, 1.0, 2.0]);
    json!({
        "id": id, "duration": duration, "loop": chance(d, 0.3), "seed": d.below(1000),
        "bounds": { "centre": [0, 1, 0], "extent": [4, 4, 4] },
        "user": { "K": { "type": "float", "default": between(d, 0.0, 4.0), "min": 0.0, "max": 4.0 } },
        "emitters": emitters
    })
}

/// A seed's library, ready to play.
fn library(seed: u64) -> Vec<Arc<Program>> {
    let mut d = Dice::run(0x5f_7856, seed as u32);
    let ids: Vec<String> = (0..LIBRARY).map(|k| format!("s{seed}_{k}")).collect();
    let none = |_: &str| -> Option<VfxEmitter> { None };
    ids.iter()
        .map(|id| {
            let record = random_system(&mut d, id, &ids);
            let s: VfxSystem = serde_json::from_value(record.clone()).unwrap_or_else(|e| panic!("{id}: {e}\n{record}"));
            Arc::new(Program::new(&s, &none).unwrap_or_else(|e| panic!("{id}: refused: {e}\n{record:#}")))
        })
        .collect()
}

/// One emitter's particles as the checker reads them.
#[derive(Clone, Debug)]
struct Pool {
    cap: usize,
    position: Vec<Vec3>,
    velocity: Vec<Vec3>,
    color: Vec<[f32; 4]>,
    size: Vec<f32>,
    rotation: Vec<f32>,
    age: Vec<u32>,
    lifetime: Vec<f32>,
}

/// One system playing, as the checker reads it after a step.
#[derive(Clone, Debug)]
struct Seen {
    id: String,
    depth: usize,
    events: Vec<Event>,
    emitters: Vec<Pool>,
}

fn seen(fx: &Effects) -> Vec<Seen> {
    fx.instances()
        .map(|(_, i)| Seen {
            id: i.program().record.id.clone(),
            depth: i.depth(),
            events: i.events().to_vec(),
            emitters: i
                .emitters()
                .map(|e| {
                    let p = e.particles;
                    Pool { cap: p.cap(), position: p.position().to_vec(), velocity: p.velocity().to_vec(), color: p.color().to_vec(), size: p.size().to_vec(), rotation: p.rotation().to_vec(), age: p.age().to_vec(), lifetime: p.lifetime().to_vec() }
                })
                .collect(),
        })
        .collect()
}

/// What breaks the rules in what's playing after a step: `frame_cap` the level's, `before` the
/// particles alive before the step (spawning pauses at the frame cap, nothing alive is killed, so
/// a step ends with at most the more of the two).
fn check(step: u64, seen: &[Seen], frame_cap: usize, before: usize) -> Vec<String> {
    let mut out = vec![];
    if seen.len() > MAX_INSTANCES {
        out.push(format!("step {step}: {} systems playing, over {MAX_INSTANCES}", seen.len()));
    }
    let total: usize = seen.iter().flat_map(|s| &s.emitters).map(|p| p.age.len()).sum();
    if total > frame_cap.max(before) {
        out.push(format!("step {step}: {total} alive, over the frame cap {frame_cap} (and the {before} before the step)"));
    }
    for s in seen {
        let at = format!("step {step}: {}#{}", s.id, s.depth);
        if s.depth > VFX_MAX_NESTING {
            out.push(format!("{at}: {} deep, over {VFX_MAX_NESTING}", s.depth));
        }
        if s.events.len() > MAX_EVENTS_A_STEP {
            out.push(format!("{at}: {} events, over {MAX_EVENTS_A_STEP}", s.events.len()));
        }
        for e in &s.events {
            if e.emitter >= s.emitters.len() || !e.position.is_finite() || !e.velocity.is_finite() {
                out.push(format!("{at}: event {e:?} from no emitter, or not finite"));
            }
        }
        let alive: usize = s.emitters.iter().map(|p| p.age.len()).sum();
        if alive > VFX_MAX_PARTICLES_SYSTEM as usize {
            out.push(format!("{at}: {alive} alive, over {VFX_MAX_PARTICLES_SYSTEM}"));
        }
        for (k, p) in s.emitters.iter().enumerate() {
            let n = p.age.len();
            if n > p.cap || p.cap > VFX_MAX_PARTICLES_EMITTER as usize {
                out.push(format!("{at}: emitter {k}: {n} alive, cap {}, over its cap or {VFX_MAX_PARTICLES_EMITTER}", p.cap));
            }
            let lists = [p.position.len(), p.velocity.len(), p.color.len(), p.size.len(), p.rotation.len(), p.lifetime.len()];
            if lists.iter().any(|l| *l != n) {
                out.push(format!("{at}: emitter {k}: lists of other lengths {lists:?}, {n} ages"));
                continue;
            }
            for i in 0..n {
                let finite = p.position[i].is_finite() && p.velocity[i].is_finite() && p.color[i].iter().all(|c| c.is_finite()) && p.size[i].is_finite() && p.rotation[i].is_finite() && p.lifetime[i].is_finite();
                if !finite {
                    out.push(format!("{at}: emitter {k} particle {i}: not finite"));
                }
                // a particle that lived its lifetime died at the step's end, before ageing
                if p.age[i] == 0 || p.lifetime[i] < 0.0 || seconds(u64::from(p.age[i] - 1)) >= p.lifetime[i] {
                    out.push(format!("{at}: emitter {k} particle {i}: age {} steps, lifetime {} s", p.age[i], p.lifetime[i]));
                }
            }
        }
    }
    out
}

/// What a seed's run counted.
#[derive(Clone, Debug, Default, PartialEq)]
struct Counts {
    particle_steps: u64,
    events: u64,
    nests: u64,
    peak_alive: usize,
    peak_systems: usize,
    deepest: usize,
    cut: u64,
    /// each step's systems' state hashes, folded
    hashes: Vec<u64>,
}

const LEVELS: [Quality; 3] = [Quality::FEW, Quality::NORMAL, Quality::MANY];

/// A seed's run: its library played (one system, or two apart), the level changed halfway by
/// chance, on flat or sloping ground; checked after every step. What it counted, and what broke
/// the rules.
fn run(seed: u64) -> (Counts, Vec<String>) {
    let lib = library(seed);
    let mut d = Dice::run(0x5f_7857, seed as u32);
    let mut fx = Effects::new(lib.iter().cloned(), *pick(&mut d, &LEVELS));
    let mut played = vec![(0usize, Vec3::ZERO)];
    if chance(&mut d, 0.5) {
        played.push((1, Vec3::new(between(&mut d, -20.0, 20.0) as f32, 0.0, between(&mut d, -20.0, 20.0) as f32)));
    }
    for (k, at) in played {
        let key = fx.play(&lib[k].record.id, &BTreeMap::new(), d.next_u64(), Anchor::at(at)).expect("it plays");
        let target = Vec3::new(between(&mut d, -6.0, 6.0) as f32, between(&mut d, 0.0, 3.0) as f32, between(&mut d, -6.0, 6.0) as f32);
        let i = fx.get_mut(key).unwrap();
        let e = i.engine();
        i.set_engine(Engine { target, night: chance(&mut d, 0.5), ..e });
    }
    let switch = chance(&mut d, 0.5).then(|| *pick(&mut d, &LEVELS));
    let sloped = chance(&mut d, 0.5);
    let slope = |x: f32, z: f32| 0.2 * x - 0.1 * z;
    let flat = Flat(0.0);
    let ground: &dyn Ground = if sloped { &slope } else { &flat };
    let (mut c, mut wrong) = (Counts::default(), vec![]);
    let mut nested: BTreeSet<u64> = BTreeSet::new();
    for step in 1..=STEPS {
        if step == STEPS / 2 {
            if let Some(q) = switch {
                fx.set_quality(q);
            }
        }
        let before = fx.alive();
        fx.step(ground);
        let s = seen(&fx);
        wrong.extend(check(step, &s, fx.quality().frame_cap(), before));
        c.particle_steps += fx.alive() as u64;
        c.events += s.iter().map(|x| x.events.len() as u64).sum::<u64>();
        c.peak_alive = c.peak_alive.max(fx.alive());
        c.peak_systems = c.peak_systems.max(fx.len());
        for (key, i) in fx.instances() {
            if i.depth() > 0 {
                nested.insert(key);
            }
            c.deepest = c.deepest.max(i.depth());
        }
        c.hashes.push(fx.instances().fold(0u64, |h, (k, i)| h.rotate_left(7) ^ i.hash() ^ k));
    }
    c.nests = nested.len() as u64;
    c.cut = fx.nests_cut();
    (c, wrong)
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

/// `counts` against the committed limits (`prefix.<name>`); what's over or under.
fn held(prefix: &str, counts: &[(&str, u64)]) -> Vec<String> {
    let limits = limits();
    let mut out = vec![];
    for (name, n) in counts {
        let key = format!("{prefix}.{name}");
        match limits.get(&key) {
            None => out.push(format!("{key}: {n}, no limit in the thresholds file")),
            Some((max, min)) => {
                if max.is_some_and(|m| *n > m) {
                    out.push(format!("{key}: {n}, over the most {}", max.unwrap()));
                }
                if min.is_some_and(|m| *n < m) {
                    out.push(format!("{key}: {n}, under the least {}", min.unwrap()));
                }
            }
        }
    }
    out
}

#[test]
fn random_systems_keep_every_rule() {
    let (mut total, mut wrong) = (Counts::default(), vec![]);
    let mut lines = vec![];
    for seed in 0..SEEDS {
        let (c, w) = run(seed);
        wrong.extend(w.into_iter().take(5).map(|w| format!("seed {seed}: {w}")));
        lines.push(format!("seed {seed}: {} particle-steps, {} events, {} nested, peak {} alive in {} systems, {} deep, {} cut", c.particle_steps, c.events, c.nests, c.peak_alive, c.peak_systems, c.deepest, c.cut));
        total.particle_steps += c.particle_steps;
        total.events += c.events;
        total.nests += c.nests;
        total.cut += c.cut;
        total.peak_alive = total.peak_alive.max(c.peak_alive);
        total.peak_systems = total.peak_systems.max(c.peak_systems);
        total.deepest = total.deepest.max(c.deepest);
    }
    println!("{}", lines.join("\n"));
    println!("total: {total:?}");
    assert!(wrong.is_empty(), "the rules broken:\n{}", wrong.join("\n"));
    // the harness reaches what it's there to check: thousands alive, events, nests cut at 3 deep
    assert!(total.peak_alive >= 1000 && total.events > 0 && total.nests > 0 && total.deepest == VFX_MAX_NESTING && total.cut > 0, "{total:?}");
    let over = held("fuzz", &[("particle_steps", total.particle_steps), ("events", total.events), ("nests", total.nests), ("peak_alive", total.peak_alive as u64)]);
    assert!(over.is_empty(), "past the committed limits:\n{}", over.join("\n"));
}

#[test]
fn a_run_played_twice_is_bit_equal() {
    for seed in [0, 5, 11, 17] {
        let (a, _) = run(seed);
        let (b, _) = run(seed);
        assert_eq!(a, b, "seed {seed}");
    }
    assert_ne!(run(1).0.hashes, run(2).0.hashes);
}

/// The checker bites: each fault planted in a clean step's reading is found, with its own words.
#[test]
fn planted_faults_are_found() {
    // a clean reading with particles in it
    let lib = library(3);
    let mut fx = Effects::new(lib.iter().cloned(), Quality::MANY);
    for p in &lib {
        fx.play(&p.record.id, &BTreeMap::new(), 1, Anchor::default()).unwrap();
    }
    let mut clean = vec![];
    for step in 1..=STEPS {
        let before = fx.alive();
        fx.step(&Flat(0.0));
        let s = seen(&fx);
        assert!(check(step, &s, Quality::MANY.frame_cap(), before).is_empty());
        if s.iter().flat_map(|x| &x.emitters).any(|p| p.age.len() >= 2) {
            clean = s;
            break;
        }
    }
    assert!(!clean.is_empty(), "a reading with particles in it");
    let (s, e) = (0..clean.len()).flat_map(|s| (0..clean[s].emitters.len()).map(move |e| (s, e))).find(|&(s, e)| clean[s].emitters[e].age.len() >= 2).unwrap();
    let says = |plant: &dyn Fn(&mut Vec<Seen>) -> usize, words: &str| {
        let mut r = clean.clone();
        let cap = plant(&mut r);
        let found = check(9, &r, cap, 0);
        assert!(found.iter().any(|f| f.contains(words)), "{words:?} not in {found:?}");
    };
    let room = 1 << 20;
    says(&|r| { r[s].emitters[e].position[0].x = f32::NAN; room }, "not finite");
    says(&|r| { r[s].emitters[e].color[1][3] = f32::INFINITY; room }, "not finite");
    says(&|r| { let p = &mut r[s].emitters[e]; p.age[0] = (p.lifetime[0] * 60.0) as u32 + 2; room }, "lifetime");
    says(&|r| { r[s].depth = VFX_MAX_NESTING + 1; room }, "deep, over 3");
    says(&|r| { r[s].emitters[e].cap = 1; room }, "over its cap");
    says(&|r| { let ev = Event { kind: EventKind::Death, name: Name::of("A"), emitter: 0, position: Vec3::ZERO, velocity: Vec3::ZERO, draw: 0 }; r[s].events = vec![ev; MAX_EVENTS_A_STEP + 1]; room }, "events, over 256");
    says(&|r| { let ev = Event { kind: EventKind::Death, name: Name::of("A"), emitter: 99, position: Vec3::ZERO, velocity: Vec3::ZERO, draw: 0 }; r[s].events = vec![ev]; room }, "from no emitter");
    says(&|_| 1, "over the frame cap");
    says(&|r| { let one = r[s].clone(); r.extend(std::iter::repeat_n(one, MAX_INSTANCES)); room }, "systems playing, over 16");
    says(&|r| { let p = &mut r[s].emitters[e]; let n = p.age.len(); p.cap = 4096; for _ in 0..(1100 / n + 1) { let q = p.clone(); p.position.extend(q.position); p.velocity.extend(q.velocity); p.color.extend(q.color); p.size.extend(q.size); p.rotation.extend(q.rotation); p.age.extend(q.age); p.lifetime.extend(q.lifetime); } room }, "over 1024");
    says(&|r| { r[s].emitters[e].size.pop(); room }, "lists of other lengths");
}

/// A limit breached fails the harness, and a limit without its why is refused.
#[test]
fn the_limits_bite() {
    let limits = limits();
    let (max, _) = limits["fuzz.events"];
    assert!(held("fuzz", &[("events", max.unwrap() + 1)])[0].contains("over the most"));
    assert!(held("fuzz", &[("events", 0)]).is_empty());
    assert_eq!(held("fuzz", &[("mood", 1)]), ["fuzz.mood: 1, no limit in the thresholds file"]);
}
