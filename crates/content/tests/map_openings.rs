//! Doors and windows at a point on a wall face in the map file (format 6): `wall_openings`,
//! one record an opening, naming a block's face and a point on it in sixteenths of a cell. A
//! map holding them is saved as format 6, the records in order, and reads back and writes
//! again to the same bytes; a chunked map keeps each in the square of the cell it names. A map
//! without them is written exactly as before. Bad records are said.

use content::*;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap().replace("\r\n", "\n")
}

fn opening(kind: &str, x: i32, z: i32, side: &str, slab: Level, u: i32, v: i32) -> WallOpening {
    WallOpening { kind: kind.into(), at: [x, z], side: side.into(), slab, u, v, ..Default::default() }
}

fn block(x: i32, z: i32, slab: Level) -> Block {
    Block { at: [x, z], slab, style: String::new() }
}

/// A 12 x 4 field of grass at level 0, the last cell of row 2 a level up: a house of blocks
/// three cells long (1 to 3 on row 1) and two slabs high, and one block at 5, 1 with the
/// raised cell south of it.
fn house() -> (Map, Cells) {
    let m = Map {
        id: "house".into(),
        name: "House".into(),
        width: 12,
        height: 4,
        legend: [("g".to_string(), "grass".to_string())].into(),
        terrain: vec!["gggggggggggg".into(); 4],
        levels: vec!["000000000000".into(), "000000000000".into(), "000001000000".into(), "000000000000".into()],
        ..Default::default()
    };
    let mut cells = m.cells(&[]);
    cells.blocks = vec![block(1, 1, 0), block(2, 1, 0), block(3, 1, 0), block(1, 1, 1), block(2, 1, 1), block(3, 1, 1), block(5, 1, 0)];
    (m, cells)
}

/// The house with a door and two windows, as an editor holds them: out of order.
fn with_openings() -> (Map, Cells) {
    let (m, mut cells) = house();
    cells.wall_openings = vec![
        WallOpening { h: 12, ..opening("small_window", 2, 1, "n", 1, 8, 2) },
        opening("wooden_door", 2, 1, "s", 0, 10, 0),
        WallOpening { h: 12, ..opening("small_window", 1, 1, "s", 1, 8, 2) },
        WallOpening { w: 10, ..opening("small_window", 3, 1, "e", 0, 8, 4) },
    ];
    (m, cells)
}

fn project() -> Content {
    let mut c = Content::default();
    c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
    c.props.put(Prop { id: "wooden_door".into(), name: "Wooden door".into(), category: "door".into(), footprint: [1, 1], height: 2.0, ..Default::default() }, Space::Content);
    c.props.put(Prop { id: "small_window".into(), name: "Small window".into(), category: "window".into(), footprint: [1, 1], height: 1.0, sill: 1.0, ..Default::default() }, Space::Content);
    c.props.put(Prop { id: "signpost".into(), name: "Signpost".into(), category: "decoration".into(), footprint: [1, 1], height: 1.0, ..Default::default() }, Space::Content);
    c
}

/// What the check says of the map's wall openings.
fn said(m: &Map) -> Vec<String> {
    let mut c = project();
    c.maps.put(m.clone(), Space::Content);
    c.validate().into_iter().filter(|p| p.starts_with("maps/house") && p.contains("wall opening")).collect()
}

/// The house saved with `openings` (in map cells) and what the check says of it.
fn said_of(openings: Vec<WallOpening>) -> Vec<String> {
    let (m, cells) = house();
    said(&m.with_rows(&Cells { wall_openings: openings, ..cells }))
}

#[test]
fn openings_are_format_6_in_order_and_write_back_to_their_bytes() {
    let (m, cells) = with_openings();
    let saved = m.with_rows(&cells);
    assert_eq!(saved.format, OPENING_FORMAT);
    assert_eq!(MAP_FORMAT, OPENING_FORMAT, "the newest form this build reads");
    let keys: Vec<_> = saved.wall_openings.iter().map(|o| (o.at, o.slab, o.side.as_str())).collect();
    assert_eq!(keys, vec![([1, 1], 1, "s"), ([2, 1], 0, "s"), ([2, 1], 1, "n"), ([3, 1], 0, "e")], "row by row, then slab and side");
    let text = to_text(&saved);
    assert!(text.contains("\"wall_openings\": ["), "{text}");
    assert!(text.contains("\"kind\": \"wooden_door\""), "{text}");
    // a size is written only where it isn't the kind's
    assert_eq!((text.matches("\"w\":").count(), text.matches("\"h\":").count()), (1, 2), "{text}");
    let back: Map = serde_json::from_str(&text).unwrap();
    assert_eq!(back, saved);
    assert_eq!(to_text(&back.with_rows(&back.cells(&[]))), text, "read and written again: the same bytes");
    assert!(said(&saved).is_empty(), "{:?}", said(&saved));
    // the blocks without them: format 4, and no trace of the list
    let bare = m.with_rows(&Cells { wall_openings: vec![], ..cells });
    assert_eq!(bare.format, WFC_FORMAT);
    assert!(!to_text(&bare).contains("wall_openings"));
}

#[test]
fn maps_without_openings_read_and_write_back_byte_for_byte() {
    // the old fixtures, rows and chunks, and the committed sample of format 4
    let maps = root().join("tests/fixtures/maps");
    for p in [maps.join("hillside.json"), root().join("../../content/data/maps/module_kit.json")] {
        let was = text(&p);
        let m: Map = serde_json::from_str(&was).unwrap();
        let cells = m.cells(&[]);
        assert!(cells.wall_openings.is_empty());
        assert!(m.format < OPENING_FORMAT, "{}", p.display());
        assert_eq!(to_text(&m.with_rows(&cells)), was, "{}: its rows from its cells", p.display());
    }
    let was = text(&maps.join("ridge.json"));
    let m: Map = serde_json::from_str(&was).unwrap();
    let files: Vec<String> = ["0_0.json", "1_0.json"].iter().map(|n| text(&maps.join("ridge").join(n))).collect();
    let chunks: Vec<Chunk> = files.iter().map(|t| serde_json::from_str(t).unwrap()).collect();
    let (header, again) = m.with_chunks(&m.cells(&chunks));
    assert_eq!(to_text(&header), was, "its header from its cells");
    assert_eq!(again.iter().map(to_text).collect::<Vec<_>>(), files, "its chunk files from its cells");
}

#[test]
fn a_chunked_map_keeps_each_opening_in_the_square_of_its_cell() {
    let (m, mut cells) = with_openings();
    cells.blocks.extend([block(9, 1, 0), block(10, 1, 0)]);
    cells.wall_openings.push(WallOpening { w: 24, ..opening("small_window", 9, 1, "s", 0, 16, 4) });
    let m = Map { chunk: 8, ..m };
    let (header, chunks) = m.with_chunks(&cells);
    assert_eq!(header.format, OPENING_FORMAT);
    assert!(header.wall_openings.is_empty(), "the header keeps none");
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].wall_openings.len(), 4);
    assert_eq!(chunks[1].wall_openings, vec![WallOpening { w: 24, ..opening("small_window", 1, 1, "s", 0, 16, 4) }], "`at` within its square");
    let back = m.cells(&chunks);
    assert_eq!(back.wall_openings, cells.sorted_openings(), "read back in map cells, in order");
    let texts: Vec<String> = chunks.iter().map(to_text).collect();
    let read: Vec<Chunk> = texts.iter().map(|t| serde_json::from_str(t).unwrap()).collect();
    let (_, again) = header.with_chunks(&header.cells(&read));
    assert_eq!(again.iter().map(to_text).collect::<Vec<_>>(), texts, "the same bytes again");
    // rows and chunks hold the same
    assert_eq!(header.with_rows(&back).wall_openings, m.with_rows(&cells).wall_openings);

    // one outside its square is dropped, and the check says so
    let stray = Chunk { wall_openings: vec![opening("small_window", 8, 1, "s", 0, 8, 4)], ..chunks[0].clone() };
    assert_eq!(m.cells(&[stray.clone(), chunks[1].clone()]).wall_openings.len(), 1);
    let lines = check_chunk(&header, &stray, (0, 0), &Settings::default());
    assert!(lines.iter().any(|p| p.contains("the wall opening at 8, 1 is outside its square of 8 cells")), "{lines:?}");
    // a chunked header with its own list is said
    let mut c = project();
    c.maps.put(Map { wall_openings: vec![opening("small_window", 2, 1, "s", 0, 8, 4)], ..header.clone() }, Space::Content);
    assert!(c.validate().iter().any(|p| p.contains("chunked, so its wall openings go in the chunk files")));
}

#[test]
fn the_point_runs_from_the_left_end_of_the_face_seen_from_outside() {
    let at = |side: &str, u: i32| opening("wooden_door", 2, 1, side, 0, u, 0);
    // a quarter cell from the left end, a cell wide: half on the face, half on the next one
    // to the left as seen from outside
    assert_eq!(at("s", 4).faces((16, 16)), vec![([1, 1], 0), ([2, 1], 0)], "south: left is west");
    assert_eq!(at("n", 4).faces((16, 16)), vec![([2, 1], 0), ([3, 1], 0)], "north: left is east");
    assert_eq!(at("e", 4).faces((16, 16)), vec![([2, 1], 0), ([2, 2], 0)], "east: left is south");
    assert_eq!(at("w", 4).faces((16, 16)), vec![([2, 0], 0), ([2, 1], 0)], "west: left is north");
    // in the middle and narrower than the face: only its own; two slabs high: the one above too
    assert_eq!(at("s", 8).faces((8, 16)), vec![([2, 1], 0)]);
    assert_eq!(at("s", 8).faces((8, 32)), vec![([2, 1], 0), ([2, 1], 1)]);
    // the line it stands on and its spans: 32nds along, sixteenths up
    assert_eq!(at("s", 8).span((8, 24)), Some((2, [72, 88], [0, 24])));
    assert_eq!(opening("x", 0, 0, "up", 0, 8, 0).span((8, 8)), None);
    // its size: its own, else its kind's
    let c = project();
    // (a cell wide less a tenth of a cell at each end, as the old buildings' holes)
    assert_eq!(at("s", 8).size(c.props.get("wooden_door")), (13, 32));
    assert_eq!(WallOpening { w: 12, ..at("s", 8) }.size(c.props.get("wooden_door")), (12, 32));
    assert_eq!(at("s", 8).size(None), (0, 0));
}

#[test]
fn bad_openings_are_said() {
    let one = |o: WallOpening| said_of(vec![o]);
    let has = |lines: &[String], what: &str| assert!(lines.iter().any(|p| p.contains(what)), "{what:?} not in {lines:?}");

    has(&one(opening("trapdoor", 2, 1, "s", 0, 8, 0)), "no such prop");
    has(&one(opening("signpost", 2, 1, "s", 0, 8, 0)), "the prop is a \"decoration\", not a door or a window");
    has(&one(opening("small_window", 2, 1, "up", 0, 8, 0)), "no such side (n, e, s or w)");
    has(&one(opening("small_window", 2, 1, "s", 0, 8, -2)), "v -2: its bottom is under the slab's floor");
    has(&one(WallOpening { w: 2000, ..opening("small_window", 2, 1, "s", 0, 8, 0) }), "at most 64 cells each way");
    // a face with no block, one with a block in front (the house's own inside) and one with the
    // raised ground in front
    has(&one(opening("small_window", 2, 2, "s", 0, 8, 4)), "its face: no block there");
    has(&one(opening("small_window", 2, 1, "e", 0, 8, 4)), "its face: a block in front of it");
    has(&one(opening("small_window", 5, 1, "s", 0, 8, 4)), "its face: the ground in front of it");
    // a box past the end of the run, and one past the storey's top
    has(&one(opening("small_window", 3, 1, "s", 0, 14, 4)), "its box leaves the wall at 4, 1 slab 0: no block there");
    has(&one(opening("wooden_door", 2, 1, "s", 1, 8, 0)), "its box leaves the wall at 2, 1 slab 2: no block there");
    // two on one wall, from neighbouring cells: the second overlaps the first
    let lines = said_of(vec![opening("small_window", 1, 1, "s", 0, 14, 4), opening("small_window", 2, 1, "s", 0, 4, 8)]);
    has(&lines, "it overlaps the \"small_window\" at 1, 1 slab 0 side \"s\" u 14");
    // side by side, and on the two faces of one wall, they don't
    assert!(said_of(vec![opening("small_window", 1, 1, "s", 0, 8, 4), opening("small_window", 2, 1, "s", 0, 8, 4)]).is_empty());
    assert!(said_of(vec![opening("small_window", 2, 1, "s", 0, 8, 4), opening("small_window", 2, 1, "n", 0, 8, 4)]).is_empty());

    // a file written by hand: an older format, out of order, off the map
    let (m, cells) = with_openings();
    let saved = m.with_rows(&cells);
    has(&said(&Map { format: CURVE_FORMAT, ..saved.clone() }), "it has wall openings, so its format is 6");
    let mut shuffled = saved.clone();
    shuffled.wall_openings.reverse();
    has(&said(&shuffled), "the wall openings aren't in order");
    let mut off = saved.clone();
    off.wall_openings.push(opening("small_window", 12, 1, "s", 0, 8, 4));
    has(&said(&off), "the wall opening at 12, 1 is off the map");
}
