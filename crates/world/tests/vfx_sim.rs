//! The VFX runtime (`world::vfx_sim`): a system plays the same bytes for the same seed, however
//! its steps are run (in one go, in runs, a frame at a time, through a stall); its user
//! parameters change what it plays; `extends` resolves one level with a written lane replacing
//! the inherited one whole; the stages run in their order; names are read and written by their
//! namespace's rules; and the step calls nothing in libm. An area system spreads its particles
//! over its rect as its distribution says, on the ground, its box and reach taking the rect in.
//! The records are the design's worked examples (docs/vfx.md, docs/research/vfx-niagara-mapping.md
//! D4) and a few made up here.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use content::{Content, Space, VfxEmitter, VfxLane, VfxNamespace, VfxSystem, VfxType, VFX_DISTRIBUTIONS};
use glam::Vec3;
use serde_json::{json, Value};
use world::vfx_sim::*;
use world::wfc::Dice;

const FIRE_BURST: &str = r##"{
  "id": "fire_burst",
  "name": "Fire burst",
  "duration": 0.6,
  "seed": 7,
  "bounds": { "centre": [0, 1, 0], "extent": [2, 2, 2] },
  "user": {
    "Colour": { "type": "color", "default": "#ff8a3d" },
    "Size": { "type": "float", "default": 1.0, "min": 0.2, "max": 3.0 }
  },
  "scalability": { "max_distance": 30 },
  "emitters": [
    {
      "id": "sparks",
      "max_particles": 64,
      "spawn": [{ "module": "spawn_burst", "count": 24, "at": 0.0 }],
      "particle_spawn": [
        { "module": "initial_position", "shape": "sphere", "radius": 0.15, "offset": [0, 0.8, 0.5] },
        { "module": "initial_velocity", "shape": "cone", "axis": [0, 1, 0], "angle": 70, "speed": { "range": [1.5, 3.5] } },
        { "module": "initial_lifetime", "seconds": { "range": [0.3, 0.6] } },
        { "module": "initial_size", "size": { "range": [0.06, 0.14] }, "scale": { "user": "Size" } },
        { "module": "initial_color", "color": { "user": "Colour" } }
      ],
      "particle_update": [
        { "module": "gravity", "accel": -4.0 },
        { "module": "drag", "amount": 1.2 },
        { "module": "scale_by_age", "curve": [[0, 1], [1, 0]] }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 2.0, "lit": false }
      ]
    },
    {
      "id": "flash",
      "max_particles": 1,
      "spawn": [{ "module": "spawn_burst", "count": 1, "at": 0.0 }],
      "particle_spawn": [
        { "module": "initial_lifetime", "seconds": 0.15 },
        { "module": "initial_position", "shape": "point", "offset": [0, 0.8, 0.5] }
      ],
      "renderers": [
        { "type": "light", "kind": "point", "color": { "user": "Colour" }, "intensity": { "curve": [[0, 1.5], [1, 0]] }, "range": 4 }
      ]
    }
  ]
}"##;

const FIREFLIES: &str = r##"{
  "id": "fireflies",
  "name": "Fireflies",
  "duration": 0,
  "loop": true,
  "seed": 3,
  "bounds": { "centre": [0, 1, 0], "extent": [8, 3, 8] },
  "user": { "Count": { "type": "int", "default": 30, "min": 0, "max": 200 } },
  "scalability": { "max_distance": 40, "spawn_scale": { "low": 0.25, "medium": 0.6, "high": 1.0 } },
  "emitters": [
    {
      "id": "flies",
      "max_particles": 200,
      "update": [{ "module": "spawn_rate", "per_second": { "attr": "User.Count" }, "while": { "attr": "Engine.Night" } }],
      "particle_spawn": [
        { "module": "initial_position", "shape": "box", "size": [16, 2, 16], "offset": [0, 1, 0] },
        { "module": "initial_lifetime", "seconds": { "range": [3, 6] } },
        { "module": "initial_size", "size": 0.08 },
        { "module": "initial_color", "color": "#d6ff7a" }
      ],
      "particle_update": [
        { "module": "curl_noise", "strength": 0.4, "frequency": 0.3 },
        { "module": "colour_by_age", "alpha": { "curve": [[0, 0], [0.2, 1], [0.8, 1], [1, 0]] } }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 3.0 }
      ]
    }
  ]
}"##;

const FIREBALL: &str = r##"{
  "id": "fireball",
  "name": "Fireball",
  "duration": 0.5,
  "user": { "Colour": { "type": "color", "default": "#ff8a3d" } },
  "emitters": [
    {
      "id": "head",
      "max_particles": 1,
      "spawn": [{ "module": "spawn_burst", "count": 1, "at": 0.0 }],
      "particle_spawn": [
        { "module": "initial_lifetime", "seconds": 0.5 },
        { "module": "initial_velocity", "shape": "direction", "toward": "Engine.Target", "speed": 8 },
        { "module": "emit_on_death", "event": "Landed" }
      ],
      "renderers": [
        { "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 3.0, "size": 0.5 },
        { "type": "ribbon", "texture": "fx/trail.png", "width": { "curve": [[0, 0.3], [1, 0]] }, "length": 0.4, "blend": "additive", "glow": 2.0 }
      ]
    },
    {
      "id": "impact",
      "max_particles": 0,
      "on": [{ "event": "Landed", "from": "head", "do": [{ "action": "spawn_system", "system": "fire_burst", "params": { "Colour": { "user": "Colour" } } }] }]
    }
  ]
}"##;

const EMBER_SPARKS: &str = r##"{
  "id": "ember_sparks",
  "name": "Ember sparks",
  "max_particles": 64,
  "spawn": [{ "module": "spawn_burst", "count": 24, "at": 0.0 }],
  "particle_spawn": [
    { "module": "initial_position", "shape": "sphere", "radius": 0.15 },
    { "module": "initial_velocity", "shape": "cone", "axis": [0, 1, 0], "angle": 70, "speed": { "range": [1.5, 3.5] } },
    { "module": "initial_lifetime", "seconds": { "range": [0.3, 0.6] } },
    { "module": "initial_size", "size": { "range": [0.06, 0.14] } },
    { "module": "initial_color", "color": "#ff8a3d" }
  ],
  "particle_update": [{ "module": "gravity", "accel": -4.0 }, { "module": "drag", "amount": 1.2 }],
  "renderers": [{ "type": "sprite", "texture": "fx/glow.png", "facing": "camera", "blend": "additive", "glow": 2.0 }]
}"##;

/// The design's emitter extending `ember_sparks`, in a system of its own.
const EMBERS: &str = r##"{
  "id": "embers",
  "name": "Embers",
  "duration": 0.6,
  "emitters": [
    {
      "id": "sparks",
      "extends": "ember_sparks",
      "max_particles": 32,
      "particle_update": [
        { "module": "gravity", "accel": -4.0 },
        { "module": "drag", "amount": 1.2 },
        { "module": "scale_by_age", "curve": [[0, 1], [1, 0]] }
      ]
    }
  ]
}"##;

/// A loop of a second: a burst of 6 to 12 as it starts and one of 5 halfway.
const PULSE: &str = r##"{
  "id": "pulse",
  "duration": 1.0,
  "loop": true,
  "seed": 4,
  "user": { "Size": { "type": "float", "default": 0.5, "min": 0.1, "max": 2.0 } },
  "emitters": [
    {
      "id": "beat",
      "max_particles": 40,
      "spawn": [{ "module": "spawn_burst", "count": { "range": [6, 12] }, "at": 0.0 }, { "module": "spawn_burst", "count": 5, "at": 0.5 }],
      "particle_spawn": [
        { "module": "initial_lifetime", "seconds": { "range": [0.2, 0.9] } },
        { "module": "initial_size", "size": { "range": [0.05, 0.2] }, "scale": { "user": "Size" } },
        { "module": "initial_color", "color": [1, 0.5, 0.25, 1] }
      ]
    }
  ]
}"##;

/// Particles that take what they read as they spawn: the emitter's count alive and the stage's
/// particles scale for their size, a user parameter for their colour.
const PROBE: &str = r##"{
  "id": "probe",
  "user": { "Tint": { "type": "color", "default": [0.5, 0.25, 1, 1] } },
  "emitters": [
    {
      "id": "p",
      "max_particles": 10,
      "spawn": [{ "module": "spawn_burst", "count": 3, "at": 0 }, { "module": "spawn_burst", "count": 2, "at": 0.05 }],
      "particle_spawn": [
        { "module": "initial_lifetime", "seconds": 5 },
        { "module": "initial_size", "size": { "attr": "Emitter.Alive" }, "scale": { "attr": "Engine.Quality" } },
        { "module": "initial_color", "color": { "user": "Tint" } }
      ]
    }
  ]
}"##;

fn system(text: &str) -> VfxSystem {
    serde_json::from_str(text).unwrap()
}

fn emitter(text: &str) -> VfxEmitter {
    serde_json::from_str(text).unwrap()
}

/// The shared emitters about: `ember_sparks`.
fn shared(id: &str) -> Option<VfxEmitter> {
    (id == "ember_sparks").then(|| emitter(EMBER_SPARKS))
}

fn program(text: &str) -> Arc<Program> {
    Arc::new(Program::new(&system(text), &shared).unwrap_or_else(|e| panic!("{e}")))
}

/// A system spawned at the origin, with these user parameters and this seed.
fn play(text: &str, params: &[(&str, Value)], seed: u64) -> Instance {
    let params: BTreeMap<String, Value> = params.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    Instance::new(program(text), &params, seed, Anchor::default())
}

fn sizes(i: &Instance, emitter: usize) -> Vec<f32> {
    i.emitters().nth(emitter).unwrap().particles.size().to_vec()
}

fn modules(ops: &[Op]) -> Vec<&'static str> {
    ops.iter().map(|o| o.module.name()).collect()
}

#[test]
fn the_same_seed_gives_the_same_bytes_twice() {
    let (mut a, mut b) = (play(FIRE_BURST, &[], 11), play(FIRE_BURST, &[], 11));
    let mut most = 0;
    for _ in 0..45 {
        assert_eq!(a.bytes(), b.bytes(), "step {}", a.clock());
        assert_eq!(a.hash(), b.hash());
        most = most.max(a.alive());
        a.step();
        b.step();
    }
    assert_eq!(most, 25, "the 24 sparks and the flash were alive to compare");
    assert!(a.done() && b.done());
    // another seed draws other lifetimes and sizes
    let (mut a, mut c) = (play(FIRE_BURST, &[], 11), play(FIRE_BURST, &[], 12));
    a.step();
    c.step();
    assert_ne!(a.bytes(), c.bytes());
    assert_ne!(sizes(&a, 0), sizes(&c, 0));
    assert_eq!(a.seed(), 7 ^ 11, "the system's seed and the instance's, mixed");
}

#[test]
fn each_emitter_draws_from_its_own_stream() {
    // the sparks play the same without the flash after them ...
    let mut whole = play(FIRE_BURST, &[], 4);
    let mut s = system(FIRE_BURST);
    s.emitters.truncate(1);
    let mut alone = Instance::new(Arc::new(Program::new(&s, &shared).unwrap()), &BTreeMap::new(), 4, Anchor::default());
    whole.run(3);
    alone.run(3);
    let (w, a) = (whole.emitter("sparks").unwrap().particles, alone.emitter("sparks").unwrap().particles);
    assert_eq!((w.size(), w.lifetime(), w.color()), (a.size(), a.lifetime(), a.color()));
    // ... and a module that draws nothing, put first, changes no particle's draws
    let mut s = system(FIRE_BURST);
    s.emitters[0].particle_spawn.as_mut().unwrap().insert(0, serde_json::from_value(json!({ "module": "initial_color", "color": "#ffffff" })).unwrap());
    let mut first = Instance::new(Arc::new(Program::new(&s, &shared).unwrap()), &BTreeMap::new(), 4, Anchor::default());
    first.run(3);
    let f = first.emitter("sparks").unwrap().particles;
    assert_eq!((f.size(), f.lifetime()), (w.size(), w.lifetime()));
}

#[test]
fn two_hundred_forty_steps_equal_four_runs_of_sixty() {
    let mut whole = play(PULSE, &[], 9);
    whole.run(215);
    assert!(whole.alive() >= 5, "the loop's bursts keep coming: {} alive", whole.alive());
    whole.run(25);
    assert_eq!(whole.clock(), 240);
    let mut parts = play(PULSE, &[], 9);
    for _ in 0..4 {
        parts.run(60);
    }
    assert_eq!(whole.bytes(), parts.bytes());
    // and a frame at a time, at the game's pace
    let mut frames = play(PULSE, &[], 9);
    let ran: u32 = (0..240).map(|_| frames.advance(1.0 / 60.0)).sum();
    assert_eq!(ran, 240);
    assert_eq!(frames.bytes(), whole.bytes());
    // a copy carried on plays on the same
    let mut copy = whole.clone();
    copy.run(60);
    whole.run(60);
    assert_eq!(copy.hash(), whole.hash());
}

#[test]
fn a_four_step_stall_does_not_spiral() {
    let mut pace = Pace::default();
    assert_eq!(pace.advance(10.0), MAX_STEPS_A_FRAME, "a stalled frame runs four steps ...");
    assert_eq!(pace.owed(), 0.0, "... and drops the rest");
    assert_eq!(pace.advance(1.0 / 60.0), 1, "so the next frame runs one, not six hundred");
    assert_eq!(pace.advance(1.0 / 120.0), 0);
    assert_eq!(pace.advance(1.0 / 120.0), 1, "half steps add up");
    assert_eq!(pace.advance(2.5 / 60.0), 2);
    assert_eq!(pace.advance(0.5 / 60.0), 1);
    assert_eq!((pace.advance(-1.0), pace.advance(f64::NAN)), (0, 0), "a frame's time is never negative");
    let mut pace = Pace::default();
    assert!((0..3600).all(|_| pace.advance(1.0 / 60.0) == 1), "a minute at the game's pace: one step a frame, never two or none");
    // an instance through a stall is where one run as many steps is
    let mut stalled = play(PULSE, &[], 3);
    assert_eq!(stalled.advance(1.0 / 60.0), 1);
    assert_eq!(stalled.advance(5.0), 4);
    assert_eq!(stalled.advance(1.0 / 60.0), 1);
    assert_eq!(stalled.clock(), 6);
    let mut steady = play(PULSE, &[], 3);
    steady.run(6);
    assert_eq!(stalled.bytes(), steady.bytes());
}

#[test]
fn a_user_parameter_changes_the_result() {
    let mut plain = play(FIRE_BURST, &[], 5);
    let mut big = play(FIRE_BURST, &[("Size", json!(2.0))], 5);
    plain.step();
    big.step();
    assert_ne!(plain.bytes(), big.bytes());
    // the same draws, the scale doubled
    let (p, b) = (sizes(&plain, 0), sizes(&big, 0));
    assert_eq!(p.len(), 24);
    assert!(p.iter().zip(&b).all(|(p, b)| *b == p * 2.0), "{p:?} {b:?}");
    // the same parameter twice plays the same
    let mut again = play(FIRE_BURST, &[("Size", json!(2.0))], 5);
    again.step();
    assert_eq!(again.bytes(), big.bytes());
    // kept within its range: 10 is over its max of 3 (an int, for a float)
    let mut huge = play(FIRE_BURST, &[("Size", json!(10))], 5);
    huge.step();
    assert_eq!(huge.user("Size"), Some(Val::Float(3.0)));
    assert!(p.iter().zip(&sizes(&huge, 0)).all(|(p, h)| *h == p * 3.0));
    // a colour: every spark takes it, made linear
    let mut red = play(FIRE_BURST, &[("Colour", json!("#ff0000"))], 5);
    red.step();
    assert!(red.emitter("sparks").unwrap().particles.color().iter().all(|c| *c == [1.0, 0.0, 0.0, 1.0]));
    // unset, the default: "#ff8a3d" made linear, as `world::color` has it
    let c = plain.emitter("sparks").unwrap().particles.color()[0];
    let want = world::color("#ff8a3d");
    assert!(c.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{c:?} {want:?}");
    // a value the parameter can't take, or a parameter it hasn't, leaves the defaults
    let wrong = play(FIRE_BURST, &[("Size", json!("big")), ("Nope", json!(1))], 5);
    assert_eq!(wrong.user("Size"), Some(Val::Float(1.0)));
    let mut set = play(FIRE_BURST, &[], 5);
    set.set_user("Size", Val::Float(2.0)).unwrap();
    set.step();
    assert_eq!(set.bytes(), big.bytes(), "set before the first step, as spawned with it");
}

#[test]
fn extends_resolves_and_a_written_lane_replaces_the_inherited_one() {
    let p = program(EMBERS);
    let e = &p.emitters[0];
    let base = emitter(EMBER_SPARKS);
    assert_eq!((e.id(), e.record.extends.as_str(), e.record.name.as_str()), ("sparks", "", "Ember sparks"), "its own id, extends cleared, the name inherited");
    assert_eq!(e.max_particles, 32, "its own cap over the shared 64");
    assert_eq!(modules(&e.spawn), ["spawn_burst"]);
    assert_eq!(modules(&e.particle_spawn), ["initial_position", "initial_velocity", "initial_lifetime", "initial_size", "initial_color"]);
    assert_eq!(modules(&e.particle_update), ["gravity", "drag", "scale_by_age"], "its own lane whole, not merged with the shared two");
    assert_eq!(e.record.renderers, base.renderers);
    // it plays the shared burst of 24, under its own cap
    let mut i = Instance::new(Arc::clone(&p), &BTreeMap::new(), 1, Anchor::default());
    i.step();
    assert_eq!(i.alive(), 24);
    let ps = i.emitter("sparks").unwrap().particles;
    assert!(ps.lifetime().iter().all(|l| (0.3..=0.6).contains(l)), "the shared particle_spawn: {:?}", ps.lifetime());
    // a lane written empty replaces the shared one with nothing: a new particle's values
    let mut s = system(EMBERS);
    s.emitters[0].particle_spawn = Some(vec![]);
    let bare = Program::new(&s, &shared).unwrap();
    assert!(bare.emitters[0].particle_spawn.is_empty());
    let mut i = Instance::new(Arc::new(bare), &BTreeMap::new(), 1, Anchor::default());
    i.step();
    let ps = i.emitter("sparks").unwrap().particles;
    assert_eq!((ps.len(), ps.size()[0], ps.lifetime()[0], ps.color()[0]), (24, DEFAULT_SIZE, DEFAULT_LIFETIME, [1.0; 4]));
    let (p, v) = (ps.position()[0], ps.velocity()[0]);
    assert_eq!((p.x, p.z, v.x, v.z), (0.0, 0.0, 0.0, 0.0), "from the origin, still but for the fall its own update lane gives it");
    assert!(p.y < 0.0 && v.y < 0.0);
    // the cap holds a burst over it
    let mut s = system(EMBERS);
    s.emitters[0].max_particles = Some(10);
    let mut i = Instance::spawn(&s, &shared, &BTreeMap::new(), 1, Anchor::default()).unwrap();
    i.run(3);
    assert_eq!(i.alive(), 10);
    // and no cap is over the content's
    s.emitters[0].max_particles = Some(600);
    assert_eq!(Program::new(&s, &shared).unwrap().emitters[0].max_particles, 512);
}

#[test]
fn what_cannot_play_is_refused_with_its_path() {
    let refused = |text: &str| Program::new(&system(text), &shared).unwrap_err();
    let one = |lane: &str, module: Value| refused(&json!({ "id": "a", "emitters": [{ "id": "e", "max_particles": 4, lane: [module] }] }).to_string());
    assert_eq!(one("particle_update", json!({ "module": "sparkle" })), "emitters[e].particle_update[0]: module \"sparkle\", no such module");
    assert_eq!(one("particle_update", json!({ "module": "spawn_burst" })), "emitters[e].particle_update[0]: module \"spawn_burst\" doesn't stand in particle_update");
    assert_eq!(one("particle_spawn", json!({ "module": "initial_size", "colour": 1 })), "emitters[e].particle_spawn[0]: \"initial_size\" has no input \"colour\"");
    assert_eq!(one("particle_spawn", json!({ "module": "initial_size", "size": "big" })), "emitters[e].particle_spawn[0].size: a float is needed, got \"big\"");
    assert_eq!(one("particle_spawn", json!({ "module": "initial_position", "shape": "star" })), "emitters[e].particle_spawn[0].shape: \"star\": point, sphere, box, disc, cone");
    assert_eq!(one("particle_spawn", json!({ "id": "m1", "module": "initial_color", "color": { "user": "Tint" } })), "emitters[e].particle_spawn[m1].color: user parameter \"Tint\", the system has no such parameter");
    assert_eq!(one("particle_spawn", json!({ "module": "initial_size", "size": { "attr": "Particle.Mood" } })), "emitters[e].particle_spawn[0].size: attribute \"Particle.Mood\", no such attribute");
    assert_eq!(one("particle_spawn", json!({ "module": "initial_size", "size": { "speed": 2 } })), "emitters[e].particle_spawn[0].size: a binding is one of user, range, curve or attr");
    assert_eq!(one("particle_update", json!({ "module": "emit_on_death" })), "emitters[e].particle_update[0]: \"emit_on_death\" needs \"event\"");
    assert_eq!(refused(r#"{ "id": "a", "update": [{ "module": "gravity" }], "emitters": [] }"#), "update[0]: module \"gravity\" doesn't stand in update");
    assert_eq!(refused(r#"{ "id": "a", "user": { "N": { "type": "int", "default": 1.5 } }, "emitters": [] }"#), "user.N: default 1.5: an int is needed");
    assert_eq!(refused(r#"{ "id": "a", "emitters": [{ "id": "e", "extends": "nothing" }] }"#), "emitters[e]: extends \"nothing\", no such shared emitter");
    let chained = |id: &str| (id == "a").then(|| emitter(r#"{ "id": "a", "extends": "b" }"#));
    assert_eq!(Program::new(&system(r#"{ "id": "s", "emitters": [{ "id": "e", "extends": "a" }] }"#), &chained).unwrap_err(), "emitters[e]: extends \"a\", which itself extends \"b\": one level only");
}

#[test]
fn a_system_with_problems_does_not_play() {
    let mut c = Content::default();
    for text in [FIRE_BURST, FIREBALL] {
        c.vfx.put(system(text), Space::Content);
    }
    assert!(Program::from_content(&c, "fire_burst").is_ok());
    assert_eq!(Program::from_content(&c, "fireball").unwrap_err(), ["emitters[head].renderers[1]: type \"ribbon\" isn't built yet: ribbons come later (use sprite or mesh)"]);
    assert_eq!(Program::from_content(&c, "nothing").unwrap_err(), ["no system \"nothing\""]);
    // its shared emitters come from the content too
    c.emitters.put(emitter(EMBER_SPARKS), Space::Content);
    c.vfx.put(system(EMBERS), Space::Content);
    assert_eq!(Program::from_content(&c, "embers").unwrap().emitters[0].max_particles, 32);
}

#[test]
fn the_examples_are_read_into_typed_bindings() {
    let p = program(FIRE_BURST);
    assert_eq!((p.duration, p.looping, p.seed, p.loop_steps()), (36, false, 7, None));
    assert_eq!(p.user.iter().map(|u| (u.name.as_str(), u.ty)).collect::<Vec<_>>(), [("Colour", VfxType::Color), ("Size", VfxType::Float)]);
    assert_eq!((p.user[1].default, p.user[1].min, p.user[1].max), (Val::Float(1.0), Some(0.2), Some(3.0)));
    let sparks = &p.emitters[p.emitter("sparks").unwrap()];
    let Module::InitialVelocity { shape, angle, speed, toward, .. } = &sparks.particle_spawn[1].module else { panic!() };
    assert_eq!((shape, angle, speed, toward), (&Bind::Const(Val::Enum(Name::of("cone"))), &Bind::Const(Val::Float(70.0)), &Bind::Range { lo: 1.5, hi: 3.5, whole: false }, &None));
    let Module::InitialSize { size, scale } = &sparks.particle_spawn[3].module else { panic!() };
    assert_eq!((size, scale), (&Bind::Range { lo: 0.06, hi: 0.14, whole: false }, &Bind::User(1)));
    let Module::ScaleByAge { curve } = &sparks.particle_update[2].module else { panic!() };
    assert_eq!(curve, &Bind::Curve(Curve(vec![[0.0, 1.0], [1.0, 0.0]])));
    // fireflies: a rate read from an int parameter, while the stage says it's night
    let f = program(FIREFLIES);
    assert_eq!((f.looping, f.duration, f.loop_steps()), (true, 0, None));
    let Module::SpawnRate { per_second, when } = &f.emitters[0].update[0].module else { panic!() };
    assert_eq!((per_second, when), (&Bind::User(0), &Bind::Attr(Attr::EngineNight)));
    let Module::ColourByAge { color, alpha } = &f.emitters[0].particle_update[1].module else { panic!() };
    assert_eq!((color, alpha), (&None, &Some(Bind::Curve(Curve(vec![[0.0, 0.0], [0.2, 1.0], [0.8, 1.0], [1.0, 0.0]])))), "unwritten, with no default: none");
    // fireball: an attribute's name to aim at, an event by its name, a handler-only emitter
    let b = program(FIREBALL);
    let Module::InitialVelocity { toward, .. } = &b.emitters[0].particle_spawn[1].module else { panic!() };
    assert_eq!(toward, &Some(Bind::Attr(Attr::EngineTarget)));
    assert_eq!(b.emitters[0].particle_spawn[2].module, Module::EmitOnDeath { event: Name::of("Landed") });
    assert_eq!(b.emitters[1].max_particles, 0);
    // an unwritten input takes the catalogue's default
    let d = program(r#"{ "id": "d", "emitters": [{ "id": "e", "particle_spawn": [{ "module": "initial_position" }] }] }"#);
    let Module::InitialPosition { shape, radius, size, offset } = &d.emitters[0].particle_spawn[0].module else { panic!() };
    assert_eq!((shape, radius, size, offset), (&Bind::Const(Val::Enum(Name::of("point"))), &Bind::Const(Val::Float(0.0)), &Bind::Const(Val::Vec3(Vec3::ONE)), &Bind::Const(Val::Vec3(Vec3::ZERO))));
}

#[test]
fn the_stages_run_in_order() {
    use VfxLane::*;
    let mut i = play(FIRE_BURST, &[], 2);
    i.set_trace(true);
    i.run(2);
    let t: Vec<(u64, VfxLane, Option<usize>, usize)> = i.trace().iter().map(|s| (s.step, s.lane, s.emitter, s.particles)).collect();
    assert_eq!(
        t,
        [
            (0, SystemSpawn, None, 0),
            (0, SystemUpdate, None, 0),
            (0, Spawn, Some(0), 0),
            (0, Update, Some(0), 0),
            (0, ParticleSpawn, Some(0), 24),
            (0, ParticleUpdate, Some(0), 24),
            (0, Spawn, Some(1), 0),
            (0, Update, Some(1), 0),
            (0, ParticleSpawn, Some(1), 1),
            (0, ParticleUpdate, Some(1), 1),
            (1, SystemUpdate, None, 0),
            (1, Update, Some(0), 0),
            (1, ParticleUpdate, Some(0), 24),
            (1, Update, Some(1), 0),
            (1, ParticleUpdate, Some(1), 1),
        ]
    );
    // a loop runs its emitters' spawn lane as each loop starts, its bursts when they're due
    let mut p = play(PULSE, &[], 1);
    p.set_trace(true);
    p.run(121);
    let steps = |lane: VfxLane| p.trace().iter().filter(|s| s.lane == lane).map(|s| s.step).collect::<Vec<_>>();
    assert_eq!(steps(Spawn), [0, 60, 120]);
    assert_eq!(steps(ParticleSpawn), [0, 30, 60, 90, 120]);
    p.set_trace(false);
    assert!(p.trace().is_empty());
}

#[test]
fn spawning_lasts_the_duration_and_a_loop_starts_over() {
    // fire_burst spawns for 0.6 s (36 steps), and is done once its sparks are (0.6 s at most)
    let mut i = play(FIRE_BURST, &[], 1);
    i.run(10);
    assert!(i.spawning() && !i.done());
    i.run(26);
    assert!(!i.spawning());
    i.run(1);
    assert!(i.done());
    // pulse loops until it's stopped, then its particles finish
    let mut p = play(PULSE, &[], 1);
    p.run(575);
    assert!(p.spawning() && p.alive() >= 5, "the burst halfway through the tenth loop");
    p.stop();
    assert!(!p.spawning() && !p.done());
    p.run(54);
    assert!(p.done(), "a lifetime is 0.9 s at most");
    // a system of no duration spawns until it's stopped
    let mut probe = play(PROBE, &[], 0);
    probe.run(3000);
    assert!(probe.spawning());
}

#[test]
fn a_particle_lives_its_lifetime_in_steps() {
    let text = r#"{ "id": "one", "emitters": [
        { "id": "half", "max_particles": 1, "spawn": [{ "module": "spawn_burst", "count": 1, "at": 0 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 0.5 }] },
        { "id": "none", "max_particles": 1, "spawn": [{ "module": "spawn_burst", "count": 1, "at": 0 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 0 }] }
    ] }"#;
    let mut i = play(text, &[], 0);
    let mut seen = [0, 0];
    let mut ages: Vec<u32> = vec![];
    for _ in 0..40 {
        i.step();
        for e in i.emitters() {
            seen[e.index] += e.particles.len();
            ages.extend(e.particles.age());
        }
    }
    assert_eq!(seen, [30, 0], "half a second is 30 frames; a lifetime of 0 is never seen");
    assert_eq!(ages, (1..=30).collect::<Vec<u32>>(), "a step old as it's first seen, its lifetime old as it's last");
}

#[test]
fn names_are_read_and_written_by_their_namespace() {
    let mut i = play(PROBE, &[], 0);
    assert_eq!(i.read("System.Age", At::System), Some(Val::Float(0.0)));
    i.run(3);
    assert_eq!(i.read("System.Age", At::System), Some(Val::Float(0.05)));
    assert_eq!(i.read("Engine.Age", At::System), Some(Val::Float(0.05)));
    assert_eq!(i.read("Emitter.Age", At::Emitter(0)), Some(Val::Float(0.05)));
    assert_eq!(i.read("Emitter.Alive", At::Emitter(0)), Some(Val::Int(3)));
    assert_eq!(i.read("Emitter.Alive", At::System), None, "an emitter's, read at the system");
    assert_eq!(i.read("Particle.Size", At::Emitter(0)), None, "a particle's, read at an emitter");
    assert_eq!(i.read("Particle.Age", At::Particle(0, 0)), Some(Val::Float(0.05)));
    assert_eq!(i.read("Particle.NormalizedAge", At::Particle(0, 0)), Some(Val::Float(0.01)));
    assert_eq!(i.read("Particle.Age", At::Particle(0, 9)), None, "no such particle");
    assert_eq!(i.read("Emitter.Age", At::Emitter(3)), None, "no such emitter");
    assert_eq!(i.read("User.Tint", At::Particle(0, 0)), Some(Val::Color([0.5, 0.25, 1.0, 1.0])));
    assert_eq!(i.read("Engine.Night", At::System), Some(Val::Bool(false)));
    assert_eq!(i.read("Nope.Thing", At::System), None);
    // the stage's, read from the next step on: the two spawned at step 3 read 3 alive, times the
    // particles scale of a half
    i.set_engine(Engine { night: true, quality: 0.5, ..Engine::default() });
    assert_eq!(i.read("Engine.Night", At::System), Some(Val::Bool(true)));
    i.step();
    assert_eq!(sizes(&i, 0), [0.0, 0.0, 0.0, 1.5, 1.5]);
    // writes are typed, and only where the namespace allows
    assert_eq!(i.write("Particle.Size", At::Particle(0, 1), Val::Float(0.7)), Ok(()));
    assert_eq!(i.read("Particle.Size", At::Particle(0, 1)), Some(Val::Float(0.7)));
    assert_eq!(i.write("Particle.Lifetime", At::Particle(0, 1), Val::Int(2)), Ok(()), "an int widens to a float");
    assert_eq!(i.read("Particle.Lifetime", At::Particle(0, 1)), Some(Val::Float(2.0)));
    assert_eq!(i.write("Particle.Position", At::Particle(0, 1), Val::Vec3(Vec3::new(1.0, 2.0, 3.0))), Ok(()));
    i.step();
    assert_eq!(i.read("Particle.Position", At::Particle(0, 1)), Some(Val::Vec3(Vec3::new(1.0, 2.0, 3.0))), "still, it stays where it was put");
    assert_eq!(i.write("Particle.Position", At::Particle(0, 1), Val::Float(1.0)), Err("Particle.Position is a vec3, got a float".into()));
    assert_eq!(i.write("Engine.Night", At::System, Val::Bool(false)), Err("Engine.Night is the stage's, read-only".into()));
    assert_eq!(i.write("Particle.Age", At::Particle(0, 1), Val::Float(0.0)), Err("Particle.Age is worked out by the step, read-only".into()));
    assert_eq!(i.write("Emitter.Alive", At::Emitter(0), Val::Int(0)), Err("Emitter.Alive is worked out by the step, read-only".into()));
    assert_eq!(i.write("System.Age", At::System, Val::Float(0.0)), Err("System.Age is worked out by the step, read-only".into()));
    assert_eq!(i.write("Particle.Size", At::Emitter(0), Val::Float(1.0)), Err("Particle.Size is a particle's: write it at one".into()));
    assert_eq!(i.write("Particle.Size", At::Particle(0, 9), Val::Float(1.0)), Err("no particle 9 in emitter 0".into()));
    assert_eq!(i.write("Particle.Mood", At::Particle(0, 1), Val::Float(1.0)), Err("Particle.Mood: no such attribute".into()));
    assert_eq!(i.write("User.Tint", At::System, Val::Color([1.0; 4])), Ok(()));
    assert_eq!(i.read("User.Tint", At::System), Some(Val::Color([1.0; 4])));
    assert_eq!(i.write("User.Tint", At::System, Val::Float(1.0)), Err("User.Tint is a color, got a float".into()));
    assert_eq!(i.write("User.Nope", At::System, Val::Float(1.0)), Err("User.Nope: the system has no such parameter".into()));
    // an enum parameter keeps to its names
    let mut s = system(PROBE);
    s.user.insert("Mood".into(), serde_json::from_value(json!({ "type": "enum", "default": "calm", "values": ["calm", "wild"] })).unwrap());
    let mut e = Instance::spawn(&s, &shared, &BTreeMap::new(), 0, Anchor::default()).unwrap();
    assert_eq!(e.read("User.Mood", At::System), Some(Val::Enum(Name::of("calm"))));
    assert_eq!(e.set_user("Mood", Val::Enum(Name::of("wild"))), Ok(()));
    assert!(e.set_user("Mood", Val::Enum(Name::of("sad"))).unwrap_err().starts_with("User.Mood: "));
}

#[test]
fn bindings_and_values_read_as_typed() {
    // a curve: piecewise linear between its points, flat outside them
    let c = Curve(vec![[0.0, 0.0], [0.25, 1.0], [1.0, 0.0]]);
    assert_eq!([-1.0, 0.0, 0.125, 0.25, 0.625, 1.0, 2.0].map(|t| c.at(t)), [0.0, 0.0, 0.5, 1.0, 0.5, 0.0, 0.0]);
    assert_eq!((Curve(vec![]).at(0.5), Curve(vec![[0.3, 2.0]]).at(0.9), Curve(vec![[0.0, 1.0], [0.5, 1.0], [0.5, 3.0], [1.0, 3.0]]).at(0.5)), (0.0, 2.0, 1.0));
    // a range: each draw within its ends, a whole one with both ends drawn
    let mut s = system(PULSE);
    s.emitters[0].max_particles = Some(200);
    s.emitters[0].spawn = Some(vec![serde_json::from_value(json!({ "module": "spawn_burst", "count": 200 })).unwrap()]);
    let mut i = Instance::spawn(&s, &shared, &BTreeMap::new(), 8, Anchor::default()).unwrap();
    i.step();
    let ps = i.emitter("beat").unwrap().particles;
    assert_eq!(ps.len(), 200);
    assert!(ps.lifetime().iter().all(|l| (0.2..=0.9).contains(l)));
    assert!(ps.lifetime().iter().any(|l| *l < 0.3) && ps.lifetime().iter().any(|l| *l > 0.8), "drawn across the range");
    let counts: Vec<usize> = (0..64).map(|seed| play(PULSE, &[], seed)).map(|mut p| {
        p.step();
        p.alive()
    }).collect();
    assert!(counts.iter().all(|n| (6..=12).contains(n)));
    assert!(counts.contains(&6) && counts.contains(&12), "both ends drawn: {counts:?}");
    // constants of each type
    assert_eq!(constant(&json!(3), VfxType::Float), Some(Val::Float(3.0)));
    assert_eq!((constant(&json!(4), VfxType::Int), constant(&json!(2.5), VfxType::Int)), (Some(Val::Int(4)), None));
    assert_eq!(constant(&json!([1, 2]), VfxType::Vec2), Some(Val::Vec2([1.0, 2.0])));
    assert_eq!(constant(&json!([1, 2, 3]), VfxType::Vec3), Some(Val::Vec3(Vec3::new(1.0, 2.0, 3.0))));
    assert_eq!(constant(&json!([2, 1, 0.5, 1]), VfxType::Color), Some(Val::Color([2.0, 1.0, 0.5, 1.0])), "four numbers are linear, and may go over 1");
    assert_eq!(constant(&json!("cone"), VfxType::Enum), Some(Val::Enum(Name::of("cone"))));
    assert_eq!((constant(&json!(true), VfxType::Bool), constant(&json!(1), VfxType::Bool)), (Some(Val::Bool(true)), None));
    // colours written "#rrggbb" are sRGB, made linear with no call into libm: as `world::color`
    // has them, to a millionth
    for b in 0..=255u8 {
        let text = format!("#{b:02x}{b:02x}{b:02x}");
        let (ours, theirs) = (hex(&text).unwrap(), world::color(&text));
        assert!((ours[0] - theirs[0]).abs() < 1e-6 && ours[0] == ours[2], "{text}: {ours:?} {theirs:?}");
    }
    assert_eq!((hex("#ffffff"), hex("#000000")), (Some([1.0; 4]), Some([0.0, 0.0, 0.0, 1.0])));
    assert_eq!(hex("#ffffff80").unwrap()[3], 128.0 / 255.0, "the alpha as it is");
    assert_eq!((hex("ffffff"), hex("#fff"), hex("#gg0000")), (None, None, None));
    // names compare as numbers
    assert_eq!(Name::of("sphere"), Name::of("sphere"));
    assert_ne!(Name::of("sphere"), Name::of("box"));
    // typed reads of a value of another type
    assert_eq!((Val::Int(3).float(), Val::Float(2.9).int(), Val::Int(2).bool(), Val::Float(0.5).vec3()), (3.0, 2, true, Vec3::splat(0.5)));
    assert_eq!((Val::Vec3(Vec3::ONE).color(), Val::Bool(true).color()), ([1.0; 4], [0.0; 4]));
    assert_eq!((Val::Int(1).to(VfxType::Float), Val::Float(1.0).to(VfxType::Int)), (Some(Val::Float(1.0)), None));
    assert_eq!((seconds(18), steps_of(0.3), steps_of(-1.0)), (0.3, 18, 0));
}

#[test]
fn a_nested_seed_derives_from_its_parent() {
    let (a, b) = (play(FIRE_BURST, &[], 1), play(FIRE_BURST, &[], 2));
    let n = nested_seed(a.seed(), 42);
    assert_eq!(n, nested_seed(a.seed(), 42), "the same parent and draw: the same seed");
    assert_ne!(n, nested_seed(b.seed(), 42), "another parent: another seed");
    assert_ne!(n, nested_seed(a.seed(), 43), "another particle's draw: another seed");
    // so a system nested with it plays the same each time its parent does
    let nested = |seed: u64| {
        let mut i = Instance::new(program(FIRE_BURST), &BTreeMap::new(), seed, Anchor::default());
        i.run(5);
        i.bytes()
    };
    assert_eq!(nested(n), nested(nested_seed(a.seed(), 42)));
    assert_ne!(nested(n), nested(nested_seed(b.seed(), 42)));
}

#[test]
fn every_module_and_attribute_of_the_content_is_the_steps() {
    // the attributes: the same names and types, in the same order, each in its namespace
    let ours: Vec<(&str, VfxType)> = Attr::ALL.iter().map(|a| (a.name(), a.ty())).collect();
    let theirs: Vec<(&str, VfxType)> = content::VFX_ATTRIBUTES.iter().map(|a| (a.name, a.ty)).collect();
    assert_eq!(ours, theirs);
    assert!(Attr::ALL.iter().all(|a| VfxNamespace::split(a.name()).map(|(ns, _)| ns) == Some(a.namespace())));
    assert!(Attr::ALL.iter().all(|a| !a.writable() || a.namespace() == VfxNamespace::Particle));
    // every module of the catalogue, alone in a lane it stands in, is read into the module of
    // its name
    let none = |_: &str| -> Option<VfxEmitter> { None };
    for def in content::VFX_CATALOGUE {
        let lane = def.lanes[0];
        let mut m = json!({ "module": def.name });
        if def.raises() {
            m["event"] = json!("Ping");
        }
        let mut e = json!({ "id": "e", "max_particles": 1 });
        e[lane.name()] = json!([m]);
        let s: VfxSystem = serde_json::from_value(json!({ "id": "s", "emitters": [e] })).unwrap();
        let p = Program::new(&s, &none).unwrap_or_else(|err| panic!("{}: {err}", def.name));
        assert_eq!(p.emitters[0].lane(lane)[0].module.name(), def.name);
    }
    // a new particle's values are the catalogue's defaults
    let default = |module: &str, input: &str| content::vfx_module(module).unwrap().input(input).unwrap().default_value().unwrap().as_f64().unwrap() as f32;
    assert_eq!((DEFAULT_LIFETIME, DEFAULT_SIZE), (default("initial_lifetime", "seconds"), default("initial_size", "size")));
}

/// A system of one emitter `e` (its fields as JSON), its other fields as `system` has them,
/// spawned with `seed` under the stage's particles scale `quality`.
fn lone(system: Value, e: Value, seed: u64, quality: f32) -> Instance {
    let mut s = system;
    s["id"] = json!("lone");
    let mut e = e;
    e["id"] = json!("e");
    s["emitters"] = json!([e]);
    let s: VfxSystem = serde_json::from_value(s).unwrap();
    let mut i = Instance::spawn(&s, &shared, &BTreeMap::new(), seed, Anchor::default()).unwrap_or_else(|err| panic!("{err}"));
    i.set_engine(Engine { quality, ..Engine::default() });
    i
}

fn alive(i: &Instance) -> usize {
    i.emitter("e").unwrap().particles.len()
}

#[test]
fn a_rate_spawns_its_count_a_second() {
    let rate = |per_second: Value, seed: u64, quality: f32| {
        let e = json!({ "max_particles": 512, "update": [{ "module": "spawn_rate", "per_second": per_second }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 60 }] });
        lone(json!({}), e, seed, quality)
    };
    for seed in 0..32 {
        let mut i = rate(json!(25), seed, 1.0);
        let mut last = 0;
        for step in 1..=600u64 {
            i.step();
            let n = alive(&i);
            assert!(n - last <= 1, "25 a second is one particle a step or none, never a clump: {} at step {step}", n - last);
            let want = 25.0 * step as f32 / 60.0;
            assert!((n as f32 - want).abs() <= 1.0, "seed {seed}, step {step}: {n} spawned, {want} owed");
            last = n;
        }
    }
    // the part of a particle a rate starts with is drawn: emitters of one rate don't spawn in step
    let firsts: Vec<u64> = (0..16).map(|seed| {
        let mut i = rate(json!(5), seed, 1.0);
        (1..).find(|_| {
            i.step();
            alive(&i) > 0
        }).unwrap()
    }).collect();
    assert!(firsts.iter().any(|s| *s != firsts[0]), "{firsts:?}");
    // a rate of 0, or below it, spawns nothing; 120 a second spawns two a step
    for (per_second, want) in [(json!(0), 0), (json!(-5), 0), (json!(120), 120)] {
        let mut i = rate(per_second.clone(), 1, 1.0);
        i.run(60);
        assert_eq!(alive(&i), want, "{per_second}");
    }
    // the fireflies spawn while it's night, User.Count a second, scaled at Normal by a half
    // and their medium spawn scale of 0.6: 30 a second becomes 9
    let mut flies = play(FIREFLIES, &[], 2);
    flies.run(120);
    assert_eq!(flies.alive(), 0, "by day");
    flies.set_engine(Engine { night: true, ..Engine::default() });
    flies.run(60);
    assert!((29..=31).contains(&flies.alive()), "{}", flies.alive());
    let mut few = play(FIREFLIES, &[("Count", json!(30))], 2);
    few.set_engine(Engine { night: true, quality: 0.5, ..Engine::default() });
    few.run(180);
    assert!((26..=28).contains(&few.alive()), "9 a second for 3 seconds: {}", few.alive());
}

#[test]
fn a_burst_spawns_its_count_when_it_is_due() {
    let e = json!({ "max_particles": 64, "spawn": [{ "module": "spawn_burst", "count": 7, "at": 0.25 }, { "module": "spawn_burst", "count": 3 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 5 }] });
    let mut i = lone(json!({}), e, 0, 1.0);
    let counts: Vec<usize> = (0..20).map(|_| {
        i.step();
        alive(&i)
    }).collect();
    assert_eq!(counts[..15], [3; 15], "3 at once, the 7 due at 0.25 s, step 15");
    assert_eq!(counts[15..], [10; 5]);
}

#[test]
fn spawn_counts_scale_with_the_particles_level_rounded_by_the_dice() {
    let burst = |n: u32, scale: Value, seed: u64, quality: f32| {
        let e = json!({ "max_particles": 64, "spawn": [{ "module": "spawn_burst", "count": n }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 5 }] });
        let mut i = lone(json!({ "scalability": { "spawn_scale": scale } }), e, seed, quality);
        i.step();
        alive(&i)
    };
    // a half scale on 25: 12 or 13, about half the time each, the same for the same seed
    let halves: Vec<usize> = (0..400).map(|seed| burst(25, json!({}), seed, 0.5)).collect();
    assert!(halves.iter().all(|n| *n == 12 || *n == 13), "{halves:?}");
    let thirteens = halves.iter().filter(|n| **n == 13).count();
    assert!((160..=240).contains(&thirteens), "13 drawn {thirteens} times in 400");
    assert!((0..400).all(|seed| burst(25, json!({}), seed, 0.5) == halves[seed as usize]), "deterministically");
    // whole scales draw nothing and spawn the count as it is
    assert!((0..16).all(|seed| burst(25, json!({}), seed, 1.0) == 25 && burst(24, json!({}), seed, 0.5) == 12));
    // the system's spawn scale for the level: Few (0.25) times its low 0.4 on 20 is 2; Normal
    // (0.5) times its medium 0.3 on 20 is 3; Many (1) times its high 0.5 is 10
    let scale = json!({ "low": 0.4, "medium": 0.3, "high": 0.5 });
    assert_eq!([0.25, 0.5, 1.0].map(|q| burst(20, scale.clone(), 3, q)), [2, 3, 10]);
    // and a stage that says no particles gets none
    assert_eq!(burst(20, json!({}), 3, 0.0), 0);
    assert_eq!(spawn_scale(&program(FIREFLIES), 0.5), 0.3);
    assert_eq!(spawn_scale(&program(FIREFLIES), f32::NAN), 0.0);
}

/// 500 particles spawned by one `initial_position`, where they are.
fn spread(position: Value) -> Vec<Vec3> {
    let mut m = position;
    m["module"] = json!("initial_position");
    let e = json!({ "max_particles": 500, "spawn": [{ "module": "spawn_burst", "count": 500 }], "particle_spawn": [m, { "module": "initial_lifetime", "seconds": 1 }] });
    let mut i = lone(json!({}), e, 6, 1.0);
    i.step();
    // where they were spawned: a still particle stays put
    i.emitter("e").unwrap().particles.position().to_vec()
}

fn mean(ps: &[Vec3]) -> Vec3 {
    ps.iter().copied().sum::<Vec3>() / ps.len() as f32
}

#[test]
fn shapes_stay_inside_their_bounds() {
    let o = Vec3::new(1.0, 2.0, -3.0);
    let eps = 1e-5;
    assert!(spread(json!({ "shape": "point", "offset": [1, 2, -3] })).iter().all(|p| *p == o));
    // a sphere: within its radius, through the whole of it (a quarter of a ball is past 0.9 of
    // its radius), its middle at the offset
    let ps = spread(json!({ "shape": "sphere", "radius": 0.5, "offset": [1, 2, -3] }));
    assert!(ps.iter().all(|p| (*p - o).length() <= 0.5 + eps));
    let out = ps.iter().filter(|p| (**p - o).length() > 0.45).count();
    assert!((90..=170).contains(&out), "{out} of 500 past 0.9 of the radius, 27% of a ball's volume");
    assert!((mean(&ps) - o).length() < 0.05, "{:?}", mean(&ps));
    // a box: within its edges, to its corners
    let ps = spread(json!({ "shape": "box", "size": [4, 1, 2], "offset": [1, 2, -3] }));
    assert!(ps.iter().all(|p| ((*p - o).abs() - Vec3::new(2.0, 0.5, 1.0)).max_element() <= eps));
    let (lo, hi) = ps.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(*p - o), hi.max(*p - o)));
    assert!(lo.cmplt(Vec3::new(-1.9, -0.45, -0.9)).all() && hi.cmpgt(Vec3::new(1.9, 0.45, 0.9)).all(), "{lo:?} {hi:?}");
    // a disc: flat on the ground, within its radius, all the way round
    let ps = spread(json!({ "shape": "disc", "radius": 2, "offset": [1, 2, -3] }));
    assert!(ps.iter().all(|p| p.y == o.y && Vec3::new(p.x - o.x, 0.0, p.z - o.z).length() <= 2.0 + eps));
    assert!((mean(&ps) - o).length() < 0.15, "{:?}", mean(&ps));
    for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        assert!(ps.iter().any(|p| (p.x - o.x) * x + (p.z - o.z) * z > 1.8), "toward {x} {z}");
    }
    // a cone: its tip at the offset, as high as its size's y, as wide as its radius at the top
    let ps = spread(json!({ "shape": "cone", "radius": 1, "size": [1, 3, 1], "offset": [1, 2, -3] }));
    for p in &ps {
        let (up, out) = (p.y - o.y, Vec3::new(p.x - o.x, 0.0, p.z - o.z).length());
        assert!((0.0..=3.0 + eps).contains(&up) && out <= up / 3.0 + eps, "{p:?}");
    }
    assert!(ps.iter().filter(|p| p.y - o.y > 1.5).count() > 350, "most of a cone's volume is in its upper half (7/8)");
}

/// 400 particles spawned by one `initial_velocity`, their velocities; at `at`, the stage's target
/// at `target`.
fn launch(velocity: Value, at: [f32; 3], target: Vec3) -> Vec<Vec3> {
    let mut m = velocity;
    m["module"] = json!("initial_velocity");
    let e = json!({ "max_particles": 400, "spawn": [{ "module": "spawn_burst", "count": 400 }], "particle_spawn": [{ "module": "initial_position", "offset": at }, m] });
    let mut i = lone(json!({}), e, 9, 1.0);
    i.set_engine(Engine { target, ..Engine::default() });
    i.step();
    i.emitter("e").unwrap().particles.velocity().to_vec()
}

#[test]
fn velocities_keep_to_their_shape() {
    // a cone of 70 degrees around up, at the speeds of its range, out to its edge
    let vs = launch(json!({ "shape": "cone", "axis": [0, 2, 0], "angle": 70, "speed": { "range": [1.5, 3.5] } }), [0.0; 3], Vec3::ZERO);
    let edge = 70f32.to_radians().cos();
    assert!(vs.iter().all(|v| (1.5 - 1e-5..=3.5 + 1e-5).contains(&v.length()) && v.normalize().y >= edge - 1e-5));
    assert!(vs.iter().any(|v| v.normalize().y < 60f32.to_radians().cos()), "out to the edge");
    assert!(mean(&vs).x.abs() < 0.2 && mean(&vs).z.abs() < 0.2, "all the way round: {:?}", mean(&vs));
    // evenly over the cap: half its area is past the cosine halfway from the edge's to 1
    let past = vs.iter().filter(|v| v.normalize().y < (1.0 + edge) / 2.0).count();
    assert!((160..=240).contains(&past), "{past} of 400");
    // a cone of 0 is its axis; one of 180 is any way at all
    assert!(launch(json!({ "shape": "cone", "axis": [1, 0, 0], "angle": 0, "speed": 2 }), [0.0; 3], Vec3::ZERO).iter().all(|v| (*v - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-5));
    let all = launch(json!({ "shape": "cone", "angle": 180 }), [0.0; 3], Vec3::ZERO);
    let down = all.iter().filter(|v| v.y < -0.5).count();
    assert!((70..=130).contains(&down), "a quarter of them well down: {down} of 400");
    // toward the stage's target from where each one is, at its speed
    let target = Vec3::new(4.0, 1.0, 3.0);
    let vs = launch(json!({ "shape": "direction", "toward": "Engine.Target", "speed": 8 }), [0.0, 1.0, 0.0], target);
    assert!(vs.iter().all(|v| (*v - Vec3::new(0.8, 0.0, 0.6) * 8.0).length() < 1e-5), "{:?}", vs[0]);
    // along its axis with nothing to aim at, or when it's already there
    assert!(launch(json!({ "shape": "direction", "axis": [0, 0, 1], "speed": 2 }), [0.0; 3], target).iter().all(|v| *v == Vec3::new(0.0, 0.0, 2.0)));
    assert!(launch(json!({ "shape": "direction", "toward": "Engine.Target", "axis": [0, 0, 1] }), [4.0, 1.0, 3.0], target).iter().all(|v| *v == Vec3::Z));
    // a sphere: any way, at its speed
    let vs = launch(json!({ "shape": "sphere", "speed": 3 }), [0.0; 3], Vec3::ZERO);
    assert!(vs.iter().all(|v| (v.length() - 3.0).abs() < 1e-5) && mean(&vs).length() < 0.4, "{:?}", mean(&vs));
}

#[test]
fn a_rotation_starts_at_its_angle_and_turns_by_its_spin() {
    let e = json!({ "max_particles": 8, "spawn": [{ "module": "spawn_burst", "count": 8 }], "particle_spawn": [{ "module": "initial_rotation", "angle": { "range": [10, 20] }, "spin": 90 }, { "module": "initial_lifetime", "seconds": 2 }] });
    let mut i = lone(json!({}), e, 1, 1.0);
    i.step();
    let first = i.emitter("e").unwrap().particles.rotation().to_vec();
    assert!(first.iter().all(|r| (11.5..=21.5).contains(r)), "its angle, a step's spin on: {first:?}");
    assert!(i.emitter("e").unwrap().particles.spin().iter().all(|s| *s == 90.0));
    i.run(59);
    let later = i.emitter("e").unwrap().particles.rotation();
    assert!(first.iter().zip(later).all(|(a, b)| (b - a - 88.5).abs() < 1e-3), "59 steps at 90 degrees a second");
}

#[test]
fn particles_expire_at_the_step_their_lifetime_ends() {
    // a burst of 40 with lifetimes drawn from 0.1 to 0.7 s: each is seen for the frames its
    // lifetime makes, the step's own count (the first whole step at or past it) and no other
    let e = json!({ "max_particles": 40, "spawn": [{ "module": "spawn_burst", "count": 40 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": { "range": [0.1, 0.7] } }] });
    let mut i = lone(json!({}), e, 5, 1.0);
    i.step();
    let frames: Vec<u64> = i.emitter("e").unwrap().particles.lifetime().iter().map(|l| (0..).find(|a| seconds(*a) >= *l).unwrap()).collect();
    assert!(frames.iter().any(|f| *f < 15) && frames.iter().any(|f| *f > 35), "{frames:?}");
    for step in 1..=45u64 {
        let want = frames.iter().filter(|f| step <= **f).count();
        assert_eq!(alive(&i), want, "after step {step}");
        i.step();
    }
    assert_eq!(alive(&i), 0);
    // and the ones a rate keeps spawning: about rate times lifetime alive once it's steady
    let e = json!({ "max_particles": 512, "update": [{ "module": "spawn_rate", "per_second": 60 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 0.5 }] });
    let mut i = lone(json!({}), e, 5, 1.0);
    i.run(120);
    assert_eq!(alive(&i), 30, "one a step, each seen 30 frames");
}

#[test]
fn directions_come_from_an_even_table_and_cosines_from_a_polynomial() {
    assert!(DIRECTIONS.iter().all(|d| (d.length() - 1.0).abs() < 1e-6));
    assert!(mean(&DIRECTIONS).length() < 0.01, "{:?}", mean(&DIRECTIONS));
    // no two alike, none far from another
    let nearest: Vec<f32> = DIRECTIONS.iter().enumerate().map(|(i, a)| DIRECTIONS.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, b)| a.dot(*b)).fold(-1.0, f32::max)).collect();
    assert!(nearest.iter().all(|d| (0.95..0.995).contains(d)), "{:?}", nearest.iter().fold((1.0f32, -1.0f32), |(lo, hi), d| (lo.min(*d), hi.max(*d))));
    for k in -1440..=1440 {
        let deg = k as f32 * 0.5;
        assert!((cos_deg(deg) as f64 - (deg as f64).to_radians().cos()).abs() < 1e-6, "{deg}");
    }
    assert_eq!((cos_deg(0.0), cos_deg(180.0), cos_deg(f32::NAN)), (1.0, -1.0, 1.0));
}

/// The banned calls (libm's, glam's that call it, the platform's), as code writes them.
const BANNED: [&str; 37] = [
    ".sin(", ".cos(", ".tan(", ".sin_cos(", ".asin(", ".acos(", ".atan(", ".atan2(", ".sinh(", ".cosh(", ".tanh(", ".exp(", ".exp2(", ".exp_m1(", ".ln(", ".ln_1p(", ".log(", ".log2(", ".log10(",
    ".powf(", ".powi(", ".cbrt(", ".hypot(", ".mul_add(", "from_angle", "from_rotation", "from_axis_angle", "angle_between", "slerp", "HashMap", "HashSet", "Instant", "SystemTime", "std::time", "std::thread", "std::env", "rand::",
];

/// A file's code, comments left out (the rules are named in them).
fn code(src: &str) -> String {
    src.lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n")
}

fn banned_in(src: &str) -> Vec<&'static str> {
    let code = code(src);
    BANNED.into_iter().filter(|b| code.contains(b)).collect()
}

#[test]
fn the_step_calls_nothing_in_libm_nor_the_platform() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![src.join("vfx_sim.rs")];
    if let Ok(dir) = std::fs::read_dir(src.join("vfx_sim")) {
        files.extend(dir.map(|e| e.unwrap().path()));
    }
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        assert_eq!(banned_in(&text), Vec::<&str>::new(), "{}", f.display());
    }
    // the grep sees what it should
    assert_eq!(banned_in("let y = x.powf(2.4).mul_add(a, b); // .sin(\n"), [".powf(", ".mul_add("]);
}

/// One step in seconds, as the runtime moves a particle by it.
const STEP: f32 = 1.0 / 60.0;

/// One particle spawned at `at` going at `velocity` (along one of its axes, or still), living
/// 10 s, its update lane `update`.
fn mover(at: [f32; 3], velocity: [f32; 3], update: Value) -> Instance {
    let speed = Vec3::from(velocity).length();
    let axis = if speed > 0.0 { velocity } else { [0.0, 1.0, 0.0] };
    let e = json!({
        "max_particles": 1,
        "spawn": [{ "module": "spawn_burst", "count": 1 }],
        "particle_spawn": [{ "module": "initial_lifetime", "seconds": 10 }, { "module": "initial_position", "offset": at }, { "module": "initial_velocity", "shape": "direction", "axis": axis, "speed": speed }],
        "particle_update": update
    });
    lone(json!({}), e, 1, 1.0)
}

/// Particle 0's position and velocity.
fn first(i: &Instance) -> (Vec3, Vec3) {
    let ps = i.emitter("e").unwrap().particles;
    (ps.position()[0], ps.velocity()[0])
}

#[test]
fn gravity_and_drag_change_the_velocity_a_step_at_a_time() {
    let mut i = mover([0.0; 3], [2.0, 0.0, 0.0], json!([{ "module": "gravity", "accel": -4.0 }, { "module": "drag", "amount": 1.2 }]));
    let (mut p, mut v) = (Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0));
    for _ in 0..90 {
        i.step();
        v.y += -4.0 * STEP;
        v /= 1.0 + 1.2 * STEP;
        p += v * STEP;
        assert_eq!(first(&i), (p, v));
    }
    assert!(v.x > 0.0 && v.x < 2.0 && v.y < 0.0);
    // gravity's default pulls down; drag never turns a particle back however strong it is, and
    // one of 0 or less does nothing
    let mut i = mover([0.0; 3], [3.0, 0.0, 0.0], json!([{ "module": "gravity" }, { "module": "drag", "amount": 1e6 }]));
    for _ in 0..30 {
        i.step();
        let (_, v) = first(&i);
        assert!(v.x >= 0.0 && v.y <= 0.0 && v.is_finite(), "{v}");
    }
    let mut i = mover([0.0; 3], [3.0, 0.0, 0.0], json!([{ "module": "drag", "amount": -5 }]));
    i.run(10);
    assert_eq!(first(&i).1, Vec3::new(3.0, 0.0, 0.0));
}

#[test]
fn wind_draws_the_velocity_toward_the_airs_across_the_ground() {
    let blown = |strength: f32| {
        let mut i = mover([0.0; 3], [0.0; 3], json!([{ "module": "wind", "strength": strength }]));
        i.set_engine(Engine { wind: Vec3::new(3.0, 1.0, -1.5), ..Engine::default() });
        i
    };
    let mut i = blown(2.0);
    let mut last = Vec3::ZERO;
    for _ in 0..240 {
        i.step();
        let v = first(&i).1;
        assert!(v.x > last.x && v.x <= 3.0 && v.z < last.z && v.z >= -1.5, "it never overtakes the wind: {v}");
        assert_eq!(v.y, 0.0, "up and down are left to the other forces");
        last = v;
    }
    assert!(last.x > 2.99 && last.z < -1.49, "it caught up with the wind: {last}");
    let mut still = blown(0.0);
    still.run(10);
    assert_eq!(first(&still).1, Vec3::ZERO);
    // the world's wind in an anchor's frame (facing +x, its forward is the world's +x)
    let a = Anchor { at: Vec3::new(5.0, 1.0, 2.0), forward: Vec3::X };
    assert_eq!(a.local_way(Vec3::new(1.0, 0.5, 0.0)), Vec3::new(0.0, 0.5, 1.0));
    assert_eq!(a.to_world(a.local_way(Vec3::new(1.0, 0.5, 0.0))) - a.at, Vec3::new(1.0, 0.5, 0.0));
}

#[test]
fn an_attractor_pulls_within_its_radius() {
    let pull = json!([{ "module": "attractor", "at": [0, 0, 0], "strength": 2.0, "radius": 2.0 }]);
    let mut near = mover([1.0, 0.0, 0.0], [0.0; 3], pull.clone());
    near.step();
    assert_eq!(first(&near).1, Vec3::new(-STEP, 0.0, 0.0), "toward it, at half its strength halfway out");
    let mut far = mover([3.0, 0.0, 0.0], [0.0; 3], pull.clone());
    far.run(10);
    assert_eq!(first(&far), (Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO), "nothing past its radius");
    let mut centre = mover([0.0; 3], [0.0; 3], pull.clone());
    centre.run(10);
    assert_eq!(first(&centre), (Vec3::ZERO, Vec3::ZERO), "nothing at its very centre, where there's no way to go");
    let mut away = mover([1.0, 0.0, 0.0], [0.0; 3], json!([{ "module": "attractor", "strength": -2.0 }]));
    away.step();
    assert!(first(&away).1.x > 0.0, "below 0 it pushes away");
    // pulled in, it goes through and swings about the point, never out past where it started
    let mut swing = mover([1.0, 0.0, 0.0], [0.0; 3], pull);
    let mut crossed = false;
    for _ in 0..240 {
        swing.step();
        let (p, _) = first(&swing);
        assert!(p.length() < 1.01, "{p}");
        crossed |= p.x < -0.5;
    }
    assert!(crossed);
}

#[test]
fn size_and_colour_follow_their_curves_over_age() {
    let e = json!({
        "max_particles": 1,
        "spawn": [{ "module": "spawn_burst", "count": 1 }],
        "particle_spawn": [{ "module": "initial_lifetime", "seconds": 1 }, { "module": "initial_size", "size": 0.2 }, { "module": "initial_color", "color": [1, 0, 0, 1] }],
        "particle_update": [
            { "module": "scale_by_age", "curve": [[0, 1], [0.5, 3], [1, 0]] },
            { "module": "colour_by_age", "color": [0, 0, 1, 1], "alpha": { "curve": [[0, 0], [0.5, 1], [1, 0]] } }
        ]
    });
    let mut i = lone(json!({}), e, 1, 1.0);
    let (size, alpha) = (Curve(vec![[0.0, 1.0], [0.5, 3.0], [1.0, 0.0]]), Curve(vec![[0.0, 0.0], [0.5, 1.0], [1.0, 0.0]]));
    let mut seen = vec![];
    for _ in 0..60 {
        i.step();
        let ps = i.emitter("e").unwrap().particles;
        // worked out at the age it had as the step began
        let t = (seconds(u64::from(ps.age()[0] - 1)) / 1.0).min(1.0);
        assert_eq!(ps.size()[0], 0.2 * size.at(t));
        assert_eq!(ps.color()[0], [1.0 + (0.0 - 1.0) * t, 0.0, t, alpha.at(t)], "from red to blue, fading in and out");
        seen.push((ps.age()[0], ps.size()[0], ps.color()[0][3]));
    }
    assert_eq!(i.alive(), 1);
    i.step();
    assert_eq!(i.alive(), 0, "a second lived");
    // piecewise linear: three times its size halfway, nothing at the end; its alpha likewise
    let at = |age: u32| *seen.iter().find(|s| s.0 == age).unwrap();
    assert_eq!([at(1).1, at(16).1, at(31).1, at(46).1], [0.2, 0.2 * 2.0, 0.2 * 3.0, 0.2 * 1.5]);
    assert_eq!([at(1).2, at(16).2, at(31).2, at(46).2], [0.0, 0.5, 1.0, 0.5]);
    // a colour over 1 glows more as it ages (emissive over life); an alpha unwritten is kept, and
    // so is a colour unwritten
    let glow = |update: Value| {
        let e = json!({ "max_particles": 1, "spawn": [{ "module": "spawn_burst", "count": 1 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 1 }, { "module": "initial_color", "color": [1, 1, 1, 0.5] }], "particle_update": update });
        let mut i = lone(json!({}), e, 1, 1.0);
        i.run(31);
        i.emitter("e").unwrap().particles.color()[0]
    };
    assert_eq!(glow(json!([{ "module": "colour_by_age", "color": [4, 2, 1, 1] }])), [2.5, 1.5, 1.0, 0.5], "halfway to four times as bright");
    assert_eq!(glow(json!([{ "module": "colour_by_age", "alpha": 0.5 }])), [1.0, 1.0, 1.0, 0.25]);
}

#[test]
fn curl_noise_is_a_hashed_flow_the_same_bits_every_time() {
    let points: Vec<Vec3> = (0..600).map(|k| k as f32).map(|k| Vec3::new((k * 0.731) % 8.0 - 4.0, (k * 0.377) % 8.0 - 4.0, (k * 0.529) % 8.0 - 4.0)).collect();
    for p in &points {
        assert_eq!(curl(9, *p).to_array().map(f32::to_bits), curl(9, *p).to_array().map(f32::to_bits), "the same point and seed, the same bits");
    }
    assert!(points.iter().filter(|p| curl(9, **p) != curl(10, **p)).count() > 590, "another seed, another flow");
    // a flow that neither gathers nor spreads: no divergence, by central differences within a cell
    let h = 0.01;
    let inside = |x: f32| (0.1..0.9).contains(&(x - x.floor()));
    let mut checked = 0;
    for p in points.iter().filter(|p| inside(p.x) && inside(p.y) && inside(p.z)) {
        let d = |e: Vec3, k: usize| (curl(9, *p + e * h)[k] - curl(9, *p - e * h)[k]) / (2.0 * h);
        let div = d(Vec3::X, 0) + d(Vec3::Y, 1) + d(Vec3::Z, 2);
        assert!(div.abs() < 1e-2, "{p}: {div}");
        checked += 1;
    }
    assert!(checked > 100, "{checked}");
    // never over 3√3, about 1 long, and nothing where a point isn't finite or is too far out
    let lengths: Vec<f32> = points.iter().map(|p| curl(9, *p).length()).collect();
    assert!(lengths.iter().all(|l| *l <= 3.0 * 3f32.sqrt() + 1e-5));
    let mean = lengths.iter().sum::<f32>() / lengths.len() as f32;
    assert!((0.4..2.5).contains(&mean), "{mean}");
    assert_eq!((curl(9, Vec3::NAN), curl(9, Vec3::splat(f32::INFINITY)), curl(9, Vec3::splat(2e6))), (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO));
    // in a system: the fireflies wander by night, the same bytes each time; at no strength, still
    let night = |text: &str| {
        let mut i = play(text, &[], 3);
        i.set_engine(Engine { night: true, ..Engine::default() });
        i.run(120);
        i
    };
    let (a, b) = (night(FIREFLIES), night(FIREFLIES));
    assert_eq!(a.bytes(), b.bytes());
    let flies = a.emitter("flies").unwrap().particles;
    assert!(flies.len() > 30 && flies.velocity().iter().all(|v| v.length() > 0.0), "the noise moves every fly");
    let calm = night(&FIREFLIES.replace("\"strength\": 0.4", "\"strength\": 0"));
    assert!(calm.emitter("flies").unwrap().particles.velocity().iter().all(|v| *v == Vec3::ZERO));
}

#[test]
fn particles_meet_the_ground_they_are_handed() {
    // falling at a cell a second from half a cell up, a particle dies at the step it would go under
    // the ground (`height` above it): flat and level with the anchor, or the map's, handed in
    let dies = |ground: f32, height: f32| {
        let (mut y, mut s) = (0.5f32, 0u32);
        while (y + -STEP) + -height >= ground {
            y += -STEP;
            s += 1;
        }
        s
    };
    let run = |height: f32, ground: &dyn Ground| {
        let mut i = mover([0.0, 0.5, 0.0], [0.0, -1.0, 0.0], json!([{ "module": "kill_below_ground", "height": height }]));
        (0..1000u32).find(|_| {
            i.step_on(ground);
            alive(&i) == 0
        })
    };
    assert_eq!(run(0.0, &Flat(0.0)), Some(dies(0.0, 0.0)));
    assert_eq!(run(0.25, &Flat(0.0)), Some(dies(0.0, 0.25)));
    assert_eq!(run(0.0, &|_: f32, _: f32| -1.0), Some(dies(-1.0, 0.0)));
    assert!((59..=61).contains(&(dies(-1.0, 0.0) - dies(0.0, 0.0))), "a cell lower, about a second later (60 steps, give or take the float rounding of the fall)");
    let mut i = mover([0.0, 0.5, 0.0], [0.0, -1.0, 0.0], json!([{ "module": "kill_below_ground" }]));
    i.run(u64::from(dies(0.0, 0.0)) + 1);
    assert_eq!(alive(&i), 0, "with no ground handed in, it's level with the anchor");
    // dropped a cell, it bounces off the ground and is never under it, each bounce lower
    let mut ball = mover([0.0, 1.0, 0.0], [0.0; 3], json!([{ "module": "gravity" }, { "module": "ground_bounce", "restitution": 0.5 }]));
    let (mut peaks, mut top) = (vec![], 0.0f32);
    for _ in 0..240 {
        ball.step();
        let ps = ball.emitter("e").unwrap().particles;
        let (p, v, hit) = (ps.position()[0], ps.velocity()[0], ps.collided()[0]);
        assert!(p.y >= 0.0, "never under the ground: {p}");
        top = top.max(p.y);
        if hit && v.y > 0.0 && top > 1e-3 {
            peaks.push(top);
            top = 0.0;
        }
    }
    assert!(peaks.len() >= 3 && peaks.windows(2).take(3).all(|w| w[1] < w[0] * 0.5), "a bounce keeps half the speed, a quarter of the height: {peaks:?}");
    // with no restitution it stays on the ground
    let mut dead = mover([0.0, 1.0, 0.0], [0.0; 3], json!([{ "module": "gravity" }, { "module": "ground_bounce", "restitution": 0 }]));
    dead.run(120);
    let (p, v) = first(&dead);
    assert!(p.y >= 0.0 && p.y < 0.01 && v.y == 0.0, "{p} {v}");
    // on a slope handed in, as it rolls along it
    let slope = |x: f32, _: f32| 0.25 * x - 0.5;
    let mut rolling = mover([-2.0, 1.0, 0.0], [1.0, 0.0, 0.0], json!([{ "module": "gravity" }, { "module": "ground_bounce", "restitution": 0.6 }]));
    let mut hits = 0;
    for _ in 0..300 {
        rolling.step_on(&slope);
        let ps = rolling.emitter("e").unwrap().particles;
        let p = ps.position()[0];
        assert!(p.y >= slope(p.x, 0.0) - 1e-5, "never under the slope: {p}");
        hits += usize::from(ps.collided()[0]);
    }
    assert!(hits > 0);
}

#[test]
fn a_flipbook_frame_follows_the_age() {
    let book = content::VfxFlipbook { columns: 4, frames: 8, fps: 12.0, mode: "by_age".into() };
    assert_eq!([0.0, 0.124, 0.125, 0.5, 0.999, 1.0].map(|t| flipbook_frame(&book, 0, t)), [0, 0, 1, 4, 7, 7], "spread over its life");
    let looping = content::VfxFlipbook { mode: "loop".into(), ..book.clone() };
    assert_eq!([0, 4, 5, 30, 60, 61].map(|age| flipbook_frame(&looping, age, 0.0)), [0, 0, 1, 6, 4, 4], "12 a second, round and round");
    // a particle of a second, half its life lived
    let e = json!({ "max_particles": 1, "spawn": [{ "module": "spawn_burst", "count": 1 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 1 }] });
    let mut i = lone(json!({}), e, 1, 1.0);
    i.run(30);
    let ps = i.emitter("e").unwrap().particles;
    assert_eq!((ps.frame(0, &book), ps.frame(0, &looping)), (4, 6));
}

#[test]
fn update_modules_never_make_a_nan() {
    // every update module at once, with large and odd inputs, on a sloping ground, for 15 s
    let e = json!({
        "max_particles": 300,
        "update": [{ "module": "spawn_rate", "per_second": 400 }],
        "particle_spawn": [
            { "module": "initial_lifetime", "seconds": { "range": [0.5, 6] } },
            { "module": "initial_position", "shape": "sphere", "radius": 3, "offset": [0, 2, 0] },
            { "module": "initial_velocity", "shape": "sphere", "speed": { "range": [0, 40] } },
            { "module": "initial_size", "size": { "range": [0, 2] } },
            { "module": "initial_color", "color": [3, 1, 0.5, 1] }
        ],
        "particle_update": [
            { "module": "gravity", "accel": -60 },
            { "module": "drag", "amount": 0.5 },
            { "module": "curl_noise", "strength": 30, "frequency": 4 },
            { "module": "wind", "strength": 8 },
            { "module": "attractor", "at": [0, 1, 0], "strength": -80, "radius": 5 },
            { "module": "scale_by_age", "curve": [[0, 0], [0.1, 4], [1, 0]] },
            { "module": "colour_by_age", "color": [0, 0, 10, 1], "alpha": { "curve": [[0, 1], [1, 0]] } },
            { "module": "ground_bounce", "restitution": 0.9 },
            { "module": "kill_below_ground", "height": -3 }
        ]
    });
    let mut i = lone(json!({}), e, 21, 1.0);
    i.set_engine(Engine { wind: Vec3::new(6.0, 0.0, -2.0), ..Engine::default() });
    let bumpy = |x: f32, z: f32| 0.3 * x - 0.2 * z;
    let mut most = 0;
    for _ in 0..900 {
        i.step_on(&bumpy);
        let ps = i.emitter("e").unwrap().particles;
        most = most.max(ps.len());
        assert!(ps.position().iter().chain(ps.velocity()).all(|v| v.is_finite()));
        assert!(ps.color().iter().flatten().chain(ps.size()).all(|x| x.is_finite()));
    }
    assert!(most >= 250, "{most} alive at most");
    // a force past what a float holds: the particle dies rather than keep a NaN or an infinity
    let mut wild = mover([0.0; 3], [0.0; 3], json!([{ "module": "gravity", "accel": 3e38 }]));
    for _ in 0..200 {
        wild.step();
        let ps = wild.emitter("e").unwrap().particles;
        assert!(ps.position().iter().chain(ps.velocity()).all(|v| v.is_finite()));
    }
    assert_eq!(alive(&wild), 0);
}

fn record(v: Value) -> VfxSystem {
    serde_json::from_value(v).unwrap()
}

fn made(v: Value) -> Arc<Program> {
    Arc::new(Program::new(&record(v), &shared).unwrap_or_else(|e| panic!("{e}")))
}

fn count(i: &Instance, emitter: &str) -> usize {
    i.emitter(emitter).unwrap().particles.len()
}

#[test]
fn an_event_drives_another_emitter() {
    // three shells pop as they die (half a second), and each pop drives four bits where it was
    let s = json!({ "id": "pop", "emitters": [
        { "id": "shell", "max_particles": 3, "spawn": [{ "module": "spawn_burst", "count": 3 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 0.5 }, { "module": "initial_position", "shape": "box", "size": [4, 0, 4] }, { "module": "emit_on_death", "event": "Pop" }] },
        { "id": "bits", "max_particles": 40, "spawn": [{ "module": "spawn_burst", "count": 4 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 1 }], "on": [{ "event": "Pop", "from": "shell", "do": [] }] }
    ] });
    let mut i = Instance::new(made(s), &BTreeMap::new(), 2, Anchor::default());
    i.run(30);
    assert_eq!((count(&i, "shell"), count(&i, "bits")), (3, 0), "the bits wait for their event, not for the system to start");
    let shells = i.emitter("shell").unwrap().particles.position().to_vec();
    i.step();
    let pops: Vec<(EventKind, Name, usize, Vec3)> = i.events().iter().map(|e| (e.kind, e.name, e.emitter, e.position)).collect();
    assert_eq!(pops, shells.iter().map(|p| (EventKind::Death, Name::of("Pop"), 0, *p)).collect::<Vec<_>>(), "a death event where each shell died, in order");
    assert_eq!(count(&i, "bits"), 0, "driven from the next step");
    i.step();
    let bits = i.emitter("bits").unwrap().particles.position().to_vec();
    assert_eq!(bits.len(), 12);
    assert!(shells.iter().all(|s| bits.iter().filter(|b| *b == s).count() == 4), "four where each shell was: {bits:?}");
    // a fall onto the ground raises its collision event there, which drives the dust
    let s = json!({ "id": "drop", "emitters": [
        { "id": "ball", "max_particles": 1, "spawn": [{ "module": "spawn_burst", "count": 1 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 3 }, { "module": "initial_position", "offset": [0.5, 1, 0] }, { "module": "emit_on_collision", "event": "Hit" }], "particle_update": [{ "module": "gravity" }, { "module": "ground_bounce", "restitution": 0.5 }] },
        { "id": "dust", "max_particles": 40, "spawn": [{ "module": "spawn_burst", "count": 2 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 0.2 }], "on": [{ "event": "Hit", "do": [] }] }
    ] });
    let mut i = Instance::new(made(s), &BTreeMap::new(), 2, Anchor::default());
    let hit = (0..120).find_map(|_| {
        i.step();
        i.events().first().copied()
    });
    let hit = hit.expect("it hits the ground");
    assert_eq!((hit.kind, hit.name, hit.position.x), (EventKind::Collision, Name::of("Hit"), 0.5));
    assert!(hit.position.y >= 0.0 && hit.position.y < 0.3, "{hit:?}");
    i.step();
    assert!(i.emitter("dust").unwrap().particles.position().iter().all(|p| *p == hit.position) && count(&i, "dust") == 2);
}

#[test]
fn a_nested_system_plays_where_its_event_was_and_ends() {
    let run = |seed: u64| {
        let mut fx = Effects::new([program(FIREBALL), program(FIRE_BURST)], Quality::MANY);
        let key = fx.play("fireball", &[("Colour".to_string(), json!("#00ff00"))].into_iter().collect(), seed, Anchor::at(Vec3::new(10.0, 2.0, -4.0))).unwrap();
        fx.get_mut(key).unwrap().set_engine(Engine { target: Vec3::new(0.0, 0.0, 4.0), ..Engine::default() });
        let ground = Flat(2.0);
        for _ in 0..30 {
            fx.step(&ground);
        }
        assert_eq!(fx.instances().map(|(_, i)| i.program().record.id.as_str()).collect::<Vec<_>>(), ["fireball"]);
        // the head dies as it reaches its target, four cells on: the impact's handler nests a
        // fire burst there, in the fireball's colour, and the fireball, done, is let go
        fx.step(&ground);
        let (_, burst) = fx.instances().next().unwrap();
        assert_eq!((fx.len(), burst.program().record.id.as_str(), burst.depth()), (1, "fire_burst", 1));
        assert!((burst.anchor().at - Vec3::new(10.0, 2.0, 0.0)).length() < 1e-3, "{:?}", burst.anchor());
        assert_eq!(burst.user("Colour"), Some(Val::Color([0.0, 1.0, 0.0, 1.0])));
        let first = fx.instances().next().unwrap().1.clone();
        let mut steps = 0;
        while !fx.is_empty() && steps < 120 {
            fx.step(&ground);
            steps += 1;
        }
        assert!(fx.is_empty() && steps > 30, "the burst plays its sparks and ends: {steps} steps");
        first
    };
    // its seed comes from its parent's, so it plays the same each time and otherwise for another
    let (a, b, c) = (run(5), run(5), run(6));
    assert_eq!(a.seed(), b.seed());
    assert_ne!(a.seed(), c.seed());
    let (mut a, mut c) = (a, c);
    a.step();
    c.step();
    assert_ne!(sizes(&a, 0), sizes(&c, 0));
}

#[test]
fn a_cycle_is_cut_three_deep() {
    // a system nesting itself as its one particle dies: 1, 2 and 3 deep, and the one 3 deep is
    // refused its own
    let echo = json!({ "id": "echo", "duration": 0.1, "emitters": [
        { "id": "p", "max_particles": 1, "spawn": [{ "module": "spawn_burst", "count": 1 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 0.1 }, { "module": "emit_on_death", "event": "Again" }] },
        { "id": "n", "on": [{ "event": "Again", "do": [{ "action": "spawn_system", "system": "echo" }] }] }
    ] });
    let mut fx = Effects::new([made(echo)], Quality::MANY);
    fx.play("echo", &BTreeMap::new(), 1, Anchor::default()).unwrap();
    let mut depths = vec![];
    for _ in 0..100 {
        fx.step(&Flat(0.0));
        for (_, i) in fx.instances() {
            if !depths.contains(&i.depth()) {
                depths.push(i.depth());
            }
        }
    }
    assert_eq!(depths, [0, 1, 2, 3]);
    assert!(fx.nests_cut() == 1 && fx.is_empty() && fx.refused() == 0, "cut once at its source, not refused by Effects");
}

#[test]
fn every_cap_holds() {
    let big = |id: &str, n: u32| json!({ "id": id, "emitters": [{ "id": "e", "max_particles": 512, "spawn": [{ "module": "spawn_burst", "count": n }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 5 }] }] });
    // an emitter's: a burst over its max_particles
    let mut i = Instance::new(made(big("one", 512)), &BTreeMap::new(), 1, Anchor::default());
    i.step();
    assert_eq!(i.alive(), 512);
    // a system's: three full emitters (the content check refuses this, the runtime holds it)
    let mut three = record(big("three", 512));
    three.emitters = (0..3).map(|k| VfxEmitter { id: format!("e{k}"), ..three.emitters[0].clone() }).collect();
    let mut i = Instance::new(Arc::new(Program::new(&three, &shared).unwrap()), &BTreeMap::new(), 1, Anchor::default());
    i.run(3);
    assert_eq!(i.emitters().map(|e| e.particles.len()).collect::<Vec<_>>(), [512, 512, 0], "spawning pauses at 1024 alive");
    // a frame's: at Many, 4096 alive in all, the nearest systems spawning first (at Few every
    // spawn count is quartered as well as the cap)
    let mut fx = Effects::new([made(big("big", 512))], Quality::MANY);
    let xs = [55.0, 10.0, 95.0, 30.0, 70.0, 20.0, 100.0, 40.0, 85.0, 60.0];
    let keys: Vec<u64> = xs.iter().map(|x| fx.play("big", &BTreeMap::new(), 1, Anchor::at(Vec3::new(*x, 0.0, 0.0))).unwrap()).collect();
    fx.step(&Flat(0.0));
    assert_eq!(fx.alive(), 4096);
    assert_eq!(keys.iter().map(|k| fx.get(*k).unwrap().alive()).collect::<Vec<_>>(), xs.map(|x| if x < 95.0 { 512 } else { 0 }), "the two farthest wait");
    // nothing alive is killed when the cap goes down: 2048 at Many stay at Few, and none spawns
    let mut fx = Effects::new([made(json!({ "id": "rate", "emitters": [{ "id": "e", "max_particles": 512, "update": [{ "module": "spawn_rate", "per_second": 6000 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 60 }] }] }))], Quality::MANY);
    for x in 0..4 {
        fx.play("rate", &BTreeMap::new(), x, Anchor::at(Vec3::new(x as f32, 0.0, 0.0))).unwrap();
    }
    fx.run(10, &Flat(0.0));
    assert_eq!(fx.alive(), 2048);
    fx.set_quality(Quality::FEW);
    fx.run(10, &Flat(0.0));
    assert_eq!(fx.alive(), 2048);
    // systems at once: 16
    let mut fx = Effects::new([made(big("big", 1))], Quality::MANY);
    let played = (0..20).filter(|k| fx.play("big", &BTreeMap::new(), *k, Anchor::default()).is_some()).count();
    assert_eq!((played, fx.len(), fx.refused()), (MAX_INSTANCES, 16, 4));
    assert_eq!(fx.play("nothing", &BTreeMap::new(), 1, Anchor::default()), None, "nor one it hasn't");
    // events a step: 256, the rest dropped and counted
    let mut s = big("pops", 400);
    s["emitters"][0]["particle_spawn"] = json!([{ "module": "initial_lifetime", "seconds": 0.1 }, { "module": "emit_on_death", "event": "Pop" }]);
    let mut i = Instance::new(made(s), &BTreeMap::new(), 1, Anchor::default());
    i.run(7);
    assert_eq!((i.events().len(), i.events_dropped()), (MAX_EVENTS_A_STEP, 400 - 256));
}

#[test]
fn bounds_and_reach_are_there_for_culling() {
    // the live particles' box encloses each, a point and half its size round it, and is no bigger
    let s = json!({ "id": "cloud", "bounds": { "centre": [0, 1, 0], "extent": [3, 1, 0.5] }, "scalability": { "max_distance": 20 }, "emitters": [{ "id": "e", "max_particles": 60, "spawn": [{ "module": "spawn_burst", "count": 50 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 5 }, { "module": "initial_position", "shape": "box", "size": [4, 2, 4], "offset": [0, 1, 0] }, { "module": "initial_size", "size": { "range": [0.1, 0.5] } }] }] });
    let anchor = Anchor { at: Vec3::new(5.0, 0.0, 5.0), forward: Vec3::X };
    let mut i = Instance::new(made(s.clone()), &BTreeMap::new(), 3, anchor);
    assert_eq!(i.particle_bounds(), None);
    i.run(2);
    let (lo, hi) = i.particle_bounds().unwrap();
    let ps = i.emitter("e").unwrap().particles;
    let boxes: Vec<(Vec3, Vec3)> = ps.position().iter().zip(ps.size()).map(|(p, s)| (anchor.to_world(*p) - Vec3::splat(s * 0.5), anchor.to_world(*p) + Vec3::splat(s * 0.5))).collect();
    assert!(boxes.iter().all(|(a, b)| a.cmpge(lo).all() && b.cmple(hi).all()));
    assert_eq!(boxes.iter().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), (a, b)| (l.min(*a), h.max(*b))), (lo, hi));
    // the record's box, at the anchor and turned with it (facing +x: its depth along x)
    assert_eq!(i.bounds(), (Vec3::new(5.0, 1.0, 5.0), Vec3::new(0.5, 1.0, 3.0)));
    // dormant beyond its max distance: not stepped, and back at its first step when in reach
    assert_eq!((i.max_distance(), i.in_reach(Vec3::new(5.0, 0.0, 24.0)), i.in_reach(Vec3::new(5.0, 0.0, 26.0))), (20.0, true, false));
    let mut fx = Effects::new([made(s)], Quality::MANY);
    let key = fx.play("cloud", &BTreeMap::new(), 3, anchor).unwrap();
    fx.set_focus(Vec3::new(100.0, 0.0, 0.0));
    fx.run(5, &Flat(0.0));
    assert_eq!((fx.get(key).unwrap().clock(), fx.alive()), (0, 0), "out of reach, it waits");
    fx.set_focus(Vec3::new(5.0, 0.0, 0.0));
    fx.run(5, &Flat(0.0));
    assert_eq!((fx.get(key).unwrap().clock(), fx.alive()), (5, 50));
    fx.set_focus(Vec3::new(100.0, 0.0, 0.0));
    fx.run(1, &Flat(0.0));
    assert_eq!((fx.get(key).unwrap().clock(), fx.alive()), (0, 0), "gone out of reach, it starts over");
}

#[test]
fn the_particles_level_scales_spawns_and_caps() {
    assert_eq!([Quality::FEW, Quality::NORMAL, Quality::MANY].map(|q| (q.frame_cap(), q.particle_lights)), [(1024, 1), (2048, 4), (4096, 8)]);
    assert_eq!(Quality::default(), Quality::NORMAL);
    // `Effects` hands its level to every system it plays: a burst of 25 at Normal is 12 or 13
    let mut fx = Effects::new([made(json!({ "id": "b", "emitters": [{ "id": "e", "max_particles": 40, "spawn": [{ "module": "spawn_burst", "count": 25 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 5 }] }] }))], Quality::NORMAL);
    let key = fx.play("b", &BTreeMap::new(), 1, Anchor::default()).unwrap();
    fx.step(&Flat(0.0));
    assert!([12, 13].contains(&fx.get(key).unwrap().alive()));
    // and handlers are read with the emitters they name: one that isn't there, an action there
    // isn't or a system unnamed is refused with its path
    let refused = |on: Value| Program::new(&record(json!({ "id": "a", "emitters": [{ "id": "e", "on": [on] }] })), &shared).unwrap_err();
    assert_eq!(refused(json!({ "event": "X", "from": "f", "do": [] })), "emitters[e].on[0]: from \"f\", no such emitter in this system");
    assert_eq!(refused(json!({ "event": "X", "do": [{ "action": "explode" }] })), "emitters[e].on[0].do[0]: action \"explode\": spawn_system");
    assert_eq!(refused(json!({ "id": "h1", "event": "X", "do": [{ "action": "spawn_system" }] })), "emitters[e].on[h1].do[0]: spawn_system names no system");
}

/// A cosmetic emitter at a rate its cap holds back (60 a second, living 0.2 to 0.4 s, 16 at
/// most), with every spawn module and no update lane: on the CPU a step's end only moves and
/// turns its particles.
const DRIFT: &str = r##"{
  "id": "drift",
  "name": "Drift",
  "duration": 4.0,
  "emitters": [{
    "id": "motes",
    "sim": "gpu",
    "max_particles": 16,
    "update": [{ "module": "spawn_rate", "per_second": 60 }],
    "particle_spawn": [
      { "module": "initial_position", "shape": "sphere", "radius": 0.5 },
      { "module": "initial_velocity", "shape": "cone", "angle": 40, "speed": { "range": [0.5, 1.5] } },
      { "module": "initial_lifetime", "seconds": { "range": [0.2, 0.4] } },
      { "module": "initial_size", "size": { "range": [0.05, 0.1] } },
      { "module": "initial_color", "color": "#ffaa44" },
      { "module": "initial_rotation", "angle": 30, "spin": 90 }
    ],
    "renderers": [{ "type": "sprite", "texture": "#glow", "blend": "additive" }]
  }]
}"##;

/// An emitter on the GPU (`Instance::set_gpu`) spawns as on the CPU (its spawn lane runs here,
/// from the same draws): each new particle is handed over as the CPU's starts, in a slot no live
/// one holds, with the age it dies at; the count kept matches the CPU's step by step (so the cap
/// and the spawn counts play the same), and none of its particles are the CPU's to draw.
#[test]
fn an_emitter_on_the_gpu_spawns_as_on_the_cpu_and_keeps_its_count() {
    const DT: f32 = 1.0 / 60.0;
    let mut cpu = play(DRIFT, &[], 5);
    let mut gpu = play(DRIFT, &[], 5);
    gpu.set_gpu(0, true);
    // each slot's step from which it's free again
    let mut held: BTreeMap<u32, u64> = BTreeMap::new();
    let mut spawned = 0;
    for step in 0..120u64 {
        cpu.step();
        gpu.step();
        assert_eq!(gpu.alive(), cpu.alive(), "step {step}: the same count");
        assert!(cpu.alive() <= 16);
        assert!(gpu.emitters().next().unwrap().particles.is_empty(), "none of them the CPU's");
        let view = gpu.gpu(0).unwrap();
        assert_eq!(view.alive, gpu.alive());
        let last = view.steps.last().unwrap();
        assert_eq!(last.clock, step);
        // the CPU's newest, moved and turned by one step's end, started as the handed over ones
        let ps = cpu.emitters().next().unwrap().particles;
        let n = last.spawns.len();
        for (k, s) in last.spawns.iter().enumerate() {
            let i = ps.len() - n + k;
            assert_eq!((s.position + s.velocity * DT, s.rotation + s.spin * DT), (ps.position()[i], ps.rotation()[i]), "step {step}");
            assert_eq!((s.velocity, s.color, s.size, s.lifetime), (ps.velocity()[i], ps.color()[i], ps.size()[i], ps.lifetime()[i]));
            assert!(s.die > 0 && seconds(u64::from(s.die)) >= s.lifetime && seconds(u64::from(s.die - 1)) < s.lifetime, "the first age at which it has lived its lifetime");
            assert!(s.slot < 16 && held.get(&s.slot).is_none_or(|&free| free <= step), "slot {} free at step {step}", s.slot);
            held.insert(s.slot, step + u64::from(s.die) + 1);
        }
        spawned += n;
    }
    assert!(spawned > 60, "{spawned} spawned: the slots taken over and over");
    assert!(held.len() == 16, "every slot used");
}

/// Started over, an emitter on the GPU stays there with none alive and a new generation (the
/// renderer empties its pool); it keeps its last `GPU_STEPS_KEPT` steps; back on the CPU it has
/// its particles there again. `Effects::set_gpu` puts the emitters of every instance played from
/// then on there.
#[test]
fn an_emitter_on_the_gpu_starts_over_keeps_its_last_steps_and_comes_back() {
    let mut i = play(DRIFT, &[], 2);
    assert!(i.gpu(0).is_none(), "on the CPU unless put on the GPU");
    i.set_gpu(0, true);
    i.run(30);
    assert!(i.alive() > 0);
    i.restart();
    let v = i.gpu(0).unwrap();
    assert_eq!((v.generation, v.steps.len(), v.alive, i.alive()), (1, 0, 0, 0));
    i.run(40);
    let v = i.gpu(0).unwrap();
    assert_eq!((v.steps.len(), v.steps[0].clock, v.steps.last().unwrap().clock), (GPU_STEPS_KEPT, 40 - GPU_STEPS_KEPT as u64, 39));
    i.set_gpu(0, false);
    assert!(i.gpu(0).is_none() && i.alive() == 0);
    i.run(10);
    assert!(!i.emitters().next().unwrap().particles.is_empty(), "back on the CPU");

    let mut fx = Effects::new([program(DRIFT)], Quality::MANY);
    fx.set_gpu("drift", vec![0]);
    assert_eq!(fx.gpu_emitters("drift"), [0]);
    let on = fx.play("drift", &BTreeMap::new(), 1, Anchor::default()).unwrap();
    fx.set_gpu("drift", vec![]);
    let off = fx.play("drift", &BTreeMap::new(), 1, Anchor::default()).unwrap();
    fx.run(20, &Flat(0.0));
    assert!(fx.get(on).unwrap().gpu(0).is_some() && fx.get(off).unwrap().gpu(0).is_none());
    assert_eq!(fx.get(on).unwrap().alive(), fx.get(off).unwrap().alive(), "the same count either way");
    assert_eq!(fx.programs().map(|p| p.record.id.as_str()).collect::<Vec<_>>(), ["drift"]);
}

/// A made-up area system: a burst of `count` still particles living 5 s, each at its point of
/// the rect and half a cell up, spread as `distribute` says (1.5 cells apart, the default half
/// jitter) over its own 8 by 4 cells; dormant past 20 cells.
fn meadow(distribute: &str, count: u32) -> Value {
    json!({ "id": "meadow", "duration": 1.0, "placement": "area",
        "area": { "distribute": distribute, "spacing": 1.5, "size": [8, 4] },
        "bounds": { "centre": [0, 1, 0], "extent": [1, 1, 1] },
        "scalability": { "max_distance": 20 },
        "emitters": [{ "id": "motes", "max_particles": 512, "spawn": [{ "module": "spawn_burst", "count": count }],
            "particle_spawn": [{ "module": "initial_lifetime", "seconds": 5 }, { "module": "initial_position", "offset": [0, 0.5, 0] }] }] })
}

/// `n` points of `area`, drawn from one dice.
fn draws(area: &Area, n: usize) -> Vec<(f32, f32)> {
    let mut dice = Dice::new(5);
    (0..n).map(|_| area.point(&mut dice)).collect()
}

/// The values met, in order, once each.
fn distinct(xs: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut v: Vec<f32> = xs.collect();
    v.sort_by(f32::total_cmp);
    v.dedup();
    v
}

/// An area system spreads its particles over its rect, centred on its anchor and turned with
/// it, each distribution its way: random into every quarter, grid on its lattice 1.5 apart
/// (centred: 6 points across 8 cells, 3 across 4), jittered within a quarter of that of the
/// lattice, edge on the rect's edge. On flat ground they're level with the anchor, the offset up.
#[test]
fn an_area_spreads_its_particles_over_its_rect() {
    // facing +x: its 8-cell width along the world's z (its right is -z), its depth along x
    let anchor = Anchor { at: Vec3::new(10.0, 2.0, 6.0), forward: Vec3::X };
    for d in VFX_DISTRIBUTIONS {
        let mut i = Instance::new(made(meadow(d, 200)), &BTreeMap::new(), 3, anchor);
        assert_eq!(i.area(), Some([8.0, 4.0]), "{d}: its own size");
        i.step();
        let local = i.emitter("motes").unwrap().particles.position().to_vec();
        assert_eq!(local.len(), 200);
        assert!(local.iter().all(|p| p.x.abs() <= 4.0 && p.z.abs() <= 2.0 && p.y == 0.5), "{d}: within the rect, level with the anchor: {local:?}");
        assert!(local.iter().map(|p| anchor.to_world(*p)).all(|w| (8.0..=12.0).contains(&w.x) && (2.0..=10.0).contains(&w.z)), "{d}: turned with its anchor");
        let span = |f: fn(&Vec3) -> f32| local.iter().map(f).fold(f32::MIN, f32::max) - local.iter().map(f).fold(f32::MAX, f32::min);
        assert!(span(|p| p.x) >= 5.0 && span(|p| p.z) >= 2.0, "{d}: spread over it");
        // how far off the lattice a coordinate is (its points at (k - half) * 1.5)
        let off = |v: f32, half: f32| {
            let k = v / 1.5 + half;
            (k - k.round()).abs() * 1.5
        };
        match d {
            "grid" => assert!(local.iter().all(|p| off(p.x, 2.5) < 1e-4 && off(p.z, 1.0) < 1e-4), "{local:?}"),
            "jittered" => {
                assert!(local.iter().all(|p| off(p.x, 2.5) <= 0.375 + 1e-4 && off(p.z, 1.0) <= 0.375 + 1e-4), "{local:?}");
                assert!(local.iter().any(|p| off(p.x, 2.5) > 0.01), "moved off it");
            }
            "edge" => assert!(local.iter().all(|p| (p.x.abs() - 4.0).abs() < 1e-4 || (p.z.abs() - 2.0).abs() < 1e-4), "{local:?}"),
            _ => assert!([(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].iter().all(|(sx, sz)| local.iter().any(|p| p.x * sx > 0.0 && p.z * sz > 0.0)), "into every quarter"),
        }
    }
}

/// The points each distribution draws, many of them, each within the rect: grid points exactly
/// `spacing` apart and centred on it (as many as fit), a spacing finer than `MAX_LATTICE` a
/// side spreading that many over it; jittered ones within half of `jitter` times the spacing
/// of a lattice point; edge ones on its edge, as many as fit round it, evenly, from its corner
/// at the least x and z; random ones anywhere, about evenly. Random and grid take two draws of
/// the particle's dice, jittered four, edge two.
#[test]
fn each_distribution_draws_its_points() {
    let area = |distribute, spacing, jitter, size| Area { distribute, spacing, jitter, size };
    let inside = |pts: &[(f32, f32)], [w, d]: [f32; 2]| pts.iter().all(|(x, z)| x.abs() <= w / 2.0 && z.abs() <= d / 2.0);
    // grid: 9 by 3 points 1 apart on 8 by 2, every one drawn; 6 points 1.5 apart across 8
    let grid = draws(&area(Distribute::Grid, 1.0, 0.5, [8.0, 2.0]), 2000);
    assert_eq!(distinct(grid.iter().map(|p| p.0)), [-4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0]);
    assert_eq!(distinct(grid.iter().map(|p| p.1)), [-1.0, 0.0, 1.0]);
    let wide = draws(&area(Distribute::Grid, 1.5, 0.5, [8.0, 2.0]), 2000);
    assert_eq!(distinct(wide.iter().map(|p| p.0)), [-3.75, -2.25, -0.75, 0.75, 2.25, 3.75], "centred on the rect");
    let fine = draws(&area(Distribute::Grid, 0.001, 0.5, [8.0, 8.0]), 20_000);
    let xs = distinct(fine.iter().map(|p| p.0));
    assert!(xs.len() <= MAX_LATTICE as usize && xs.len() > 200, "{} points across", xs.len());
    assert!((xs[0] + 4.0).abs() < 1e-4 && (xs[xs.len() - 1] - 4.0).abs() < 1e-4, "spread over the whole side: {xs:?}");
    // jittered: within a quarter cell of the lattice 1 apart (half of 0.5 of 1), most moved
    let jittered = draws(&area(Distribute::Jittered, 1.0, 0.5, [8.0, 2.0]), 2000);
    let off = |v: f32| (v - v.round()).abs();
    assert!(jittered.iter().all(|(x, z)| off(*x) <= 0.25 && off(*z) <= 0.25));
    assert!(jittered.iter().filter(|(x, _)| off(*x) > 0.01).count() > 1000, "moved off it");
    // edge: 24 points 1 apart round 8 by 4, its corners among them; moved along it, still on it;
    // 5 apart, 4 fit round 24 cells (6 apart)
    let edge = draws(&area(Distribute::Edge, 1.0, 0.0, [8.0, 4.0]), 4000);
    assert!(edge.iter().all(|(x, z)| x.abs() == 4.0 || z.abs() == 2.0), "on its edge");
    let mut points = edge.clone();
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    assert_eq!(points.len(), 24, "{points:?}");
    assert!([(-4.0, -2.0), (4.0, -2.0), (4.0, 2.0), (-4.0, 2.0)].iter().all(|c| points.contains(c)), "its corners");
    let moved = draws(&area(Distribute::Edge, 1.0, 1.0, [8.0, 4.0]), 2000);
    assert!(moved.iter().all(|(x, z)| (x.abs() - 4.0).abs() < 1e-5 || (z.abs() - 2.0).abs() < 1e-5));
    let mut few = draws(&area(Distribute::Edge, 5.0, 0.0, [8.0, 4.0]), 400);
    few.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    few.dedup();
    assert_eq!(few, [(-4.0, -2.0), (-2.0, 2.0), (2.0, -2.0), (4.0, 2.0)], "6 apart round it from its corner");
    // random: anywhere in it, about evenly
    let random = draws(&area(Distribute::Random, 1.0, 0.5, [8.0, 2.0]), 4000);
    let (sx, sz) = random.iter().fold((0.0, 0.0), |m, p| (m.0 + p.0, m.1 + p.1));
    assert!((sx / 4000.0f32).abs() < 0.2 && (sz / 4000.0f32).abs() < 0.1);
    for (pts, size) in [(&grid, [8.0, 2.0]), (&wide, [8.0, 2.0]), (&fine, [8.0, 8.0]), (&jittered, [8.0, 2.0]), (&edge, [8.0, 4.0]), (&moved, [8.0, 4.0]), (&random, [8.0, 2.0])] {
        assert!(inside(&pts[..], size), "within the rect");
    }
    // a rect of nothing: its middle
    assert!(draws(&area(Distribute::Edge, 1.0, 0.5, [0.0, 0.0]), 10).iter().all(|&(x, z)| x == 0.0 && z == 0.0));
    // the draws each takes from the particle's dice
    for (distribute, n) in [(Distribute::Random, 2), (Distribute::Grid, 2), (Distribute::Jittered, 4), (Distribute::Edge, 2)] {
        let (mut a, mut b) = (Dice::new(9), Dice::new(9));
        area(distribute, 1.0, 0.5, [8.0, 2.0]).point(&mut a);
        for _ in 0..n {
            b.next_u64();
        }
        assert_eq!(a.next_u64(), b.next_u64(), "{distribute:?}: {n} draws");
    }
}

/// An area's points follow the ground under them: each as high above the anchor as the ground
/// under it is above the ground under the anchor (a step up shows), at the same points of the
/// rect as on flat ground, where they're level with the anchor.
#[test]
fn an_areas_points_follow_the_ground_under_them() {
    // the ground 1.5 higher from x 10 on, the anchor on the lower part at its height
    let ground = |x: f32, _z: f32| if x < 10.0 { 1.0 } else { 2.5 };
    let anchor = Anchor::at(Vec3::new(9.5, 1.0, 5.0));
    let mut hilly = Instance::new(made(meadow("random", 300)), &BTreeMap::new(), 4, anchor);
    let mut flat = Instance::new(made(meadow("random", 300)), &BTreeMap::new(), 4, anchor);
    hilly.step_on(&ground);
    flat.step_on(&Flat(1.0));
    let (h, f) = (hilly.emitter("motes").unwrap().particles.position().to_vec(), flat.emitter("motes").unwrap().particles.position().to_vec());
    assert!(h.iter().zip(&f).all(|(a, b)| a.x == b.x && a.z == b.z), "the same points of the rect");
    assert!(f.iter().all(|p| p.y == 0.5), "on flat ground level with the anchor, the offset up");
    let (low, high): (Vec<&Vec3>, Vec<&Vec3>) = h.iter().partition(|p| anchor.to_world(**p).x < 10.0);
    assert!(low.len() > 50 && high.len() > 50, "{} low, {} high", low.len(), high.len());
    assert!(low.iter().all(|p| p.y == 0.5) && high.iter().all(|p| p.y == 2.0), "up the step where the ground is");
}

/// The same seed plays the same bytes over an area, each distribution; another seed, or
/// another size, plays otherwise.
#[test]
fn the_same_seed_gives_the_same_bytes_over_an_area() {
    for d in VFX_DISTRIBUTIONS {
        let run = |seed: u64, size: [f64; 2]| {
            let at = Vec3::new(3.0, 0.0, 4.0);
            let mut fx = Effects::new([made(meadow(d, 50))], Quality::MANY);
            let key = fx.play_sized("meadow", &BTreeMap::new(), seed, Anchor::at(at), Some(size)).unwrap();
            fx.set_focus(at);
            fx.run(30, &Flat(0.0));
            let i = fx.get(key).unwrap();
            assert_eq!(i.alive(), 50);
            i.bytes()
        };
        let pinned = run(7, [12.0, 6.0]);
        assert_eq!(run(7, [12.0, 6.0]), pinned, "{d}: the same seed, the same bytes");
        assert_ne!(run(8, [12.0, 6.0]), pinned, "{d}: another seed");
        assert_ne!(run(7, [6.0, 12.0]), pinned, "{d}: another size");
    }
}

/// An area's box takes in its rect (wider and deeper by half of it, turned with its anchor)
/// and holds its particles; its reach is measured from the rect's nearest point, so the camera
/// looking at its edge or its corner from its max distance keeps it playing where a point
/// system would be dormant; dormant and back, it keeps its rect.
#[test]
fn an_areas_bounds_and_reach_take_in_its_rect() {
    // facing +x: its 8-cell width along the world's z (cells 1 to 9), its 4-cell depth along x
    let anchor = Anchor { at: Vec3::new(5.0, 0.0, 5.0), forward: Vec3::X };
    let mut i = Instance::new(made(meadow("random", 100)), &BTreeMap::new(), 1, anchor);
    assert_eq!(i.bounds(), (Vec3::new(5.0, 1.0, 5.0), Vec3::new(1.0 + 2.0, 1.0, 1.0 + 4.0)));
    i.step();
    let (centre, half) = i.bounds();
    assert!(i.emitter("motes").unwrap().particles.position().iter().all(|p| (anchor.to_world(*p) - centre).abs().cmple(half).all()), "its particles within its box");
    assert!(i.in_reach(Vec3::new(5.0, 0.0, -19.0)) && !i.in_reach(Vec3::new(5.0, 0.0, -19.5)), "20 cells from its edge, not its middle");
    assert!(i.in_reach(Vec3::new(23.0, 0.0, -11.0)) && !i.in_reach(Vec3::new(23.5, 0.0, -11.0)), "20 from its corner");
    assert!(i.in_reach(Vec3::new(6.0, 0.0, 8.0)), "within it");
    let mut point = record(meadow("random", 100));
    point.placement.clear();
    let point = Instance::new(Arc::new(Program::new(&point, &shared).unwrap()), &BTreeMap::new(), 1, anchor);
    assert_eq!(point.bounds(), (Vec3::new(5.0, 1.0, 5.0), Vec3::new(1.0, 1.0, 1.0)), "a point system's box: the record's");
    assert!(!point.in_reach(Vec3::new(5.0, 0.0, -19.0)), "a point system there, 24 cells off");
    // dormant past its reach and back: from its first step again, with the same rect
    let mut fx = Effects::new([made(meadow("random", 100))], Quality::MANY);
    let key = fx.play_sized("meadow", &BTreeMap::new(), 1, anchor, Some([16.0, 2.0])).unwrap();
    fx.set_focus(Vec3::new(5.0, 0.0, -40.0));
    fx.run(3, &Flat(0.0));
    assert_eq!((fx.get(key).unwrap().clock(), fx.alive()), (0, 0), "out of reach, it waits");
    fx.set_focus(Vec3::new(5.0, 0.0, -20.0));
    fx.run(3, &Flat(0.0));
    assert_eq!((fx.get(key).unwrap().clock(), fx.alive()), (3, 100), "17 cells from its edge: playing");
    fx.set_focus(Vec3::new(5.0, 0.0, -40.0));
    fx.run(1, &Flat(0.0));
    let i = fx.get(key).unwrap();
    assert_eq!((i.clock(), i.area()), (0, Some([16.0, 2.0])), "started over, its rect kept");
}

/// A size is an area system's alone: given to a point system it changes nothing (the same
/// bytes, no rect, the same box); an area system played with none has its own, with one that
/// one; `set_area` keeps a side a finite number of 0 or more, and a point system's rect stays
/// none.
#[test]
fn a_size_is_an_area_systems_alone() {
    let anchor = Anchor::at(Vec3::new(2.0, 0.0, -3.0));
    let mut fx = Effects::new([program(FIRE_BURST), made(meadow("grid", 20))], Quality::MANY);
    let plain = fx.play("fire_burst", &BTreeMap::new(), 5, anchor).unwrap();
    let sized = fx.play_sized("fire_burst", &BTreeMap::new(), 5, anchor, Some([16.0, 16.0])).unwrap();
    let own = fx.play("meadow", &BTreeMap::new(), 5, anchor).unwrap();
    let given = fx.play_sized("meadow", &BTreeMap::new(), 5, anchor, Some([2.0, 12.0])).unwrap();
    fx.set_focus(anchor.at);
    fx.run(10, &Flat(0.0));
    let (a, b) = (fx.get(plain).unwrap(), fx.get(sized).unwrap());
    assert!(a.alive() > 0);
    assert_eq!((a.bytes(), a.area(), a.bounds()), (b.bytes(), None, b.bounds()));
    assert_eq!(b.area(), None);
    assert_eq!((fx.get(own).unwrap().area(), fx.get(given).unwrap().area()), (Some([8.0, 4.0]), Some([2.0, 12.0])));
    let mut point = Instance::new(program(FIRE_BURST), &BTreeMap::new(), 1, anchor);
    point.set_area([4.0, 4.0]);
    assert_eq!(point.area(), None);
    let mut area = Instance::new(made(meadow("random", 10)), &BTreeMap::new(), 1, anchor);
    area.set_area([3.0, -1.0]);
    assert_eq!(area.area(), Some([3.0, 0.0]));
    area.set_area([f64::NAN, 1e12]);
    assert_eq!(area.area(), Some([0.0, 1e6]));
    area.run(2);
    assert!(area.emitter("motes").unwrap().particles.position().iter().all(|p| p.is_finite()));
}

/// What an event drives in an area system starts where its event was, at no other point of the
/// rect: three shells spread over it pop as they die, and four bits come where each was.
#[test]
fn an_areas_driven_particles_start_where_their_event_was() {
    let s = json!({ "id": "pop", "placement": "area", "area": { "size": [10, 6] }, "emitters": [
        { "id": "shell", "max_particles": 3, "spawn": [{ "module": "spawn_burst", "count": 3 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 0.5 }, { "module": "initial_position" }, { "module": "emit_on_death", "event": "Pop" }] },
        { "id": "bits", "max_particles": 40, "spawn": [{ "module": "spawn_burst", "count": 4 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 1 }, { "module": "initial_position" }], "on": [{ "event": "Pop", "from": "shell", "do": [] }] }
    ] });
    let mut i = Instance::new(made(s), &BTreeMap::new(), 2, Anchor::default());
    i.run(30);
    let shells = i.emitter("shell").unwrap().particles.position().to_vec();
    assert!(shells.iter().all(|p| p.x.abs() <= 5.0 && p.z.abs() <= 3.0) && shells[0] != shells[1], "spread over the rect: {shells:?}");
    i.run(2);
    let bits = i.emitter("bits").unwrap().particles.position().to_vec();
    assert_eq!(bits.len(), 12);
    assert!(shells.iter().all(|s| bits.iter().filter(|b| *b == s).count() == 4), "four where each shell was: {bits:?}");
}

/// An area is read once with its program: its distribution must be one there is (a point
/// system's block is inert, and plays). Its points are drawn in `initial_position` alone, so an
/// emitter without one puts its particles at the anchor, the rect's middle.
#[test]
fn an_area_is_read_with_its_program_and_drawn_in_initial_position() {
    assert_eq!(made(meadow("jittered", 1)).area, Some(Area { distribute: Distribute::Jittered, spacing: 1.5, jitter: 0.5, size: [8.0, 4.0] }));
    let odd = json!({ "id": "odd", "placement": "area", "area": { "distribute": "ring" }, "emitters": [] });
    assert_eq!(Program::new(&record(odd), &shared).unwrap_err(), "area.distribute \"ring\": random, grid, jittered or edge");
    let inert = json!({ "id": "odd", "area": { "distribute": "ring" }, "emitters": [] });
    assert_eq!(Program::new(&record(inert), &shared).unwrap().area, None);
    let bare = json!({ "id": "bare", "placement": "area", "emitters": [{ "id": "e", "max_particles": 8, "spawn": [{ "module": "spawn_burst", "count": 8 }], "particle_spawn": [{ "module": "initial_lifetime", "seconds": 1 }] }] });
    let mut i = Instance::new(made(bare), &BTreeMap::new(), 1, Anchor::default());
    i.step();
    assert_eq!(i.area(), Some([8.0, 8.0]), "the default size");
    let ps = i.emitter("e").unwrap().particles;
    assert!(ps.len() == 8 && ps.position().iter().all(|p| *p == Vec3::ZERO));
}
