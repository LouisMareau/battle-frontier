//! The sample kit's test map (`content/data/maps/module_kit.json`): a two-step block of stone,
//! wall modules round its foot, plain pillars round its top, air about it. Every module it lays
//! fills exactly the map's blocks round its node, every two laid neighbours mate (shapes and
//! tags), and it lays each of the kit's modules at least once, so it shows each beside modules
//! it fits with.

use std::collections::BTreeMap;
use std::path::Path;

use content::socket::{Dir, Tuple};
use content::*;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

#[test]
fn the_kit_map_lays_every_module_beside_ones_it_fits() {
    let content = disk::load(root());
    let m = content.maps.get("module_kit").expect("the kit's test map");
    assert_eq!(m.format, WFC_FORMAT);
    let problems: Vec<String> = content
        .validate()
        .into_iter()
        .filter(|p| p.starts_with("maps/module_kit") || p.starts_with("modules"))
        .collect();
    assert!(problems.is_empty(), "{problems:?}");
    let cells = m.cells(&[]);
    let filled = |x: i32, z: i32, slab: Level| {
        cells
            .blocks
            .iter()
            .any(|b| b.at == [x, z] && b.slab == slab)
    };
    // each laid module as its tuple, by node
    let mut laid: BTreeMap<(i32, i32, Level), Tuple> = BTreeMap::new();
    for p in &cells.modules {
        let module = content
            .modules
            .get(&p.module)
            .unwrap_or_else(|| panic!("{}: no such module", p.module));
        let t = Tuple::of(module).unwrap().variant(p.turn, p.flip);
        // what it fills is what the map's blocks fill round its node
        let [x, z] = p.at;
        let mut code = 0u8;
        for (s, slab) in [p.slab, p.slab + 1].into_iter().enumerate() {
            for (place, (cx, cz)) in [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)]
                .into_iter()
                .enumerate()
            {
                if filled(cx, cz, slab) {
                    code |= 1 << (s * 4 + place);
                }
            }
        }
        assert_eq!(
            t.occupancy, code,
            "{} at {:?} slab {}: its blocks",
            p.module, p.at, p.slab
        );
        laid.insert((x, z, p.slab), t);
    }
    // every two neighbours mate, east, south and up
    let mut pairs = 0;
    for (&(x, z, slab), t) in &laid {
        for (dir, at) in [
            (Dir::East, (x + 1, z, slab)),
            (Dir::South, (x, z + 1, slab)),
            (Dir::Up, (x, z, slab + 1)),
        ] {
            if let Some(other) = laid.get(&at) {
                assert!(
                    t.mates(dir, other),
                    "{:?} slab {slab} and its neighbour {dir:?}",
                    [x, z]
                );
                pairs += 1;
            }
        }
    }
    assert!(pairs > 200, "{pairs} pairs");
    // every module of the sample kit is laid (the starter house kit beside it has its own map,
    // `block_house`)
    let mut used: Vec<&str> = cells.modules.iter().map(|p| p.module.as_str()).collect();
    used.sort();
    used.dedup();
    let sample = [
        "air",
        "ground_corner",
        "ground_flat",
        "ground_run",
        "pillar_corner",
        "pillar_run",
        "solid",
        "wall_outer_corner",
        "wall_run",
    ];
    assert_eq!(used, sample);
    assert!(sample.iter().all(|id| content.modules.get(id).is_some()));
}
