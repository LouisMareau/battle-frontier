//! The map file's forms: maps saved before voids existed (the fixtures under
//! `tests/fixtures/maps`, rows and chunks) read and write back to the very same bytes; a dug
//! map is saved as format 2 with its voids, and goes back to the old form once filled; a map
//! with a building's railings laid is format 3, and goes back once it has none; a later format
//! is refused; bad voids and buildings not laid yet are said.

use content::*;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps")
}

fn text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap().replace("\r\n", "\n")
}

/// The row map and its text.
fn hillside() -> (Map, String) {
    let was = text(&fixtures().join("hillside.json"));
    (serde_json::from_str(&was).unwrap(), was)
}

/// The chunked map, its text, and its chunk files with their texts (by name).
fn ridge() -> (Map, String, Vec<Chunk>, Vec<(String, String)>) {
    let was = text(&fixtures().join("ridge.json"));
    let mut files: Vec<(String, String)> = ["0_0.json", "1_0.json"].iter().map(|n| (n.to_string(), text(&fixtures().join("ridge").join(n)))).collect();
    files.sort();
    let chunks = files.iter().map(|(_, t)| serde_json::from_str(t).unwrap()).collect();
    (serde_json::from_str(&was).unwrap(), was, chunks, files)
}

fn chunk_files(chunks: &[Chunk]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = chunks.iter().map(|c| (format!("{}_{}.json", c.chunk[0], c.chunk[1]), to_text(c))).collect();
    out.sort();
    out
}

fn void(x: i32, z: i32, from: Level, to: Level) -> Void {
    Void { at: [x, z], from, to }
}

#[test]
fn old_maps_read_and_write_back_byte_for_byte() {
    let (m, was) = hillside();
    assert_eq!((m.format, m.voids.len()), (0, 0));
    assert_eq!(to_text(&m), was, "read and written as it is");
    let cells = m.cells(&[]);
    assert!(cells.voids.is_empty());
    assert_eq!(to_text(&m.with_rows(&cells)), was, "its rows from its cells");

    let (m, was, chunks, files) = ridge();
    let cells = m.cells(&chunks);
    assert!(cells.voids.is_empty());
    let (header, again) = m.with_chunks(&cells);
    assert_eq!(to_text(&header), was, "its header from its cells");
    assert_eq!(chunk_files(&again), files, "its chunk files from its cells");
}

#[test]
fn a_dug_row_map_is_format_2_and_goes_back_once_filled() {
    let (m, was) = hillside();
    let mut cells = m.cells(&[]);
    // a tunnel under the stones (levels 1 to 3 of two cells at 4), a cavern of two voids
    // in one column, given out of order: a save sorts them
    cells.voids = vec![void(3, 1, 1, 3), void(2, 1, 1, 3), void(3, 0, 2, 3), void(3, 0, 0, 1)];
    let dug = m.with_rows(&cells);
    assert_eq!(dug.format, VOID_FORMAT);
    assert_eq!(dug.voids, [void(3, 0, 0, 1), void(3, 0, 2, 3), void(2, 1, 1, 3), void(3, 1, 1, 3)]);
    let saved = to_text(&dug);
    assert!(saved.contains("\"format\": 2,"), "{saved}");
    assert!(saved.contains("{ \"at\": [3, 0], \"from\": 0, \"to\": 1 }"), "{saved}");
    // read back: the same cells, and written the same again
    let back: Map = serde_json::from_str(&saved).unwrap();
    let again = back.cells(&[]);
    assert_eq!(again.voids, dug.voids);
    assert_eq!(again.level, cells.level);
    assert_eq!(to_text(&back.with_rows(&again)), saved);
    // every void filled: no format, no voids, the old file to the byte
    let filled = Cells { voids: vec![], ..again };
    assert_eq!(to_text(&back.with_rows(&filled)), was);
    // a void off the map isn't read
    let off = Map { voids: vec![void(6, 0, 0, 1), void(-1, 2, 0, 1)], ..m.clone() };
    assert!(off.cells(&[]).voids.is_empty());
}

#[test]
fn a_dug_chunked_map_keeps_its_voids_in_the_chunks_they_lie_in() {
    let (m, was, chunks, files) = ridge();
    let mut cells = m.cells(&chunks);
    // a tunnel through the ridge across the chunks' edge (x 7 | 8), and a hole in a cell of
    // the second square alone
    cells.voids = vec![void(6, 1, 1, 3), void(7, 1, 1, 3), void(8, 1, 1, 3), void(8, 0, 0, 2)];
    cells.voids.sort_by_key(Void::key);
    let (header, dug) = m.with_chunks(&cells);
    assert_eq!(header.format, VOID_FORMAT);
    assert!(header.voids.is_empty(), "the header holds no cells");
    assert!(to_text(&header).contains("\"format\": 2,"));
    assert_eq!(dug.len(), 2);
    assert_eq!(dug[0].voids, [[6, 1, 1, 3], [7, 1, 1, 3]], "cell-local, in the first square");
    assert_eq!(dug[1].voids, [[0, 0, 0, 2], [0, 1, 1, 3]], "cell-local, in the second");
    assert!(to_text(&dug[1]).contains("\"voids\": [\n    [0, 0, 0, 2],\n    [0, 1, 1, 3]\n  ]"), "one void a line: {}", to_text(&dug[1]));
    // read back from the texts: the same cells, written the same again
    let header: Map = serde_json::from_str(&to_text(&header)).unwrap();
    let read: Vec<Chunk> = dug.iter().map(|c| serde_json::from_str(&to_text(c)).unwrap()).collect();
    let again = header.cells(&read);
    assert_eq!(again, cells);
    let (h2, c2) = header.with_chunks(&again);
    assert_eq!((to_text(&h2), chunk_files(&c2)), (to_text(&header), chunk_files(&dug)));
    // filled: the old files to the byte
    let (h3, c3) = header.with_chunks(&Cells { voids: vec![], ..again });
    assert_eq!((to_text(&h3), chunk_files(&c3)), (was, files));
    // a square holding nothing but a void keeps its file; a void outside its square is dropped
    let blank = Chunk { map: "ridge".into(), chunk: [1, 0], voids: vec![[0, 0, 0, 1]], ..Default::default() };
    assert!(!blank.is_blank());
    let stray = Chunk { voids: vec![[8, 0, 0, 1], [-1, 0, 0, 1], [0, 0, 0, 300]], ..chunks[0].clone() };
    assert!(m.cells(&[stray]).voids.is_empty());
}

#[test]
fn a_map_of_a_later_format_is_refused_and_formats_2_and_3_are_read() {
    let (m, _) = hillside();
    let mut c = Content::default();
    let later = serde_json::to_value(Map { format: MAP_FORMAT + 1, ..m.clone() }).unwrap();
    let err = c.add(Space::Content, "maps/hillside.json", later).unwrap_err();
    assert!(err.contains("newer editor") && err.contains("format 5; this one reads up to 4"), "{err}");
    assert!(c.maps.get("hillside").is_none(), "not read with its cells dropped");
    let dug = Map { format: VOID_FORMAT, voids: vec![void(2, 1, 1, 3)], ..m.clone() };
    c.add(Space::Content, "maps/hillside.json", serde_json::to_value(&dug).unwrap()).unwrap();
    assert_eq!(c.maps.get("hillside").map(|m| m.voids.len()), Some(1));
    let baked = Map { buildings: vec![tower(railed())], ..m.with_rows(&Cells { voids: vec![void(2, 1, 1, 3)], ..m.cells(&[]) }) };
    let baked = baked.with_rows(&baked.cells(&[]));
    assert_eq!(baked.format, RAIL_FORMAT, "voids and railings: the later form");
    c.add(Space::Content, "maps/hillside.json", serde_json::to_value(&baked).unwrap()).unwrap();
    assert_eq!(c.maps.get("hillside").map(|m| (m.format, m.buildings[0].floors[1].railings.len())), Some((3, 3)));
}

#[test]
fn bad_voids_are_said_and_good_ones_are_not() {
    let (m, _) = hillside();
    let mut c = Content::default();
    for t in ["grass", "stones"] {
        c.terrains.put(Terrain { id: t.into(), pattern: t.into(), walk: "walk".into(), ..Default::default() }, Space::Content);
    }
    c.props.put(Prop { id: "signpost".into(), name: "Signpost".into(), category: "sign".into(), footprint: [1, 1], height: 1.0, ..Default::default() }, Space::Content);
    let said = |m: &Map| {
        let mut c = c.clone();
        c.maps.put(m.clone(), Space::Content);
        c.validate().into_iter().filter(|p| p.starts_with("maps/hillside")).collect::<Vec<_>>()
    };
    assert!(said(&m).is_empty(), "{:?}", said(&m));
    let good = Map { format: MAP_FORMAT, voids: vec![void(3, 0, 0, 1), void(3, 0, 2, 3), void(2, 1, 1, 3)], ..m.clone() };
    assert!(said(&good).is_empty(), "{:?}", said(&good));
    let cases: [(Vec<Void>, u8, &str); 9] = [
        (vec![void(2, 1, 2, 2)], MAP_FORMAT, "its floor must be under its ceiling"),
        (vec![void(2, 1, -25, 1)], MAP_FORMAT, "within levels -20 to 9"),
        (vec![void(2, 1, 1, 4)], MAP_FORMAT, "reaches the cell's top (4)"),
        (vec![void(0, 0, -1, 0)], MAP_FORMAT, "reaches the cell's top (0)"),
        (vec![void(2, 1, 0, 2), void(2, 1, 2, 3)], MAP_FORMAT, "overlaps or touches another void"),
        (vec![void(6, 1, 0, 1)], MAP_FORMAT, "off the map"),
        (vec![void(2, 1, 1, 3), void(2, 0, 1, 3)], MAP_FORMAT, "aren't in order"),
        (vec![void(2, 1, 1, 3)], 0, "so its format is 2"),
        (vec![], MAP_FORMAT + 1, "format 5: this editor reads up to 4"),
    ];
    for (voids, format, word) in cases {
        let bad = Map { format, voids, ..m.clone() };
        let p = said(&bad);
        assert!(p.len() == 1 && p[0].contains(word), "{word}: {p:?}");
    }
    // the Abyss has no ground to dig
    let mut abyss = good.clone();
    abyss.levels[1] = "00~421".into();
    abyss.voids = vec![void(2, 1, 1, 3)];
    let p = said(&abyss);
    assert!(p.iter().any(|s| s.contains("in the Abyss")), "{p:?}");
    // chunked maps keep their voids in the chunks
    let p = said(&Map { chunk: 8, terrains: vec!["grass".into()], legend: Default::default(), terrain: vec![], levels: vec![], ..good });
    assert!(p.iter().any(|s| s.contains("its voids go in the chunk files")), "{p:?}");
}

fn put(prop: &str, at: [i32; 2], turn: u16) -> RailingPut {
    RailingPut { prop: prop.into(), at, turn }
}

/// Railings as the editor lays them round the hole at (1, 0) upstairs, in order.
fn railed() -> Vec<RailingPut> {
    vec![put("rail_post", [2, 0], 0), put("rail_post", [2, 2], 270), put("rail_span", [2, 1], 90)]
}

/// A tower of two floors on the stones, its upper floor open at (1, 0) with a wooden railing.
fn tower(railings: Vec<RailingPut>) -> Building {
    let ground = Floor { tile: "boards".into(), ..Default::default() };
    let upper = Floor { tile: "boards".into(), holes: vec![Hole { cell: [1, 0], railing: "wood".into() }], railings, ..Default::default() };
    Building { id: "tower".into(), at: [2, 0], level: 4, cells: vec!["##".into(), "##".into()], wall: "plaster".into(), roof: "slates".into(), floors: vec![ground, upper], ..Default::default() }
}

#[test]
fn a_map_with_railings_laid_is_format_3_and_goes_back_once_it_has_none() {
    let (m, was) = hillside();
    // laid but not in order: a save puts them in order
    let mut laid = railed();
    laid.reverse();
    let with = Map { buildings: vec![tower(laid)], ..m.clone() };
    assert_eq!(with.format_for(&with.cells(&[])), RAIL_FORMAT);
    let saved = with.with_rows(&with.cells(&[]));
    assert_eq!(saved.format, RAIL_FORMAT);
    assert_eq!(saved.buildings[0].floors[1].railings, railed(), "in order");
    let text = to_text(&saved);
    assert!(text.contains("\"format\": 3,"), "{text}");
    assert!(text.contains("{ \"prop\": \"rail_span\", \"at\": [2, 1], \"turn\": 90 }"), "{text}");
    // read back: the same, and written the same again
    let back: Map = serde_json::from_str(&text).unwrap();
    assert_eq!(back.buildings, saved.buildings);
    assert_eq!(to_text(&back.with_rows(&back.cells(&[]))), text);
    // chunked: the header says it
    let (header, _) = with.with_chunks(&with.cells(&[]));
    assert_eq!(header.format, RAIL_FORMAT);
    assert_eq!(header.buildings[0].floors[1].railings, railed());
    // no railing laid any more (say its hole closed): no format, no railings
    let mut plain = back.clone();
    plain.buildings[0].floors[1].railings.clear();
    let again = plain.with_rows(&plain.cells(&[]));
    assert_eq!(again.format, 0);
    assert!(!to_text(&again).contains("format") && !to_text(&again).contains("railings"));
    // and without the building, the old file to the byte
    let gone = Map { buildings: vec![], ..again };
    assert_eq!(to_text(&gone.with_rows(&gone.cells(&[]))), was);
}

#[test]
fn railings_turn_with_their_building() {
    let mut b = tower(railed());
    b.floors[1].set_railings(railed().into_iter().rev().collect());
    assert_eq!(b.floors[1].railings, railed(), "kept in order");
    let t = b.turned();
    // the hole at (1, 0) of two rows is at (1, 1) turned; the span on its west edge (x 1, z 0
    // to 1) on its north one (z 1, x 1 to 2), turned a quarter
    assert!(t.floors[1].is_hole(1, 1));
    assert!(t.floors[1].railings.contains(&put("rail_span", [3, 2], 180)), "{:?}", t.floors[1].railings);
    assert!(t.floors[1].railings.is_sorted());
    assert_eq!(t.turned().turned().turned(), b);
}

#[test]
fn buildings_not_laid_yet_are_said() {
    let (m, _) = hillside();
    let mut c = Content::default();
    for t in ["grass", "stones"] {
        c.terrains.put(Terrain { id: t.into(), pattern: t.into(), walk: "walk".into(), ..Default::default() }, Space::Content);
    }
    let prop = |id: &str, category: &str| Prop { id: id.into(), name: id.into(), category: category.into(), footprint: [1, 1], height: 1.0, ..Default::default() };
    for (id, category) in [("signpost", "sign"), ("boards", "floor"), ("plaster", "wall"), ("slates", "roof")] {
        c.props.put(prop(id, category), Space::Content);
    }
    let slab = |id: &str| Prop { floor: Some(FloorTile { set: "flagstones".into(), ..Default::default() }), ..prop(id, "floor") };
    c.props.put(slab("flag_slab"), Space::Content);
    c.props.put(slab("flag_corner"), Space::Content);
    let piece = |id: &str, part: &str| Prop { railing: Some(RailingPiece { style: "wood".into(), part: part.into(), weight: 1.0, ..Default::default() }), ..prop(id, "railing") };
    c.props.put(piece("rail_span", "span"), Space::Content);
    c.props.put(piece("rail_post", "post"), Space::Content);
    let said = |b: Building| {
        let mut c = c.clone();
        let m = Map { buildings: vec![b], ..m.clone() };
        let m = m.with_rows(&m.cells(&[]));
        c.maps.put(m, Space::Content);
        c.validate().into_iter().filter(|p| p.starts_with("maps/hillside")).collect::<Vec<_>>()
    };
    // laid: nothing to say (plain boards need no laying)
    assert!(said(tower(railed())).is_empty(), "{:?}", said(tower(railed())));
    // its hole's railing not put together
    let p = said(tower(vec![]));
    assert!(p.len() == 1 && p[0].contains("floor 2: its holes' railings aren't put together yet"), "{p:?}");
    // a style with no span piece is drawn plainly, and no railing: nothing to put together
    for style in ["rope", ""] {
        let mut plain = tower(vec![]);
        plain.floors[1].holes[0].railing = style.into();
        assert!(said(plain).iter().all(|p| !p.contains("put together")), "{style}");
    }
    // holes with nowhere for a railing (the floor round them open too) need none
    let mut open = tower(vec![]);
    open.floors[1].holes = [[0, 0], [1, 0], [0, 1], [1, 1]].map(|cell| Hole { cell, railing: "wood".into() }).to_vec();
    assert!(said(open).iter().all(|p| !p.contains("put together")));
    // a set's floor: every cell walked on laid, the hole's none
    let mut flags = tower(railed());
    flags.floors[1].tile = "flag_slab".into();
    let p = said(flags.clone());
    assert!(p.len() == 1 && p[0].contains("floor 2: 3 cells of its \"flag_slab\" flooring aren't laid yet"), "{p:?}");
    for (x, z) in [(0, 0), (0, 1)] {
        flags.floors[1].set_baked(x, z, "flag_corner", 1, false);
    }
    // the floor's own unturned is kept when laid by the bake; by set_laid it's not
    flags.floors[1].set_laid(1, 1, "flag_slab", 0);
    let p = said(flags.clone());
    assert!(p.len() == 1 && p[0].contains("1 cells"), "{p:?}");
    flags.floors[1].set_baked(1, 1, "flag_slab", 0, false);
    assert_eq!(flags.floors[1].laid(1, 1).map(|t| (t.tile.as_str(), t.turn, t.by_hand)), Some(("flag_slab", 0, false)));
    assert!(said(flags.clone()).is_empty(), "{:?}", said(flags.clone()));
    // what was put by hand stays
    flags.floors[1].place(0, 0, "flag_slab", 2, false);
    flags.floors[1].set_baked(0, 0, "flag_corner", 1, false);
    assert!(flags.floors[1].laid(0, 0).is_some_and(|t| t.by_hand && t.tile == "flag_slab"));
    // a laid piece that's no prop any more
    let mut gone = tower(railed());
    gone.floors[1].railings[0].prop = "rail_lost".into();
    let p = said(gone);
    assert!(p.len() == 1 && p[0].contains("a railing piece \"rail_lost\" at [2, 0], no such prop"), "{p:?}");
    // railings laid in a file that says an older form
    let mut older = c.clone();
    older.maps.put(Map { buildings: vec![tower(railed())], ..m.clone() }, Space::Content);
    let p: Vec<String> = older.validate().into_iter().filter(|p| p.starts_with("maps/hillside")).collect();
    assert!(p.len() == 1 && p[0].contains("its railings laid, so its format is 3"), "{p:?}");
}
