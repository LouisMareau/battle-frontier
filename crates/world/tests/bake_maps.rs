//! `bake-maps` on a project of its own (the game's records, and the fixture house whose floor
//! and railings aren't laid yet): the house is laid and written as format 4 (its railings the
//! detail layer's records), the maps with
//! nothing to lay are left as they were, and a second run changes nothing.

use std::path::{Path, PathBuf};
use std::process::Command;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let path = e.path();
        if path.is_dir() {
            copy_dir(&path, &to.join(e.file_name()));
        } else {
            std::fs::copy(&path, to.join(e.file_name())).unwrap();
        }
    }
}

fn run(root: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_bake-maps")).env("GAME_ROOT", root).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).replace('\\', "/")
}

#[test]
fn bake_maps_lays_what_isnt_laid_and_only_that() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root: PathBuf = std::env::temp_dir().join(format!("bf-bake-maps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    copy_dir(&project.join("content/data"), &root.join("content/data"));
    let maps = root.join("content/data/maps");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/maps/railed_house.json"), maps.join("railed_house.json")).unwrap();
    let text = |id: &str| std::fs::read_to_string(maps.join(format!("{id}.json"))).unwrap().replace("\r\n", "\n");
    let before: Vec<(String, String)> = ["test_meadow", "east_field"].iter().map(|id| (id.to_string(), text(id))).collect();

    let first = run(&root);
    assert!(first.contains("maps/railed_house.json: baked"), "{first}");
    let house = text("railed_house");
    assert!(house.contains("\"format\": 4,") && house.contains("\"layer\": \"detail\"") && !house.contains("\"railings\": ["), "{house}");
    let m: content::Map = serde_json::from_str(&house).unwrap();
    let content = content::disk::load(&root);
    let read = world::WorldMap::from_record(&m);
    assert!(read.buildings.iter().any(|b| b.floors.iter().any(|f| !f.railings.is_empty())), "the railings read back onto their floors");
    assert!(read.buildings.iter().all(|b| b.unbaked(&content).is_empty()), "{:?}", read.buildings.iter().map(|b| b.unbaked(&content)).collect::<Vec<_>>());
    assert!(!content.validate().iter().any(|p| p.starts_with("maps/railed_house")), "{:?}", content.validate());
    for (id, was) in &before {
        assert!(first.contains(&format!("maps/{id}.json: unchanged")), "{first}");
        assert_eq!(&text(id), was, "{id} untouched");
    }

    let second = run(&root);
    assert!(second.contains("0 maps baked") && !second.contains(": baked"), "{second}");
    assert_eq!(text("railed_house"), house, "the same again");
    let _ = std::fs::remove_dir_all(&root);
}
