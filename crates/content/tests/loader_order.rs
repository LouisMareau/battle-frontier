//! The two loaders give the solver the same records in the same order: `disk::load` (the
//! desktop: `read_dir`, whatever order the folder lists) and `from_bundles` (the browser:
//! bundle.json, whatever order its files come in). Module and variant order is the solver's
//! domain order, so a loader that kept file order would lay otherwise on one target.

use std::path::Path;

use content::*;

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Every collection's ids of the game's own space, in the order the loader left them (the
/// disk side also loads the author's local temporary/ space, which no bundle here holds).
fn orders(c: &Content) -> Vec<(&'static str, Vec<String>)> {
    fn ids<T: Record>(c: &Collection<T>) -> (&'static str, Vec<String>) {
        (T::COLLECTION, c.entries().iter().filter(|e| e.space == Space::Content).map(|e| e.value.id().to_string()).collect())
    }
    vec![
        ids(&c.types),
        ids(&c.creatures),
        ids(&c.moves),
        ids(&c.abilities),
        ids(&c.items),
        ids(&c.natures),
        ids(&c.growth_rates),
        ids(&c.egg_groups),
        ids(&c.regions),
        ids(&c.encounters),
        ids(&c.parties),
        ids(&c.settings),
        ids(&c.terrains),
        ids(&c.props),
        ids(&c.maps),
        ids(&c.spawns),
        ids(&c.worlds),
        ids(&c.templates),
        ids(&c.fx),
        ids(&c.modules),
        ids(&c.recipes),
        ids(&c.vfx),
        ids(&c.emitters),
    ]
}

/// A bundle of the game's own space with its files in the given order (serde_json keeps an
/// object's order here, so the bundle's order is really what the loader sees).
fn bundle(files: &[(String, serde_json::Value)]) -> String {
    let mut map = serde_json::Map::new();
    for (path, value) in files {
        map.insert(path.clone(), value.clone());
    }
    serde_json::json!({ "format": FORMAT, "space": "content", "files": map }).to_string()
}

#[test]
fn disk_and_bundle_load_the_same_records_in_id_order() {
    let files = disk::read_space(&root().join("content")).unwrap();
    assert!(files.iter().any(|(p, _)| p.starts_with("modules/")), "no modules read");
    let on_disk = disk::load(root());
    let mut reversed = files.clone();
    reversed.reverse();
    let mut shuffled = files.clone();
    shuffled.sort_by_key(|(p, _)| p.bytes().rev().collect::<Vec<u8>>());
    let want = orders(&on_disk);
    for (what, order) in [("in order", &files), ("reversed", &reversed), ("shuffled", &shuffled)] {
        let from_bundle = from_bundles(&[&bundle(order)]);
        assert!(from_bundle.problems.is_empty(), "{what}: {:?}", from_bundle.problems);
        assert_eq!(orders(&from_bundle), want, "bundle {what}: another order than the disk's");
        assert_eq!(from_bundle.space_texts(Space::Content), on_disk.space_texts(Space::Content), "bundle {what}: other records");
    }
    // the modules (the solver's domains) are by id
    let modules = &want.iter().find(|(c, _)| *c == "modules").unwrap().1;
    let mut sorted = modules.clone();
    sorted.sort();
    assert_eq!(modules, &sorted);
}
