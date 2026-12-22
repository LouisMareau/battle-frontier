//! The buildings of the game's maps, meshed, come out the same as when their look was pinned:
//! a digest of every vertex and index of `buildings::buildings` for each map under
//! `content/data/maps` (`BF_MAPS_ROOT`: another tree's) and for the fixture under
//! `tests/fixtures/maps`, whose house has a floor of a set's tiles (laid to fit, one put by
//! hand) and holes railed in every style. The digests were pinned while the floors and
//! railings were still solved at mesh time, so they hold the game to the same look once the
//! solving is baked into the map files instead. A map with buildings that isn't pinned fails
//! and prints its digest, to be added to `PINNED`.

use std::path::{Path, PathBuf};

use content::{Map, Space};
use world::gltf_in::load_disk_models;
use world::mesh::{Mesh, Scene};
use world::WorldMap;

/// The pinned digests: a map's id and its buildings' digest. A map with no buildings has an
/// empty scene (`EMPTY`), so only maps with buildings are listed.
const PINNED: &[(&str, u64)] = &[
    // the committed route_1's building, until the newer route_1 without one is merged; its
    // railings (unbaked in the file) put together by the shared solver (0x9649647e140f89c6
    // by the railings' own)
    ("route_1", 0xe773021dc927d39e),
    // re-pinned when every wall, roof and floor tile went toon (0x3af14fb67f2373c8 before)
    ("test_meadow", 0xb7e53d55327eebbc),
    // its flagstones and railings laid by the shared solver (0xd1f32ae01c12e07f by the floors'
    // and railings' own, 0x4dad83b2f84c7269 with the floors' alone ported); re-pinned when every
    // wall, roof and floor tile went toon (0xccc488d3010325bc before)
    ("railed_house", 0x1a238577f4dd160e),
    // the tower house of seven floors on a hill whose top is level 46, the world's top floors
    ("tower_hill", 0x44dfe388a952526a),
];

/// The solve counts are the crate's, so the tests that read them run one at a time.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn root() -> PathBuf {
    std::env::var_os("BF_MAPS_ROOT").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// FNV-1a over the bytes.
fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h = (*h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
}

/// A float to its nearest ten-thousandth, as bits: the digest minds the shape, not the last
/// bits of arithmetic.
fn rounded(v: f32) -> [u8; 4] {
    ((v * 1e4).round() / 1e4).to_bits().to_le_bytes()
}

/// A mesh's digest: the sum of its triangles' digests (each over its three vertices in order),
/// so the order the triangles were drawn in doesn't count, only which there are. (A building's
/// railing pieces are drawn in the order they're kept, which a bake sorts.)
fn mesh_digest(name: &str, m: &Mesh) -> u64 {
    let mut sum = 0u64;
    for t in m.indices.chunks(3) {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        fnv(&mut h, name.as_bytes());
        for &i in t {
            let v = &m.vertices[i as usize];
            for f in v.pos.iter().chain(&v.normal).chain(&v.uv).chain(&v.color).chain(std::iter::once(&v.toon)) {
                fnv(&mut h, &rounded(*f));
            }
            fnv(&mut h, &v.wind);
        }
        sum = sum.wrapping_add(h);
    }
    sum.wrapping_add(m.indices.len() as u64)
}

/// The digest of a scene: its plain mesh, then each textured one by its texture's name.
fn digest(s: &Scene) -> u64 {
    let mut h = mesh_digest("plain", &s.plain);
    for (name, m) in &s.textured {
        h = h.wrapping_add(mesh_digest(name, m));
    }
    h
}

fn triangles(s: &Scene) -> usize {
    s.plain.indices.len() / 3 + s.textured.values().map(|m| m.indices.len() / 3).sum::<usize>()
}

#[test]
fn the_games_buildings_mesh_as_pinned() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let root = root();
    let content = content::disk::load(&root);
    let (models, problems) = load_disk_models(&root, &content);
    assert!(problems.is_empty(), "models: {problems:?}");
    let lh = content.world().level_height() as f32;
    let mut ids: Vec<String> = vec![];
    for entry in std::fs::read_dir(root.join("content/data/maps")).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        ids.push(path.file_stem().unwrap().to_string_lossy().to_string());
    }
    ids.sort();
    assert!(ids.len() >= 3, "the game's maps: {ids:?}");
    let mut wrong = vec![];
    for id in &ids {
        let mut w = world::load_map(&root, &content, id).unwrap();
        // laid as the editor lays it (what the map file has already stays), then drawn from
        // that alone: the drawing lays nothing
        let baked = world::bake::bake_buildings(&mut w.buildings, &content).changed;
        let before = world::solves::so_far();
        let scene = world::buildings::buildings(&w, &content, lh, None, &models);
        let after = world::solves::so_far();
        let d = digest(&scene);
        let solved = (after.0 - before.0, after.1 - before.1);
        println!("{id}: {} buildings, {} triangles, digest {d:#018x}, baked here: {baked}, solved drawing {solved:?} (floors, railings)", w.buildings.len(), triangles(&scene));
        assert_eq!(solved, (0, 0), "{id}: the drawing laid a floor or put a railing together");
        // a map without buildings is the empty scene, pinned or not (route_1's pin guards its
        // building only until the newer route_1, which has none, is merged)
        if w.buildings.is_empty() {
            assert_eq!(d, digest(&Scene::default()), "{id}: no buildings, an empty scene");
            continue;
        }
        match PINNED.iter().find(|(m, _)| m == id) {
            Some((_, pinned)) if *pinned != d => wrong.push(format!("{id}: digest {d:#018x}, pinned {pinned:#018x}")),
            Some(_) => {}
            None => wrong.push(format!("{id}: has buildings but no pinned digest; add (\"{id}\", {d:#018x}) to PINNED")),
        }
    }
    assert!(wrong.is_empty(), "the buildings' meshes differ from the pinned look:\n{}", wrong.join("\n"));
}

/// The fixture's house: its ground floor's flagstones are a set, laid to fit round the slab
/// put by hand; its first floor's holes are railed in wood, iron and stone. The file keeps
/// none of that laid, so laying it (`bake_building`) runs the solvers (the floors once, the
/// railings once per style) and keeps every cell's tile and every piece; drawn from that, it
/// comes out as pinned when the game still laid it while drawing, and drawing lays nothing.
/// Laid again, nothing changes.
#[test]
fn the_railed_house_is_laid_once_and_meshes_as_pinned() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let root = root();
    let mut content = content::disk::load(&root);
    let (models, _) = load_disk_models(&root, &content);
    let lh = content.world().level_height() as f32;
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps/railed_house.json")).unwrap();
    let m: Map = serde_json::from_str(&text).unwrap();
    content.maps.put(m.clone(), Space::Content);
    let mut w = WorldMap::from_chunks(&m, &[]);
    w.know_doors(&content);
    let house = &w.buildings[0];
    assert_eq!(house.floors[0].tile, "flagstones_slab");
    assert!(house.floors[0].tiles.iter().any(|t| t.by_hand), "a tile put by hand");
    let styles: Vec<&str> = house.floors[1].holes.iter().map(|h| h.railing.as_str()).collect();
    assert_eq!(styles, ["wood", "iron", "stone"]);
    assert!(house.floors[1].railings.is_empty() && house.floors[0].tiles.len() == 1, "the file keeps nothing laid");
    assert!(!house.unbaked(&content).is_empty(), "the content check says so");
    // laid: the floors' set once, each railing style put together once
    let before = world::solves::so_far();
    let changed = world::bake::bake_building(&mut w.buildings[0], &content).changed;
    let after = world::solves::so_far();
    assert!(changed);
    assert_eq!((after.0 - before.0, after.1 - before.1), (1, 3), "floors laid, railings put together");
    let house = &w.buildings[0];
    assert_eq!(house.floors[0].tiles.len(), 12, "every cell of the ground floor has its tile");
    assert!(house.floors[0].tiles.iter().all(|t| t.tile.starts_with("flagstones_")));
    assert_eq!(house.floors[0].laid(1, 1).map(|t| (t.tile.as_str(), t.turn, t.by_hand)), Some(("flagstones_long_a", 1, true)), "the slab put by hand as it was");
    let pieces = &house.floors[1].railings;
    assert!(pieces.windows(2).all(|p| p[0] <= p[1]), "kept in order");
    let posts_at_wall: Vec<&content::RailingPut> = pieces.iter().filter(|p| p.prop.ends_with("_post") || p.prop.ends_with("_pier")).filter(|p| world::bake::at_wall(house, (p.at[0] / 2, p.at[1] / 2))).collect();
    assert!(!posts_at_wall.is_empty(), "posts ending against the outside wall: {pieces:?}");
    assert!(house.unbaked(&content).is_empty(), "{:?}", house.unbaked(&content));
    // drawn from what's kept alone, as pinned
    let before = world::solves::so_far();
    let scene = world::buildings::buildings(&w, &content, lh, None, &models);
    let after = world::solves::so_far();
    let d = digest(&scene);
    println!("railed_house: {} triangles, digest {d:#018x}, solved drawing {:?} (floors, railings)", triangles(&scene), (after.0 - before.0, after.1 - before.1));
    assert_eq!((after.0 - before.0, after.1 - before.1), (0, 0), "the drawing laid a floor or put a railing together");
    let pinned = PINNED.iter().find(|(m, _)| *m == "railed_house").map(|(_, d)| *d).unwrap();
    assert_eq!(d, pinned, "the house's mesh differs from the pinned look: digest {d:#018x}");
    // laid again: the same, and nothing to lay
    let kept = w.buildings[0].clone();
    let before = world::solves::so_far();
    assert!(!world::bake::bake_building(&mut w.buildings[0], &content).changed, "laid again, nothing changes");
    let after = world::solves::so_far();
    assert_eq!(after.0 - before.0, 0, "no floor to lay again");
    assert_eq!(w.buildings[0], kept);
    // a hole closed: its railing pieces go, the others stay as they were
    let mut other = kept.clone();
    other.floors[1].set_hole(3, 2, None);
    assert!(world::bake::bake_building(&mut other, &content).changed);
    assert!(other.floors[1].railings.iter().all(|p| !p.prop.starts_with("stone_")), "the stone railing went with its hole");
    assert!(other.floors[1].railings.iter().all(|p| kept.floors[1].railings.contains(p)), "the others as they were");
}

/// Opening a map lays only what isn't laid yet: a building laid already keeps its records as
/// they are, whatever the solver would lay now (the editor's `bake_opened` and `bake-maps`
/// go through `bake_buildings`). And laying a building again keeps each railing style whose
/// pieces still fit its holes: here the house's iron railing put together from another seed
/// (as an older solver might have) stays as it is, opened or laid again; only a style whose
/// holes change is put together again.
#[test]
fn opening_a_map_rewrites_no_building_laid_already() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let root = root();
    let mut content = content::disk::load(&root);
    // every committed map opened: its buildings laid already unchanged
    for entry in std::fs::read_dir(root.join("content/data/maps")).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let id = path.file_stem().unwrap().to_string_lossy().to_string();
        let mut w = world::load_map(&root, &content, &id).unwrap();
        let before = w.buildings.clone();
        let _ = world::bake::bake_buildings(&mut w.buildings, &content);
        for (was, now) in before.iter().zip(&w.buildings) {
            if was.unbaked(&content).is_empty() {
                assert_eq!(was, now, "{id}: building {} was laid already, and opening the map changed it", was.id);
            }
        }
    }
    // the house laid, then its iron railing as another seed puts it together
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps/railed_house.json")).unwrap();
    let m: Map = serde_json::from_str(&text).unwrap();
    content.maps.put(m.clone(), Space::Content);
    let mut w = WorldMap::from_chunks(&m, &[]);
    w.know_doors(&content);
    assert!(world::bake::bake_building(&mut w.buildings[0], &content).changed);
    let house = &w.buildings[0];
    let cells = world::bake::floor_cells(house, 1, &content);
    let edges = world::bake::railed_edges(house, 1, &cells.open, &cells.wells);
    let iron: Vec<&world::railings::Edge> = edges.iter().filter(|e| e.style == "iron").collect();
    let wall = |p: (i32, i32)| world::bake::at_wall(house, p);
    let is_iron = |r: &content::RailingPut| r.prop.starts_with("iron_");
    let mine: Vec<content::RailingPut> = house.floors[1].railings.iter().filter(|r| is_iron(r)).cloned().collect();
    let other = (1..200u64)
        .map(|s| {
            let puts = world::railings::one_style("iron", &iron, &content, &wall, world::buildings::WALL, s).unwrap().unwrap();
            let mut kept: Vec<content::RailingPut> = puts.iter().map(|p| content::RailingPut { prop: p.prop.clone(), at: [(p.at.x * 2.0).round() as i32, (p.at.z * 2.0).round() as i32], turn: p.turn.round() as u16 }).collect();
            kept.sort();
            kept
        })
        .find(|k| *k != mine)
        .expect("another seed, another iron railing");
    let mut older = house.clone();
    let mut pieces: Vec<content::RailingPut> = older.floors[1].railings.iter().filter(|r| !is_iron(r)).cloned().collect();
    pieces.extend(other.clone());
    older.floors[1].set_railings(pieces);
    assert!(older.unbaked(&content).is_empty());
    // opened, and laid again: kept as it is
    let mut map = [older.clone()];
    let baked = world::bake::bake_buildings(&mut map, &content);
    assert!(!baked.changed && baked.failed.is_empty(), "{baked:?}");
    assert_eq!(map[0], older, "opened: the older iron railing kept");
    let mut again = older.clone();
    assert!(!world::bake::bake_building(&mut again, &content).changed, "laid again: the older iron railing still fits, kept");
    assert_eq!(again, older);
    // the stone hole closed: the stone railing goes, the iron and wood ones stay as they were
    again.floors[1].set_hole(3, 2, None);
    assert!(world::bake::bake_building(&mut again, &content).changed);
    assert!(again.floors[1].railings.iter().all(|p| !p.prop.starts_with("stone_")));
    assert!(other.iter().all(|p| again.floors[1].railings.contains(p)), "the older iron railing as it was");
    assert!(again.floors[1].railings.iter().all(|p| older.floors[1].railings.contains(p)), "nothing else put together again");
}
