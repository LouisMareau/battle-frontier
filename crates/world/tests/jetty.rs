//! The jetty pieces, as data (`content/data/modules/jetty_*.json` and the recipes `jetty`,
//! `jetty_corner`, `jetty_inner`): where an upper storey two slabs high stands out a cell over
//! the one under it, the node at the lower wall's top takes a `jetty_back_*` (its soffit and
//! the consoles against the wall) and the node at the upper wall's foot over air a
//! `jetty_under_*` (the rim: soffit, bressumer, brackets), a run along a front, a corner round
//! an outer corner and an inner piece in an L's notch. Laid through the volume layer's own rules
//! (`Rules::new`), whatever the seed, with every node of the blocks laid; anywhere else (a wall's
//! foot on the ground, an overhang two cells deep or one slab thick) the plain pieces stay.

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
    let mut m = WorldMap::new("jetty_test", "Jetties", w, h, "grass");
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

fn jetty_pieces(m: &WorldMap) -> usize {
    m.modules
        .iter()
        .filter(|p| p.module.starts_with("jetty_"))
        .count()
}

/// Over 16 seeds, the nodes given (a node, slab 1, and its piece) take those pieces, and no
/// other node takes a jetty piece.
fn lays(m: &WorldMap, expected: &[([i32; 2], &str)]) {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    for seed in 0..16 {
        let laid = lay(&rules, m.clone(), seed);
        for &(at, module) in expected {
            assert_eq!(piece(&laid, at, 1), module, "seed {seed}: node {at:?}");
        }
        assert_eq!(
            jetty_pieces(&laid),
            expected.len(),
            "seed {seed}: nowhere else"
        );
    }
}

#[test]
fn a_jetty_along_a_front_is_one_piece_all_along() {
    // a storey of 8 by 4 cells, two slabs high, and over it one of 8 by 5: a cell out north
    let mut m = blank(13, 10);
    put(&mut m, 2..=9, 3..=6, 0..=1, |_, _| true);
    put(&mut m, 2..=9, 2..=6, 2..=3, |_, _| true);
    // the lower wall's top along the front, and the upper wall's foot a cell out over air; at
    // either end, where the upper storey's side walls stand flush, the plain pieces
    let mut expected = vec![];
    for x in 3..=9 {
        expected.push(([x, 3], "jetty_back_run"));
        expected.push(([x, 2], "jetty_under_run"));
    }
    lays(&m, &expected);
}

#[test]
fn a_jetty_round_a_corner_turns_it() {
    // a storey of 6 by 6 cells and over it one of 7 by 7: a cell out north and west
    let mut m = blank(12, 12);
    put(&mut m, 3..=8, 3..=8, 0..=1, |_, _| true);
    put(&mut m, 2..=8, 2..=8, 2..=3, |_, _| true);
    let mut expected = vec![
        ([3, 3], "jetty_back_corner"),
        ([2, 2], "jetty_under_corner"),
    ];
    for k in 4..=8 {
        expected.push(([k, 3], "jetty_back_run"));
        expected.push(([3, k], "jetty_back_run"));
    }
    for k in 3..=8 {
        expected.push(([k, 2], "jetty_under_run"));
        expected.push(([2, k], "jetty_under_run"));
    }
    lays(&m, &expected);
}

#[test]
fn an_l_shaped_jetty_takes_an_inner_corner() {
    // an L of 7 by 7 cells (its north-west 3 by 3 cut away) and over it an L a cell out into
    // the notch, both ways
    let mut m = blank(11, 11);
    put(&mut m, 2..=8, 2..=8, 0..=1, |x, z| x >= 5 || z >= 5);
    put(&mut m, 2..=8, 2..=8, 2..=3, |x, z| x >= 4 || z >= 4);
    lays(
        &m,
        &[
            ([5, 5], "jetty_back_inner"),
            ([4, 4], "jetty_under_inner"),
            ([5, 4], "jetty_back_run"),
            ([4, 5], "jetty_back_run"),
            ([5, 3], "jetty_back_run"),
            ([3, 5], "jetty_back_run"),
            ([4, 3], "jetty_under_run"),
            ([3, 4], "jetty_under_run"),
        ],
    );
}

/// The recipes want a jetty one cell deep under a wall two slabs high: an overhang two cells
/// deep, or one slab thick, keeps the plain pieces, every node laid.
#[test]
fn other_overhangs_keep_the_plain_pieces() {
    let mut deep = blank(13, 11);
    put(&mut deep, 2..=9, 4..=7, 0..=1, |_, _| true);
    put(&mut deep, 2..=9, 2..=7, 2..=3, |_, _| true);
    let mut thin = blank(13, 10);
    put(&mut thin, 2..=9, 3..=6, 0..=1, |_, _| true);
    put(&mut thin, 2..=9, 2..=6, 2..=2, |_, _| true);
    lays(&deep, &[]);
    lays(&thin, &[]);
}

/// Jetty pieces on nodes inside the square `lo..=hi` (both ways).
fn jetty_pieces_in(m: &WorldMap, lo: i32, hi: i32) -> usize {
    m.modules
        .iter()
        .filter(|p| p.module.starts_with("jetty_"))
        .filter(|p| (lo..=hi).contains(&p.at[0]) && (lo..=hi).contains(&p.at[1]))
        .count()
}

/// A hollow upper room standing a cell out over the storey under it: inside, its walls stand on
/// the solid floor (no rim over air), so no jetty piece is laid there. With walls two cells
/// thick the upper storey is solid over the lower wall's top, and the outside gets its jetty.
#[test]
fn a_hollow_upper_room_takes_no_jetty_piece_inside() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    let ring = |x: i32, z: i32, lo: i32, hi: i32, t: i32| {
        x < lo + t || x > hi - t || z < lo + t || z > hi - t
    };
    // walls a cell thick round a room whose nodes are 3..=9, over a 6 by 6 storey
    let mut thin = blank(12, 12);
    put(&mut thin, 3..=8, 3..=8, 0..=1, |_, _| true);
    put(&mut thin, 2..=9, 2..=9, 2..=3, |x, z| ring(x, z, 2, 9, 1));
    // walls two cells thick round a room whose nodes are 4..=10, over an 8 by 8 storey
    let mut thick = blank(14, 14);
    put(&mut thick, 3..=10, 3..=10, 0..=1, |_, _| true);
    put(&mut thick, 2..=11, 2..=11, 2..=3, |x, z| {
        ring(x, z, 2, 11, 2)
    });
    for seed in 0..16 {
        assert_eq!(
            jetty_pieces_in(&lay(&rules, thin.clone(), seed), 3, 9),
            0,
            "seed {seed}: thin walls"
        );
        let laid = lay(&rules, thick.clone(), seed);
        assert_eq!(jetty_pieces_in(&laid, 4, 10), 0, "seed {seed}: thick walls");
        assert!(
            jetty_pieces(&laid) > 0,
            "seed {seed}: thick walls, the jetty outside"
        );
    }
}
