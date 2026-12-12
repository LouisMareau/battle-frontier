//! Lays what maps' buildings haven't had laid yet (`world::bake`): their set floors and their
//! holes' railings, kept in the map files for the game to read, as the editor does when a
//! building is built or changed. For maps saved before the game stopped laying them itself:
//!   bake-maps               every map in content/
//!   bake-maps --temporary   and those in temporary/ too
//! Writes only the files whose text changes (a map in chunk files: its header), and says of
//! each map whether it was laid or already was. Run from the project folder (or set
//! GAME_ROOT).

use std::path::{Path, PathBuf};

use content::{disk, to_text, Map, Space};

/// The map laid and as it's saved (its format the one it needs now), or none when there was
/// nothing to lay.
fn baked(root: &Path, space: Space, m: &Map, content: &content::Content) -> Result<Option<Map>, String> {
    let mut m = m.clone();
    if !world::bake::bake_buildings(&mut m.buildings, content) {
        return Ok(None);
    }
    let chunks = if m.chunked() { disk::read_chunks(root, space, &m)? } else { vec![] };
    m.format = m.format.max(m.format_for(&m.cells(&chunks)));
    Ok(Some(m))
}

fn main() {
    let root = PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(a) = args.iter().find(|a| *a != "--temporary") {
        eprintln!("bake-maps [--temporary]: not \"{a}\"");
        std::process::exit(2);
    }
    let spaces: &[Space] = if args.is_empty() { &[Space::Content] } else { &[Space::Content, Space::Temporary] };
    let content = disk::load(&root);
    let (mut laid, mut failed) = (0, 0);
    for e in content.maps.entries().iter().filter(|e| spaces.contains(&e.space)) {
        let m = &e.value;
        let path = root.join(e.space.dir()).join("data").join("maps").join(format!("{}.json", m.id));
        let was = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        match baked(&root, e.space, m, &content) {
            Ok(Some(m)) if to_text(&m) != was => match disk::save(&root, e.space, &m) {
                Ok(p) => {
                    laid += 1;
                    println!("{}: baked", p.display());
                }
                Err(err) => {
                    failed += 1;
                    eprintln!("{err}");
                }
            },
            Ok(_) => println!("{}: unchanged", path.display()),
            Err(err) => {
                failed += 1;
                eprintln!("{}: {err}", path.display());
            }
        }
    }
    println!("{laid} maps baked");
    if failed > 0 {
        std::process::exit(1);
    }
}
