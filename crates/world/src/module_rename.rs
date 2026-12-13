//! A module id renamed or deleted from its kit, put right on a map (`bake-maps --rename`): the
//! records laying the old id named anew, or, the module deleted, laid again by their layers'
//! own solves so the map never keeps the plain boxes of a module that's gone (`laid::look`).
//! Which maps lay an id no module has is the content crate's scan (`content::module_use`).
//!
//! Laid again, only the places of the old id are solved at first, everything round them pinned
//! to what's laid (a window of `r` 0); only where no piece fits in place does the window grow,
//! as an edit's does, and the neighbours that then change are counted (`Renamed::neighbours`).

use std::collections::{BTreeMap, BTreeSet};

use content::module_use::railing_record;
use content::{Content, Level, ModuleLayer, ModulePut};

use crate::volume::window::{self, Rules};
use crate::wfc::local::Growth;
use crate::{auto_detail, detail_layer, stroke_layer, WorldMap};

/// What a rename did on a map: how many records named the old id, and on which layers (in
/// layer order), and how many other places had to change with them (a delete whose pieces
/// couldn't be laid with their neighbours as they were). None, and the map is as it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Renamed {
    pub records: usize,
    pub layers: Vec<ModuleLayer>,
    pub neighbours: usize,
}

/// A delete's windows: the old id's places alone (`r` 0), then 2, 4, 6, 8 round them where
/// nothing fits in place.
const IN_PLACE: Growth = Growth {
    r: 0,
    ..window::GROWTH
};

/// A record's place, whatever its module: its layer, node or cell (or half cell) and slab.
type At = (&'static str, i32, i32, Level);

/// The places, other than `gone`, whose records differ between `was` and `now`.
fn moved(was: &[ModulePut], now: &[ModulePut], gone: &BTreeSet<At>) -> usize {
    let by_place = |ps: &[ModulePut]| {
        let mut out: BTreeMap<At, Vec<ModulePut>> = BTreeMap::new();
        for p in ps.iter().filter(|p| !gone.contains(&p.key())) {
            out.entry(p.key()).or_default().push(p.clone());
        }
        out
    };
    let (was, now) = (by_place(was), by_place(now));
    let places: BTreeSet<&At> = was.keys().chain(now.keys()).collect();
    places
        .into_iter()
        .filter(|k| was.get(k) != now.get(k))
        .count()
}

/// A record naming `old`, a module no module is (a railing's piece names its prop: never one).
fn names(content: &Content, p: &ModulePut, old: &str) -> bool {
    p.module == old && !railing_record(content, p)
}

/// The records of `map` naming `old` (no module of `content` any more) named `new`, a module of
/// the same layer; or with `new` none (the module deleted), laid again by their layers' solves,
/// in place first (`IN_PLACE`): the volume nodes as an edit with no block changed lays them
/// (`window::relay`), the stroke cells taken out and their styles laid again there
/// (`stroke_layer::relay_with`), and the detail round all that (`detail_layer::relay_with`),
/// which also lays its own records of `old` again. A piece of `old` put by hand isn't kept.
/// Refused, the map as it was: `old` still a
/// module, `new` not one or of another layer than a record, or a place that can't be laid.
pub fn rename_module(
    map: &mut WorldMap,
    content: &Content,
    old: &str,
    new: Option<&str>,
) -> Result<Renamed, String> {
    if content.modules.contains(old) {
        return Err(format!(
            "\"{old}\" is still a module: rename or delete its file first"
        ));
    }
    let mut layers: Vec<ModuleLayer> = map
        .modules
        .iter()
        .filter(|p| names(content, p, old))
        .map(|p| p.layer)
        .collect();
    let out = Renamed {
        records: layers.len(),
        ..Renamed::default()
    };
    layers.sort_by_key(|l| l.name());
    layers.dedup();
    if layers.is_empty() {
        return Ok(out);
    }
    match new {
        Some(new) => {
            let Some(m) = content.modules.get(new) else {
                return Err(format!("no module \"{new}\" to name \"{old}\" anew"));
            };
            if let Some(l) = layers.iter().find(|&&l| l != m.layer) {
                return Err(format!("\"{new}\" is a {} module, and \"{old}\" is laid on the {} layer here: lay it again instead (\"{old}=\")", m.layer.name(), l.name()));
            }
            for p in map
                .modules
                .iter_mut()
                .filter(|p| p.module == old && !railing_record(content, p))
            {
                p.module = new.to_string();
            }
        }
        None => {
            let gone: BTreeSet<At> = map
                .modules
                .iter()
                .filter(|p| names(content, p, old))
                .map(|p| p.key())
                .collect();
            let now = laid_again(map, content, old, &layers)?;
            let neighbours = moved(&map.modules, &now.modules, &gone);
            *map = now;
            return Ok(Renamed {
                layers,
                neighbours,
                ..out
            });
        }
    }
    Ok(Renamed { layers, ..out })
}

/// `map` with its records of `old` laid again (see `rename_module`), or why not.
fn laid_again(
    map: &WorldMap,
    content: &Content,
    old: &str,
    layers: &[ModuleLayer],
) -> Result<WorldMap, String> {
    let mut work = map.clone();
    let before = auto_detail::slots(&work, content);
    for p in work.modules.iter_mut().filter(|p| names(content, p, old)) {
        p.by_hand = false;
    }
    // a node whose module the kit hasn't is unfit: an edit of nothing lays it again
    if layers.contains(&ModuleLayer::Volume) {
        let kit =
            crate::volume::kit(content).map_err(|e| format!("volume: no kit to lay with ({e})"))?;
        let rules = Rules {
            growth: IN_PLACE,
            ..Rules::new(&kit, content)
        };
        match window::relay(&mut work, &rules, &[]) {
            Ok(Ok(_)) => {}
            Ok(Err(u)) => return Err(format!("volume: {}", u.report.headline())),
            Err(e) => return Err(format!("volume: {e}")),
        }
    }
    // a stroke record of no style would stand beside the new piece: out first, then each style
    // with a cell left bare laid again (a bare cell of the style is in its edit)
    if layers.contains(&ModuleLayer::Stroke) {
        let gone: Vec<(i32, i32)> = work
            .modules
            .iter()
            .filter(|p| p.layer == ModuleLayer::Stroke && names(content, p, old))
            .map(|p| (p.at[0], p.at[1]))
            .collect();
        work.modules
            .retain(|p| !(p.layer == ModuleLayer::Stroke && names(content, p, old)));
        let styles: BTreeSet<String> = work.strokes.iter().map(|s| s.style.clone()).collect();
        for style in styles {
            let bare = stroke_layer::unfit(&work, content, &style).map_err(|r| r.to_string())?;
            if bare.iter().any(|c| gone.contains(c)) {
                work.modules = stroke_layer::relay_with(&work, content, &style, &[], &IN_PLACE)
                    .map_err(|r| r.to_string())?
                    .modules;
            }
        }
    }
    match detail_layer::relay_with(&mut work, content, &before, &IN_PLACE) {
        Ok(r) if r.unlaid.is_empty() => {}
        Ok(r) => return Err(format!("detail: {}", r.unlaid[0].report.headline())),
        Err(e) => return Err(format!("detail: {e}")),
    }
    if let Some(p) = work.modules.iter().find(|p| names(content, p, old)) {
        return Err(format!(
            "{} node [{}, {}] slab {}: nothing laid there again",
            p.layer.name(),
            p.at[0],
            p.at[1],
            p.slab
        ));
    }
    Ok(work)
}
