//! A module id renamed or deleted from its kit, put right on the maps that lay it
//! (`world::module_rename`, `bake-maps --rename`): the game's block house with a fence laid
//! beside it, its records named anew or laid again on both layers, a map that doesn't lay the
//! id left as it was, and the tool writing only the maps that lay it, once.

use std::path::{Path, PathBuf};
use std::process::Command;

use content::{to_text, Content, ModuleLayer, Space};
use world::module_rename::{rename_module, Renamed};
use world::wfc_fuzz::{check_curves, check_volume};
use world::WorldMap;

fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The block house with a fence along its south row, both layers laid.
fn fenced_house(c: &Content) -> WorldMap {
    let mut m = WorldMap::from_record(c.maps.get("block_house").unwrap());
    m.strokes = vec![content::Stroke {
        style: "fence".into(),
        points: vec![[1, 19], [21, 19]],
        ..Default::default()
    }];
    m.modules = world::stroke_layer::lay(&m, c).unwrap().modules;
    m
}

/// The map as it's saved (header and chunk files).
fn text(m: &WorldMap) -> String {
    let (header, chunks) = m.records();
    format!(
        "{}{}",
        to_text(&header),
        chunks.iter().map(to_text).collect::<String>()
    )
}

/// `content` with the module `old` saved as `new`, every field else the same.
fn renamed_in_kit(c: &Content, old: &str, new: &str) -> Content {
    let mut c = c.clone();
    let mut m = c.modules.remove(old).unwrap().value;
    m.id = new.into();
    c.modules.put(m, Space::Content);
    c
}

/// Renamed in the kit: the house's seven wall records name the new id, nothing else of the map
/// changes; a new id the kit hasn't, an old one it still has, and a map that doesn't lay the
/// old id change nothing.
#[test]
fn a_renamed_module_is_named_anew_and_nothing_else_moves() {
    let game = content::disk::load(&project());
    let house = fenced_house(&game);
    let c = renamed_in_kit(&game, "house_wall", "house_side");
    let mut m = house.clone();
    let r = rename_module(&mut m, &c, "house_wall", Some("house_side")).unwrap();
    assert_eq!(
        r,
        Renamed {
            records: 7,
            layers: vec![ModuleLayer::Volume],
            neighbours: 0
        }
    );
    assert_eq!(
        text(&m),
        text(&house).replace("\"house_wall\"", "\"house_side\"")
    );
    assert!(text(&house).contains("\"house_wall\""));
    // again: nothing names it now
    assert_eq!(
        rename_module(&mut m.clone(), &c, "house_wall", Some("house_side")).unwrap(),
        Renamed::default()
    );
    // refused, the map as it was
    for (content, new, why) in [
        (&c, "house_nowhere", "no module \"house_nowhere\""),
        (&game, "house_side", "still a module"),
    ] {
        let mut m = house.clone();
        let err = rename_module(&mut m, content, "house_wall", Some(new)).unwrap_err();
        assert!(err.contains(why), "{err}");
        assert_eq!(text(&m), text(&house));
    }
    // a map that doesn't lay it: as it was, to the byte
    let mut meadow = WorldMap::from_record(game.maps.get("test_meadow").unwrap());
    let was = text(&meadow);
    assert_eq!(
        rename_module(&mut meadow, &c, "house_wall", None).unwrap(),
        Renamed::default()
    );
    assert_eq!(text(&meadow), was);
}

/// The records of `m` at none of `places`, as saved.
fn others(m: &WorldMap, places: &[(ModuleLayer, [i32; 2], content::Level)]) -> Vec<String> {
    m.modules
        .iter()
        .filter(|p| !places.contains(&(p.layer, p.at, p.slab)))
        .map(|p| serde_json::to_string(p).unwrap())
        .collect()
}

/// An id no module has laid on two layers (the house's walls and the fence's runs): deleted,
/// each record is laid again by its layer's solve, in place (every other record as it was, to
/// the byte), both layers come out whole, the blocks and strokes don't move, and no record
/// names it; named as a volume module it's refused, since the fence's records are on the
/// stroke layer.
#[test]
fn a_deleted_module_is_laid_again_on_both_layers() {
    let c = content::disk::load(&project());
    let mut house = fenced_house(&c);
    let run = house
        .modules
        .iter()
        .filter(|p| p.layer == ModuleLayer::Stroke)
        .map(|p| p.module.clone())
        .max_by_key(|id| house.modules.iter().filter(|p| &p.module == id).count())
        .unwrap();
    let mut places = vec![];
    for p in house
        .modules
        .iter_mut()
        .filter(|p| p.module == "house_wall" || p.module == run)
    {
        p.module = "gone".into();
        places.push((p.layer, p.at, p.slab));
    }
    let strokes = places.iter().filter(|p| p.0 == ModuleLayer::Stroke).count();
    assert!(
        strokes >= 2 && places.len() == 7 + strokes,
        "{run}: {places:?}"
    );

    let mut wrong = house.clone();
    let err = rename_module(&mut wrong, &c, "gone", Some("house_wall")).unwrap_err();
    assert!(err.contains("on the stroke layer"), "{err}");
    assert_eq!(text(&wrong), text(&house));

    let mut m = house.clone();
    let r = rename_module(&mut m, &c, "gone", None).unwrap();
    assert_eq!(
        r,
        Renamed {
            records: places.len(),
            layers: vec![ModuleLayer::Stroke, ModuleLayer::Volume],
            neighbours: 0
        }
    );
    assert!(!m.modules.iter().any(|p| p.module == "gone"));
    assert!(others(&house, &places).len() > 100);
    assert_eq!(
        others(&m, &places),
        others(&house, &places),
        "only the places of the id are laid again"
    );
    for (layer, at, slab) in &places {
        assert!(
            m.modules
                .iter()
                .any(|p| p.layer == *layer && p.at == *at && p.slab == *slab),
            "{layer:?} {at:?} {slab}: laid again"
        );
    }
    let kit = world::volume::kit(&c).unwrap();
    assert_eq!(check_volume(&m, &kit, None), Vec::<String>::new());
    assert_eq!(check_curves(&m, &c), Vec::<String>::new());
    assert_eq!((&m.blocks, &m.strokes), (&house.blocks, &house.strokes));
    // a second time: nothing to do
    let again = text(&m);
    assert_eq!(
        rename_module(&mut m, &c, "gone", None).unwrap(),
        Renamed::default()
    );
    assert_eq!(text(&m), again);
}

/// Deleted from the kit itself: the house's walls have other pieces that fit beside their
/// neighbours, so only their places change; the pillar's corners have none, so the window grows
/// round them and every place round them that changed is counted, the map whole either way.
#[test]
fn a_module_deleted_from_the_kit_widens_only_when_it_must_and_says_what_moved() {
    let game = content::disk::load(&project());
    let house = fenced_house(&game);
    for (id, widens) in [("house_wall", false), ("pillar_corner", true)] {
        let mut c = game.clone();
        c.modules.remove(id).unwrap();
        let places: Vec<_> = house
            .modules
            .iter()
            .filter(|p| p.module == id)
            .map(|p| (p.layer, p.at, p.slab))
            .collect();
        let mut m = house.clone();
        let r = rename_module(&mut m, &c, id, None).unwrap();
        assert_eq!(
            (r.records, r.layers.as_slice()),
            (places.len(), &[ModuleLayer::Volume][..]),
            "{id}"
        );
        // the places that changed, counted apart from the tool
        let at = |m: &WorldMap| -> std::collections::BTreeMap<_, String> {
            m.modules
                .iter()
                .filter(|p| !places.contains(&(p.layer, p.at, p.slab)))
                .map(|p| {
                    (
                        (p.layer.name(), p.at, p.slab),
                        serde_json::to_string(p).unwrap(),
                    )
                })
                .collect()
        };
        let (was, now) = (at(&house), at(&m));
        let moved = was
            .keys()
            .chain(now.keys())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|k| was.get(*k) != now.get(*k))
            .count();
        assert_eq!(r.neighbours, moved, "{id}");
        assert_eq!(moved > 0, widens, "{id}: {moved} places round it changed");
        if !widens {
            assert_eq!(others(&m, &places), others(&house, &places), "{id}");
        }
        assert_eq!(
            check_volume(&m, &world::volume::kit(&c).unwrap(), None),
            Vec::<String>::new(),
            "{id}"
        );
        assert!(!m.modules.iter().any(|p| p.module == id));
        assert_eq!(
            rename_module(&mut m.clone(), &c, id, None).unwrap(),
            Renamed::default()
        );
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_owned();
        if path.is_dir() {
            copy_dir(&path, &to.join(name));
        } else {
            std::fs::copy(&path, to.join(name)).unwrap();
        }
    }
}

fn bake(root: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_bake-maps"))
        .args(args)
        .env("GAME_ROOT", root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).replace('\\', "/")
}

/// The tool on a copy of the game's content whose house wall was renamed, then deleted: only the
/// maps laying it are written (the others to the byte as they were), a second run writes
/// nothing, and after the delete the content check says no map lays a module that's gone.
#[test]
fn bake_maps_renames_and_lays_again_only_the_maps_laying_the_id() {
    let root = std::env::temp_dir().join(format!("bf-module-rename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    copy_dir(&project().join("content/data"), &root.join("content/data"));
    let data = root.join("content/data");
    let read = |p: &str| {
        std::fs::read_to_string(data.join(p))
            .unwrap()
            .replace("\r\n", "\n")
    };
    let others: Vec<(String, String)> = [
        "maps/test_meadow.json",
        "maps/module_kit.json",
        "maps/east_field.json",
        "maps/route_1.json",
    ]
    .iter()
    .map(|p| (p.to_string(), read(p)))
    .collect();
    let house = read("maps/block_house.json");
    let roofs = read("maps/recipe_roofs.json");
    // the module's file renamed
    std::fs::write(
        data.join("modules/house_side.json"),
        read("modules/house_wall.json").replace("\"house_wall\"", "\"house_side\""),
    )
    .unwrap();
    std::fs::remove_file(data.join("modules/house_wall.json")).unwrap();

    let first = bake(&root, &["--rename", "house_wall=house_side"]);
    assert!(
        first.contains("maps/block_house.json: house_wall: 7 records (volume) named house_side")
            && first
                .contains("maps/recipe_roofs.json: house_wall: 4 records (volume) named house_side")
            && first.contains(
                "maps/setbacks_jetties.json: house_wall: 108 records (volume) named house_side"
            )
            && first.contains("3 maps put right"),
        "{first}"
    );
    assert_eq!(
        read("maps/block_house.json"),
        house.replace("\"house_wall\"", "\"house_side\"")
    );
    assert_eq!(
        read("maps/recipe_roofs.json"),
        roofs.replace("\"house_wall\"", "\"house_side\"")
    );
    let second = bake(&root, &["--rename", "house_wall=house_side"]);
    assert!(
        second.contains("house_wall: no map lays it") && second.contains("0 maps put right"),
        "{second}"
    );

    // then deleted: laid again from the kit without it
    std::fs::remove_file(data.join("modules/house_side.json")).unwrap();
    let third = bake(&root, &["--rename", "house_side="]);
    assert!(
        third.contains("maps/block_house.json: house_side: 7 records (volume) laid again\n")
            && third.contains("maps/recipe_roofs.json: house_side: 4 records (volume) laid again")
            && third.contains("maps/setbacks_jetties.json: house_side: 108 records (volume) laid again")
            && third.contains("3 maps put right"),
        "{third}"
    );
    let c = content::disk::load(&root);
    assert_eq!(
        content::disk::check_stale_modules(&root, &c),
        Vec::<String>::new()
    );
    assert!(
        !c.validate().iter().any(|p| p.contains("no such module")),
        "{:?}",
        c.validate()
    );
    assert!(bake(&root, &["--rename", "house_side="]).contains("0 maps put right"));
    for (p, was) in &others {
        assert_eq!(&read(p), was, "{p} untouched");
    }

    // a module none of whose kin fits beside its neighbours: the places round it that changed
    // are said
    std::fs::remove_file(data.join("modules/pillar_corner.json")).unwrap();
    let fourth = bake(&root, &["--rename", "pillar_corner="]);
    assert!(
        fourth
            .contains("maps/block_house.json: pillar_corner: 3 records (volume) laid again, and ")
            && fourth.contains(" round them changed too"),
        "{fourth}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
