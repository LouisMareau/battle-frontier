//! The map file's forms: maps saved before voids existed (the fixtures under
//! `tests/fixtures/maps`, rows and chunks) read and write back to the very same bytes; a dug
//! map is saved as format 2 with its voids, and goes back to the old form once filled; a
//! later format is refused; bad voids are said.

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
    assert_eq!(dug.format, MAP_FORMAT);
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
    assert_eq!(header.format, MAP_FORMAT);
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
fn a_map_of_a_later_format_is_refused_and_format_2_is_read() {
    let (m, _) = hillside();
    let mut c = Content::default();
    let later = serde_json::to_value(Map { format: MAP_FORMAT + 1, ..m.clone() }).unwrap();
    let err = c.add(Space::Content, "maps/hillside.json", later).unwrap_err();
    assert!(err.contains("newer editor") && err.contains("format 3"), "{err}");
    assert!(c.maps.get("hillside").is_none(), "not read with its cells dropped");
    let dug = Map { format: MAP_FORMAT, voids: vec![void(2, 1, 1, 3)], ..m };
    c.add(Space::Content, "maps/hillside.json", serde_json::to_value(&dug).unwrap()).unwrap();
    assert_eq!(c.maps.get("hillside").map(|m| m.voids.len()), Some(1));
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
        (vec![], MAP_FORMAT + 1, "format 3: this editor reads up to 2"),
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
