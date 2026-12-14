//! The auto-detail layer's railing slots on the railings golden's own inputs (every committed
//! map and the railed fixture maps): its hole edges are `bake::railed_edges` edge for edge, and the
//! vertices of each group are `railings::junctions` point for point, so the port of railings
//! onto the layer starts from the same graph.

use std::path::Path;

use content::{Content, Map, Space};
use world::auto_detail::{self, SlotKind};
use world::{bake, railings, WorldMap};

fn content() -> Content {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut content = Content::default();
    for (path, value) in content::disk::read_space(&root.join(Space::Content.dir())).unwrap() {
        content.add(Space::Content, &path, value).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    content.sort();
    content
}

/// The railed fixture maps under `tests/fixtures/maps`, so the test never rests on a committed
/// map keeping a railed building.
const FIXTURES: [&str; 2] = ["railed_gallery", "railed_house"];

/// The committed maps and the fixture maps, as the editor decodes them.
fn maps(content: &Content) -> Vec<WorldMap> {
    let mut out: Vec<WorldMap> = content.maps.iter().map(WorldMap::from_record).collect();
    for id in FIXTURES {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/maps/{id}.json"));
        let map: Map = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        out.push(WorldMap::from_record(&map));
    }
    out
}

#[test]
fn hole_slots_are_the_railed_edges_and_their_junctions() {
    let content = content();
    let mut railed: Vec<String> = Vec::new();
    for map in maps(&content) {
        let edges = auto_detail::hole_edges(&map, &content);
        let at_wall = |source: &str, p: (i32, i32)| {
            let id = source.strip_prefix("hole:").unwrap().rsplit_once(':').unwrap().0;
            let b = map.buildings.iter().find(|b| b.id == id).unwrap();
            bake::at_wall(b, (p.0 - b.at[0], p.1 - b.at[1]))
        };
        let points = auto_detail::vertices(&edges, &at_wall);
        for b in &map.buildings {
            for f in 0..b.floors.len() {
                let cells = bake::floor_cells(b, f, &content);
                let want = bake::railed_edges(b, f, &cells.open, &cells.wells);
                let source = format!("hole:{}:{f}", b.id);
                let shift = |p: (i32, i32)| (p.0 + b.at[0], p.1 + b.at[1]);
                let slab = b.level as i32 + f as i32 * content::FLOOR_LEVELS as i32;
                for (style, mine) in railings::by_style(&want) {
                    railed.push(map.id.clone());
                    let spans: Vec<railings::Span> = railings::spans(&mine).into_iter().map(|(a, c)| (shift(a), shift(c))).collect();
                    let got: Vec<railings::Span> = edges.iter().filter(|e| e.source == source && e.style == style).map(|e| auto_detail::ends(e.at)).collect();
                    let mut sorted = got.clone();
                    sorted.sort();
                    assert_eq!(sorted, spans, "{}/{}/floor {}: {style}'s edges", map.id, b.id, f + 1);
                    assert!(edges.iter().filter(|e| e.source == source).all(|e| e.kind == SlotKind::Edge && e.slab == slab && e.tags == ["hole_edge"]));
                    let kinds = railings::junctions(&railings::spans(&mine), &|p| bake::at_wall(b, p));
                    let want: Vec<((i32, i32), String)> = kinds.into_iter().map(|(p, k)| (shift(p), k.to_string())).collect();
                    let mut got: Vec<((i32, i32), String)> = points.iter().filter(|v| v.source == source && v.style == style).map(|v| ((v.at[0] / 2, v.at[1] / 2), v.tags.join("+"))).collect();
                    got.sort();
                    assert_eq!(got, want, "{}/{}/floor {}: {style}'s points", map.id, b.id, f + 1);
                }
                if want.is_empty() {
                    assert!(edges.iter().all(|e| e.source != source), "{}/{}/floor {}: no railed edge, no slot", map.id, b.id, f + 1);
                }
            }
        }
    }
    // every fixture has railed floors of its own, whatever the committed maps hold
    for id in FIXTURES {
        assert!(railed.iter().any(|m| m == id), "the fixture map {id} has no railed floor: railed {railed:?}");
    }
}
