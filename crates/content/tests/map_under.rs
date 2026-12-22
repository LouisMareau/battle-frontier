//! The ground under strokes in the map file (format 5): `under`, one record a cell a path or
//! river covers, with what was there before it. A map holding it is saved as format 5, the
//! records in order, and reads back and writes again to the same bytes; a chunked map keeps
//! each in its square. Without it a map with strokes is still format 4. Bad records are said.

use content::*;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps")
}

/// The row map (6 x 4).
fn hillside() -> Map {
    let was = std::fs::read_to_string(fixtures().join("hillside.json")).unwrap();
    serde_json::from_str(&was).unwrap()
}

fn under(x: i32, z: i32, terrain: &str, level: Level, voids: &[[Level; 2]]) -> Under {
    Under { at: [x, z], terrain: terrain.into(), level, voids: voids.to_vec() }
}

fn path(points: &[[i32; 2]]) -> Stroke {
    Stroke { style: "path".into(), points: points.to_vec(), ..Default::default() }
}

/// The hillside with a path along its bottom row and the ground under it, as an editor holds
/// them: out of order.
fn with_under() -> (Map, Cells) {
    let m = Map { wfc: [("stroke".to_string(), Wfc { seed: 7, v: WFC_VERSION })].into(), ..hillside() };
    let mut cells = m.cells(&[]);
    cells.strokes = vec![path(&[[1, 7], [9, 7]])];
    cells.under = vec![under(4, 3, "grass", 0, &[]), under(0, 3, "grass", 0, &[]), under(2, 3, "grass", 0, &[]), under(1, 3, "grass", 0, &[]), under(3, 3, "grass", 0, &[])];
    (m, cells)
}

fn project() -> Content {
    let mut c = Content::default();
    for (t, walk) in [("grass", "walk"), ("stones", "walk"), ("dirt", "walk"), ("water", "water")] {
        c.terrains.put(Terrain { id: t.into(), pattern: t.into(), walk: walk.into(), ..Default::default() }, Space::Content);
    }
    c.props.put(Prop { id: "signpost".into(), name: "Signpost".into(), footprint: [1, 1], ..Default::default() }, Space::Content);
    c
}

fn said(c: &Content, m: &Map) -> Vec<String> {
    let mut c = c.clone();
    c.maps.put(m.clone(), Space::Content);
    c.validate().into_iter().filter(|p| p.starts_with("maps/hillside")).collect()
}

#[test]
fn ground_under_strokes_is_format_5_in_order_and_writes_back_to_its_bytes() {
    let (m, cells) = with_under();
    let saved = m.with_rows(&cells);
    assert_eq!(saved.format, CURVE_FORMAT);
    let keys: Vec<(i32, i32)> = saved.under.iter().map(Under::key).collect();
    assert_eq!(keys, vec![(3, 0), (3, 1), (3, 2), (3, 3), (3, 4)]);
    let text = to_text(&saved);
    assert!(text.contains("\"under\": ["), "{text}");
    // voids are left out when there are none
    assert!(!text.contains("\"voids\""), "{text}");
    let back: Map = serde_json::from_str(&text).unwrap();
    assert_eq!(to_text(&back.with_rows(&back.cells(&[]))), text, "read and written again: the same bytes");
    assert!(said(&project(), &saved).is_empty(), "{:?}", said(&project(), &saved));
    // the strokes without it: format 4, as before
    let bare = m.with_rows(&Cells { under: vec![], ..cells.clone() });
    assert_eq!(bare.format, WFC_FORMAT);
    assert!(!to_text(&bare).contains("under"));
}

#[test]
fn a_chunked_map_keeps_its_ground_under_strokes_in_the_squares() {
    let (m, mut cells) = with_under();
    cells.under[0].voids = vec![[-2, -1]];
    let chunked = Map { chunk: 4, ..m.clone() };
    let (header, chunks) = chunked.with_chunks(&cells);
    assert_eq!(header.format, CURVE_FORMAT);
    assert!(header.under.is_empty());
    let squares: Vec<(Vec<i32>, Vec<[i32; 2]>)> = chunks.iter().map(|c| (c.chunk.to_vec(), c.under.iter().map(|u| u.at).collect())).collect();
    assert_eq!(squares, vec![(vec![0, 0], vec![[0, 3], [1, 3], [2, 3], [3, 3]]), (vec![1, 0], vec![[0, 3]])]);
    let back = header.cells(&chunks);
    assert_eq!(back.under, cells.sorted_under(), "read back in map cells");
    // one outside its square is dropped
    let stray = Chunk { under: vec![under(4, 0, "grass", 0, &[])], ..chunks[0].clone() };
    assert!(header.cells(&[stray]).under.is_empty());
}

#[test]
fn bad_ground_under_strokes_is_said() {
    let (m, cells) = with_under();
    let good = m.with_rows(&cells);
    let c = project();
    type Edit = Box<dyn Fn(&mut Map)>;
    let cases: Vec<(&str, Edit)> = vec![
        ("it has ground under strokes, so its format is 5", Box::new(|m| m.format = WFC_FORMAT)),
        ("under: the cell 0, 3: terrain \"mud\", no such terrain", Box::new(|m| m.under[0].terrain = "mud".into())),
        ("under: the cell 0, 3: level 61: within levels -20 to 60", Box::new(|m| m.under[0].level = 61)),
        ("under: the cell 0, 3: the void 1 to 1", Box::new(|m| m.under[0].voids = vec![[1, 1]])),
        ("under: the cell 0, 3: the void -2 to 0", Box::new(|m| m.under[0].voids = vec![[-2, 0]])),
        ("under: the cell 0, 3: the void -3 to -2", Box::new(|m| m.under[0].voids = vec![[-5, -3], [-3, -2]])),
        ("under: the cell 0, 3 is out of order", Box::new(|m| m.under.swap(0, 1))),
        ("under: the cell 1, 3 is there twice", Box::new(|m| m.under[0].at = [1, 3])),
        ("under: the cell 6, 3 is off the map", Box::new(|m| m.under[4].at = [6, 3])),
        ("under: ground kept for strokes, but no path or river stroke on the map", Box::new(|m| m.strokes[0].style = "wall".into())),
    ];
    for (word, edit) in &cases {
        let mut bad = good.clone();
        edit(&mut bad);
        let p = said(&c, &bad);
        assert!(p.iter().any(|p| p.starts_with(&format!("maps/hillside: {word}"))), "{word}:\n{p:#?}");
    }
    // a chunked map's go in the chunk files
    let chunked = Map { chunk: 8, terrains: vec!["grass".into()], legend: Default::default(), terrain: vec![], levels: vec![], strokes: vec![], ..good.clone() };
    assert!(said(&c, &chunked).contains(&"maps/hillside: chunked, so its ground under strokes goes in the chunk files: remove it".to_string()));
}
