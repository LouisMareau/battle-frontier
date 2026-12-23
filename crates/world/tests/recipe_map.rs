//! The game's first recipe, as data (`content/data/recipes/chimney.json`): the middle of a flat
//! roof three nodes long, between its two ends, takes a `roof_chimney` (the one module with the
//! tag `chimney`). Its test map (`content/data/maps/recipe_roofs.json`: a block of 4 by 2 cells,
//! two slabs high) builds from the recipe through the volume layer's own rules (`Rules::new`,
//! no recipe in code): one chimney, on the roof's middle, whatever the seed, and nowhere a
//! recipe doesn't put it. `RECIPE_MAP_WRITE=1` lays the map from its blocks again and writes it
//! back (its `modules`), as its header's seed lays it.

use std::path::PathBuf;

use content::{Content, Level, ModuleLayer, Wfc};
use world::volume::window::{relay, Rules, LAYER};
use world::WorldMap;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn content() -> Content {
    content::disk::load(&root())
}

/// The roof's middle node: the corner of cells 3 and 4 along x, 2 and 3 along z, on slab 1.
const MIDDLE: ([i32; 2], Level) = ([4, 3], 1);

fn map(content: &Content) -> WorldMap {
    WorldMap::from_record(content.maps.get("recipe_roofs").expect("the recipe's test map"))
}

/// The map laid again from its blocks alone, from `seed`.
fn laid(content: &Content, rules: &Rules, seed: u32) -> WorldMap {
    let mut m = map(content);
    m.modules.clear();
    m.wfc.insert(LAYER.into(), Wfc { seed, v: content::WFC_VERSION });
    let every: Vec<(i32, i32, Level)> = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
    relay(&mut m, rules, &every).unwrap().unwrap_or_else(|u| panic!("seed {seed}: {}", u.report));
    m
}

fn chimneys(m: &WorldMap) -> Vec<([i32; 2], Level)> {
    m.modules.iter().filter(|p| p.layer == ModuleLayer::Volume && p.module == "roof_chimney").map(|p| (p.at, p.slab)).collect()
}

#[test]
fn the_recipe_map_builds_from_the_recipe() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let rules = Rules::new(&kit, &content);
    assert_eq!(rules.recipes.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["chimney", "jetty", "jetty_corner", "jetty_inner", "setback", "setback_corner", "setback_inner"]);
    for seed in 0..16 {
        assert_eq!(chimneys(&laid(&content, &rules, seed)), [MIDDLE], "seed {seed}");
    }
    // the file is the map as its header's seed lays it
    let path = root().join("content/data/maps/recipe_roofs.json");
    let seed = map(&content).wfc[LAYER].seed;
    let text = content::to_text(&laid(&content, &rules, seed).to_record());
    if std::env::var_os("RECIPE_MAP_WRITE").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n"), text, "the map as laid (RECIPE_MAP_WRITE=1 writes it)");
    assert_eq!(chimneys(&map(&content)), [MIDDLE], "the committed map");
}

/// A module carrying a tag a recipe forces is the recipe's: with no recipe to force it, no
/// solve lays a chimney, the whole bake (`solve_whole`, as the golden cases lay) included.
#[test]
fn a_chimney_is_laid_only_where_the_recipe_puts_it() {
    let content = content();
    let kit = world::volume::kit(&content).unwrap();
    let none = Rules { recipes: vec![], ..Rules::new(&kit, &content) };
    for seed in 0..16 {
        assert!(chimneys(&laid(&content, &none, seed)).is_empty(), "seed {seed}");
        let m = map(&content);
        let whole = world::volume::solve_whole(&m, &kit, seed).unwrap().unwrap();
        assert!(whole.iter().all(|p| p.module != "roof_chimney"), "seed {seed}, a whole bake");
    }
    // a kit built from the modules alone keeps none back
    let all = world::kit::Kit::new(content.modules.iter(), ModuleLayer::Volume).unwrap();
    let v = all.index_of("roof_chimney", 0, false).unwrap();
    assert!(!all.recipe_only(v) && kit.recipe_only(kit.index_of("roof_chimney", 0, false).unwrap()));
}

/// The content check has nothing to say of the recipe, its module and its map; against a kit
/// without the chimney module, it says the recipe never forces anything.
#[test]
fn the_check_passes_the_recipe_and_says_when_no_module_fits() {
    let content = content();
    let problems: Vec<String> = content
        .validate()
        .into_iter()
        .filter(|p| p.starts_with("recipes/") || p.starts_with("modules/roof_chimney") || p.starts_with("maps/recipe_roofs") || p.starts_with("modules: "))
        .collect();
    assert!(problems.is_empty(), "{problems:?}");
    let recipe = content.recipes.get("chimney").unwrap();
    assert_eq!(
        recipe.kit_problems(content.modules.iter().filter(|m| m.id != "roof_chimney")),
        ["pattern [0, 0, 0]: no volume module fills low 1111, high 0000 with the tag \"chimney\" on a face: it's never forced"]
    );
}
