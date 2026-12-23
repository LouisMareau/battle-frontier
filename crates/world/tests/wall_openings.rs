//! The editor's map keeps the wall openings (`Map::wall_openings`) as it read them and saves
//! them back: rows and chunks, the same bytes again. What it lets one put (`can_open`), what a
//! block put or taken out takes with it (`prune_openings`), and the way a door opens through a
//! wall for the walker (`door_through`).

use content::*;
use world::{NoOpening, WorldMap};

fn opening(kind: &str, x: i32, z: i32, side: &str, u: i32) -> WallOpening {
    WallOpening { kind: kind.into(), at: [x, z], side: side.into(), slab: 0, u, v: 4, ..Default::default() }
}

/// A 12 x 2 field with a wall of blocks along row 0 and three windows on it, out of order.
fn walled(chunk: u16) -> (Map, Vec<Chunk>) {
    let m = Map {
        id: "walled".into(),
        name: "Walled".into(),
        width: 12,
        height: 2,
        legend: [("g".to_string(), "grass".to_string())].into(),
        terrain: vec!["gggggggggggg".into(); 2],
        levels: vec!["000000000000".into(); 2],
        ..Default::default()
    };
    let mut cells = m.cells(&[]);
    cells.blocks = (0..12).map(|x| Block { at: [x, 0], slab: 0, style: String::new() }).collect();
    cells.wall_openings = vec![opening("small_window", 9, 0, "s", 3), WallOpening { w: 6, ..opening("small_window", 2, 0, "s", 11) }, opening("small_window", 2, 0, "n", 8)];
    if chunk > 0 {
        Map { chunk, ..m }.with_chunks(&cells)
    } else {
        (m.with_rows(&cells), vec![])
    }
}

fn texts(header: &Map, chunks: &[Chunk]) -> (String, Vec<String>) {
    (to_text(header), chunks.iter().map(to_text).collect())
}

#[test]
fn the_editor_keeps_wall_openings_and_saves_them_back_to_their_bytes() {
    for chunk in [0, 8] {
        let (m, chunks) = walled(chunk);
        assert_eq!(m.format, OPENING_FORMAT);
        let was = texts(&m, &chunks);
        let map = WorldMap::from_chunks(&m, &chunks);
        let sides: Vec<(i32, &str)> = map.wall_openings.iter().map(|o| (o.at[0], o.side.as_str())).collect();
        assert_eq!(sides, vec![(2, "n"), (2, "s"), (9, "s")], "in map cells, in order (chunk {chunk})");
        let (header, again) = map.records();
        assert_eq!(texts(&header, &again), was, "saved back to the same bytes (chunk {chunk})");
    }
    // a map without them: none read, none written
    let mut bare = WorldMap::new("bare", "Bare", 4, 4, "grass");
    assert!(!to_text(&bare.records().0).contains("wall_openings"));
    bare.wall_openings.push(opening("small_window", 1, 1, "s", 8));
    assert_eq!(bare.records().0.format, OPENING_FORMAT);
}

fn game_content() -> Content {
    content::disk::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// A 10 x 8 field with a wall two blocks high along row 3, from x 2 to 8.
fn wall(content: &Content) -> WorldMap {
    let mut m = WorldMap::new("wall", "Wall", 10, 8, "grass");
    for x in 2..=8 {
        for s in 0..2 {
            m.add_block(Block { at: [x, 3], slab: s, style: String::new() }, -20, 60, content).unwrap();
        }
    }
    m.know_doors(content);
    m
}

fn put(kind: &str, x: i32, side: &str, u: i32, v: i32) -> WallOpening {
    WallOpening { kind: kind.into(), at: [x, 3], side: side.into(), slab: 0, u, v, ..Default::default() }
}

/// Each refusal of `can_open`, and what it takes; asking changes nothing, and `put_opening`
/// and `move_opening` refuse the same.
#[test]
fn a_door_or_window_goes_only_on_open_wall_clear_of_the_others() {
    let c = game_content();
    let mut m = wall(&c);
    m.add_block(Block { at: [7, 4], slab: 0, style: String::new() }, -20, 60, &c).unwrap();
    let not_a_door = c.props.iter().find(|p| p.category != "door" && p.category != "window" && !p.parts.is_empty()).unwrap().id.clone();
    let cases = [
        (put("glass_door", 3, "s", 5, 0), Ok(())),
        (put("small_window", 5, "n", 11, 3), Ok(())),
        (put("nothing_of_the_kind", 3, "s", 5, 0), Err(NoOpening::Kind)),
        (put(&not_a_door, 3, "s", 5, 0), Err(NoOpening::Kind)),
        (put("glass_door", 3, "up", 5, 0), Err(NoOpening::Side)),
        (put("glass_door", 3, "s", 5, -1), Err(NoOpening::UnderFloor)),
        (put("glass_door", 0, "s", 8, 0), Err(NoOpening::NoWall)),
        (put("glass_door", 7, "s", 8, 0), Err(NoOpening::NoWall)),
        // past the run's east end, and past the wall's top
        (put("glass_door", 8, "s", 15, 0), Err(NoOpening::Leaves)),
        (put("glass_door", 3, "s", 8, 8), Err(NoOpening::Leaves)),
        // into the block in front of the next cell
        (put("small_window", 6, "s", 15, 3), Err(NoOpening::Leaves)),
    ];
    let before = m.clone();
    for (o, want) in &cases {
        assert_eq!(m.can_open(o, None, &c), *want, "{o:?}");
        assert_eq!(m.clone().put_opening(o.clone(), &c).map(|_| ()), *want, "{o:?}");
    }
    assert_eq!(m.wall_openings, before.wall_openings, "asking changed nothing");
    // two on a wall: the second may not overlap the first, on the other face it may
    m.put_opening(put("glass_door", 4, "s", 8, 0), &c).unwrap();
    assert_eq!(m.put_opening(put("glass_door", 4, "s", 14, 0), &c), Err(NoOpening::Overlaps));
    assert_eq!(m.put_opening(put("glass_door", 5, "s", 1, 2), &c), Err(NoOpening::Overlaps), "named on the next cell");
    m.put_opening(put("glass_door", 4, "n", 8, 0), &c).unwrap();
    m.put_opening(put("glass_door", 3, "s", 1, 0), &c).unwrap();
    assert_eq!(m.wall_openings.iter().map(|o| (o.at[0], o.side.as_str(), o.u)).collect::<Vec<_>>(), [(3, "s", 1), (4, "n", 8), (4, "s", 8)], "kept in order");
    // moved a little: not refused by where it was
    let i = m.wall_openings.iter().position(|o| o.at == [4, 3] && o.side == "s").unwrap();
    let j = m.move_opening(i, put("glass_door", 4, "s", 10, 0), &c).unwrap();
    assert_eq!(m.wall_openings[j].u, 10);
    assert_eq!(m.move_opening(j, put("glass_door", 3, "s", 5, 0), &c), Err(NoOpening::Overlaps), "onto the other");
    assert_eq!(m.move_opening(9, put("glass_door", 6, "s", 8, 0), &c), Err(NoOpening::Gone));
    for no in [NoOpening::Kind, NoOpening::Side, NoOpening::Size, NoOpening::UnderFloor, NoOpening::NoWall, NoOpening::Leaves, NoOpening::Overlaps, NoOpening::Gone] {
        assert!(!no.why().is_empty());
    }
}

/// A block taken out of a wall takes the doors and windows its faces carried, one put in front
/// of a wall those on it; the others stay. The content check agrees with what's left.
#[test]
fn a_wall_removed_or_covered_takes_its_openings() {
    let c = game_content();
    let mut m = wall(&c);
    for o in [put("glass_door", 6, "s", 8, 0), put("small_window", 2, "n", 8, 3), put("small_window", 4, "s", 8, 3)] {
        m.put_opening(o, &c).unwrap();
    }
    // the door reaches into slab 1: the block over it carries it too
    m.remove_block(6, 3, 1, &c).unwrap();
    assert_eq!(m.wall_openings.len(), 2);
    assert!(m.wall_openings.iter().all(|o| o.at != [6, 3]));
    m.add_block(Block { at: [2, 2], slab: 0, style: String::new() }, -20, 60, &c).unwrap();
    assert_eq!(m.wall_openings.iter().map(|o| o.at[0]).collect::<Vec<_>>(), [4], "covered");
    // nothing more goes for a block elsewhere
    m.add_block(Block { at: [9, 7], slab: 0, style: String::new() }, -20, 60, &c).unwrap();
    assert_eq!(m.wall_openings.len(), 1);
    let (rec, _) = m.records();
    let problems = c.check_openings("wall", &rec, &rec.cells(&[]));
    assert!(problems.is_empty(), "{problems:?}");
}

/// A door on both faces of a wall one block thick opens the way through it, level with the
/// ground either side; a door on one face only, or windows, keep it shut.
#[test]
fn a_door_through_a_wall_opens_the_way_and_a_window_does_not() {
    let c = game_content();
    let across = |m: &WorldMap| {
        let blocked = m.blocked(&c);
        (m.step_on(&blocked, (5, 4), 0, (5, 3)), m.step_on(&blocked, (5, 3), 0, (5, 2)))
    };
    let mut m = wall(&c);
    assert_eq!(across(&m), (None, None), "a plain wall");
    m.put_opening(put("glass_door", 5, "s", 8, 0), &c).unwrap();
    assert_eq!(across(&m), (None, None), "a door on one face: a niche");
    assert_eq!(m.door_through(5, 3, 0), None);
    m.put_opening(put("glass_door", 5, "n", 6, 0), &c).unwrap();
    assert_eq!(m.door_through(5, 3, 0), Some(2), "the door's 27 sixteenths, two slabs");
    assert_eq!(across(&m), (Some(0), Some(0)), "through");
    assert_eq!(m.door_through(4, 3, 0), None, "only the cell under the doors' middles");
    // windows, either side: shut
    let mut w = wall(&c);
    w.put_opening(put("small_window", 5, "s", 8, 3), &c).unwrap();
    w.put_opening(put("small_window", 5, "n", 8, 3), &c).unwrap();
    assert_eq!(across(&w), (None, None));
    // a door standing off its floor: shut
    let mut high = wall(&c);
    high.put_opening(put("wooden_door", 5, "s", 8, 0), &c).unwrap();
    high.put_opening(put("wooden_door", 5, "n", 8, 5), &c).unwrap();
    assert_eq!(across(&high), (None, None));
}

/// Ground raised in front of a wall takes the window on it, and a map made smaller past a
/// door's wall takes the door, once `prune_openings` runs after the edit (the editor runs it in
/// the edit's own undo step); what's left is what the content check accepts, and the map as it
/// was (an undo step's copy) still holds both.
#[test]
fn raised_ground_and_a_smaller_map_take_their_openings() {
    let c = game_content();
    let mut m = wall(&c);
    for o in [put("small_window", 5, "s", 8, 3), put("small_window", 4, "n", 8, 3), put("glass_door", 7, "s", 15, 0)] {
        m.put_opening(o, &c).unwrap();
    }
    let was = m.clone();
    // the ground in front of the window's face raised a level: it's gone, the others stay
    m.set_level(5, 4, 1);
    assert_eq!(m.prune_openings(&c).len(), 1);
    assert_eq!(m.wall_openings.iter().map(|o| (o.at[0], o.side.as_str())).collect::<Vec<_>>(), [(4, "n"), (7, "s")]);
    // the map cut at x 8: the door named on cell 7 reaches into cell 8's face, which is gone
    m.resize(8, 8, "grass");
    assert_eq!(m.wall_openings.len(), 2, "its cell is still on the map");
    assert_eq!(m.prune_openings(&c).len(), 1);
    assert_eq!(m.wall_openings.iter().map(|o| (o.at[0], o.side.as_str())).collect::<Vec<_>>(), [(4, "n")]);
    // cut further: those on cells off the map go with the resize itself
    m.resize(4, 8, "grass");
    assert!(m.wall_openings.is_empty());
    let (rec, _) = m.records();
    assert!(c.check_openings("wall", &rec, &rec.cells(&[])).is_empty());
    assert_eq!(was.wall_openings.len(), 3, "the copy kept before holds them all");
    let (rec, _) = was.records();
    assert!(c.check_openings("wall", &rec, &rec.cells(&[])).is_empty());
}
