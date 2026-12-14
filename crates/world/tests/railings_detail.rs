//! Railings baked into the map's `modules` as detail records: a map's railings saved
//! (`WorldMap::records`) and read again (`WorldMap::from_chunks`) are the ones laid, on every
//! committed map and the railed fixture maps, with the detail layer's `wfc` header; and the detail
//! seed (`bake::detail_salt`) moves only railings, from 0 (the floors' own seeds, what the
//! railings golden pins) on.

use std::path::Path;

use content::{Content, Map, ModuleLayer, Space, Wfc, WFC_VERSION};
use world::{bake, WorldMap};

fn content() -> Content {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut content = Content::default();
    for (path, value) in content::disk::read_space(&root.join(Space::Content.dir())).unwrap() {
        content.add(Space::Content, &path, value).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    content.sort();
    content
}

/// The railed fixture maps under `tests/fixtures/maps`, each with railed holes of its own, so
/// the test never rests on a committed map keeping a railed building (the house last: the seed
/// test below takes it).
const FIXTURES: [&str; 2] = ["railed_gallery", "railed_house"];

/// The committed maps and the fixture maps, decoded (a chunked map from its chunk files).
fn maps(content: &Content) -> Vec<WorldMap> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut out: Vec<WorldMap> = content.maps.iter().map(|m| WorldMap::from_chunks(m, &content::disk::read_chunks(&root, Space::Content, m).unwrap())).collect();
    for id in FIXTURES {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/maps/{id}.json"));
        let map: Map = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        out.push(WorldMap::from_record(&map));
    }
    out
}

/// Every floor's railings, by building and floor.
fn railings(map: &WorldMap) -> Vec<Vec<content::RailingPut>> {
    map.buildings.iter().flat_map(|b| b.floors.iter().map(|f| f.railings.clone())).collect()
}

#[test]
fn railings_are_saved_as_detail_records_and_read_back() {
    let content = content();
    let mut railed = Vec::new();
    for mut map in maps(&content) {
        for b in map.buildings.iter_mut() {
            for f in b.floors.iter_mut() {
                f.railings.clear();
            }
        }
        assert!(bake::bake_buildings(&mut map.buildings, &content).failed.is_empty(), "{}", map.id);
        let laid = railings(&map);
        let pieces: usize = laid.iter().map(Vec::len).sum();
        let (header, chunks) = map.records();
        let cells = header.cells(&chunks);
        let records = cells.modules.iter().filter(|p| p.layer == ModuleLayer::Detail).count();
        assert_eq!(records, pieces, "{}: each piece a detail record", map.id);
        assert!(header.buildings.iter().all(|b| b.floors.iter().all(|f| f.railings.is_empty())), "{}: none left on the floors", map.id);
        if pieces > 0 {
            railed.push(map.id.clone());
            assert_eq!(header.wfc.get("detail"), Some(&Wfc { seed: 0, v: WFC_VERSION }), "{}", map.id);
            assert!(header.format >= content::WFC_FORMAT, "{}: format {}", map.id, header.format);
        } else {
            assert!(!header.wfc.contains_key("detail"), "{}: no detail, no header", map.id);
        }
        let back = WorldMap::from_chunks(&header, &chunks);
        assert_eq!(railings(&back), laid, "{}: read back onto their floors", map.id);
        assert_eq!(back.modules, map.modules, "{}: the other layers' records as they were", map.id);
        assert_eq!(back.records().0, header, "{}: saved again, the same", map.id);
        // what the content check says of it: laid
        let mut c = content.clone();
        c.maps.put(header.clone(), Space::Content);
        let said: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with(&format!("maps/{}:", map.id)) && (p.contains("railing") || p.contains("detail"))).collect();
        assert!(said.is_empty(), "{said:?}");
    }
    // every fixture lays railings of its own, whatever the committed maps hold
    for id in FIXTURES {
        assert!(railed.iter().any(|m| m == id), "the fixture map {id} lays no railings: railed {railed:?}");
    }
}

/// The gallery fixture is what keeps the test above from resting on the house alone: its upper
/// floor lays wood and stone railings, some past half the map's width (a detail record's place
/// is in half cells, twice the width), and the content check says nothing of them.
#[test]
fn the_gallery_fixture_lays_wood_and_stone_railings_across_the_map() {
    let content = content();
    let mut map = maps(&content).into_iter().find(|m| m.id == "railed_gallery").unwrap();
    let b = &map.buildings[0];
    let cells = bake::floor_cells(b, 1, &content);
    let mut styles: Vec<String> = world::railings::by_style(&bake::railed_edges(b, 1, &cells.open, &cells.wells)).into_iter().map(|(s, _)| s.to_string()).collect();
    styles.sort();
    assert_eq!(styles, ["stone", "wood"], "railed_gallery: its upper floor's railing styles");
    assert!(bake::bake_buildings(&mut map.buildings, &content).failed.is_empty(), "railed_gallery: laid");
    assert!(!railings(&map)[1].is_empty(), "railed_gallery: its upper floor lays railings");
    let (header, chunks) = map.records();
    let detail: Vec<[i32; 2]> = header.cells(&chunks).modules.iter().filter(|p| p.layer == ModuleLayer::Detail).map(|p| p.at).collect();
    assert!(detail.iter().any(|at| at[0] > map.width as i32), "railed_gallery: a railing past half the map's width: {detail:?}");
    let mut c = content.clone();
    c.maps.put(header, Space::Content);
    let said: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("maps/railed_gallery:")).collect();
    assert!(said.is_empty(), "{said:?}");
}

#[test]
fn the_detail_seed_moves_only_railings_and_0_is_the_floors_own() {
    assert_eq!(bake::detail_salt(0), 0, "seed 0: the railings golden's own seeds");
    assert_ne!(bake::detail_salt(1), 0);
    assert_ne!(bake::detail_salt(1), bake::detail_salt(2));
    let content = content();
    let mut moved = false;
    for map in maps(&content) {
        for b in &map.buildings {
            for f in 0..b.floors.len() {
                let cells = bake::floor_cells(b, f, &content);
                let edges = bake::railed_edges(b, f, &cells.open, &cells.wells);
                if edges.is_empty() {
                    continue;
                }
                let mut fresh = b.clone();
                fresh.floors[f].railings.clear();
                let own = bake::railed(&fresh, f, &edges, &content).unwrap();
                assert_eq!(bake::railed_with(&fresh, f, &edges, &content, bake::detail_salt(0)).unwrap(), own);
                for seed in 1..6 {
                    let salt = bake::detail_salt(seed);
                    let one = bake::railed_with(&fresh, f, &edges, &content, salt).unwrap();
                    assert_eq!(bake::railed_with(&fresh, f, &edges, &content, salt).unwrap(), one, "the same seed, the same railing");
                    // the same edges railed, whatever the seed: only the pieces' looks change
                    let at = |r: &[content::RailingPut]| {
                        let mut at: Vec<[i32; 2]> = r.iter().map(|p| p.at).collect();
                        at.sort();
                        at
                    };
                    assert_eq!(at(&one), at(&own));
                    moved |= one != own;
                }
            }
        }
    }
    assert!(moved, "another detail seed changes some railing");
    // a map's header keeps its seed when saved
    let mut map = maps(&content).pop().unwrap();
    let laid = bake::bake_buildings_with(&mut map.buildings, &content, bake::detail_salt(7));
    assert!(laid.failed.is_empty());
    map.wfc.insert("detail".into(), Wfc { seed: 7, v: WFC_VERSION });
    let (header, chunks) = map.records();
    assert_eq!(header.wfc.get("detail"), Some(&Wfc { seed: 7, v: WFC_VERSION }));
    assert_eq!(WorldMap::from_chunks(&header, &chunks).detail_seed(), 7);
}
