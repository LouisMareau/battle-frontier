//! The sample map of storeys whose footprint changes (`content/data/maps/setbacks_jetties.json`):
//! a tower narrowing over three storeys (two set-back rings, `ledge_*` or `skirt_*`), a jetty
//! along a front, a jetty round a corner and an L-shaped jetty's inner corner (`jetty_*`), every
//! node laid by the sample kit through the recipes, whatever the seed. The file is the map as its
//! header's seed lays it (SETBACKS_JETTIES_WRITE=1 writes it).

use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use content::{Block, Content, Level, ModuleLayer, Wfc};
use world::volume::window::{relay, Rules, LAYER};
use world::WorldMap;

const ID: &str = "setbacks_jetties";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn content() -> Content {
    content::disk::load(&root())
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

/// The map's blocks, a case on each quarter of the field.
fn blocks() -> WorldMap {
    let mut m = WorldMap::new(ID, "Set-backs and jetties", 24, 24, "grass");
    m.level.fill(0);
    // a tower narrowing over three storeys of two slabs: 7, 5 and 3 cells square
    put(&mut m, 2..=8, 2..=8, 0..=1, |_, _| true);
    put(&mut m, 3..=7, 3..=7, 2..=3, |_, _| true);
    put(&mut m, 4..=6, 4..=6, 4..=5, |_, _| true);
    // a jetty along a front: a storey of 8 by 4 and over it one of 8 by 5, a cell out north
    put(&mut m, 13..=20, 4..=7, 0..=1, |_, _| true);
    put(&mut m, 13..=20, 3..=7, 2..=3, |_, _| true);
    // a jetty round a corner: 6 by 6 and over it 7 by 7, a cell out north and west
    put(&mut m, 3..=8, 15..=20, 0..=1, |_, _| true);
    put(&mut m, 2..=8, 14..=20, 2..=3, |_, _| true);
    // an L-shaped jetty: an L of 7 by 7 (its north-west 3 by 3 cut away) and over it an L a
    // cell out into the notch, both ways
    put(&mut m, 14..=20, 14..=20, 0..=1, |x, z| x >= 17 || z >= 17);
    put(&mut m, 14..=20, 14..=20, 2..=3, |x, z| x >= 16 || z >= 16);
    m.blocks.sort_by_key(Block::key);
    m
}

/// The map laid from its blocks alone, from `seed`; every node of the blocks has a piece.
fn laid(rules: &Rules, seed: u32) -> WorldMap {
    let mut m = blocks();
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
    let at: BTreeSet<([i32; 2], Level)> = m.modules.iter().map(|p| (p.at, p.slab)).collect();
    assert_eq!(at, nodes, "seed {seed}: every node laid, once");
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
        .find(|p| p.layer == ModuleLayer::Volume && p.at == at && p.slab == slab)
        .map(|p| p.module.as_str())
        .unwrap_or("")
}

fn count(m: &WorldMap, prefixes: &[&str]) -> usize {
    m.modules
        .iter()
        .filter(|p| prefixes.iter().any(|f| p.module.starts_with(f)))
        .count()
}

/// The tower's set-back rings: the foot of each upper storey's walls, `corner` at its corners.
fn rings() -> Vec<Vec<([i32; 2], Level, &'static str)>> {
    let ring = |lo: i32, hi: i32, slab: Level| {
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
    vec![ring(3, 8, 1), ring(4, 7, 3)]
}

/// The jetties' pieces, slab 1: the front, the corner and the L.
fn jetties() -> Vec<([i32; 2], &'static str)> {
    let mut out = vec![];
    for x in 14..=20 {
        out.push(([x, 4], "jetty_back_run"));
        out.push(([x, 3], "jetty_under_run"));
    }
    out.push(([3, 15], "jetty_back_corner"));
    out.push(([2, 14], "jetty_under_corner"));
    for k in 4..=8 {
        out.push(([k, 15], "jetty_back_run"));
        out.push(([3, k + 12], "jetty_back_run"));
    }
    for k in 3..=8 {
        out.push(([k, 14], "jetty_under_run"));
        out.push(([2, k + 12], "jetty_under_run"));
    }
    out.extend([
        ([17, 17], "jetty_back_inner"),
        ([16, 16], "jetty_under_inner"),
        ([17, 16], "jetty_back_run"),
        ([16, 17], "jetty_back_run"),
        ([17, 15], "jetty_back_run"),
        ([15, 17], "jetty_back_run"),
        ([16, 15], "jetty_under_run"),
        ([15, 16], "jetty_under_run"),
    ]);
    out
}

/// Each case laid as it should be: each ring one kind all round, every jetty piece in its place,
/// and none of them anywhere else.
fn cases(m: &WorldMap, seed: u32) -> BTreeSet<&'static str> {
    let mut kinds = BTreeSet::new();
    for ring in rings() {
        let kind = if piece(m, ring[0].0, ring[0].1).starts_with("ledge_") {
            "ledge"
        } else {
            "skirt"
        };
        for &(at, slab, shape) in &ring {
            assert_eq!(
                piece(m, at, slab),
                format!("{kind}_{shape}"),
                "seed {seed}: node {at:?} slab {slab}"
            );
        }
        kinds.insert(kind);
    }
    for (at, module) in jetties() {
        assert_eq!(piece(m, at, 1), module, "seed {seed}: node {at:?}");
    }
    assert_eq!(
        count(m, &["ledge_", "skirt_"]),
        32,
        "seed {seed}: set-back pieces nowhere else"
    );
    assert_eq!(
        count(m, &["jetty_"]),
        jetties().len(),
        "seed {seed}: jetty pieces nowhere else"
    );
    kinds
}

#[test]
fn the_sample_map_lays_each_case_whatever_the_seed() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    let mut kinds = BTreeSet::new();
    for seed in 0..8 {
        kinds.extend(cases(&laid(&rules, seed), seed));
    }
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        ["ledge", "skirt"],
        "both kinds over the seeds"
    );
}

#[test]
fn the_sample_map_file_is_the_map_as_laid() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    let path = root().join(format!("content/data/maps/{ID}.json"));
    let text = content::to_text(&laid(&rules, 0).to_record());
    if std::env::var_os("SETBACKS_JETTIES_WRITE").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n"),
        text,
        "the map as laid (SETBACKS_JETTIES_WRITE=1 writes it)"
    );
    let committed = WorldMap::from_record(content.maps.get(ID).expect("the sample map"));
    cases(&committed, committed.wfc[LAYER].seed);
}
