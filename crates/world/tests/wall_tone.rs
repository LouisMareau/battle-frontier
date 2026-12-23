//! A flat wall laid by the volume layer's own rules (`Rules::new`, the editor's build mode) is
//! one family of pieces from corner to corner: the house's plaster (`house_wall`,
//! `house_window`) does not alternate with the plain stone fall-back (`block_*`, `pillar_*`) or
//! another family's piece (`wall_run`'s brick, `roof_slope`), which drew a flat wall as a quilt
//! of tones and broke its sill band piece by piece. Whatever the seed.

use std::collections::BTreeSet;
use std::path::PathBuf;

use content::{Block, Content, Level, Wfc};
use world::volume::window::{relay, Rules, LAYER};
use world::WorldMap;

fn content() -> Content {
    content::disk::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// A box of blocks, cells `x0..=x1` by `z0..=z1`, slabs `0..=top`, on a blank map, laid again
/// whole by the editor's rules from `seed`.
fn laid(rules: &Rules, (x0, x1, z0, z1, top): (i32, i32, i32, i32, Level), seed: u32) -> WorldMap {
    let mut m = WorldMap::new("wall_tone_test", "Wall tone", 14, 12, "grass");
    m.level.fill(0);
    for z in z0..=z1 {
        for x in x0..=x1 {
            for slab in 0..=top {
                m.blocks.push(Block { at: [x, z], slab, style: String::new() });
            }
        }
    }
    m.blocks.sort_by_key(Block::key);
    m.wfc.insert(LAYER.into(), Wfc { seed, v: content::WFC_VERSION });
    let every: Vec<(i32, i32, Level)> = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
    relay(&mut m, rules, &every).unwrap().unwrap_or_else(|u| panic!("seed {seed}: {}", u.report));
    m
}

fn piece(m: &WorldMap, at: [i32; 2], slab: Level) -> String {
    m.modules.iter().find(|p| p.at == at && p.slab == slab).map(|p| p.module.clone()).unwrap_or_default()
}

/// The pieces along each of the box's four faces on node slab `slab`, corners left out: one
/// list a face, west to east or north to south.
fn faces(m: &WorldMap, (x0, x1, z0, z1, _): (i32, i32, i32, i32, Level), slab: Level) -> Vec<(String, Vec<String>)> {
    // the nodes of a face of cells x0..=x1 stand at x0..=x1 + 1; the corners at either end
    let along_x = |z: i32| ((x0 + 1)..=x1).map(|x| piece(m, [x, z], slab)).collect();
    let along_z = |x: i32| ((z0 + 1)..=z1).map(|z| piece(m, [x, z], slab)).collect();
    vec![
        ("north".into(), along_x(z0)),
        ("south".into(), along_x(z1 + 1)),
        ("west".into(), along_z(x0)),
        ("east".into(), along_z(x1 + 1)),
    ]
}

/// A piece's family: the words of its tags (signs and `@k` left out), or "plain" for the
/// fall-back with none. `house_wall` and `house_window` are both "house": a window in a plaster
/// wall is the same wall.
fn family(content: &Content, id: &str) -> String {
    let Some(m) = content.modules.get(id) else { return format!("({id}?)") };
    let words: BTreeSet<String> = m.tags.0.values().flat_map(|t| t.split('|')).map(|t| t.split(['+', '-', '@']).next().unwrap_or("").to_string()).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        "plain".into()
    } else {
        words.into_iter().collect::<Vec<_>>().join("+")
    }
}

/// Every face of the box, on node slab `slab`, takes pieces of one family all along, over 16
/// seeds.
fn one_kind_along(slab: Level, what: &str) {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    // a storey of 6 by 3 cells two slabs high: the build mode check's jetty's ground storey
    let shape = (2, 7, 3, 5, 1);
    let mut mixed = vec![];
    for seed in 0..16 {
        let m = laid(&rules, shape, seed);
        for (face, run) in faces(&m, shape, slab) {
            let kinds: BTreeSet<String> = run.iter().map(|id| family(&content, id)).collect();
            if kinds.len() != 1 {
                mixed.push(format!("seed {seed} {face}: {}", run.join(" ")));
            }
        }
    }
    assert!(mixed.is_empty(), "{what}: a flat face laid with more than one kind of piece ({} of 64):\n{}", mixed.len(), mixed.join("\n"));
}

/// The wall itself: node slab 0, its cube a block of each of the two slabs, full height.
#[test]
fn a_flat_wall_is_one_kind_of_piece_corner_to_corner() {
    one_kind_along(0, "the wall");
}

/// The wall's top: node slab 1, the top slab's blocks with air over them (the eaves).
#[test]
fn a_flat_walls_top_is_one_kind_of_piece_corner_to_corner() {
    one_kind_along(1, "the wall's top");
}
