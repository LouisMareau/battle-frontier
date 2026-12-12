use super::super::tests::{block, module, plain_kit, random_map, root, tagged};
use super::super::{nodes_of, solve_whole};
use super::*;
use crate::wfc::Dice;
use content::{Module, Occupancy, RecipeNode};

fn rules(kit: &Kit) -> Rules<'_> {
    Rules { kit, recipes: vec![], globals: &no_globals, growth: GROWTH }
}

/// Puts a block in or takes it out, as the editor's tools do, without their refusals.
fn toggle(m: &mut WorldMap, x: i32, z: i32, s: Level) {
    match m.blocks.binary_search_by_key(&(z, x, s), content::Block::key) {
        Ok(i) => {
            m.blocks.remove(i);
        }
        Err(i) => m.blocks.insert(i, block(x, z, s)),
    }
}

fn volume(m: &WorldMap) -> Vec<&ModulePut> {
    m.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).collect()
}

/// Every node holding a block has one module, it fills exactly those blocks, and every two
/// side by side mate.
fn fully_laid(m: &WorldMap, kit: &Kit, case: &str) {
    let dual = Dual::of(m).unwrap();
    let laid = volume(m);
    assert_eq!(laid.iter().map(|p| DualNode { at: p.at, slab: p.slab }).collect::<Vec<_>>(), dual.nodes, "{case}: a module at each node, no other");
    let vs: Vec<&content::ModuleVariant> = laid.iter().map(|p| &kit.variants()[kit.index_of(&p.module, p.turn, p.flip).unwrap() as usize]).collect();
    for (i, v) in vs.iter().enumerate() {
        assert_eq!(v.occupancy, dual.codes[i], "{case}: {:?}", dual.nodes[i]);
        for e in dual.graph.out(i as Node) {
            assert!(v.mates(e.dir as usize, vs[e.to as usize]), "{case}: {:?} {} {:?}", v.key(), e.dir, vs[e.to as usize].key());
        }
    }
}

/// The volume records outside an area.
fn outside<'m>(m: &'m WorldMap, area: &Area) -> Vec<&'m ModulePut> {
    volume(m).into_iter().filter(|p| !area.contains(DualNode { at: p.at, slab: p.slab })).collect()
}

/// Random kits of plain and tagged modules, random blocks laid whole with them (so the ring
/// round any window is a random mix of tagged pieces), then blocks put and taken at random:
/// each window lays, the same twice, nothing outside it moves, and the whole stays laid.
#[test]
fn random_tagged_rings_never_fail_on_sockets() {
    let mut dice = Dice::new(41);
    let (mut edits, mut tagged_laid) = (0, 0);
    for round in 0..8 {
        let mut modules = plain_kit();
        modules.extend(tagged(&mut dice, 30));
        let kit = Kit::new(&modules, ModuleLayer::Volume).unwrap();
        let mut m = random_map(&mut dice, 8, 6);
        m.modules = solve_whole(&m, &kit, round).unwrap().expect("plain modules always solve");
        tagged_laid += m.modules.iter().filter(|p| p.module.starts_with("tagged_")).count();
        for k in 0..15 {
            let case = format!("round {round} edit {k}");
            let (x, z, s) = (dice.below(8) as i32, dice.below(6) as i32, dice.below(4) as Level);
            toggle(&mut m, x, z, s);
            let before = m.clone();
            let laid = solve_window(&m, &rules(&kit), &[(x, z, s)]).unwrap().unwrap_or_else(|u| panic!("{case}: unsolved {u:?}"));
            assert_eq!(solve_window(&m, &rules(&kit), &[(x, z, s)]).unwrap().unwrap(), laid, "{case}: the same edit, the same modules");
            assert!(touched(&[(x, z, s)]).iter().all(|&n| laid.area.contains(n)), "{case}: the edit is in its window");
            commit(&mut m, &laid);
            assert_eq!(outside(&m, &laid.area), outside(&before, &laid.area), "{case}: a record outside the window moved");
            assert_eq!(m.blocks, before.blocks);
            fully_laid(&m, &kit, &case);
            edits += 1;
        }
    }
    assert!(edits == 120 && tagged_laid > 100, "rings with tagged pieces in them: {tagged_laid}");
}

fn game() -> (content::Content, Kit) {
    let content = content::disk::load(&root());
    let kit = super::super::kit(&content).unwrap();
    (content, kit)
}

fn house(content: &content::Content) -> WorldMap {
    WorldMap::from_record(content.maps.get("block_house").expect("the house's test map"))
}

/// The starter kit has no global constraint: every block the editor's tools put or take away
/// on the test house lays, and the map saves and reads back the same.
#[test]
fn with_the_starter_kit_a_paint_or_remove_always_commits() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    let mut m = house(&content);
    fully_laid(&m, &kit, "the house as committed");
    let mut dice = Dice::new(9);
    let mut done = 0;
    while done < 60 {
        let (x, z, s) = (dice.below(12) as i32, dice.below(10) as i32, dice.below(5) as Level);
        let did = if m.block_at(x, z, s).is_some() { m.remove_block(x, z, s, &content).is_ok() } else { m.add_block(block(x, z, s), -20, 30, &content).is_ok() };
        if !did {
            continue;
        }
        let before = m.clone();
        let laid = relay(&mut m, &r, &[(x, z, s)]).unwrap().unwrap_or_else(|u| panic!("edit {done} at {x},{z} slab {s}: unsolved {u:?}"));
        assert_eq!(outside(&m, &laid.area), outside(&before, &laid.area));
        fully_laid(&m, &kit, &format!("edit {done}"));
        let text = content::to_text(&m.to_record());
        assert_eq!(content::to_text(&WorldMap::from_record(&m.to_record()).to_record()), text, "edit {done}: saved and read back the same");
        done += 1;
    }
}

/// The saved text's lines that differ, either way (as many times as they differ), a list's
/// comma aside (the last record of a list has none: putting one after it gives it one).
fn changed_lines(a: &str, b: &str) -> Vec<String> {
    let lines = |t: &str| -> Vec<String> { t.lines().map(|l| l.trim_end_matches(',').to_string()).collect() };
    let (mut a, mut b) = (lines(a), lines(b));
    a.sort_unstable();
    b.sort_unstable();
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < a.len() || j < b.len() {
        match (a.get(i), b.get(j)) {
            (Some(x), Some(y)) if x == y => (i, j) = (i + 1, j + 1),
            (Some(x), Some(y)) if x < y => {
                out.push(x.to_string());
                i += 1;
            }
            (_, Some(y)) if i >= a.len() || a[i] > *y => {
                out.push(y.to_string());
                j += 1;
            }
            (Some(x), _) => {
                out.push(x.to_string());
                i += 1;
            }
            (None, _) => unreachable!(),
        }
    }
    out
}

/// One block put on or taken from the test house: the saved file's diff is that block's line
/// and module records of nodes in the window, nothing else.
#[test]
fn a_one_block_edits_saved_diff_is_its_window() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    for (x, z, s) in [(4, 3, 3), (9, 7, 0), (6, 2, 1)] {
        let mut m = house(&content);
        let before = content::to_text(&m.to_record());
        if m.block_at(x, z, s).is_some() {
            m.remove_block(x, z, s, &content).unwrap();
        } else {
            m.add_block(block(x, z, s), -20, 30, &content).unwrap();
        }
        let laid = relay(&mut m, &r, &[(x, z, s)]).unwrap().unwrap();
        let after = content::to_text(&m.to_record());
        let diff = changed_lines(&before, &after);
        let block_line = |l: &str| serde_json::from_str::<serde_json::Value>(l.trim().trim_end_matches(',')).is_ok_and(|b| b.get("layer").is_none() && b["at"] == serde_json::json!([x, z]) && b["slab"] == serde_json::json!(s));
        assert_eq!(diff.iter().filter(|l| block_line(l)).count(), 1, "{x},{z},{s}: the block's line: {diff:#?}");
        let mut modules = 0;
        for l in diff.iter().filter(|l| !block_line(l)) {
            let p: ModulePut = serde_json::from_str(l.trim().trim_end_matches(',')).unwrap_or_else(|e| panic!("{x},{z},{s}: a line not a module record ({e}): {l}"));
            assert!(laid.area.contains(DualNode { at: p.at, slab: p.slab }), "{x},{z},{s}: {l} is outside the window");
            modules += 1;
        }
        assert!(modules >= 8, "{x},{z},{s}: the nodes round the block changed: {diff:#?}");
    }
}

/// A module put by hand round an edit stays as it was, though the window round it is laid.
#[test]
fn a_module_put_by_hand_stays() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    let mut m = house(&content);
    // a wall, and a block put a cell or two from it (not one of its own eight)
    let (i, change) = m
        .modules
        .iter()
        .enumerate()
        .filter(|(_, p)| ["house_wall", "house_window"].contains(&p.module.as_str()))
        .flat_map(|(i, p)| (-2..=2).flat_map(move |dz| (-2..=2).map(move |dx| (i, (p.at[0] + dx, p.at[1] + dz, p.slab)))))
        .find(|&(i, change)| {
            let n = DualNode { at: m.modules[i].at, slab: m.modules[i].slab };
            !touched(&[change]).contains(&n) && m.clone().add_block(block(change.0, change.1, change.2), -20, 30, &content).is_ok()
        })
        .expect("a wall round an edit");
    assert!(Area::round(&touched(&[change]), GROWTH.r).contains(DualNode { at: m.modules[i].at, slab: m.modules[i].slab }));
    // the other of wall and window, put by hand
    m.modules[i].module = if m.modules[i].module == "house_wall" { "house_window" } else { "house_wall" }.into();
    m.modules[i].by_hand = true;
    let kept = m.modules[i].clone();
    m.add_block(block(change.0, change.1, change.2), -20, 30, &content).unwrap();
    for seed in 0..8 {
        let mut m = m.clone();
        m.wfc.get_mut(LAYER).unwrap().seed = seed;
        let laid = relay(&mut m, &r, &[change]).unwrap().unwrap();
        assert!(laid.area.contains(DualNode { at: kept.at, slab: kept.slab }));
        assert!(m.modules.contains(&kept), "seed {seed}");
    }
}

/// A long wall two blocks high, laid plain, and a kit with a brick wall piece besides; the
/// brick's variants.
fn brick_wall() -> (WorldMap, Kit, Vec<Variant>) {
    let mut modules = plain_kit();
    modules.push(module("brick", 0b0011_0011, true, false, &[("west", "brick".into()), ("east", "brick".into())]));
    let kit = Kit::new(&modules, ModuleLayer::Volume).unwrap();
    let mut m = WorldMap::new("wall", "Wall", 28, 5, "grass");
    m.level.fill(0);
    for x in 1..=25 {
        for s in 0..2 {
            m.blocks.push(block(x, 2, s));
        }
    }
    m.blocks.sort_by_key(content::Block::key);
    let dual = Dual::of(&m).unwrap();
    m.modules = dual
        .nodes
        .iter()
        .zip(&dual.codes)
        .map(|(n, &c)| {
            let v = kit.variants().iter().find(|v| v.occupancy == c && v.module.starts_with("plain_")).unwrap();
            ModulePut { layer: ModuleLayer::Volume, at: n.at, slab: n.slab, module: v.module.clone(), turn: v.turn, flip: v.flip, by_hand: false }
        })
        .collect();
    let bricks = (0..kit.variants().len() as Variant).filter(|&v| kit.variants()[v as usize].module == "brick").collect();
    (m, kit, bricks)
}

/// With a global constraint a window can fail: here at least `min` bricks, none laid
/// outside. The window grows until it holds enough wall for them; asked for more than the map
/// has room for, it grows to `r_max` and then lays nothing, the bake as it was (D2).
#[test]
fn a_kit_with_a_min_count_grows_the_window_then_keeps_the_bake() {
    let (mut m, kit, bricks) = brick_wall();
    let change = (13, 2, 2);
    toggle(&mut m, change.0, change.1, change.2);
    let dual = Dual::of(&m).unwrap();
    let brick_codes: Vec<u8> = bricks.iter().map(|&v| kit.variants()[v as usize].occupancy).collect();
    let room = |r: u32| {
        let area = Area::round(&touched(&[change]), r);
        dual.nodes.iter().zip(&dual.codes).filter(|&(n, c)| area.contains(*n) && brick_codes.contains(c)).count() as u32
    };
    let (at2, at4) = (room(2), room(4));
    assert!(at4 > at2 && at2 > 0, "{at2} {at4}");
    let counted = |min: u32| {
        let bricks = bricks.clone();
        move |d: &Dual| vec![Global::Count { nodes: (0..d.nodes.len() as Node).collect(), set: bricks.clone(), min, max: d.nodes.len() as u32, offset: 0 }]
    };
    let grows = counted(at2 + 1);
    let r = Rules { kit: &kit, recipes: vec![], globals: &grows, growth: GROWTH };
    let mut grown = m.clone();
    let laid = relay(&mut grown, &r, &[change]).unwrap().expect("a wider window has room for the bricks");
    assert_eq!(laid.area.r, 4, "r 2 can't hold them");
    assert!(laid.modules.iter().filter(|p| p.module == "brick").count() as u32 > at2);
    assert_eq!(outside(&grown, &laid.area), outside(&m, &laid.area));
    fully_laid(&grown, &kit, "grown");
    // more than there's room for: no window can, the bake stays
    let never = counted(dual.codes.iter().filter(|c| brick_codes.contains(c)).count() as u32 + 1);
    let r = Rules { kit: &kit, recipes: vec![], globals: &never, growth: GROWTH };
    let mut kept = m.clone();
    let u = relay(&mut kept, &r, &[change]).unwrap().expect_err("no window has room");
    assert_eq!(u.r, GROWTH.r_max, "grown to r_max first");
    assert!(matches!(u.why, Why::Conflict(_)), "{:?}", u.why);
    assert_eq!((&kept.modules, &kept.wfc), (&m.modules, &m.wfc), "nothing laid, the old bake kept");
    assert!(touched(&[change]).iter().filter(|n| dual.index(**n).is_some()).all(|n| u.nodes.contains(n)), "the edit's nodes are marked unsolved");
    assert!(u.nodes.is_sorted());
    // and it isn't luck: the same again
    assert_eq!(solve_window(&m, &r, &[change]).unwrap().unwrap_err(), u);
}

/// A window's seed is the map's, the layer header's and the window origin's: another map or a
/// re-roll lays its own.
#[test]
fn the_seed_is_the_maps_the_headers_and_the_windows() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    let mut m = house(&content);
    m.add_block(block(4, 3, 3), -20, 30, &content).unwrap();
    let a = solve_window(&m, &r, &[(4, 3, 3)]).unwrap().unwrap();
    let mut renamed = m.clone();
    renamed.id = "block_house_2".into();
    let mut rerolled = m.clone();
    rerolled.wfc.get_mut(LAYER).unwrap().seed += 1;
    let seeds: Vec<u64> = [&renamed, &rerolled].iter().map(|m| solve_window(m, &r, &[(4, 3, 3)]).unwrap().unwrap().seed).collect();
    assert!(seeds.iter().all(|&s| s != a.seed), "{seeds:?} {}", a.seed);
    let first = &a.modules[0];
    assert_eq!(a.seed, seed_of(&m, m.wfc[LAYER].seed, DualNode { at: first.at, slab: first.slab }), "the origin is the window's first node");
}

/// A window is 2 cells round each of the edit's nodes and a slab up and down, then 4 and 2,
/// 6 and 3...; one block touches its eight nodes.
#[test]
fn a_window_is_r_cells_across_and_half_as_many_slabs_up_and_down() {
    let n = DualNode { at: [5, 5], slab: 3 };
    assert_eq!(Area::round(&[n], 2).nodes.len(), 5 * 5 * 3);
    assert_eq!(Area::round(&[n], 4).nodes.len(), 9 * 9 * 5);
    assert_eq!(Area::round(&[n], 6).nodes.len(), 13 * 13 * 7);
    let a = Area::round(&[n], 2);
    assert!(a.contains(DualNode { at: [3, 7], slab: 2 }) && a.contains(DualNode { at: [7, 3], slab: 4 }));
    assert!(!a.contains(DualNode { at: [5, 5], slab: 5 }) && !a.contains(DualNode { at: [8, 5], slab: 3 }));
    assert!(a.nodes.is_sorted());
    assert_eq!(touched(&[(4, 4, 3)]), [[4, 4], [5, 4], [4, 5], [5, 5]].into_iter().flat_map(|at| [2, 3].map(|slab| DualNode { at, slab })).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>());
}

/// What an old window left unsolved (D2) is laid with the next edit, however far: nodes with
/// no module, a module that no longer fills its blocks, a module where no block is left.
#[test]
fn what_was_left_unsolved_is_laid_with_the_next_edit() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    let mut m = house(&content);
    // the east wing's modules gone, one of the back wing's wrong, one where there's nothing
    m.modules.retain(|p| p.at[0] < 7);
    let wrong = m.modules.iter().position(|p| p.at[1] <= 1 && p.module != "solid").unwrap();
    m.modules[wrong].module = "solid".into();
    m.modules.push(ModulePut { layer: ModuleLayer::Volume, at: [11, 9], slab: 4, module: "house_wall".into(), turn: 0, flip: false, by_hand: false });
    m.modules.sort_by(|a, b| a.key().cmp(&b.key()));
    m.add_block(block(0, 9, 0), -20, 30, &content).unwrap();
    relay(&mut m, &r, &[(0, 9, 0)]).unwrap().unwrap();
    fully_laid(&m, &kit, "laid again");
}

/// Only blocks taken away: their modules go, and nothing else is laid.
#[test]
fn taking_the_last_blocks_away_takes_their_modules() {
    let (_, kit) = game();
    let mut m = WorldMap::new("t", "Test", 4, 4, "grass");
    m.blocks = vec![block(1, 1, 0)];
    relay(&mut m, &rules(&kit), &[(1, 1, 0)]).unwrap().unwrap();
    assert_eq!(volume(&m).len(), 8);
    assert_eq!(m.wfc[LAYER], content::Wfc { seed: FIRST_SEED, v: content::WFC_VERSION });
    m.blocks.clear();
    let laid = relay(&mut m, &rules(&kit), &[(1, 1, 0)]).unwrap().unwrap();
    assert!(laid.modules.is_empty() && m.modules.is_empty());
}

/// The turn a recipe's pattern is tried in is the blocks' turn: turning a map's blocks a
/// quarter clockwise turns each node's place as `turned` and its code as `turn_code`.
#[test]
fn a_patterns_turn_is_the_blocks_turn() {
    let mut dice = Dice::new(3);
    for _ in 0..10 {
        let m = random_map(&mut dice, 6, 4);
        let mut t = WorldMap::new("t", "Test", 4, 6, "grass");
        t.level.fill(0);
        // cell (x, z) turned round the origin is (-z - 1, x); moved 4 east
        t.blocks = m.blocks.iter().map(|b| block(4 - b.at[1] - 1, b.at[0], b.slab)).collect();
        t.blocks.sort_by_key(content::Block::key);
        for n in nodes_of(&m) {
            let [x, z, s] = turned([n.at[0], n.at[1], n.slab as i32], 1);
            assert_eq!(code(&t, DualNode { at: [x + 4, z], slab: s as Level }), turn_code(code(&m, n)), "{n:?}");
        }
    }
}

fn flat_top(at: [i32; 3], tag: &str) -> RecipeNode {
    RecipeNode { at, occupancy: Occupancy { low: "1111".into(), high: "0000".into() }, tag: tag.into() }
}

/// A chimney recipe: the middle of three flat tops in a row gets a chimney.
fn chimney_recipe(turns: bool) -> Recipe {
    Recipe { id: "chimney".into(), layer: ModuleLayer::Volume, turns, pattern: vec![flat_top([0, 0, 0], "chimney"), flat_top([-1, 0, 0], ""), flat_top([1, 0, 0], "")] }
}

/// Recipes as data: where the blocks show the pattern (turned too, if it turns), its tagged
/// node may only take a module with the tag; elsewhere the solver picks as it likes.
#[test]
fn a_recipe_forces_its_tag_where_its_pattern_is() {
    let mut modules: Vec<Module> = plain_kit();
    modules.push(module("chimney", 0b0000_1111, true, false, &[("north", "chimney".into())]));
    let kit = Kit::new(&modules, ModuleLayer::Volume).unwrap();
    // a slab of blocks 6 cells long, 2 deep: the nodes between its rows are flat tops
    let slab = |long_x: bool| {
        let mut m = WorldMap::new("t", "Test", 9, 9, "grass");
        m.level.fill(0);
        for a in 1..=6 {
            for b in 1..=2 {
                m.blocks.push(if long_x { block(a, b, 0) } else { block(b, a, 0) });
            }
        }
        m.blocks.sort_by_key(content::Block::key);
        m
    };
    let every = |m: &WorldMap| -> Vec<(i32, i32, Level)> { m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect() };
    let turning = chimney_recipe(true);
    let along = |i: i32, long_x: bool| if long_x { DualNode { at: [i, 2], slab: 0 } } else { DualNode { at: [2, i], slab: 0 } };
    for long_x in [true, false] {
        let m = slab(long_x);
        for i in 1..=7 {
            let want: &[&str] = if (3..=5).contains(&i) { &["chimney"] } else { &[] };
            assert_eq!(forced(&m, &[&turning], along(i, long_x)), want, "node {i}, along x {long_x}");
        }
        // not turned, it's along x only
        let fixed = chimney_recipe(false);
        assert_eq!(forced(&m, &[&fixed], along(4, long_x)).is_empty(), !long_x);
        // laid from nothing: the recipe's nodes are chimneys, whatever the seed
        for seed in 0..6 {
            let mut m = m.clone();
            m.wfc.insert(LAYER.into(), content::Wfc { seed, v: content::WFC_VERSION });
            let r = Rules { kit: &kit, recipes: vec![&turning], globals: &no_globals, growth: GROWTH };
            let all = every(&m);
            relay(&mut m, &r, &all).unwrap().unwrap();
            fully_laid(&m, &kit, "the slab");
            for i in 3..=5 {
                let n = along(i, long_x);
                assert!(m.modules.iter().any(|p| p.at == n.at && p.slab == n.slab && p.module == "chimney"), "seed {seed} node {i}");
            }
        }
    }
    // a recipe whose tag no module there carries is passed over, never a failure
    let mut m = slab(true);
    let wrong = Recipe { pattern: vec![flat_top([0, 0, 0], "spire"), flat_top([1, 0, 0], "")], ..chimney_recipe(true) };
    assert_eq!(forced(&m, &[&wrong], along(3, true)), ["spire"]);
    let r = Rules { kit: &kit, recipes: vec![&wrong], globals: &no_globals, growth: GROWTH };
    let all = every(&m);
    relay(&mut m, &r, &all).unwrap().expect("a recipe that can't apply changes nothing");
    fully_laid(&m, &kit, "spire");
    // and the content check says so of the record
    assert_eq!(wrong.kit_problems(&modules).len(), 1);
    assert_eq!(chimney_recipe(true).kit_problems(&modules), Vec::<String>::new());
}

/// The map as saved: what "unchanged" means for a failed solve, byte for byte.
fn saved(m: &WorldMap) -> String {
    content::to_text(&m.to_record())
}

/// A message for the user: no debug dump in it.
fn readable(text: &str) {
    for bad in ["{", "}", "Some(", "None", "Conflict", "DualNode", "?", "Initial", "Budget("] {
        assert!(!text.contains(bad), "{bad:?} in {text}");
    }
}

type BrokenCase<'a> = (&'a dyn Fn(&Dual) -> Vec<Global>, &'a [&'a str]);

/// Deliberately broken kits (D-1): a count no window has room for, a run rule nothing can
/// keep, and a kit with no piece for one shape. Each says which cells and which rule, in plain
/// words, and the map is saved exactly as it was.
#[test]
fn a_broken_kit_says_which_cells_and_rule_and_leaves_the_map_as_it_was() {
    let (mut m, kit, bricks) = brick_wall();
    let change = (13, 2, 2);
    toggle(&mut m, change.0, change.1, change.2);
    let dual = Dual::of(&m).unwrap();
    // at least one brick more than the wall has room for
    let room = dual.codes.iter().filter(|&&c| bricks.iter().any(|&v| kit.variants()[v as usize].occupancy == c)).count() as u32;
    let never = |d: &Dual| vec![Global::Count { nodes: (0..d.nodes.len() as Node).collect(), set: bricks.clone(), min: room + 1, max: d.nodes.len() as u32, offset: 0 }];
    // no more than 2 pieces of any kind in a row along the wall's bottom row: nothing keeps it
    let row = |d: &Dual| {
        let chain: Vec<Node> = d.nodes.iter().enumerate().filter(|(_, n)| n.at[1] == 2 && n.slab == 0).map(|(i, _)| i as Node).collect();
        vec![Global::MaxRun { chain, set: (0..kit.variants().len() as Variant).collect(), max_len: 2, head: 0, tail: 0, ring: false }]
    };
    let cases: [BrokenCase; 2] = [(&never, &["at least", "brick"]), (&row, &["no more than 2", "in a row"])];
    for (globals, words) in cases {
        let r = Rules { kit: &kit, recipes: vec![], globals, growth: GROWTH };
        let mut after = m.clone();
        let u = relay(&mut after, &r, &[change]).unwrap().expect_err("the kit can't");
        assert_eq!(saved(&after), saved(&m), "{words:?}: the map as it was");
        let rep = &u.report;
        assert_eq!(rep.kind, crate::solve_report::Kind::NoArrangement, "{words:?}: a proof");
        assert!(!rep.rerolls(), "a proof offers no re-roll");
        let text = rep.to_string();
        for w in words {
            assert!(rep.constraint.as_deref().is_some_and(|c| c.contains(w)), "{w:?} not in {:?}", rep.constraint);
            assert!(text.contains(w), "{w:?} not in {text}");
        }
        readable(&text);
        // the cells are the window's, the culprit first
        assert_eq!(rep.cells.len(), u.nodes.len());
        assert!(u.nodes.iter().all(|&n| rep.cells.contains(&place(n))));
        if let Some(at) = u.at {
            assert_eq!(rep.culprit, Some(place(at)));
            assert_eq!(rep.cells[0], place(at));
            assert!(text.contains(&place(at).to_string()), "{text}");
        }
    }
    // a kit with no piece for the shape of one block's corner
    let mut one = WorldMap::new("one", "One", 4, 4, "grass");
    one.level.fill(0);
    one.blocks = vec![block(1, 1, 0)];
    let corner = DualNode { at: [1, 1], slab: 0 };
    let lost = content::socket::class_key(code(&one, corner), true);
    let modules: Vec<Module> = plain_kit().into_iter().filter(|p| p.id != format!("plain_{lost:03}")).collect();
    let holed = Kit::new(&modules, ModuleLayer::Volume).unwrap();
    let before = saved(&one);
    let u = relay(&mut one, &rules(&holed), &[(1, 1, 0)]).unwrap().expect_err("a shape the kit hasn't");
    assert_eq!(saved(&one), before);
    assert_eq!(u.report.kind, crate::solve_report::Kind::NoFit);
    let culprit = u.report.culprit.unwrap();
    assert_eq!(content::socket::class_key(code(&one, DualNode { at: culprit.at, slab: culprit.slab.unwrap() }), true), lost, "the culprit is a node of the lost shape");
    let text = u.report.to_string();
    assert!(text.starts_with(&format!("the kit has no volume piece for the shape at {culprit}")), "{text}");
    assert!(u.report.constraint.is_none());
    readable(&text);
}

/// Pinned pieces (D-4): put by hand on the test house, they stay through edits round them,
/// re-rolls of their windows and a window grown by a global rule, as long as their own blocks
/// stay; one whose blocks change is laid again (the one exception).
#[test]
fn pieces_put_by_hand_survive_every_resolve_that_leaves_their_blocks() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    let mut m = house(&content);
    // every fifth piece of the house, put by hand
    for p in m.modules.iter_mut().filter(|p| p.layer == ModuleLayer::Volume).step_by(5) {
        p.by_hand = true;
    }
    let pinned = |m: &WorldMap| -> Vec<ModulePut> { m.modules.iter().filter(|p| p.by_hand).cloned().collect() };
    let first = pinned(&m);
    assert!(first.len() > 10);
    let mut dice = Dice::new(77);
    let (mut edits, mut rerolls, mut freed) = (0, 0, 0);
    for k in 0..200 {
        let before = pinned(&m);
        if k % 2 == 0 {
            let at = before[dice.below(before.len() as _) as usize].clone();
            let window = Area::round(&[DualNode { at: at.at, slab: at.slab }], 1).nodes;
            reroll(&mut m, &r, &window).unwrap().unwrap_or_else(|u| panic!("re-roll {k}: {}", u.report));
            assert_eq!(pinned(&m), before, "re-roll {k}: a pinned piece moved");
            rerolls += 1;
            continue;
        }
        let (x, z, s) = (dice.below(12) as i32, dice.below(10) as i32, dice.below(5) as Level);
        let did = if m.block_at(x, z, s).is_some() { m.remove_block(x, z, s, &content).is_ok() } else { m.add_block(block(x, z, s), -20, 30, &content).is_ok() };
        if !did {
            continue;
        }
        relay(&mut m, &r, &[(x, z, s)]).unwrap().unwrap_or_else(|u| panic!("edit {k}: {}", u.report));
        let mine = touched(&[(x, z, s)]);
        for p in &before {
            let n = DualNode { at: p.at, slab: p.slab };
            if mine.contains(&n) {
                freed += 1;
                continue;
            }
            assert!(m.modules.contains(p), "edit {k} at {x},{z},{s}: {p:?} moved, its blocks as they were");
        }
        fully_laid(&m, &kit, &format!("edit {k}"));
        edits += 1;
    }
    assert!(edits > 50 && rerolls == 100 && freed > 0, "{edits} {rerolls} {freed}");
    // a window grown by a global rule keeps the pin at every width
    let (mut w, kit, bricks) = brick_wall();
    let change = (13, 2, 2);
    toggle(&mut w, change.0, change.1, change.2);
    let near = w.modules.iter().position(|p| !touched(&[change]).contains(&DualNode { at: p.at, slab: p.slab }) && Area::round(&touched(&[change]), 2).contains(DualNode { at: p.at, slab: p.slab })).unwrap();
    w.modules[near].by_hand = true;
    let kept = w.modules[near].clone();
    let dual = Dual::of(&w).unwrap();
    let at2 = Area::round(&touched(&[change]), 2);
    let room2 = dual.nodes.iter().zip(&dual.codes).filter(|&(n, c)| at2.contains(*n) && bricks.iter().any(|&v| kit.variants()[v as usize].occupancy == *c)).count() as u32;
    let grows = |d: &Dual| vec![Global::Count { nodes: (0..d.nodes.len() as Node).collect(), set: bricks.clone(), min: room2 + 1, max: d.nodes.len() as u32, offset: 0 }];
    let laid = relay(&mut w, &Rules { kit: &kit, recipes: vec![], globals: &grows, growth: GROWTH }, &[change]).unwrap().unwrap();
    assert!(laid.area.r > 2 && laid.area.contains(DualNode { at: kept.at, slab: kept.slab }));
    assert!(w.modules.contains(&kept), "pinned through the grown window");
}

/// Re-roll (D-3): the header's next seed, written only when the window lays; the same map,
/// window and seed give the same pieces; nothing outside the window moves; and a re-roll that
/// can't lay leaves the map, its seed too, as it was.
#[test]
fn a_reroll_moves_the_seed_only_when_it_lays() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    let mut m = house(&content);
    let window = Area::round(&[DualNode { at: [4, 3], slab: 2 }], 1).nodes;
    let seed = m.wfc[LAYER].seed;
    let mut twin = m.clone();
    let before = m.clone();
    let a = reroll(&mut m, &r, &window).unwrap().unwrap();
    assert_eq!((a.seed, m.wfc[LAYER].seed), (seed + 1, seed + 1));
    assert_eq!(reroll(&mut twin, &r, &window).unwrap().unwrap(), a, "the same seed, the same pieces");
    assert_eq!(saved(&twin), saved(&m));
    assert_eq!(outside(&m, &a.laid.area), outside(&before, &a.laid.area));
    fully_laid(&m, &kit, "re-rolled");
    // undo is the snapshot taken before: it gives the map back exactly
    let undone = before.clone();
    assert_eq!(saved(&undone), saved(&house(&content)));
    let mut moved = a.same as u32;
    for k in 2..12 {
        let b = reroll(&mut m, &r, &window).unwrap().unwrap();
        assert_eq!(b.seed, seed + k);
        moved += (!b.same) as u32;
    }
    assert!(moved > 0, "some seed lays other pieces");
    // can't lay: nothing changes, the seed stays
    let (mut w, kit, bricks) = brick_wall();
    let change = (13, 2, 2);
    toggle(&mut w, change.0, change.1, change.2);
    w.wfc.insert(LAYER.into(), content::Wfc { seed: 7, v: content::WFC_VERSION });
    let never = |d: &Dual| vec![Global::Count { nodes: (0..d.nodes.len() as Node).collect(), set: bricks.clone(), min: d.nodes.len() as u32 + 1, max: d.nodes.len() as u32 + 1, offset: 0 }];
    let before = saved(&w);
    let u = reroll(&mut w, &Rules { kit: &kit, recipes: vec![], globals: &never, growth: GROWTH }, &touched(&[change])).unwrap().unwrap_err();
    assert_eq!(saved(&w), before, "the map and its seed as they were");
    assert_eq!(w.wfc[LAYER].seed, 7);
    readable(&u.report.to_string());
}

/// `unfit` (D-2) is what the next relay lays, read off the map alone: a block taken away with
/// nothing laid leaves its nodes unfit; laid, none is.
#[test]
fn unfit_is_what_the_next_relay_lays() {
    let (content, kit) = game();
    let r = Rules::new(&kit, &content);
    let mut m = house(&content);
    assert_eq!(unfit(&m, &kit).unwrap(), vec![], "the house as committed fits");
    let (x, z, s) = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).find(|&(x, z, s)| m.clone().remove_block(x, z, s, &content).is_ok()).unwrap();
    m.remove_block(x, z, s, &content).unwrap();
    let marked = unfit(&m, &kit).unwrap();
    assert!(!marked.is_empty() && marked.iter().all(|n| touched(&[(x, z, s)]).contains(n)), "{marked:?}");
    assert_eq!(unfit(&m, &kit).unwrap(), marked, "a function of the map");
    // a relay with no edit lays exactly them
    let laid = relay(&mut m, &r, &[]).unwrap().unwrap();
    assert!(marked.iter().all(|&n| laid.area.contains(n)));
    assert_eq!(unfit(&m, &kit).unwrap(), vec![]);
}
