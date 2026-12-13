//! The solver's golden cases: a floors-style problem as plain JSON (a set's tiles, the cells,
//! what's laid round them, a seed), laid by `floors::lay` on the shared solver, the result as
//! one line per cell. The same case gives the same lines on every target: `cargo test`
//! (tests/golden.rs) and the built site (`tools/goldencheck.mjs`, through the app's
//! `wfcgolden:` command) both compare them with `tests/fixtures/wfc_golden.json`.
//!
//! A case: `{ "name", "set", "tiles": [{ "id", "edges": [n, e, s, w], "weight", "turns" }],
//! "width", "height", "holes": [[x, z]], "fixed": [{ "at": [x, z], "tile", "turn", "flip" }],
//! "seed" }`. Its lines: `"x,z tile turn"` for each cell laid, in cell order (x, then z), or
//! one `"unlaid at x,z"` when nothing could be laid.
//!
//! A case with a `kind` other than `floors` is laid with the game's committed content (its
//! `content/` space only, so a local `temporary/` never changes it):
//! - `"kind": "volume"`, `"map"` (a committed map's id), `"seed"`: the map's blocks laid whole
//!   with the volume kit (`volume::solve_whole`); a line `"x,z,s module turn flip"` a node, in
//!   node order, or one `"unsolved"`.
//! - `"kind": "curves"`, `"width"`, `"height"`, `"strokes": [{ "style", "points", "seed_salt"
//!   }]`, `"seed"` (the stroke layer's): the strokes laid on flat ground with the styles' kits
//!   (`stroke_layer::lay`); a line `"x,z module turn flip"` a piece, in order, or one
//!   `"refused: ..."`.
//! - `"kind": "detail"`, `"map"` (a committed map's id, with blocks or strokes to give it
//!   slots), `"pieces"` (detail modules as their files have them, standing in for the content's
//!   own: the game has none yet), `"seed"` (the detail seed, never 0): the map's detail laid
//!   whole from that seed by a re-roll (`detail_layer::reroll`, its detail records taken out
//!   first); a line `"x,z,s module turn flip"` a record (in half cells), in record order, or a
//!   line `"unlaid: source style: why"` a group that couldn't be laid.

use std::collections::HashMap;

use content::{Content, FloorTile, Module, ModuleLayer, Prop, Space, Stroke, Wfc};
use serde_json::Value;

use crate::floors::{self, Laid};
use crate::WorldMap;

/// The game's own modules and maps of `content` (its `content/` space).
fn committed(content: &Content) -> Content {
    let mut out = content.clone();
    let temporary: Vec<String> = out.modules.entries().iter().filter(|e| e.space != Space::Content).map(|e| e.value.id.clone()).collect();
    for id in temporary {
        out.modules.remove(&id);
    }
    let temporary: Vec<String> = out.maps.entries().iter().filter(|e| e.space != Space::Content).map(|e| e.value.id.clone()).collect();
    for id in temporary {
        out.maps.remove(&id);
    }
    out
}

/// A case's lines with the game's content for the kinds that need it (none: only `floors`).
pub fn lay_with(case: &Value, content: Option<&Content>) -> Result<Vec<String>, String> {
    let kind = case["kind"].as_str().unwrap_or("floors");
    if kind == "floors" {
        return lay(case);
    }
    let content = committed(content.ok_or(format!("a {kind} case needs the game's content"))?);
    let seed = case["seed"].as_u64().ok_or("seed: not a whole number")?;
    match kind {
        "volume" => {
            let id = case["map"].as_str().ok_or("map: not a text")?;
            let record = content.maps.get(id).ok_or(format!("{id}: no such committed map"))?;
            let map = WorldMap::from_record(record);
            let kit = crate::volume::kit(&content).map_err(|e| e.to_string())?;
            Ok(match crate::volume::solve_whole(&map, &kit, seed as u32).map_err(|e| e.to_string())? {
                Ok(puts) => puts.iter().map(|p| format!("{},{},{} {} {} {}", p.at[0], p.at[1], p.slab, p.module, p.turn, p.flip)).collect(),
                Err(_) => vec!["unsolved".into()],
            })
        }
        "curves" => {
            let int = |v: &Value, what: &str| v.as_i64().ok_or(format!("{what}: not a whole number"));
            let mut map = WorldMap::new("golden", "Golden", int(&case["width"], "width")? as usize, int(&case["height"], "height")? as usize, "grass");
            map.level.fill(0);
            for s in case["strokes"].as_array().ok_or("strokes: not a list")? {
                let points = s["points"].as_array().ok_or("a stroke's points: not a list")?.iter().map(|p| Ok([int(&p[0], "a point")? as i32, int(&p[1], "a point")? as i32])).collect::<Result<Vec<_>, String>>()?;
                let style = s["style"].as_str().ok_or("a stroke's style: not a text")?.to_string();
                map.strokes.push(Stroke { style, points, seed_salt: s["seed_salt"].as_u64().unwrap_or(0) as u32, ..Default::default() });
            }
            map.strokes.sort();
            map.wfc.insert(ModuleLayer::Stroke.name().into(), Wfc { seed: seed as u32, v: content::WFC_VERSION });
            Ok(match crate::stroke_layer::lay(&map, &content) {
                Ok(laid) => laid.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke).map(|p| format!("{},{} {} {} {}", p.at[0], p.at[1], p.module, p.turn, p.flip)).collect(),
                Err(r) => vec![format!("refused: {r}")],
            })
        }
        "detail" => {
            let id = case["map"].as_str().ok_or("map: not a text")?;
            let mut map = WorldMap::from_record(content.maps.get(id).ok_or(format!("{id}: no such committed map"))?);
            let mut content = content;
            if let Some(pieces) = case["pieces"].as_array() {
                let own: Vec<String> = content.modules.iter().filter(|m| m.layer == ModuleLayer::Detail).map(|m| m.id.clone()).collect();
                for id in own {
                    content.modules.remove(&id);
                }
                for p in pieces {
                    let m: Module = serde_json::from_value(p.clone()).map_err(|e| format!("a piece: {e}"))?;
                    if m.layer != ModuleLayer::Detail {
                        return Err(format!("{}: not a detail piece", m.id));
                    }
                    content.modules.put(m, Space::Content);
                }
            }
            let seed = u32::try_from(seed).ok().filter(|&s| s > 0).ok_or("seed: a detail seed is 1 to 4294967295")?;
            map.modules.retain(|p| p.layer != ModuleLayer::Detail);
            // a re-roll lays from the seed after the map's
            map.wfc.insert(ModuleLayer::Detail.name().into(), Wfc { seed: seed - 1, v: content::WFC_VERSION });
            let (relaid, _) = crate::detail_layer::reroll(&mut map, &content).map_err(|e| e.to_string())?;
            Ok(if relaid.unlaid.is_empty() {
                map.modules.iter().filter(|p| p.layer == ModuleLayer::Detail).map(|p| format!("{},{},{} {} {} {}", p.at[0], p.at[1], p.slab, p.module, p.turn, p.flip)).collect()
            } else {
                relaid.unlaid.iter().map(|u| format!("unlaid: {} {}: {}", u.source, u.style, u.report.headline().replace(';', ","))).collect()
            })
        }
        _ => Err(format!("kind: {kind} isn't floors, volume, curves or detail")),
    }
}

/// `answer` with the game's content, for the kinds that need it.
pub fn answer_with(text: &str, content: Option<&Content>) -> String {
    match serde_json::from_str::<Value>(text) {
        Err(e) => format!("?|error: {e}"),
        Ok(case) => {
            let name = case["name"].as_str().unwrap_or("?").to_string();
            match lay_with(&case, content) {
                Ok(lines) => format!("{name}|{}", lines.join(";")),
                Err(e) => format!("{name}|error: {e}"),
            }
        }
    }
}

/// A floors case's lines, or what's wrong with the case.
pub fn lay(case: &Value) -> Result<Vec<String>, String> {
    let str_of = |v: &Value, what: &str| v.as_str().map(str::to_string).ok_or_else(|| format!("{what}: not a text"));
    let int_of = |v: &Value, what: &str| v.as_i64().ok_or_else(|| format!("{what}: not a whole number"));
    let set = str_of(&case["set"], "set")?;
    let mut content = Content::default();
    for t in case["tiles"].as_array().ok_or("tiles: not a list")? {
        let id = str_of(&t["id"], "a tile's id")?;
        let edges: Vec<String> = t["edges"].as_array().ok_or("a tile's edges: not a list")?.iter().map(|e| str_of(e, "an edge")).collect::<Result<_, _>>()?;
        let edges: [String; 4] = edges.try_into().map_err(|_| format!("{id}: not four edges"))?;
        let floor = FloorTile { set: set.clone(), edges, weight: t["weight"].as_f64().unwrap_or(1.0), turns: t["turns"].as_bool().unwrap_or(false) };
        content.props.put(Prop { id: id.clone(), name: id, category: "floor".into(), footprint: [1, 1], height: 0.05, floor: Some(floor), ..Default::default() }, Space::Content);
    }
    let pair = |v: &Value, what: &str| -> Result<(i32, i32), String> { Ok((int_of(&v[0], what)? as i32, int_of(&v[1], what)? as i32)) };
    let holes: Vec<(i32, i32)> = case["holes"].as_array().map(|h| h.iter().map(|c| pair(c, "a hole")).collect::<Result<_, _>>()).transpose()?.unwrap_or_default();
    let (w, h) = (int_of(&case["width"], "width")? as i32, int_of(&case["height"], "height")? as i32);
    let cells: Vec<(i32, i32)> = (0..h).flat_map(|z| (0..w).map(move |x| (x, z))).filter(|c| !holes.contains(c)).collect();
    let mut fixed: HashMap<(i32, i32), Laid> = HashMap::new();
    for f in case["fixed"].as_array().map(Vec::as_slice).unwrap_or_default() {
        fixed.insert(pair(&f["at"], "a fixed cell")?, Laid { tile: str_of(&f["tile"], "a fixed tile")?, turn: int_of(&f["turn"], "a fixed turn")? as u8, flip: f["flip"].as_bool().unwrap_or(false) });
    }
    let seed = case["seed"].as_u64().ok_or("seed: not a whole number")?;
    Ok(match floors::lay(&content, &set, &cells, &fixed, seed) {
        Ok(laid) => laid.iter().map(|((x, z), l)| format!("{x},{z} {} {}", l.tile, l.turn)).collect(),
        Err(e) => vec![e.at.map(|(x, z)| format!("unlaid at {x},{z}")).unwrap_or_else(|| "unlaid".into())],
    })
}

/// A case given as JSON text, its answer as one text: `name|line;line;...`, or `name|error:
/// ...`; without the game's content (a floors case). The app's `wfcgolden:` command puts
/// `answer_with` its content in the `wfcgolden` hook.
pub fn answer(text: &str) -> String {
    answer_with(text, None)
}
