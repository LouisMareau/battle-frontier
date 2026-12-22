//! The solver's lists in the map file (format 4): `blocks`, `strokes`, `modules` and the
//! per-layer `wfc` header. A map holding them is saved as format 4 with each list in its order,
//! reads back and writes again to the same bytes, and an edit to one record changes that line
//! alone; without them it's the old file to the byte. Chunked maps keep the lists in the
//! squares they belong to. A later format is refused; bad lists and a laid module whose id no
//! module has are said. Every committed map reads and writes back to its very bytes.

use content::*;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps")
}

fn text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap().replace("\r\n", "\n")
}

/// The row map (6 x 4) and its text.
fn hillside() -> (Map, String) {
    let was = text(&fixtures().join("hillside.json"));
    (serde_json::from_str(&was).unwrap(), was)
}

fn chunk_files(chunks: &[Chunk]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = chunks
        .iter()
        .map(|c| (format!("{}_{}.json", c.chunk[0], c.chunk[1]), to_text(c)))
        .collect();
    out.sort();
    out
}

fn block(x: i32, z: i32, slab: Level) -> Block {
    Block {
        at: [x, z],
        slab,
        style: String::new(),
    }
}

fn laid(module: &str, x: i32, z: i32, slab: Level, turn: u8) -> ModulePut {
    ModulePut {
        layer: ModuleLayer::Volume,
        at: [x, z],
        slab,
        module: module.into(),
        turn,
        flip: false,
        by_hand: false,
    }
}

fn stroke(style: &str, points: &[[i32; 2]]) -> Stroke {
    Stroke {
        style: style.into(),
        points: points.to_vec(),
        ..Default::default()
    }
}

fn wfc(layers: &[&str]) -> std::collections::BTreeMap<String, Wfc> {
    layers
        .iter()
        .map(|l| {
            (
                l.to_string(),
                Wfc {
                    seed: 7,
                    v: WFC_VERSION,
                },
            )
        })
        .collect()
}

/// The lists as an editor might hold them: out of order.
fn give_lists(cells: &mut Cells) {
    cells.blocks = vec![
        block(1, 1, 1),
        block(0, 1, 1),
        block(0, 0, 2),
        block(0, 0, 1),
    ];
    cells.strokes = vec![
        stroke("river", &[[0, 7], [11, 7]]),
        stroke("path", &[[1, 1], [5, 1], [5, 7]]),
    ];
    cells.modules = vec![
        laid("wall_run", 3, 1, 1, 0),
        ModulePut {
            flip: true,
            by_hand: true,
            ..laid("wall_outer_corner", 2, 1, 1, 1)
        },
        ModulePut {
            layer: ModuleLayer::Stroke,
            ..laid("rail", 4, 2, 0, 0)
        },
    ];
}

#[test]
fn a_row_map_with_the_lists_is_format_4_in_order_and_byte_stable() {
    let (m, was) = hillside();
    let m = Map {
        wfc: wfc(&["volume", "stroke"]),
        ..m
    };
    let mut cells = m.cells(&[]);
    give_lists(&mut cells);
    let saved = m.with_rows(&cells);
    assert_eq!(saved.format, WFC_FORMAT);
    assert_eq!(
        saved.blocks,
        [
            block(0, 0, 1),
            block(0, 0, 2),
            block(0, 1, 1),
            block(1, 1, 1)
        ],
        "row by row, then up"
    );
    assert_eq!(
        saved
            .strokes
            .iter()
            .map(|s| s.style.as_str())
            .collect::<Vec<_>>(),
        ["path", "river"]
    );
    // by layer name (stroke before volume), then node
    assert_eq!(
        saved
            .modules
            .iter()
            .map(|p| p.module.as_str())
            .collect::<Vec<_>>(),
        ["rail", "wall_outer_corner", "wall_run"]
    );
    let saved_text = to_text(&saved);
    for line in [
        "\"format\": 4,",
        "    { \"at\": [0, 0], \"slab\": 1 },",
        // a stroke's points one a line: a point moved is a line changed
        "    {\n      \"style\": \"path\",\n      \"points\": [\n        [1, 1],\n        [5, 1],\n        [5, 7]\n      ]\n    },",
        "    { \"layer\": \"volume\", \"at\": [2, 1], \"slab\": 1, \"module\": \"wall_outer_corner\", \"turn\": 1, \"flip\": true, \"by_hand\": true },",
        "    { \"layer\": \"volume\", \"at\": [3, 1], \"slab\": 1, \"module\": \"wall_run\" }",
        "  \"wfc\": {\n    \"stroke\": {\n      \"seed\": 7,\n      \"v\": 1\n    },\n    \"volume\": {",
    ] {
        assert!(saved_text.contains(line), "{line}\n{saved_text}");
    }
    // after the floors, before the jumps: the fields' order is the file's
    let at = |k: &str| saved_text.find(&format!("\"{k}\"")).unwrap();
    assert!(
        at("props") < at("blocks")
            && at("blocks") < at("strokes")
            && at("strokes") < at("modules")
            && at("modules") < at("wfc")
    );

    // read back: the same lists, written the same again
    let back: Map = serde_json::from_str(&saved_text).unwrap();
    let again = back.cells(&[]);
    assert_eq!(
        (&again.blocks, &again.strokes, &again.modules),
        (&saved.blocks, &saved.strokes, &saved.modules)
    );
    assert_eq!(to_text(&back.with_rows(&again)), saved_text);

    // one module turned: that line changes, and no other
    let mut turned = again.clone();
    turned
        .modules
        .iter_mut()
        .find(|p| p.module == "wall_run")
        .unwrap()
        .turn = 2;
    let turned_text = to_text(&back.with_rows(&turned));
    let changed: Vec<(&str, &str)> = saved_text
        .lines()
        .zip(turned_text.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(saved_text.lines().count(), turned_text.lines().count());
    assert_eq!(changed, [(
        "    { \"layer\": \"volume\", \"at\": [3, 1], \"slab\": 1, \"module\": \"wall_run\" }",
        "    { \"layer\": \"volume\", \"at\": [3, 1], \"slab\": 1, \"module\": \"wall_run\", \"turn\": 2 }",
    )]);

    // two records at one place: the first is kept
    let mut twice = again.clone();
    twice.blocks.push(Block {
        style: "brick".into(),
        ..block(0, 0, 1)
    });
    twice.blocks.insert(
        0,
        Block {
            style: "stone".into(),
            ..block(0, 0, 1)
        },
    );
    let kept = back.with_rows(&twice);
    assert_eq!(
        kept.blocks
            .iter()
            .filter(|b| b.at == [0, 0] && b.slab == 1)
            .map(|b| b.style.as_str())
            .collect::<Vec<_>>(),
        ["stone"]
    );

    // no lists and no header: the old file to the byte
    let none = Cells {
        blocks: vec![],
        strokes: vec![],
        modules: vec![],
        ..again
    };
    let plain = Map {
        wfc: Default::default(),
        ..back.clone()
    };
    assert_eq!(plain.format_for(&none), 0);
    assert_eq!(to_text(&plain.with_rows(&none)), was);
    // a header alone is format 4 too (an older editor would drop it)
    assert_eq!(back.format_for(&none), WFC_FORMAT);
    // records off the map aren't read: a block past the edge, a node past the last
    let off = Map {
        blocks: vec![block(6, 0, 0), block(-1, 0, 0)],
        modules: vec![laid("wall_run", 7, 0, 0, 0), laid("wall_run", 6, 4, 0, 0)],
        ..plain
    };
    let read = off.cells(&[]);
    assert!(read.blocks.is_empty());
    assert_eq!(
        read.modules,
        [laid("wall_run", 6, 4, 0, 0)],
        "the south-east corner is a node"
    );
}

#[test]
fn a_chunked_map_keeps_its_lists_in_the_squares_they_belong_to() {
    // 16 x 4 cells in squares of 8: nodes 0 to 16 along x, the last one the second square's
    let m = Map {
        id: "wide".into(),
        name: "Wide".into(),
        width: 16,
        height: 4,
        chunk: 8,
        terrains: vec!["grass".into()],
        wfc: wfc(&["volume", "stroke"]),
        ..Default::default()
    };
    let mut cells = m.cells(&[]);
    cells.blocks = vec![block(8, 1, 0), block(7, 1, 0)];
    cells.modules = vec![
        laid("wall_run", 16, 2, 0, 0),
        laid("wall_run", 8, 1, 0, 3),
        laid("wall_outer_corner", 0, 4, 0, 0),
    ];
    // a stroke from the first square running on into the second, and one in the second
    cells.strokes = vec![
        stroke("path", &[[17, 3], [30, 3]]),
        stroke("path", &[[15, 3], [20, 3]]),
    ];
    let (header, chunks) = m.with_chunks(&cells);
    assert_eq!(header.format, WFC_FORMAT);
    assert!(
        header.blocks.is_empty() && header.strokes.is_empty() && header.modules.is_empty(),
        "the header holds no cells"
    );
    assert_eq!(header.wfc, m.wfc, "the header keeps the solve");
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].blocks, [block(7, 1, 0)]);
    assert_eq!(chunks[1].blocks, [block(0, 1, 0)], "square-local");
    assert_eq!(
        chunks[0].modules,
        [laid("wall_outer_corner", 0, 4, 0, 0)],
        "the last row's nodes are the squares above it"
    );
    assert_eq!(
        chunks[1].modules,
        [laid("wall_run", 0, 1, 0, 3), laid("wall_run", 8, 2, 0, 0)],
        "the last column's node: the square's size"
    );
    assert_eq!(
        chunks[0].strokes,
        [stroke("path", &[[15, 3], [20, 3]])],
        "the map's own half cells, where it starts"
    );
    assert_eq!(chunks[1].strokes, [stroke("path", &[[17, 3], [30, 3]])]);
    let text1 = to_text(&chunks[1]);
    assert!(
        text1.contains(
            "    { \"layer\": \"volume\", \"at\": [8, 2], \"slab\": 0, \"module\": \"wall_run\" }"
        ),
        "{text1}"
    );

    // read back from the texts: the same cells, written the same again
    let header: Map = serde_json::from_str(&to_text(&header)).unwrap();
    let read: Vec<Chunk> = chunks
        .iter()
        .map(|c| serde_json::from_str(&to_text(c)).unwrap())
        .collect();
    let again = header.cells(&read);
    let mut want = cells.clone();
    (want.blocks, want.strokes, want.modules) = cells.sorted_lists();
    assert_eq!(again, want);
    let (h2, c2) = header.with_chunks(&again);
    assert_eq!(
        (to_text(&h2), chunk_files(&c2)),
        (to_text(&header), chunk_files(&chunks))
    );

    // records that aren't their square's own are dropped: a block past the square, a node of
    // the next square, a stroke starting in another
    let stray = Chunk {
        blocks: vec![block(8, 0, 0), block(-1, 0, 0)],
        modules: vec![laid("wall_run", 8, 0, 0, 0)],
        strokes: vec![stroke("path", &[[17, 3], [30, 3]])],
        ..read[0].clone()
    };
    let dropped = header.cells(&[stray]);
    assert!(
        dropped.blocks.is_empty() && dropped.modules.is_empty() && dropped.strokes.is_empty(),
        "{dropped:?}"
    );
    // a square with nothing but a laid module keeps its file
    assert!(!Chunk {
        map: "wide".into(),
        chunk: [1, 0],
        modules: vec![laid("wall_run", 0, 0, 0, 0)],
        ..Default::default()
    }
    .is_blank());

    // no lists and no header: no format, and no lists in the files
    let plain = Map {
        wfc: Default::default(),
        ..header
    };
    let (h3, c3) = plain.with_chunks(&Cells {
        blocks: vec![],
        strokes: vec![],
        modules: vec![],
        ..again
    });
    assert_eq!(h3.format, 0);
    assert!(c3
        .iter()
        .all(|c| c.blocks.is_empty() && c.modules.is_empty() && c.strokes.is_empty()));
}

#[test]
fn a_later_format_is_refused_and_format_4_is_read() {
    let (m, _) = hillside();
    let mut c = Content::default();
    let later = serde_json::to_value(Map {
        format: MAP_FORMAT + 1,
        ..m.clone()
    })
    .unwrap();
    assert_eq!(c.add(Space::Content, "maps/hillside.json", later).unwrap_err(), "maps/hillside.json: this map was made by a newer editor (format 6; this one reads up to 5)");
    let mut cells = m.cells(&[]);
    give_lists(&mut cells);
    let saved = Map {
        wfc: wfc(&["volume", "stroke"]),
        ..m.clone()
    }
    .with_rows(&cells);
    c.add(
        Space::Content,
        "maps/hillside.json",
        serde_json::to_value(&saved).unwrap(),
    )
    .unwrap();
    let read = c.maps.get("hillside").unwrap();
    assert_eq!(
        (
            read.format,
            read.blocks.len(),
            read.strokes.len(),
            read.modules.len()
        ),
        (4, 4, 2, 3)
    );
}

/// A project with the hillside's terrains and prop, and a few modules.
fn project() -> Content {
    let mut c = Content::default();
    // the default stroke styles' terrains: a path's dirt, a river's water
    for (t, walk) in [("grass", "walk"), ("stones", "walk"), ("dirt", "walk"), ("water", "water")] {
        c.terrains.put(
            Terrain {
                id: t.into(),
                pattern: t.into(),
                walk: walk.into(),
                ..Default::default()
            },
            Space::Content,
        );
    }
    c.props.put(
        Prop {
            id: "signpost".into(),
            name: "Signpost".into(),
            category: "sign".into(),
            footprint: [1, 1],
            height: 1.0,
            ..Default::default()
        },
        Space::Content,
    );
    let occupancy = |low: &str| {
        Some(Occupancy {
            low: low.into(),
            high: "0000".into(),
        })
    };
    let volume = |id: &str, low: &str, mirror: bool| Module {
        id: id.into(),
        mesh: format!("models/{id}.glb"),
        mirror,
        occupancy: occupancy(low),
        ..Default::default()
    };
    c.modules
        .put(volume("wall_outer_corner", "0001", true), Space::Content);
    c.modules
        .put(volume("wall_run", "0011", true), Space::Content);
    c.modules
        .put(volume("pillar", "0001", false), Space::Content);
    let sockets = Faces(
        [("prev", "rail"), ("next", "rail")]
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
    );
    c.modules.put(
        Module {
            id: "rail".into(),
            layer: ModuleLayer::Stroke,
            mesh: "models/rail.glb".into(),
            sockets,
            ..Default::default()
        },
        Space::Content,
    );
    c
}

fn said(c: &Content, m: &Map) -> Vec<String> {
    let mut c = c.clone();
    c.maps.put(m.clone(), Space::Content);
    c.validate()
        .into_iter()
        .filter(|p| p.starts_with("maps/hillside"))
        .collect()
}

#[test]
fn bad_lists_and_a_stale_module_are_said() {
    let (m, _) = hillside();
    let c = project();
    let mut cells = m.cells(&[]);
    give_lists(&mut cells);
    let good = Map {
        wfc: wfc(&["volume", "stroke"]),
        ..m.clone()
    }
    .with_rows(&cells);
    assert!(said(&c, &good).is_empty(), "{:?}", said(&c, &good));

    // a laid module whose id no module has: said with the map, the node and the id
    let mut stale = good.clone();
    stale.modules[1].module = "wall_gone".into();
    assert_eq!(
        said(&c, &stale),
        [r#"maps/hillside: modules: volume node [2, 1] slab 1: no such module "wall_gone" (renamed: `bake-maps --rename wall_gone=<new id>` names it anew on every map; deleted: `bake-maps --rename wall_gone=` lays its nodes again)"#]
    );

    let with = |f: &dyn Fn(&mut Map)| {
        let mut m = good.clone();
        f(&mut m);
        said(&c, &m)
    };
    type Edit = Box<dyn Fn(&mut Map)>;
    let cases: Vec<(&str, Edit)> = vec![
        ("it has blocks, strokes, modules and a wfc header, so its format is 4 (an older editor would drop them)", Box::new(|m| m.format = RAIL_FORMAT)),
        ("the block at 6, 3 is off the map", Box::new(|m| m.blocks.push(block(6, 3, 1)))),
        ("modules: volume node [7, 4] is off the map (nodes 0 to 6, 0 to 4)", Box::new(|m| m.modules.push(laid("wall_run", 7, 4, 1, 0)))),
        ("the blocks aren't in order (row by row, then up)", Box::new(|m| m.blocks.reverse())),
        ("two blocks at 0, 0 slab 1: one a place (a save keeps the first)", Box::new(|m| m.blocks.insert(0, block(0, 0, 1)))),
        ("the modules aren't in order (by layer, row by row, then up)", Box::new(|m| m.modules.reverse())),
        ("the strokes aren't in order (by style, then points)", Box::new(|m| m.strokes.reverse())),
        ("wfc detail: nothing on that layer: remove it", Box::new(|m| _ = m.wfc.insert("detail".into(), Wfc { seed: 1, v: 1 }))),
        ("the stroke layer has no wfc header (its seed and the solver's version)", Box::new(|m| _ = m.wfc.remove("stroke"))),
        ("wfc \"roof\": no such layer (volume, stroke, detail)", Box::new(|m| _ = m.wfc.insert("roof".into(), Wfc { seed: 1, v: 1 }))),
        ("wfc volume: v 0: the solver's version it was laid with, 1 or more", Box::new(|m| m.wfc.get_mut("volume").unwrap().v = 0)),
        ("modules: volume node [3, 1] slab 1: flipped, but \"pillar\" isn't to be mirrored (its \"mirror\")", Box::new(|m| m.modules[2] = ModulePut { flip: true, ..laid("pillar", 3, 1, 1, 0) })),
        ("modules: volume node [3, 1] slab 1: turn 4: 0 to 3", Box::new(|m| m.modules[2].turn = 4)),
        ("modules: volume node [3, 1] slab 1: \"rail\" is a stroke module", Box::new(|m| m.modules[2].module = "rail".into())),
        ("modules: volume node [3, 1] slab 60: a node is on slabs -21 to 59 (round blocks within levels -20 to 60)", Box::new(|m| m.modules[2].slab = 60)),
        ("modules: volume node [3, 1] slab -22: a node is on slabs -21 to 59 (round blocks within levels -20 to 60)", Box::new(|m| m.modules[2].slab = -22)),
        ("the block at 1, 1 slab 60: blocks are within levels -20 to 60", Box::new(|m| m.blocks[3].slab = 60)),
        // the cell 2, 0 is 4 levels up: slab 3 is its ground, slab 4 is open above it
        ("the block at 2, 0 slab 3 is in the ground (the cell's top is 4): a block fills open space", Box::new(|m| {
            m.blocks.extend([block(2, 0, 3), block(2, 0, 4)]);
            m.blocks.sort_by_key(Block::key);
        })),
        // a void opens the ground: a block in it is in open space, one under it isn't
        ("the block at 2, 1 slab 0 is in the ground (the cell's top is 4)", Box::new(|m| {
            m.voids.push(Void { at: [2, 1], from: 1, to: 3 });
            m.blocks.extend([block(2, 1, 0), block(2, 1, 1), block(2, 1, 2)]);
            m.blocks.sort_by_key(Block::key);
        })),
        ("the stroke \"path\" from [1, 1]: a stroke has two points or more", Box::new(|m| m.strokes[0].points.truncate(1))),
        ("the stroke \"path\" from [1, 1]: width 9: a path stroke is 1 to 4 cells wide", Box::new(|m| m.strokes[0].width = 9)),
        ("the stroke \"path\" from [1, 1]: width 5: a path stroke is 1 to 4 cells wide", Box::new(|m| m.strokes[0].width = 5)),
        ("the stroke \"moat\" from [1, 1]: no such style (fence, path, river, wall)", Box::new(|m| m.strokes[0].style = "moat".into())),
        ("the stroke \"path\" from [1, 1]: the point [5, 1] twice in a row: remove one", Box::new(|m| m.strokes[0].points.insert(1, [5, 1]))),
        ("the stroke \"path\" from [1, 1]: the point [5, 9] is off the map (half cells: 0 to 12, 0 to 8)", Box::new(|m| m.strokes[0].points[2] = [5, 9])),
    ];
    for (word, edit) in &cases {
        let p = with(edit.as_ref());
        assert!(
            p.len() == 1 && p[0].starts_with(&format!("maps/hillside: {word}")),
            "{word}:\n{p:#?}"
        );
    }
    // up to the world's top: a block on slab 59 reaches level 60, and its node there too (air
    // over it); at the bottom a block on -20 has its node on -21
    assert!(with(&|m: &mut Map| m.blocks[3].slab = 59).is_empty(), "{:?}", with(&|m: &mut Map| m.blocks[3].slab = 59));
    for slab in [58, 59, -21] {
        assert!(with(&|m: &mut Map| m.modules[2].slab = slab).is_empty(), "{slab}: {:?}", with(&|m: &mut Map| m.modules[2].slab = slab));
    }
    // a detail record's place is in half cells: twice the width and height is on the map
    let off = |x: i32, z: i32| -> Vec<String> {
        let edit = |m: &mut Map| m.modules.push(ModulePut { layer: ModuleLayer::Detail, ..laid("wall_run", x, z, 1, 0) });
        with(&edit).into_iter().filter(|p| p.contains("off the map")).collect()
    };
    assert!(off(12, 8).is_empty(), "{:?}", off(12, 8));
    assert_eq!(off(13, 8), ["maps/hillside: modules: detail node [13, 8] is off the map (half cells 0 to 12, 0 to 8)"]);
    // a chunked map keeps its lists in the chunk files
    let chunked = Map {
        chunk: 8,
        terrains: vec!["grass".into()],
        legend: Default::default(),
        terrain: vec![],
        levels: vec![],
        ..good.clone()
    };
    let p = said(&c, &chunked);
    for name in ["blocks", "strokes", "modules"] {
        assert!(
            p.contains(&format!(
                "maps/hillside: chunked, so its {name} go in the chunk files: remove them"
            )),
            "{p:?}"
        );
    }
}

/// A stroke's style is the world's: its terrain must be there and be water for a river only,
/// and a style of the world's own is checked with the settings.
#[test]
fn stroke_styles_are_the_worlds_and_their_terrains_are_checked() {
    let (m, _) = hillside();
    let mut cells = m.cells(&[]);
    give_lists(&mut cells);
    let good = Map {
        wfc: wfc(&["volume", "stroke"]),
        ..m.clone()
    }
    .with_rows(&cells);
    let mut c = project();
    c.terrains.remove("dirt");
    assert_eq!(
        said(&c, &good),
        [r#"maps/hillside: the stroke "path" from [1, 1]: its style's terrain "dirt": no such terrain"#]
    );
    // the world's own styles: a path of water, and a style of its own
    let mut c = project();
    let mut world = Settings::default();
    world.strokes.0.get_mut("path").unwrap().terrain = "water".into();
    world.strokes.0.insert(
        "moat".into(),
        StrokeStyle {
            kind: "ditch".into(),
            width: [3, 2],
            ..Default::default()
        },
    );
    c.settings.put(world, Space::Content);
    let mut p = c.validate();
    p.retain(|p| p.starts_with("settings/") || p.starts_with("maps/hillside"));
    assert_eq!(
        p,
        [
            r#"settings/world: strokes: "moat": kind "ditch": one of path, river, wall, fence"#,
            r#"settings/world: strokes: "moat": width 3 to 2: 1 to 8 cells, the least first"#,
        ]
    );
    let mut c2 = c.clone();
    c2.maps.put(good.clone(), Space::Content);
    assert_eq!(
        c2.validate().into_iter().filter(|p| p.starts_with("maps/hillside")).collect::<Vec<_>>(),
        [r#"maps/hillside: the stroke "path" from [1, 1]: its style's terrain "water" is water, and it's a path"#]
    );
    // the default styles aren't written in the world's file
    let text = to_text(&Settings::default());
    assert!(!text.contains("strokes"), "{text}");
}

/// A path's anchors: written in their words, on this map, on a path only, and in format 5; a
/// stroke module's style is one of the world's.
#[test]
fn anchors_and_module_styles_are_checked() {
    let (m, _) = hillside();
    let mut cells = m.cells(&[]);
    give_lists(&mut cells);
    let good = Map {
        wfc: wfc(&["volume", "stroke"]),
        ..m.clone()
    }
    .with_rows(&cells);
    let c = project();
    let anchored = |anchors: &[&str], river: bool| {
        let mut m = good.clone();
        let i = if river { 1 } else { 0 };
        m.strokes[i].anchors = anchors.iter().map(|a| a.to_string()).collect();
        m.format = CURVE_FORMAT;
        m
    };
    assert_eq!(said(&c, &anchored(&["cell:1,1", "cell:5,3"], false)), Vec::<String>::new());
    // anchors make a map format 5
    let mut old = anchored(&["cell:1,1"], false);
    let cells = old.cells(&[]);
    assert_eq!((cells.format(), old.format_for(&cells)), (CURVE_FORMAT, CURVE_FORMAT));
    old.format = WFC_FORMAT;
    assert_eq!(
        said(&c, &old),
        ["maps/hillside: it has strokes with anchors, so its format is 5 (an older editor would drop them)"]
    );
    assert_eq!(
        said(&c, &anchored(&["door", "actor:bo", "start", "cell:9,1"], false)),
        [
            r#"maps/hillside: the stroke "path" from [1, 1]: the anchor "door": cell:<x>,<z>, actor:<id> or start"#,
            r#"maps/hillside: the stroke "path" from [1, 1]: the anchor "actor:bo" isn't on this map"#,
            r#"maps/hillside: the stroke "path" from [1, 1]: the anchor "start" isn't on this map"#,
            r#"maps/hillside: the stroke "path" from [1, 1]: the anchor "cell:9,1" is off the map (9, 1)"#,
        ]
    );
    assert_eq!(
        said(&c, &anchored(&["cell:0,3"], true)),
        [r#"maps/hillside: the stroke "river" from [0, 7]: anchors: only a path joins anchors"#]
    );
    // a stroke module of a style the world hasn't
    let mut c2 = c.clone();
    c2.modules.put(
        Module {
            id: "moat_end".into(),
            layer: ModuleLayer::Stroke,
            style: "moat".into(),
            mesh: "models/moat_end.glb".into(),
            ..Default::default()
        },
        Space::Content,
    );
    assert!(c2.validate().contains(
        &r#"modules/moat_end: style "moat": no such stroke style (fence, path, river, wall)"#.to_string()
    ));
}

/// The chunk files' own checks (from disk): records that aren't the square's, out of order,
/// and a laid module whose id no module has.
#[test]
fn bad_lists_in_chunk_files_are_said() {
    let root = std::env::temp_dir().join(format!("bf-map-lists-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("content/data/maps/wide");
    std::fs::create_dir_all(&dir).unwrap();
    let m = Map {
        id: "wide".into(),
        name: "Wide".into(),
        width: 16,
        height: 4,
        chunk: 8,
        terrains: vec!["grass".into()],
        wfc: wfc(&["volume"]),
        format: WFC_FORMAT,
        ..Default::default()
    };
    let chunk = Chunk {
        map: "wide".into(),
        chunk: [0, 0],
        terrain: vec![vec![0; 8]; 4],
        levels: vec![vec![0; 8]; 4],
        blocks: vec![block(2, 1, 0), block(1, 1, 0), block(8, 0, 0)],
        modules: vec![laid("wall_run", 8, 0, 0, 0), laid("wall_gone", 1, 1, 0, 0)],
        ..Default::default()
    };
    std::fs::write(dir.join("0_0.json"), to_text(&chunk)).unwrap();
    let mut c = project();
    c.maps.put(m.clone(), Space::Content);
    let p = disk::check_chunks(&root, &c);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        p,
        [
            "maps/wide: chunk 0_0.json: the block at 8, 0 is outside its square of 8 cells: it's dropped",
            "maps/wide: chunk 0_0.json: modules: volume node [8, 0] isn't one of its square's nodes: it's dropped",
            "maps/wide: chunk 0_0.json: the blocks aren't in order (row by row, then up): a save puts them in order",
            r#"maps/wide: modules: volume node [1, 1] slab 0: no such module "wall_gone" (renamed: `bake-maps --rename wall_gone=<new id>` names it anew on every map; deleted: `bake-maps --rename wall_gone=` lays its nodes again)"#,
        ]
    );
}

/// The hint the content check gives after "no such module".
fn hint(id: &str) -> String {
    format!("renamed: `bake-maps --rename {id}=<new id>` names it anew on every map; deleted: `bake-maps --rename {id}=` lays its nodes again")
}

/// The chunked map "wide" (16 x 4 cells, one square of 8 laid) with its modules in a chunk
/// file under `root`, and the content with it.
fn wide_on_disk(root: &Path, c: &mut Content, modules: Vec<ModulePut>) {
    let dir = root.join("content/data/maps/wide");
    std::fs::create_dir_all(&dir).unwrap();
    let m = Map {
        id: "wide".into(),
        name: "Wide".into(),
        width: 16,
        height: 4,
        chunk: 8,
        terrains: vec!["grass".into()],
        wfc: wfc(&["volume"]),
        format: WFC_FORMAT,
        ..Default::default()
    };
    let chunk = Chunk {
        map: "wide".into(),
        chunk: [0, 0],
        terrain: vec![vec![0; 8]; 4],
        levels: vec![vec![0; 8]; 4],
        modules,
        ..Default::default()
    };
    std::fs::write(dir.join("0_0.json"), to_text(&chunk)).unwrap();
    c.maps.put(m, Space::Content);
}

/// A module id two maps lay (one in rows, one in chunk files) that no module has: one line
/// names both maps and their nodes, maps by id, ids in order, and what to do; a map laying only
/// the kit's modules isn't named, and each node's own line says what to do.
#[test]
fn a_stale_id_two_maps_lay_is_said_once_with_every_map() {
    let root = std::env::temp_dir().join(format!("bf-stale-two-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (m, _) = hillside();
    let mut cells = m.cells(&[]);
    give_lists(&mut cells);
    let good = Map {
        wfc: wfc(&["volume", "stroke"]),
        ..m.clone()
    }
    .with_rows(&cells);
    let mut c = project();
    // "wide" first: the lines still go by map id
    wide_on_disk(
        &root,
        &mut c,
        vec![laid("arch_gone", 1, 1, 0, 0), laid("wall_gone", 2, 1, 0, 0), laid("wall_gone", 3, 1, 0, 0)],
    );
    let mut stale = good.clone();
    stale.modules[1].module = "wall_gone".into();
    c.maps.put(stale, Space::Content);
    c.maps.put(Map { id: "clean".into(), ..good.clone() }, Space::Content);
    let lines = disk::check_stale_modules(&root, &c);
    let chunks = disk::check_chunks(&root, &c);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        lines,
        [
            format!("modules/arch_gone: no such module, and 1 map lays it: wide (volume node [1, 1] slab 0) ({})", hint("arch_gone")),
            format!(
                "modules/wall_gone: no such module, and 2 maps lay it: hillside (volume node [2, 1] slab 1), wide (volume node [2, 1] slab 0, volume node [3, 1] slab 0) ({})",
                hint("wall_gone")
            ),
        ]
    );
    // each node's own line, from the rows and from the chunk files
    let rows: Vec<String> = c.validate().into_iter().filter(|p| p.contains("no such module")).collect();
    assert_eq!(rows, [format!(r#"maps/hillside: modules: volume node [2, 1] slab 1: no such module "wall_gone" ({})"#, hint("wall_gone"))]);
    assert_eq!(
        chunks,
        [
            format!(r#"maps/wide: modules: volume node [1, 1] slab 0: no such module "arch_gone" ({})"#, hint("arch_gone")),
            format!(r#"maps/wide: modules: volume node [2, 1] slab 0: no such module "wall_gone" ({})"#, hint("wall_gone")),
            format!(r#"maps/wide: modules: volume node [3, 1] slab 0: no such module "wall_gone" ({})"#, hint("wall_gone")),
        ]
    );
}

/// A module deleted from the kit while maps lay it and another module's `not_next_to` names
/// it: each node and the list say what to do, and one line names every map, node and module
/// naming it. With the module back, nothing is said.
#[test]
fn a_module_deleted_from_the_kit_names_every_map_laying_it() {
    let root = std::env::temp_dir().join(format!("bf-stale-deleted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (m, _) = hillside();
    let mut cells = m.cells(&[]);
    give_lists(&mut cells);
    let good = Map {
        wfc: wfc(&["volume", "stroke"]),
        ..m.clone()
    }
    .with_rows(&cells);
    let mut kit = project();
    let mut corner = kit.modules.get("wall_outer_corner").unwrap().clone();
    corner.not_next_to = vec!["wall_run".into()];
    kit.modules.put(corner, Space::Content);
    kit.maps.put(good, Space::Content);
    wide_on_disk(&root, &mut kit, vec![laid("wall_run", 1, 1, 0, 0), laid("wall_outer_corner", 2, 1, 0, 0)]);
    assert_eq!(disk::check_stale_modules(&root, &kit), Vec::<String>::new(), "the kit has it");

    let mut c = kit.clone();
    c.modules.remove("wall_run");
    let lines = disk::check_stale_modules(&root, &c);
    let chunks = disk::check_chunks(&root, &c);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        lines,
        [format!(
            "modules/wall_run: no such module, and 2 maps lay it: hillside (volume node [3, 1] slab 1), wide (volume node [1, 1] slab 0); the not_next_to of wall_outer_corner names it ({})",
            hint("wall_run")
        )]
    );
    let p = c.validate();
    assert!(p.contains(&format!(r#"maps/hillside: modules: volume node [3, 1] slab 1: no such module "wall_run" ({})"#, hint("wall_run"))), "{p:#?}");
    assert!(
        p.contains(&r#"modules/wall_outer_corner: not_next_to "wall_run", no such module (renamed: write its new id here; deleted: take it out)"#.to_string()),
        "{p:#?}"
    );
    assert_eq!(chunks, [format!(r#"maps/wide: modules: volume node [1, 1] slab 0: no such module "wall_run" ({})"#, hint("wall_run"))]);
}

/// Every map the game ships reads and writes back to its very bytes (rows, or header and chunk
/// files): the new lists change nothing for a map without them.
#[test]
fn every_committed_map_writes_back_byte_for_byte() {
    let maps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/data/maps");
    let mut seen = 0;
    for e in std::fs::read_dir(&maps).unwrap().flatten() {
        let path = e.path();
        if path.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let was = text(&path);
        let m: Map = serde_json::from_str(&was).unwrap();
        let has_lists;
        if m.chunked() {
            let dir = maps.join(&m.id);
            let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|f| (f.file_name().to_string_lossy().to_string(), text(&f.path())))
                .filter(|(n, _)| n.ends_with(".json"))
                .collect();
            files.sort();
            let chunks: Vec<Chunk> = files
                .iter()
                .map(|(_, t)| serde_json::from_str(t).unwrap())
                .collect();
            let cells = m.cells(&chunks);
            has_lists =
                !(cells.blocks.is_empty() && cells.strokes.is_empty() && cells.modules.is_empty());
            let (header, again) = m.with_chunks(&cells);
            assert_eq!(to_text(&header), was, "{}", m.id);
            assert_eq!(chunk_files(&again), files, "{}", m.id);
        } else {
            let cells = m.cells(&[]);
            has_lists =
                !(cells.blocks.is_empty() && cells.strokes.is_empty() && cells.modules.is_empty());
            assert_eq!(to_text(&m.with_rows(&cells)), was, "{}", m.id);
        }
        // format 4 exactly where the lists are (the module kit's test map), older elsewhere
        assert_eq!(
            m.format >= WFC_FORMAT,
            has_lists || !m.wfc.is_empty(),
            "{}: format {}",
            m.id,
            m.format
        );
        seen += 1;
    }
    assert!(seen >= 3, "{seen} maps");
}
