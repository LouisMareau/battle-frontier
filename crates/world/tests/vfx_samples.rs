//! The committed Glow Dance (`content/data/vfx/glow_dance.json`) played as the battle stage
//! plays it, from the content on disk: its motes rise while it lasts, its core's death is the
//! event that drives the flare (no flare before it), and the flare's handler nests the glow
//! flash one deep, coloured by the dance's own `Colour`. The same seed plays the same
//! particles; another plays otherwise.

use std::collections::BTreeMap;
use std::path::Path;

use content::Content;
use glam::Vec3;
use serde_json::Value;
use world::vfx_sim::*;

fn content() -> Content {
    content::disk::load(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")))
}

/// Per system playing, by `<id>#<depth>`: its live particles by emitter, and its hash.
type Seen = BTreeMap<String, (BTreeMap<String, usize>, u64)>;

fn seen(fx: &Effects) -> Seen {
    fx.instances()
        .map(|(_, i)| {
            let by = i.emitters().map(|e| (e.id().to_string(), e.particles.len())).collect();
            (format!("{}#{}", i.program().record.id, i.depth()), (by, i.hash()))
        })
        .collect()
}

/// Glow Dance played with `params` and `seed`, what it holds at each of `seconds`.
fn play(c: &Content, params: &BTreeMap<String, Value>, seed: u64, seconds: &[f32]) -> Vec<Seen> {
    let (mut fx, problems) = Effects::from_content(c, Quality::MANY);
    let mine: Vec<&String> = problems.iter().filter(|p| p.contains("glow_")).collect();
    assert!(mine.is_empty(), "{mine:?}");
    fx.set_focus(Vec3::ZERO);
    fx.play("glow_dance", params, seed, Anchor::at(Vec3::ZERO)).expect("glow_dance plays");
    let (mut out, mut clock) = (vec![], 0);
    for &s in seconds {
        let step = steps_of(s);
        fx.run(step - clock, &Flat(0.0));
        clock = step;
        out.push(seen(&fx));
    }
    out
}

fn count(s: &Seen, system: &str, emitter: &str) -> usize {
    s.get(system).and_then(|(by, _)| by.get(emitter).copied()).unwrap_or(0)
}

#[test]
fn glow_dance_drives_its_flare_at_the_cores_end_and_nests_the_flash() {
    let c = content();
    let colour = BTreeMap::from([("Colour".to_string(), Value::from("#7fd0ff"))]);
    let at = play(&c, &colour, 1, &[0.5, 0.75, 0.95]);
    let (mid, before, after) = (&at[0], &at[1], &at[2]);
    assert!((10..=40).contains(&count(mid, "glow_dance#0", "motes")), "motes rising: {mid:?}");
    assert_eq!(count(mid, "glow_dance#0", "core"), 1, "the core while it lives");
    assert_eq!(count(before, "glow_dance#0", "flare"), 0, "no flare before the core's end");
    assert!(!before.contains_key("glow_flash#1"), "nothing nested yet");
    assert!(count(after, "glow_dance#0", "flare") > 0, "the flare its end drives: {after:?}");
    assert_eq!(count(after, "glow_dance#0", "core"), 0);
    assert_eq!((count(after, "glow_flash#1", "ring"), count(after, "glow_flash#1", "lamp")), (1, 1), "the glow flash, one deep");

    // the same seed and parameters play the same; another seed, or colour, otherwise
    assert_eq!(play(&c, &colour, 1, &[0.5, 0.75, 0.95]), at);
    assert_ne!(play(&c, &colour, 2, &[0.95]), at[2..]);
    assert_ne!(play(&c, &BTreeMap::new(), 1, &[0.95])[0]["glow_flash#1"].1, after["glow_flash#1"].1, "the flash takes the dance's colour");
}

/// What test_meadow plays of itself: its fireflies over the open meadow and its stone well's
/// glow, a cell up from the well's feet.
#[test]
fn test_meadow_places_its_fireflies_and_its_wells_glow() {
    let c = content();
    let map = world::WorldMap::from_record(c.maps.get("test_meadow").expect("test_meadow"));
    let lh = 0.5;
    let got = world::vfx_places::places(&map, &c, lh);
    assert_eq!(got.iter().map(|p| p.system.as_str()).collect::<Vec<_>>(), ["meadow_fireflies", "well_glow"]);
    assert_eq!((got[0].at.x, got[0].at.z), (18.0, 18.0));
    let well = map.props.iter().find(|p| p.prop == "stone_well").unwrap();
    assert!((got[1].at - (map.prop_foot(well, lh) + Vec3::Y)).length() < 1e-4, "{:?}", got[1].at);
}

/// The fireflies come out by night only, their pulses with them; the well glows day and night.
#[test]
fn the_fireflies_wait_for_the_night_and_the_well_glows() {
    let c = content();
    let alive = |id: &str, night: bool| -> BTreeMap<String, usize> {
        let (mut fx, _) = Effects::from_content(&c, Quality::MANY);
        fx.set_focus(Vec3::ZERO);
        let key = fx.play(id, &BTreeMap::new(), 1, Anchor::at(Vec3::ZERO)).expect("it plays");
        fx.get_mut(key).unwrap().set_engine(Engine { night, quality: 1.0, ..Engine::default() });
        fx.run(steps_of(3.0), &Flat(0.0));
        seen(&fx).remove(&format!("{id}#0")).map(|(by, _)| by).unwrap_or_default()
    };
    let day = alive("meadow_fireflies", false);
    assert_eq!((day.get("flies"), day.get("pulses")), (Some(&0), Some(&0)), "none by day");
    let night = alive("meadow_fireflies", true);
    assert!(night["flies"] > 30 && night["pulses"] > 0, "{night:?}");
    let well = alive("well_glow", false);
    assert!(well["motes"] > 5 && well["halo"] >= 1, "{well:?}");
}

/// The well's halo (a burst of 1 each 4 s loop) and so its light hold in every loop at Normal
/// and at Few, for the seed the editor gives it: a burst of 1 is never scaled away.
#[test]
fn the_wells_halo_holds_in_every_loop_below_many() {
    let c = content();
    for quality in [Quality::NORMAL, Quality::FEW] {
        let (mut fx, _) = Effects::from_content(&c, quality);
        fx.set_focus(Vec3::ZERO);
        let key = fx.play("well_glow", &BTreeMap::new(), (1 << 32) + 1, Anchor::at(Vec3::ZERO)).expect("it plays");
        fx.get_mut(key).unwrap().set_engine(Engine { night: true, quality: quality.particles, ..Engine::default() });
        let halos: Vec<usize> = (0..8)
            .map(|_| {
                fx.run(steps_of(2.0), &Flat(0.0));
                let halo = seen(&fx)["well_glow#0"].0["halo"];
                fx.run(steps_of(2.0), &Flat(0.0));
                halo
            })
            .collect();
        assert!(halos.iter().all(|&n| n >= 1), "at {quality:?}: {halos:?}");
    }
}
