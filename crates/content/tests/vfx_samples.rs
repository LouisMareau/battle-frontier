//! The committed sample visual effects (`docs/research/vfx-first-samples.md`): the shared
//! emitters drawn from `tools/make_vfx_art.py`'s pictures; Glow Dance's systems, which its
//! move's timeline plays with a `"vfx"` clip; the fireflies `test_meadow` plays of itself
//! (`Map::vfx`) and the glow of its stone well (`Prop::vfx`). They are pinned here: their ids
//! and counts, what each sample is there to show (a user parameter, an event driving a second
//! emitter, a nested system, a glow and a light by night), that the content check says nothing
//! of them, that their pictures are there, that each record writes back to the very same
//! bytes, that the move's clip and the spawners resolve, and what the check says of a wrong one.

use std::path::Path;

use content::*;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn ids<T: Record>(c: &Collection<T>) -> Vec<String> {
    c.entries().iter().filter(|e| e.space == Space::Content).map(|e| e.value.id().to_string()).collect()
}

#[test]
fn the_committed_systems_and_emitters_are_pinned() {
    let c = disk::load(root());
    assert_eq!(ids(&c.vfx), ["glow_dance", "glow_flash", "meadow_fireflies", "well_glow"]);
    assert_eq!(ids(&c.emitters), ["ember_drift", "glow_mote", "smoke_puff", "spark_burst", "twinkle"]);
    let counts = c.counts();
    assert_eq!((counts.get(&("vfx", Space::Content)), counts.get(&("emitters", Space::Content))), (Some(&4), Some(&5)));

    // Glow Dance: its motes, a core whose death is an event, and a flare that event drives,
    // which plays the nested glow_flash with the dance's colour
    let dance = c.vfx.get("glow_dance").expect("glow_dance");
    assert_eq!(dance.emitters.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["motes", "core", "flare"]);
    assert_eq!(dance.user.keys().collect::<Vec<_>>(), ["Colour", "Size"], "its user parameters");
    let flare = dance.emitter("flare").unwrap();
    assert_eq!(flare.extends, "twinkle", "the flipbook's shared emitter");
    let handler = &flare.on.as_deref().expect("a handler")[0];
    assert_eq!((handler.event.as_str(), handler.from.as_str(), handler.actions.len()), ("core_end", "core", 1));
    assert_eq!(dance.spawns(&|id| c.emitters.get(id).cloned()).into_iter().map(|(_, s)| s).collect::<Vec<_>>(), ["glow_flash"], "the system it nests");
    let flash = c.vfx.get("glow_flash").expect("glow_flash");
    assert_eq!(flash.emitters.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["ring", "lamp"]);
    assert_eq!(flash.user.keys().collect::<Vec<_>>(), ["Colour"]);
    assert!(flash.emitter("lamp").unwrap().renderers.as_deref().unwrap_or(&[]).iter().any(|r| r.ty == "light"), "its point light");

    // nothing said of them, and every picture they name there
    let problems: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("vfx/") || p.starts_with("emitters/") || p.contains("glow_dance") || p.contains("vfx ")).collect();
    assert!(problems.is_empty(), "{problems:?}");
    let assets = root().join("content/assets");
    for e in c.emitters.entries().iter().filter(|e| e.space == Space::Content) {
        for (at, _, file) in e.value.textures() {
            assert!(assets.join(file).is_file(), "emitters/{}: {at}: {file}", e.value.id);
        }
    }
    for e in c.vfx.entries().iter().filter(|e| e.space == Space::Content) {
        for (at, _, file) in e.value.textures() {
            assert!(file.starts_with('#') || assets.join(file).is_file(), "vfx/{}: {at}: {file}", e.value.id);
        }
    }

    // read and written as they are
    let same = |path: String, text: String| {
        let was = std::fs::read_to_string(root().join(&path)).unwrap().replace("\r\n", "\n");
        assert_eq!(text, was, "{path}: read and written as it is");
    };
    for id in ids(&c.vfx) {
        same(format!("content/data/vfx/{id}.json"), to_text(c.vfx.get(&id).unwrap()));
    }
    for id in ids(&c.emitters) {
        same(format!("content/data/emitters/{id}.json"), to_text(c.emitters.get(&id).unwrap()));
    }
    same("content/data/moves/glow_dance.json".into(), to_text(c.moves.get("glow_dance").unwrap()));
    same("content/data/props/stone_well.json".into(), to_text(c.props.get("stone_well").unwrap()));
    same("content/data/maps/test_meadow.json".into(), to_text(c.maps.get("test_meadow").unwrap()));
}

/// The glowing samples: fireflies over test_meadow by night and the stone well's mist and
/// halo, each with an emissive sprite (a glow above 0) and a point light kept to the night;
/// the well's motes are the shared glow mote, its `Tint` declared. The map and the prop name
/// them in their `vfx` lists; a list entry naming no system, a parameter the system hasn't or
/// a place off the map is said, and the review's diff shows the list field by field.
#[test]
fn the_map_and_the_prop_play_their_glowing_systems() {
    let mut c = disk::load(root());
    let lit = |s: &VfxSystem, emitter: &str| {
        let r = s.emitter(emitter).and_then(|e| e.renderers.clone()).unwrap_or_default();
        (r.iter().any(|r| r.ty == "sprite" && r.glow > 0.0), r.iter().any(|r| r.ty == "light" && r.night_only))
    };
    let flies = c.vfx.get("meadow_fireflies").expect("meadow_fireflies");
    assert!(flies.looping);
    assert_eq!(flies.emitters.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["flies", "pulses"]);
    assert_eq!(flies.user.keys().collect::<Vec<_>>(), ["Count"]);
    assert_eq!((lit(flies, "flies"), lit(flies, "pulses")), ((true, false), (true, true)), "they glow, and the pulses light the ground by night");
    let well = c.vfx.get("well_glow").expect("well_glow");
    assert_eq!(well.emitters.iter().map(|e| (e.id.as_str(), e.extends.as_str())).collect::<Vec<_>>(), [("motes", "glow_mote"), ("halo", "")]);
    assert_eq!(well.user.keys().collect::<Vec<_>>(), ["Tint"], "the shared mote's colour");
    assert_eq!(lit(well, "halo"), (true, true));

    let meadow = c.maps.get("test_meadow").expect("test_meadow");
    assert_eq!(meadow.vfx, [MapVfx { system: "meadow_fireflies".into(), at: [18.0, 18.0], ..Default::default() }]);
    let stone = c.props.get("stone_well").expect("stone_well");
    assert_eq!(stone.vfx, [PropVfx { system: "well_glow".into(), at: [0.0, 0.7, 0.0], ..Default::default() }]);
    let spawners = |c: &Content| -> Vec<String> { c.validate().into_iter().filter(|p| p.contains(": vfx ")).collect() };
    assert_eq!(spawners(&c), Vec::<String>::new());

    // the review's diff, field by field
    let before = serde_json::to_value(stone).unwrap();
    let mut after = before.clone();
    after["vfx"][0]["system"] = serde_json::json!("meadow_fireflies");
    assert_eq!(diff::fields(&before, &after).iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["vfx[0].system"]);

    // wrong ones, said
    let mut map = meadow.clone();
    map.vfx.push(MapVfx { system: "meadow_fireflies".into(), at: [41.0, 3.0], params: [("Count".to_string(), serde_json::json!("many"))].into(), ..Default::default() });
    let mut prop = stone.clone();
    prop.vfx.push(PropVfx { system: "well_glows".into(), ..Default::default() });
    prop.vfx.push(PropVfx { system: "well_glow".into(), params: [("Colour".to_string(), serde_json::json!("#ffffff"))].into(), ..Default::default() });
    c.maps.put(map, Space::Content);
    c.props.put(prop, Space::Content);
    let said = spawners(&c);
    let count = c.vfx.get("meadow_fireflies").unwrap().user["Count"].refuses(&serde_json::json!("many")).expect("refused");
    assert_eq!(
        said,
        [
            "props/stone_well: vfx 1 (well_glows): no such vfx system".to_string(),
            "props/stone_well: vfx 2 (well_glow): parameter \"Colour\": the system has no such user parameter".to_string(),
            format!("maps/test_meadow: vfx 1 (meadow_fireflies): parameter \"Count\": {count}"),
            "maps/test_meadow: vfx 1 (meadow_fireflies): at [41.0, 3.0], off the map".to_string(),
        ]
    );
}

/// Glow Dance's timeline plays its system with a `"vfx"` clip whose user parameters the system
/// has, of their types; the same clip naming a system that isn't there, or a parameter it
/// hasn't, is refused.
#[test]
fn the_glow_dance_clip_resolves() {
    let c = disk::load(root());
    let mv = c.moves.get("glow_dance").expect("the move");
    let clip = mv.timeline.clips.iter().find(|k| k.kind == "vfx").expect("a vfx clip");
    assert_eq!((clip.who.as_str(), clip.what.as_str()), ("user", "glow_dance"));
    assert_eq!(clip.params.keys().collect::<Vec<_>>(), ["Colour", "Size"]);
    let fx = |id: &str| c.fx.contains(id);
    let vfx = |id: &str| c.vfx.get(id).map(|s| s.user.clone());
    assert_eq!(mv.timeline.problems(&fx, &vfx), Vec::<String>::new());

    let mut wrong = mv.timeline.clone();
    let k = wrong.clips.iter().position(|k| k.kind == "vfx").unwrap();
    wrong.clips[k].params.insert("Speed".into(), serde_json::json!(2.0));
    assert_eq!(wrong.problems(&fx, &vfx), [format!("clip {k} (vfx glow_dance): parameter \"Speed\": the system has no such user parameter")]);
    wrong.clips[k].what = "glow_dances".into();
    wrong.clips[k].params.clear();
    assert_eq!(wrong.problems(&fx, &vfx), [format!("clip {k} (vfx glow_dances): no such vfx system")]);
}
