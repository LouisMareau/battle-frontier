//! Constraints as data, end to end: a kit whose records declare a `count` and a `walk`
//! (`tests/fixtures/declared_kit`: a `walkway` flat top, 3 to 5 per building and walked through
//! its four sides, and a `beacon` top corner, exactly one on the map), read from disk next to
//! the game's modules, no module or constraint built in code. Two roofs are laid from their
//! blocks alone (the volume grown from nothing), then a block is put on the long one and only
//! the window round it is laid again (D2): the counts hold, each roof's walkways are in one
//! piece, and every line of the saved map outside the window is as it was. A block that leaves
//! the short roof too few flat tops for its walkways can't be laid: the window grows to
//! `r_max`, nothing is laid and the map is saved byte for byte as it was.

use std::path::PathBuf;

use content::{Block, Content, Level, ModuleLayer, ModulePut, Space, Wfc};
use world::kit::Kit;
use world::volume::window::{relay, Area, Rules, GROWTH, LAYER};
use world::volume::{Dual, DualNode};
use world::wfc::local::Global;
use world::WorldMap;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The game's content with the fixture's module records put in, as read from disk.
fn content() -> Content {
    let mut c = content::disk::load(&root());
    let fixture = content::disk::load(&root().join("crates/world/tests/fixtures/declared_kit"));
    assert!(fixture.problems.is_empty(), "{:?}", fixture.problems);
    let ids: Vec<&str> = fixture.modules.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["beacon", "walkway"]);
    for m in fixture.modules.iter() {
        c.modules.put(m.clone(), Space::Content);
    }
    c.sort();
    c
}

fn block(x: i32, z: i32, slab: Level) -> Block {
    Block { at: [x, z], slab, style: String::new() }
}

/// Two flat roofs one slab high: a long one of 10 by 4 cells (27 flat tops) and, three cells
/// east, a short one of 5 by 2 (4 flat tops in a row: with 3, the game's `chimney` recipe would
/// take the middle one, leaving room for 2 walkways only).
fn roofs(seed: u32) -> WorldMap {
    let mut m = WorldMap::new("declared_roofs", "Declared roofs", 20, 7, "grass");
    m.level.fill(0);
    for x in 1..=10 {
        for z in 1..=4 {
            m.blocks.push(block(x, z, 0));
        }
    }
    for x in 13..=17 {
        for z in 2..=3 {
            m.blocks.push(block(x, z, 0));
        }
    }
    m.blocks.sort_by_key(Block::key);
    m.wfc.insert(LAYER.into(), Wfc { seed, v: content::WFC_VERSION });
    m
}

fn put(m: &mut WorldMap, x: i32, z: i32, s: Level) {
    m.blocks.push(block(x, z, s));
    m.blocks.sort_by_key(Block::key);
}

fn saved(m: &WorldMap) -> String {
    content::to_text(&m.to_record())
}

/// The saved map's lines but the volume records inside `area` and the line of `block`, in
/// order (a list's last comma aside): what a window's solve may not touch.
fn outside_lines(text: &str, area: &Area, block: (i32, i32, Level)) -> Vec<String> {
    text.lines()
        .map(|l| l.trim_end_matches(',').to_string())
        .filter(|l| {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(l.trim()) else { return true };
            if v.get("layer").is_some() {
                let p: ModulePut = serde_json::from_value(v).unwrap();
                return !(p.layer == ModuleLayer::Volume && area.contains(DualNode { at: p.at, slab: p.slab }));
            }
            !(v.get("at") == Some(&serde_json::json!([block.0, block.1])) && v.get("slab") == Some(&serde_json::json!(block.2)))
        })
        .collect()
}

/// Every node has a module filling its blocks; each declared count holds over its scope (the
/// map, or each building); and in each building the walkway nodes are one piece, joined
/// through faces both sides walk through.
fn constraints_hold(m: &WorldMap, kit: &Kit, case: &str) {
    let dual = Dual::of(m).unwrap();
    let laid: Vec<&ModulePut> = m.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).collect();
    assert_eq!(laid.iter().map(|p| DualNode { at: p.at, slab: p.slab }).collect::<Vec<_>>(), dual.nodes, "{case}: a module at each node");
    let vs: Vec<&content::ModuleVariant> = laid.iter().map(|p| &kit.variants()[kit.index_of(&p.module, p.turn, p.flip).unwrap() as usize]).collect();
    for (i, v) in vs.iter().enumerate() {
        assert_eq!(v.occupancy, dual.codes[i], "{case}: {:?}", dual.nodes[i]);
    }
    let of = |id: &str, nodes: &[u32]| nodes.iter().filter(|&&x| vs[x as usize].module == id).count();
    let all: Vec<u32> = (0..dual.nodes.len() as u32).collect();
    assert_eq!(of("beacon", &all), 1, "{case}: one beacon on the map");
    let buildings = dual.components();
    assert_eq!(buildings.len(), 2, "{case}");
    for (b, nodes) in buildings.iter().enumerate() {
        let walk: Vec<u32> = nodes.iter().copied().filter(|&x| vs[x as usize].module == "walkway").collect();
        assert!((3..=5).contains(&walk.len()), "{case}: building {b} has {} walkways", walk.len());
        // one piece: a walk from the first walkway reaches every other
        let mut reached = vec![walk[0]];
        let mut stack = vec![walk[0]];
        while let Some(a) = stack.pop() {
            for e in dual.graph.out(a) {
                let back = ModuleLayer::Volume.opposite(e.dir as usize);
                if walk.contains(&e.to) && !reached.contains(&e.to) && vs[a as usize].walk >> e.dir & 1 == 1 && vs[e.to as usize].walk >> back & 1 == 1 {
                    reached.push(e.to);
                    stack.push(e.to);
                }
            }
        }
        assert_eq!(reached.len(), walk.len(), "{case}: building {b}'s walkways in one piece");
    }
}

#[test]
fn a_kit_declared_in_data_grows_then_relays_its_window_keeping_its_constraints() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    // the records reach the solve: a Count per building and one over the map, a Connected per building
    let dual = Dual::of(&roofs(0)).unwrap();
    let globals = kit.declared_globals(&dual);
    let counts = globals.iter().filter(|g| matches!(g, Global::Count { .. })).count();
    let connected = globals.iter().filter(|g| matches!(g, Global::Connected { .. })).count();
    assert_eq!((counts, connected), (3, 2), "{globals:?}");
    let rules = Rules::new(&kit, &content);
    let change = (8, 2, 1);
    for seed in 0..8 {
        // grown from the blocks alone
        let mut m = roofs(seed);
        let every: Vec<(i32, i32, Level)> = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
        relay(&mut m, &rules, &every).unwrap().unwrap_or_else(|u| panic!("seed {seed}, laid whole: {}", u.report));
        constraints_hold(&m, &kit, &format!("seed {seed}, laid whole"));
        // a block on the long roof: its window only is laid again
        let before = saved(&m);
        put(&mut m, change.0, change.1, change.2);
        let laid = relay(&mut m, &rules, &[change]).unwrap().unwrap_or_else(|u| panic!("seed {seed}, the edit: {}", u.report));
        let case = format!("seed {seed}, the edit");
        constraints_hold(&m, &kit, &case);
        assert!(laid.area.r <= GROWTH.r_max);
        // the window isn't the whole roof, and nothing outside it moved
        let dual = Dual::of(&m).unwrap();
        let long = &dual.components()[0];
        assert!(long.iter().any(|&x| !laid.area.contains(dual.nodes[x as usize])), "{case}: part of the long roof is outside the window");
        let after = saved(&m);
        assert_eq!(outside_lines(&after, &laid.area, change), outside_lines(&before, &laid.area, change), "{case}: a line outside the window changed");
        assert_ne!(after, before);
    }
}

/// D2 with declared constraints: a block that leaves the short roof two flat tops, too few for
/// its three walkways at least, lays nothing however wide the window; the map stays as it was.
#[test]
fn a_declared_count_no_window_can_keep_leaves_the_map_as_it_was() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    let mut m = roofs(3);
    let every: Vec<(i32, i32, Level)> = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
    relay(&mut m, &rules, &every).unwrap().unwrap_or_else(|u| panic!("laid whole: {}", u.report));
    let change = (14, 2, 1);
    put(&mut m, change.0, change.1, change.2);
    let before = saved(&m);
    let u = relay(&mut m, &rules, &[change]).unwrap().expect_err("two flat tops can't hold three walkways");
    assert_eq!(u.r, GROWTH.r_max, "grown to r_max first");
    assert_eq!(saved(&m), before, "nothing laid: the map byte for byte as it was");
    let text = u.report.to_string();
    assert!(text.contains("walkway"), "{text}");
}
