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

use std::collections::HashMap;

use content::{Content, FloorTile, Prop, Space};
use serde_json::Value;

use crate::floors::{self, Laid};

/// A case's lines, or what's wrong with the case.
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
/// ...` (the app's `wfcgolden:` command puts it in the `wfcgolden` hook).
pub fn answer(text: &str) -> String {
    match serde_json::from_str::<Value>(text) {
        Err(e) => format!("?|error: {e}"),
        Ok(case) => {
            let name = case["name"].as_str().unwrap_or("?").to_string();
            match lay(&case) {
                Ok(lines) => format!("{name}|{}", lines.join(";")),
                Err(e) => format!("{name}|error: {e}"),
            }
        }
    }
}
