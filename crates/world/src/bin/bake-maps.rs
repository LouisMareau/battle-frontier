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
//!
//! A module id renamed or deleted from its kit, after the content check said which maps lay it:
//!   bake-maps --rename old=new   the maps' records of `old` named `new` (a module of its layer)
//!   bake-maps --rename old=      the module deleted: those records laid again by their layers
//! (repeatable, with --temporary too). Only the maps laying `old` are read and written, and only
//! when their text changes; a map that can't be put right is left as it was and said. A delete
//! lays only the old id's places, their neighbours as they were, and says so when some piece
//! couldn't fit there and places round it had to change too.

use std::path::{Path, PathBuf};

use content::{disk, to_text, Chunk, Content, Entry, Map, Space};

/// The map as it's saved: its header (its format the one it needs now) and a chunked map's
/// chunk files.
fn saved(m: &Map, w: &world::WorldMap) -> (Map, Vec<Chunk>) {
    let (mut header, chunks) = w.records();
    header.format = m.format.max(header.format_for(&header.cells(&chunks)));
    (header, chunks)
}

/// Writes a map put right: its chunk files that changed, and its record when its text changed
/// or a chunk file was written. Whether it wrote anything.
fn write(root: &Path, space: Space, header: &Map, chunks: &[Chunk], was: &str) -> Result<bool, String> {
    let chunks_written = if header.chunked() { disk::save_chunks(root, space, header, chunks)?.0 > 0 } else { false };
    if to_text(header) != was || chunks_written {
        disk::save(root, space, header)?;
        return Ok(true);
    }
    Ok(false)
}

/// `--rename`: each map laying one of the old ids (`content::module_use`, every map read once)
/// put right with every rename in turn (`world::module_rename`). The maps written and the
/// failures.
fn rename(root: &Path, content: &Content, spaces: &[Space], renames: &[(String, Option<String>)]) -> (usize, usize) {
    let chunks_of = |e: &Entry<Map>| if e.value.chunked() { disk::read_chunks(root, e.space, &e.value).unwrap_or_default() } else { vec![] };
    let stale = content::module_use::stale_modules(content, &chunks_of);
    let (mut written, mut failed) = (0, 0);
    let mut maps = std::collections::BTreeSet::new();
    for (old, _) in renames {
        if content.modules.contains(old) {
            eprintln!("{old}: still a module: rename or delete its file first");
            failed += 1;
            continue;
        }
        let Some(s) = stale.get(old) else {
            println!("{old}: no map lays it");
            continue;
        };
        maps.extend(s.nodes.iter().filter(|n| spaces.contains(&n.space)).map(|n| n.map.clone()));
        if !s.named_by.is_empty() {
            println!("{old}: the not_next_to of {} still names it: edit those lists", s.named_by.join(", "));
        }
    }
    for id in maps {
        let Some(e) = content.maps.entry(&id) else { continue };
        let m = &e.value;
        let path = root.join(e.space.dir()).join("data").join("maps").join(format!("{id}.json"));
        let chunks = if m.chunked() { disk::read_chunks(root, e.space, m) } else { Ok(vec![]) };
        let mut w = match chunks {
            Ok(chunks) => world::WorldMap::from_chunks(m, &chunks),
            Err(err) => {
                eprintln!("{}: {err}", path.display());
                failed += 1;
                continue;
            }
        };
        let mut said = vec![];
        let done = renames.iter().filter(|(old, _)| !content.modules.contains(old)).try_for_each(|(old, new)| {
            let r = world::module_rename::rename_module(&mut w, content, old, new.as_deref())?;
            if r.records > 0 {
                let how = new.as_ref().map_or("laid again".to_string(), |n| format!("named {n}"));
                let layers: Vec<&str> = r.layers.iter().map(|l| l.name()).collect();
                let s = |n: usize| if n == 1 { "" } else { "s" };
                // laid again in place, unless no piece fitted beside the neighbours as they were
                let round = match r.neighbours {
                    0 => String::new(),
                    n => format!(", and {n} place{} round them changed too (no piece fitted with the neighbours as they were)", s(n)),
                };
                said.push(format!("{old}: {} record{} ({}) {how}{round}", r.records, s(r.records), layers.join(", ")));
            }
            Ok::<(), String>(())
        });
        if let Err(why) = done {
            eprintln!("{}: left as it was: {why}", path.display());
            failed += 1;
            continue;
        }
        let was = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        let (header, chunks) = saved(m, &w);
        match write(root, e.space, &header, &chunks, &was) {
            Ok(true) => {
                written += 1;
                println!("{}: {}", path.display(), said.join("; "));
            }
            Ok(false) => println!("{}: unchanged", path.display()),
            Err(err) => {
                failed += 1;
                eprintln!("{}: {err}", path.display());
            }
        }
    }
    (written, failed)
}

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
    Ok((Some(saved(m, &w)), failed))
}

fn main() {
    let root = PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
    let mut args = std::env::args().skip(1);
    let (mut temporary, mut renames) = (false, vec![]);
    while let Some(a) = args.next() {
        let pair = if a == "--rename" { args.next().and_then(|r| r.split_once('=').map(|(o, n)| (o.to_string(), n.to_string()))) } else { None };
        match pair {
            _ if a == "--temporary" => temporary = true,
            Some((old, new)) if content::rename::id_ok(&old) && (new.is_empty() || content::rename::id_ok(&new)) => renames.push((old, (!new.is_empty()).then_some(new))),
            _ => {
                eprintln!("bake-maps [--temporary] [--rename old=new | --rename old=]...: not \"{a}\" (or what follows it)");
                std::process::exit(2);
            }
        }
    }
    let spaces: &[Space] = if temporary { &[Space::Content, Space::Temporary] } else { &[Space::Content] };
    let content = disk::load(&root);
    if !renames.is_empty() {
        let (written, failed) = rename(&root, &content, spaces, &renames);
        println!("{written} maps put right");
        if failed > 0 {
            std::process::exit(1);
        }
        return;
    }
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
