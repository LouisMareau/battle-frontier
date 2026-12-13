//! The auto-detail layer kept up with its map (`world::detail_layer`, design note
//! `docs/research/auto-detail.md`, acceptance 26 to 29): detail follows edits to blocks and
//! strokes, laid again only within a window round what changed, every other record byte for
//! byte as it was; a re-roll changes the detail seed and the detail pieces, never the blocks,
//! the strokes or their pieces; the same edits and seed lay the same pieces.

use std::path::Path;

use content::{Block, Content, Faces, Map, Module, ModuleLayer, ModulePut, Space, Stroke, Terrain};
use world::auto_detail::{self, ends, Slot, SlotKind};
use world::detail_layer::{relay, reroll, RADIUS};
use world::WorldMap;

fn piece(id: &str, slot: &str, style: &str, needs: &[&str], sockets: &[(&str, &str)], weight: u32) -> Module {
    Module {
        id: id.into(),
        layer: ModuleLayer::Detail,
        slot: slot.into(),
        mesh: format!("models/{id}.glb"),
        weight,
        style: style.into(),
        needs: needs.iter().map(|s| s.to_string()).collect(),
        sockets: Faces(sockets.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
        ..Default::default()
    }
}

/// Three detail pieces: a lip along block tops (with a post where lips meet), a kerb along a
/// path's sides, a tuft on grass beside a path.
fn add_pieces(c: &mut Content) {
    for m in [
        piece("lip", "edge", "", &["block_top"], &[("start", "lip|none"), ("end", "lip|none")], 2),
        piece("lip_alt", "edge", "", &["block_top"], &[("start", "lip|none"), ("end", "lip|none")], 1),
        piece("lip_post", "vertex", "", &[], &[("join", "lip")], 1),
        piece("kerb", "edge", "path", &["path_side"], &[("start", "kerb|none"), ("end", "kerb|none")], 2),
        piece("tuft", "cell", "", &["grass_border"], &[], 2),
    ] {
        c.modules.put(m, Space::Content);
    }
}

/// A grass field 16 by 16 and content that knows grass and the pieces.
fn field() -> (WorldMap, Content) {
    let mut c = Content::default();
    c.terrains.put(Terrain { id: "grass".into(), name: "Grass".into(), pattern: "grass".into(), ..Default::default() }, Space::Content);
    add_pieces(&mut c);
    (WorldMap::new("t", "T", 16, 16, "grass"), c)
}

fn detail(map: &WorldMap) -> Vec<ModulePut> {
    map.modules.iter().filter(|p| p.layer == ModuleLayer::Detail).cloned().collect()
}

/// The slot a record stands in.
fn slot_of<'a>(slots: &'a [Slot], r: &ModulePut) -> Option<&'a Slot> {
    slots.iter().find(|s| s.at == r.at && s.slab == r.slab as i32 && !s.source.starts_with("hole:"))
}

/// Every record stands in a slot whose tags its piece needs.
fn all_fit(map: &WorldMap, content: &Content) {
    let slots = auto_detail::slots(map, content);
    for r in detail(map) {
        let m = content.modules.get(&r.module).unwrap();
        let fits = slots.iter().any(|s| s.at == r.at && s.slab == r.slab as i32 && m.needs.iter().all(|n| s.has(n)) && s.style == m.style);
        assert!(fits, "{r:?} stands where its needs aren't");
    }
}

/// A block put in, and the detail relaid after it: what it did.
fn put_block(map: &mut WorldMap, c: &Content, at: [i32; 2]) -> world::detail_layer::Relaid {
    let before = auto_detail::slots(map, c);
    map.add_block(Block { at, slab: 0, style: String::new() }, 0, 8, c).unwrap();
    relay(map, c, &before).unwrap()
}

/// The grid points within `RADIUS` cells of a slot's points: what a window may reach (one hop
/// along a run is a cell).
fn near(slots: &[&Slot], r: &ModulePut) -> bool {
    let p = (r.at[0].div_euclid(2), r.at[1].div_euclid(2));
    let reach = RADIUS as i32 + 1;
    slots.iter().any(|s| {
        let q = match s.kind {
            SlotKind::Edge => ends(s.at).0,
            _ => (s.at[0].div_euclid(2), s.at[1].div_euclid(2)),
        };
        (p.0 - q.0).abs() <= reach && (p.1 - q.1).abs() <= reach
    })
}

#[test]
fn detail_follows_block_edits_within_their_windows() {
    let (mut map, c) = field();
    let first = put_block(&mut map, &c, [3, 3]);
    assert!(first.put > 0 && first.unlaid.is_empty(), "{first:?}");
    let lips = detail(&map);
    assert!(lips.iter().any(|r| r.module == "lip"), "{lips:?}");
    all_fit(&map, &c);
    // a block far off: the first block's records stay byte for byte
    let before = auto_detail::slots(&map, &c);
    let second = put_block(&mut map, &c, [12, 12]);
    assert!(second.put > 0);
    let after = auto_detail::slots(&map, &c);
    let changed: Vec<&Slot> = after.iter().filter(|s| !before.contains(s)).collect();
    for r in &lips {
        assert!(detail(&map).contains(r), "{r:?} moved by an edit far from it");
    }
    for r in detail(&map).iter().filter(|r| !lips.contains(r)) {
        assert!(near(&changed, r), "{r:?} laid outside the window round the edit");
    }
    all_fit(&map, &c);
    // the first block taken out: its lips go, the second's stay
    let second_lips: Vec<ModulePut> = detail(&map).into_iter().filter(|r| !lips.contains(r)).collect();
    let before = auto_detail::slots(&map, &c);
    map.remove_block(3, 3, 0, &c).unwrap();
    let out = relay(&mut map, &c, &before).unwrap();
    assert!(out.taken >= lips.len(), "{out:?}");
    assert_eq!(detail(&map), second_lips);
    // an edit that changes no slot lays nothing
    let before = auto_detail::slots(&map, &c);
    assert_eq!(relay(&mut map, &c, &before).unwrap(), Default::default());
}

#[test]
fn a_relay_counts_its_solver_steps() {
    let (mut map, c) = field();
    let out = put_block(&mut map, &c, [5, 5]);
    assert!(out.groups > 0 && out.steps > 0, "a block's lips took no step: {out:?}");
    // nothing dirty: no window, no step
    let before = auto_detail::slots(&map, &c);
    let again = relay(&mut map, &c, &before).unwrap();
    assert_eq!((again.groups, again.steps), (0, 0), "{again:?}");
}

#[test]
fn detail_follows_stroke_edits_and_leaves_the_rest() {
    let (mut map, c) = field();
    put_block(&mut map, &c, [12, 2]);
    let lips = detail(&map);
    let before = auto_detail::slots(&map, &c);
    map.strokes.push(Stroke { style: "path".into(), points: vec![[3, 6], [9, 6]], ..Default::default() });
    let out = relay(&mut map, &c, &before).unwrap();
    assert!(out.unlaid.is_empty(), "{out:?}");
    let now = detail(&map);
    assert!(now.iter().any(|r| r.module == "kerb") && now.iter().any(|r| r.module == "tuft"), "{now:?}");
    for r in &lips {
        assert!(now.contains(r), "the block's {r:?} moved");
    }
    all_fit(&map, &c);
    // an edge piece is turned by its slot's frame: a quarter along z
    let slots = auto_detail::slots(&map, &c);
    for r in now.iter().filter(|r| r.module == "kerb") {
        let s = slot_of(&slots, r).unwrap();
        assert_eq!(r.turn % 2, u8::from(s.at[0] % 2 == 0), "{r:?}");
    }
    // the stroke deleted: its kerbs and tufts go, the lips stay
    let before = auto_detail::slots(&map, &c);
    map.strokes.clear();
    relay(&mut map, &c, &before).unwrap();
    assert_eq!(detail(&map), lips);
}

#[test]
fn the_same_edits_lay_the_same_detail() {
    let lay = || {
        let (mut map, c) = field();
        put_block(&mut map, &c, [3, 3]);
        put_block(&mut map, &c, [4, 3]);
        let before = auto_detail::slots(&map, &c);
        map.strokes.push(Stroke { style: "path".into(), points: vec![[2, 8], [10, 8]], ..Default::default() });
        relay(&mut map, &c, &before).unwrap();
        content::to_text(&map.to_record())
    };
    let one = lay();
    assert_eq!(lay(), one);
    assert!(one.contains("\"layer\": \"detail\""), "{one}");
}

fn committed() -> Content {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut content = Content::default();
    for (path, value) in content::disk::read_space(&root.join(Space::Content.dir())).unwrap() {
        content.add(Space::Content, &path, value).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
    add_pieces(&mut content);
    content.sort();
    content
}

/// The map's text without the detail layer: its records, its header.
fn without_detail(map: &WorldMap) -> String {
    let mut m: Map = map.to_record();
    m.wfc.remove(ModuleLayer::Detail.name());
    let mut text = content::to_text(&m);
    // the cells' records, the detail ones left out
    let lines: Vec<&str> = text.lines().filter(|l| !l.contains("\"layer\": \"detail\"")).collect();
    text = lines.join("\n");
    text
}

#[test]
fn a_reroll_changes_the_detail_and_nothing_else() {
    let c = committed();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps/railed_house.json");
    let record: Map = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut map = WorldMap::from_record(&record);
    world::bake::bake_buildings(&mut map.buildings, &c);
    // a block and a path where nothing stands
    let free = (0..map.height as i32).flat_map(|z| (0..map.width as i32).map(move |x| (x, z))).filter(|&(x, z)| map.diggable(x, z, &c).is_ok() && !map.buildings.iter().any(|b| b.has(x - b.at[0], z - b.at[1]))).collect::<Vec<_>>();
    let (bx, bz) = free[0];
    put_block(&mut map, &c, [bx, bz]);
    let before = auto_detail::slots(&map, &c);
    let (px, pz) = free[free.len() / 2];
    map.strokes.push(Stroke { style: "path".into(), points: vec![[px, pz]], ..Default::default() });
    relay(&mut map, &c, &before).unwrap();
    let walls = without_detail(&map);
    let blocks = map.blocks.clone();
    let strokes = map.strokes.clone();
    let other: Vec<ModulePut> = map.modules.iter().filter(|p| p.layer != ModuleLayer::Detail).cloned().collect();
    let text = content::to_text(&map.to_record());
    let mut seen = vec![text.clone()];
    // the pieces of the layer's own groups (not the railings), roll by roll
    let own = |map: &WorldMap| detail(map).into_iter().filter(|r| ["lip", "lip_alt", "lip_post", "kerb", "tuft"].contains(&r.module.as_str())).collect::<Vec<_>>();
    let mut owns = vec![own(&map)];
    for k in 1..=3 {
        let (laid, baked) = reroll(&mut map, &c).unwrap();
        assert!(laid.unlaid.is_empty() && baked.failed.is_empty(), "{laid:?} {baked:?}");
        assert_eq!(map.detail_seed(), k, "the seed goes up by one");
        assert_eq!(without_detail(&map), walls, "a re-roll moved something that isn't detail");
        assert_eq!((&map.blocks, &map.strokes), (&blocks, &strokes));
        assert_eq!(map.modules.iter().filter(|p| p.layer != ModuleLayer::Detail).cloned().collect::<Vec<_>>(), other);
        all_fit(&map, &c);
        seen.push(content::to_text(&map.to_record()));
        owns.push(own(&map));
    }
    assert!(owns[1..].windows(2).any(|w| w[0] != w[1]), "a re-roll lays the layer's own pieces otherwise, not only the railings: {owns:?}");
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "each re-roll lays the detail otherwise");
    // the same seed, the same detail: the map read back and rolled from the same seed again
    let mut again = WorldMap::from_record(&serde_json::from_str::<Map>(&seen[2]).unwrap());
    let mut once = WorldMap::from_record(&serde_json::from_str::<Map>(&seen[2]).unwrap());
    reroll(&mut again, &c).unwrap();
    reroll(&mut once, &c).unwrap();
    assert_eq!(content::to_text(&again.to_record()), content::to_text(&once.to_record()));
    assert_eq!(content::to_text(&again.to_record()), seen[3]);
}

/// The words of a piece's socket on a face, `none` when nothing stands there.
fn words(c: &Content, r: Option<&ModulePut>, face: &str) -> Vec<String> {
    match r {
        None => vec!["none".into()],
        Some(r) => c.modules.get(&r.module).and_then(|m| m.sockets.get(face)).map_or(vec![], |w| w.split('|').map(String::from).collect()),
    }
}

/// Pieces put by hand are never laid again: a block edit whose window covers them leaves each
/// byte for byte, alone in its slot (one that doesn't fit its slot too), and the pieces laid
/// round them mate with them.
#[test]
fn pieces_put_by_hand_stay_as_they_are() {
    let (mut map, c) = field();
    put_block(&mut map, &c, [3, 3]);
    // the first block's lips put by hand as the other lip; a kerb (a path's piece, which
    // doesn't fit a block top) put by hand on one of its edges with none
    let tops: Vec<Slot> = auto_detail::slots(&map, &c).into_iter().filter(|s| s.has("block_top")).collect();
    assert_eq!(tops.len(), 4, "{tops:?}");
    let mut hand: Vec<ModulePut> = vec![];
    for s in &tops {
        let mine = map.modules.iter().position(|r| r.layer == ModuleLayer::Detail && r.at == s.at && r.slab as i32 == s.slab);
        let turn = u8::from(s.at[0] % 2 == 0);
        let put = match mine {
            Some(i) => {
                let r = map.modules.remove(i);
                ModulePut { module: if r.module == "lip" { "lip_alt".into() } else { "lip".into() }, by_hand: true, ..r }
            }
            None => ModulePut { layer: ModuleLayer::Detail, at: s.at, slab: s.slab as content::Level, module: "kerb".into(), turn, flip: false, by_hand: true },
        };
        hand.push(put.clone());
        map.modules.push(put);
    }
    if !hand.iter().any(|r| r.module == "kerb") {
        // every top had a lip: the first one's becomes a kerb, which doesn't fit
        let r = map.modules.iter_mut().find(|r| r.by_hand).unwrap();
        r.module = "kerb".into();
        hand[0] = r.clone();
    }
    map.modules.sort_by(|a, b| a.place().cmp(&b.place()));
    // a block beside it: the slots round the first block change, its tops are in the window
    let out = put_block(&mut map, &c, [4, 3]);
    assert!(out.groups > 0 && out.unlaid.is_empty(), "{out:?}");
    let now = detail(&map);
    for h in &hand {
        assert!(now.contains(h), "{h:?} put by hand was laid again: {now:?}");
        let there: Vec<&ModulePut> = now.iter().filter(|r| r.at == h.at && r.slab == h.slab).collect();
        assert_eq!(there, [h], "only the piece put by hand stands there");
    }
    // the edges laid round them mate with the posts at their ends, and the posts with them
    let slots = auto_detail::slots(&map, &c);
    for e in now.iter().filter(|r| slot_of(&slots, r).is_some_and(|s| s.kind == SlotKind::Edge) && r.module != "kerb") {
        let (a, b) = ends(e.at);
        for (face, p) in [("start", a), ("end", b)] {
            let post = now.iter().find(|r| r.at == [2 * p.0, 2 * p.1] && r.slab == e.slab);
            let (x, y) = (words(&c, Some(e), face), words(&c, post, "join"));
            assert!(x.iter().any(|w| y.contains(w)), "{e:?} at {p:?} meets {post:?}");
        }
    }
    for r in now.iter().filter(|r| !r.by_hand) {
        let s = slot_of(&slots, r).unwrap();
        let m = c.modules.get(&r.module).unwrap();
        assert!(m.needs.iter().all(|n| s.has(n)), "{r:?}");
    }
}
