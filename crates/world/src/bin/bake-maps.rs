//! Lays what maps' buildings haven't had laid yet (`world::bake`): their set floors and their
//! holes' railings, kept in the map files for the game to read, as the editor does when a
//! building is built or changed. For maps saved before the game stopped laying them itself:
//!   bake-maps               every map in content/
//!   bake-maps --temporary   and those in temporary/ too
//! The railings are kept as the map's detail records (`modules`: a chunked map's in its chunk
//! files, written again with its header when it was laid). Writes only the files whose text
//! changes, and says of
//! each map whether it was laid or already was. What couldn't be laid (a set whose tiles can't
//! fit) is left as it was and said on stderr, and the run then exits 1. Run from the project folder (or set
//! GAME_ROOT).

use std::path::{Path, PathBuf};

use content::{disk, to_text, Chunk, Map, Space};

/// The map laid and as it's saved (its header, its format the one it needs now, and a chunked
/// map's chunk files), or none when there was nothing to lay; and what couldn't be laid (left
/// as it was).
type Laid = (Option<(Map, Vec<Chunk>)>, Vec<String>);

fn baked(root: &Path, space: Space, m: &Map, content: &content::Content) -> Result<Laid, String> {
    let chunks = if m.chunked() { disk::read_chunks(root, space, m)? } else { vec![] };
    let mut w = world::WorldMap::from_chunks(m, &chunks);
    let salt = world::bake::detail_salt(w.detail_seed());
    let baked = world::bake::bake_buildings_with(&mut w.buildings, content, salt);
    let failed = baked.failed.into_iter().map(|e| e.why).collect();
    if !baked.changed {
        return Ok((None, failed));
    }
    let (mut header, chunks) = w.records();
    header.format = m.format.max(header.format_for(&header.cells(&chunks)));
    Ok((Some((header, chunks)), failed))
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
        let laid_now = baked(&root, e.space, m, &content).map(|(m, unlaid)| {
            for why in &unlaid {
                eprintln!("{}: couldn't lay {why}", path.display());
            }
            failed += unlaid.len();
            m
        });
        // a chunked map's railings are in its chunk files: written whenever it was laid
        let chunks_saved = match &laid_now {
            Ok(Some((m, chunks))) if m.chunked() => disk::save_chunks(&root, e.space, m, chunks).map(|_| true),
            _ => Ok(false),
        };
        if let Err(err) = &chunks_saved {
            failed += 1;
            eprintln!("{}: {err}", path.display());
        }
        match laid_now.map(|l| l.map(|(m, _)| m)) {
            Ok(Some(m)) if to_text(&m) != was || chunks_saved == Ok(true) => match disk::save(&root, e.space, &m) {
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
