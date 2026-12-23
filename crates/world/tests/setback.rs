//! The set-back pieces, as data (`content/data/modules/ledge_*.json`, `skirt_*.json` and the
//! recipes `setback`, `setback_corner`, `setback_inner`): where an upper storey two slabs high
//! stands back from the one under it, the node at its wall's foot takes a ledge (a stone kerb)
//! or a skirt (a pent roof), a run along a wall, a corner round the upper storey's corner and an
//! inner piece in an L's notch, one kind all along by their side tags. Laid through the volume
//! layer's own rules (`Rules::new`), whatever the seed, with every node of the blocks laid.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use content::{Block, Content, Level, Wfc};
use world::volume::window::{relay, Rules, LAYER};
use world::WorldMap;

fn content() -> Content {
    content::disk::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn put(
    m: &mut WorldMap,
    xs: RangeInclusive<i32>,
    zs: RangeInclusive<i32>,
    slabs: RangeInclusive<Level>,
    keep: impl Fn(i32, i32) -> bool,
) {
    for z in zs {
        for x in xs.clone() {
            for s in slabs.clone().filter(|_| keep(x, z)) {
                m.blocks.push(Block {
                    at: [x, z],
                    slab: s,
                    style: String::new(),
                });
            }
        }
    }
}

fn blank(w: usize, h: usize) -> WorldMap {
    let mut m = WorldMap::new("setback_test", "Set-backs", w, h, "grass");
    m.level.fill(0);
    m
}

/// Every block laid again by the editor's rules (a whole relay), from `seed`; every node of the
/// blocks has a piece.
fn lay(rules: &Rules, mut m: WorldMap, seed: u32) -> WorldMap {
    m.blocks.sort_by_key(Block::key);
    m.blocks.dedup_by_key(|b| b.key());
    m.wfc.insert(
        LAYER.into(),
        Wfc {
            seed,
            v: content::WFC_VERSION,
        },
    );
    let every: Vec<(i32, i32, Level)> = m
        .blocks
        .iter()
        .map(|b| (b.at[0], b.at[1], b.slab))
        .collect();
    relay(&mut m, rules, &every)
        .unwrap()
        .unwrap_or_else(|u| panic!("seed {seed}: {}", u.report));
    let nodes: BTreeSet<([i32; 2], Level)> = world::volume::nodes_of(&m)
        .iter()
        .map(|n| (n.at, n.slab))
        .collect();
    let laid: BTreeSet<([i32; 2], Level)> = m.modules.iter().map(|p| (p.at, p.slab)).collect();
    assert_eq!(laid, nodes, "seed {seed}: every node laid, once");
    assert_eq!(
        m.modules.len(),
        nodes.len(),
        "seed {seed}: one piece a node"
    );
    m
}

fn piece(m: &WorldMap, at: [i32; 2], slab: Level) -> &str {
    m.modules
        .iter()
        .find(|p| p.at == at && p.slab == slab)
        .map(|p| p.module.as_str())
        .unwrap_or("")
}

/// The pieces on the given nodes are `ledge_<shape>` or `skirt_<shape>` as `expected` says (a
/// node and its shape), all of one kind; returns the kind.
fn one_kind(m: &WorldMap, seed: u32, expected: &[([i32; 2], Level, &str)]) -> &'static str {
    let kind = if piece(m, expected[0].0, expected[0].1).starts_with("ledge_") {
        "ledge"
    } else {
        "skirt"
    };
    for &(at, slab, shape) in expected {
        assert_eq!(
            piece(m, at, slab),
            format!("{kind}_{shape}"),
            "seed {seed}: node {at:?} slab {slab}"
        );
    }
    kind
}

fn set_back_pieces(m: &WorldMap) -> usize {
    m.modules
        .iter()
        .filter(|p| p.module.starts_with("ledge_") || p.module.starts_with("skirt_"))
        .count()
}

/// Both kinds show up over the seeds, as their equal weights should have it.
fn both(kinds: &BTreeSet<&str>) {
    assert_eq!(
        kinds.iter().copied().collect::<Vec<_>>(),
        ["ledge", "skirt"]
    );
}

#[test]
fn a_set_back_run_is_one_piece_all_along() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    // a storey of 8 by 4 cells, two slabs high, and over it one of 8 by 3: the south row set back
    let mut m = blank(13, 9);
    put(&mut m, 2..=9, 2..=5, 0..=1, |_, _| true);
    put(&mut m, 2..=9, 2..=4, 2..=3, |_, _| true);
    let run: Vec<([i32; 2], Level, &str)> = (3..=9).map(|x| ([x, 5], 1, "run")).collect();
    let mut kinds = BTreeSet::new();
    for seed in 0..16 {
        let laid = lay(&rules, m.clone(), seed);
        kinds.insert(one_kind(&laid, seed, &run));
        assert_eq!(
            set_back_pieces(&laid),
            run.len(),
            "seed {seed}: nowhere else"
        );
    }
    both(&kinds);
}

#[test]
fn a_tower_narrowing_turns_its_outer_corners() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    // three storeys of two slabs, 7, 5 and 3 cells square, each set back a cell all round
    let mut m = blank(11, 11);
    put(&mut m, 2..=8, 2..=8, 0..=1, |_, _| true);
    put(&mut m, 3..=7, 3..=7, 2..=3, |_, _| true);
    put(&mut m, 4..=6, 4..=6, 4..=5, |_, _| true);
    // the foot of each upper storey's walls: a ring of nodes, corners at its four corners
    let ring = |lo: i32, hi: i32, slab: Level| -> Vec<([i32; 2], Level, &'static str)> {
        let mut out = vec![];
        for z in lo..=hi {
            for x in lo..=hi {
                let (ex, ez) = (x == lo || x == hi, z == lo || z == hi);
                if ex || ez {
                    out.push(([x, z], slab, if ex && ez { "corner" } else { "run" }));
                }
            }
        }
        out
    };
    let (first, second) = (ring(3, 8, 1), ring(4, 7, 3));
    let mut kinds = BTreeSet::new();
    for seed in 0..16 {
        let laid = lay(&rules, m.clone(), seed);
        kinds.insert(one_kind(&laid, seed, &first));
        kinds.insert(one_kind(&laid, seed, &second));
        assert_eq!(
            set_back_pieces(&laid),
            first.len() + second.len(),
            "seed {seed}: nowhere else"
        );
    }
    both(&kinds);
}

#[test]
fn an_l_shaped_storey_takes_an_inner_corner() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    // a storey of 6 by 6 cells and over it an L: the south-east quarter of 3 by 3 set back
    let mut m = blank(10, 10);
    put(&mut m, 2..=7, 2..=7, 0..=1, |_, _| true);
    put(&mut m, 2..=7, 2..=7, 2..=3, |x, z| x < 5 || z < 5);
    let expected = [
        ([5, 5], 1, "inner"),
        ([5, 6], 1, "run"),
        ([5, 7], 1, "run"),
        ([6, 5], 1, "run"),
        ([7, 5], 1, "run"),
    ];
    let mut kinds = BTreeSet::new();
    for seed in 0..16 {
        let laid = lay(&rules, m.clone(), seed);
        kinds.insert(one_kind(&laid, seed, &expected));
        assert_eq!(
            set_back_pieces(&laid),
            expected.len(),
            "seed {seed}: nowhere else"
        );
    }
    both(&kinds);
}

/// The recipes want a two-slab wall over the set-back node, so a staircase (its steps are the
/// same blocks, one slab each) keeps its stairs and never takes a set-back piece.
#[test]
fn a_staircase_takes_no_set_back_piece() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    let mut m = blank(6, 12);
    for (k, z) in (2..=7).enumerate() {
        put(&mut m, 2..=3, z..=z, 0..=k as Level, |_, _| true);
    }
    for seed in 0..16 {
        assert_eq!(
            set_back_pieces(&lay(&rules, m.clone(), seed)),
            0,
            "seed {seed}"
        );
    }
}

/// Set-back pieces on nodes inside the square `lo..=hi` (both ways).
fn set_back_pieces_in(m: &WorldMap, lo: i32, hi: i32) -> usize {
    m.modules
        .iter()
        .filter(|p| p.module.starts_with("ledge_") || p.module.starts_with("skirt_"))
        .filter(|p| (lo..=hi).contains(&p.at[0]) && (lo..=hi).contains(&p.at[1]))
        .count()
}

/// The inner foot of a hollow upper room's wall holds a set-back's blocks with the wall over
/// it; the recipes also want the upper storey solid behind the wall, which a wall one cell thick
/// with the open air past it is not, so no kerb or pent roof is laid inside the room.
#[test]
fn a_hollow_upper_room_takes_no_set_back_piece_inside() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    let ring = |x: i32, z: i32, lo: i32, hi: i32| x == lo || x == hi || z == lo || z == hi;
    // an 8 by 8 storey with a ring of walls a cell thick on its rim, and a 10 by 10 one with
    // the same ring standing back a cell from its rim; the room's nodes are 3..=9 both ways
    let mut flush = blank(12, 12);
    put(&mut flush, 2..=9, 2..=9, 0..=1, |_, _| true);
    put(&mut flush, 2..=9, 2..=9, 2..=3, |x, z| ring(x, z, 2, 9));
    let mut back = blank(13, 13);
    put(&mut back, 1..=10, 1..=10, 0..=1, |_, _| true);
    put(&mut back, 2..=9, 2..=9, 2..=3, |x, z| ring(x, z, 2, 9));
    for seed in 0..16 {
        assert_eq!(
            set_back_pieces(&lay(&rules, flush.clone(), seed)),
            0,
            "seed {seed}: flush"
        );
        assert_eq!(
            set_back_pieces_in(&lay(&rules, back.clone(), seed), 3, 9),
            0,
            "seed {seed}: set back"
        );
    }
}
