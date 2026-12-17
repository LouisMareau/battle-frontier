//! The `vfx` and `emitters` collections load like every other: from a space on disk and from
//! a bundle, the game's own record over a temporary one of the same id; and a move whose
//! timeline plays only old `fx` clips is written exactly as before `Clip` had `params`.

use std::path::Path;

use content::*;

const SYSTEM: &str = r#"{ "id": "burst", "name": "Burst", "duration": 0.5, "emitters": [{ "id": "sparks", "extends": "sparks_base", "max_particles": 64 }] }"#;
const SYSTEM_TEMP: &str = r#"{ "id": "burst", "name": "Burst (placeholder)", "emitters": [] }"#;
const EMITTER: &str = r#"{ "id": "sparks_base", "name": "Sparks", "max_particles": 128, "sim": "gpu" }"#;
const EMITTER_TEMP: &str = r#"{ "id": "embers", "max_particles": 32 }"#;

fn json(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

fn write(root: &Path, space: Space, path: &str, text: &str) {
    let file = root.join(space.dir()).join("data").join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn bundle(space: Space, files: &[(&str, &str)]) -> String {
    let mut map = serde_json::Map::new();
    for (path, text) in files {
        map.insert(path.to_string(), json(text));
    }
    let space = match space {
        Space::Content => "content",
        Space::Temporary => "temporary",
    };
    serde_json::json!({ "format": FORMAT, "space": space, "files": map }).to_string()
}

/// What both loaders must give: the game's `burst` over the temporary one, both emitters.
fn assert_loaded(c: &Content, what: &str) {
    assert!(c.problems.is_empty(), "{what}: {:?}", c.problems);
    let burst = c.vfx.entry("burst").unwrap_or_else(|| panic!("{what}: no vfx burst"));
    assert_eq!(burst.space, Space::Content, "{what}");
    assert_eq!(burst.value.name, "Burst", "{what}");
    assert_eq!(burst.value.emitters[0].extends, "sparks_base", "{what}");
    assert_eq!(burst.value.emitters[0].max_particles, Some(64), "{what}");
    let base = c.emitters.entry("sparks_base").unwrap_or_else(|| panic!("{what}: no emitter sparks_base"));
    assert_eq!((base.space, base.value.sim()), (Space::Content, "gpu"), "{what}");
    let embers = c.emitters.entry("embers").unwrap_or_else(|| panic!("{what}: no emitter embers"));
    assert_eq!((embers.space, embers.value.sim()), (Space::Temporary, "cpu"), "{what}");
    assert_eq!(c.emitters.entries().iter().map(|e| e.value.id.as_str()).collect::<Vec<_>>(), ["embers", "sparks_base"], "{what}: by id");
    let counts = c.counts();
    assert_eq!(counts.get(&("vfx", Space::Content)), Some(&1), "{what}");
    assert_eq!(counts.get(&("emitters", Space::Content)), Some(&1), "{what}");
    assert_eq!(counts.get(&("emitters", Space::Temporary)), Some(&1), "{what}");
}

#[test]
fn vfx_and_emitters_load_from_disk() {
    let root = std::env::temp_dir().join(format!("bf-vfx-records-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    write(&root, Space::Content, "vfx/burst.json", SYSTEM);
    write(&root, Space::Content, "emitters/sparks_base.json", EMITTER);
    write(&root, Space::Temporary, "vfx/burst.json", SYSTEM_TEMP);
    write(&root, Space::Temporary, "emitters/embers.json", EMITTER_TEMP);
    let c = disk::load(&root);
    let texts = c.space_texts(Space::Content);
    let _ = std::fs::remove_dir_all(&root);
    assert_loaded(&c, "disk");
    // a save writes them back where they came from
    assert_eq!(texts.keys().collect::<Vec<_>>(), ["emitters/sparks_base.json", "vfx/burst.json"]);
}

#[test]
fn vfx_and_emitters_load_from_bundles() {
    let temp = bundle(Space::Temporary, &[("vfx/burst.json", SYSTEM_TEMP), ("emitters/embers.json", EMITTER_TEMP)]);
    let own = bundle(Space::Content, &[("emitters/sparks_base.json", EMITTER), ("vfx/burst.json", SYSTEM)]);
    // whichever order the bundles come in
    assert_loaded(&from_bundles(&[&temp, &own]), "bundles");
    assert_loaded(&from_bundles(&[&own, &temp]), "bundles, the game's first");
}

#[test]
fn a_removed_vfx_file_takes_its_record_out() {
    let mut c = from_bundles(&[&bundle(Space::Content, &[("vfx/burst.json", SYSTEM), ("emitters/sparks_base.json", EMITTER)])]);
    assert!(c.remove_file("vfx/burst.json"));
    assert!(c.remove_file("emitters/sparks_base.json"));
    assert!(c.vfx.get("burst").is_none() && c.emitters.get("sparks_base").is_none());
}

/// The golden: a move playing only old `fx` clips, its file's bytes before `Clip` had
/// `params`; read and written back, not a byte moves.
const FX_MOVE: &str = r#"{
  "id": "ember_flick",
  "name": "Ember Flick",
  "number": 7,
  "type": "fire",
  "category": "special",
  "power": 40,
  "accuracy": 100,
  "pp": 25,
  "target": "selected",
  "effect": "burn_chance",
  "effect_chance": 10,
  "description": "A flick of embers.",
  "timeline": {
    "seconds": 1.5,
    "clips": [
      { "kind": "animation", "who": "user", "at": 0.0, "what": "attack" },
      { "kind": "fx", "who": "target", "at": 0.25, "seconds": 0.5, "what": "embers" },
      { "kind": "sound", "who": "target", "at": 0.25, "what": "sounds/fire.wav", "value": 0.8 }
    ]
  }
}
"#;

#[test]
fn an_fx_only_move_is_written_byte_for_byte_as_before() {
    let m: Move = serde_json::from_str(FX_MOVE).unwrap();
    assert!(m.timeline.clips.iter().all(|c| c.params.is_empty()));
    assert_eq!(to_text(&m), FX_MOVE);
    assert!(m.timeline.problems(&|id| id == "embers", &|_| None).is_empty());
}

#[test]
fn a_vfx_clips_params_round_trip() {
    let text = r#"{ "kind": "vfx", "who": "target", "at": 0.25, "what": "burst", "params": { "Color": [1.0, 0.5, 0.2], "Count": 24 } }"#;
    let c: Clip = serde_json::from_str(text).unwrap();
    assert_eq!(c.params.len(), 2);
    assert_eq!(c.params["Count"], 24);
    let back: Clip = serde_json::from_str(&to_text(&c)).unwrap();
    assert_eq!(back, c);
    let want = "{\n  \"kind\": \"vfx\",\n  \"who\": \"target\",\n  \"at\": 0.25,\n  \"what\": \"burst\",\n  \"params\": {\n    \"Color\": [1.0, 0.5, 0.2],\n    \"Count\": 24\n  }\n}\n";
    assert_eq!(to_text(&c), want);
    // and a clip without any writes no `params`
    assert!(!to_text(&Clip::default()).contains("params"));
    assert!(CLIP_KINDS.contains(&"vfx") && CLIP_KINDS.last() == Some(&"vfx"));
}

/// A system file from before `placement`: a point, and written back without the new keys.
const POINT_SYSTEM: &str = r#"{
  "id": "spark",
  "name": "Spark",
  "duration": 2.0,
  "loop": true,
  "emitters": [
    { "id": "a" }
  ]
}
"#;

/// An area system: its placement and area block beside its duration, loop and seed.
const AREA_SYSTEM: &str = r#"{
  "id": "motes",
  "name": "Motes",
  "duration": 0.0,
  "loop": true,
  "seed": 3,
  "placement": "area",
  "area": {
    "distribute": "jittered",
    "spacing": 2.0,
    "jitter": 0.6,
    "size": [16.0, 8.0]
  },
  "emitters": [
    { "id": "a" }
  ]
}
"#;

#[test]
fn a_point_and_an_area_system_write_back_byte_for_byte() {
    let point: VfxSystem = serde_json::from_str(POINT_SYSTEM).unwrap();
    assert!(!point.is_area() && point.placement.is_empty(), "an old file with no placement is a point");
    assert_eq!(point.area, VfxArea::default());
    assert_eq!(to_text(&point), POINT_SYSTEM);
    let area: VfxSystem = serde_json::from_str(AREA_SYSTEM).unwrap();
    assert!(area.is_area());
    assert_eq!(area.area, VfxArea { distribute: "jittered".into(), spacing: 2.0, jitter: 0.6, size: [16.0, 8.0] });
    assert_eq!(to_text(&area), AREA_SYSTEM);
}

#[test]
fn a_map_entrys_size_is_written_only_when_given() {
    let bare = MapVfx { system: "motes".into(), at: [8.0, 6.0], ..Default::default() };
    assert_eq!(bare.size, [0.0, 0.0], "unwritten");
    assert!(!to_text(&bare).contains("size"));
    let read: MapVfx = serde_json::from_str(r#"{ "system": "motes", "at": [8.0, 6.0] }"#).unwrap();
    assert_eq!(read, bare);
    let sized = MapVfx { size: [16.0, 8.0], ..bare.clone() };
    let text = to_text(&sized);
    assert!(text.contains("\"size\": [16.0, 8.0]"), "{text}");
    assert_eq!(serde_json::from_str::<MapVfx>(&text).unwrap(), sized);
    let zero: MapVfx = serde_json::from_str(r#"{ "system": "motes", "at": [8.0, 6.0], "size": [0, 0] }"#).unwrap();
    assert_eq!(zero, bare, "[0, 0] is unwritten");
    assert!(!to_text(&zero).contains("size"));
}

/// What the check says of a 20 by 12 map's `vfx` entries, with the point `spark` and the
/// area `motes` (16 by 8 unless the entry says) about.
fn map_said(entries: Vec<MapVfx>) -> Vec<String> {
    let mut c = Content::default();
    c.vfx.put(serde_json::from_str(POINT_SYSTEM).unwrap(), Space::Content);
    c.vfx.put(serde_json::from_str(AREA_SYSTEM).unwrap(), Space::Content);
    let map = Map { id: "field".into(), width: 20, height: 12, vfx: entries, ..Default::default() };
    c.check_map(&map, &Settings::default()).into_iter().filter(|p| p.contains(": vfx ")).collect()
}

fn entry(system: &str, at: [f64; 2], size: [f64; 2]) -> MapVfx {
    MapVfx { system: system.into(), at, size, ..Default::default() }
}

#[test]
fn a_map_entrys_size_is_over_0_on_both_sides() {
    assert_eq!(map_said(vec![entry("motes", [10.0, 6.0], [0.0, 4.0])]), ["maps/field: vfx 0 (motes): size [0.0, 4.0]: over 0 on both sides"]);
    assert_eq!(map_said(vec![entry("spark", [10.0, 6.0], [4.0, -1.0])]), ["maps/field: vfx 0 (spark): size [4.0, -1.0]: over 0 on both sides"]);
    assert_eq!(map_said(vec![entry("motes", [10.0, 6.0], [4.0, 4.0]), entry("motes", [10.0, 6.0], [0.0, 0.0])]), Vec::<String>::new(), "written and over 0, or unwritten");
}

#[test]
fn a_map_entrys_area_stays_on_the_map() {
    // the system's own 16 by 8 round [10, 6] fits 20 by 12; moved 3 cells east it doesn't
    assert_eq!(map_said(vec![entry("motes", [10.0, 6.0], [0.0; 2])]), Vec::<String>::new());
    assert_eq!(map_said(vec![entry("motes", [13.0, 6.0], [0.0; 2])]), ["maps/field: vfx 0 (motes): its area at [13.0, 6.0], size [16.0, 8.0], reaches off the map"]);
    // the entry's own size wins: 20 by 12 fills the map exactly, 4 by 14 is too deep
    assert_eq!(map_said(vec![entry("motes", [10.0, 6.0], [20.0, 12.0])]), Vec::<String>::new());
    assert_eq!(map_said(vec![entry("motes", [10.0, 6.0], [4.0, 14.0])]), ["maps/field: vfx 0 (motes): its area at [10.0, 6.0], size [4.0, 14.0], reaches off the map"]);
    // a point system has no area to reach off; a centre off the map is said once, as before
    assert_eq!(map_said(vec![entry("spark", [19.5, 0.5], [40.0, 40.0])]), Vec::<String>::new());
    assert_eq!(map_said(vec![entry("motes", [21.0, 6.0], [0.0; 2])]), ["maps/field: vfx 0 (motes): at [21.0, 6.0], off the map"]);
}
