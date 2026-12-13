//! The module ids the maps lay that no module has (a module renamed or deleted from its kit):
//! which maps lay each one, on which nodes, and which modules' `not_next_to` name it, read in
//! one pass over every map, rows and chunks. The content check says it (`disk::check_stale_modules`);
//! `bake-maps --rename` names the records anew or lays them again.

use std::collections::BTreeMap;

use crate::model::{Chunk, Level, Map, ModulePut};
use crate::module::ModuleLayer;
use crate::{Content, Entry, Space};

/// How many of a map's nodes a summary line names before it counts the rest.
const NODES_SAID: usize = 8;

/// One laid record naming a module no module is.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleUse {
    pub map: String,
    pub space: Space,
    pub layer: ModuleLayer,
    pub at: [i32; 2],
    pub slab: Level,
}

impl ModuleUse {
    /// The node as the content check names it: "volume node [2, 1] slab 1".
    pub fn node(&self) -> String {
        format!("{} node [{}, {}] slab {}", self.layer.name(), self.at[0], self.at[1], self.slab)
    }
}

/// An id no module has, and what names it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StaleModule {
    /// the records laying it: maps by id, each map's records in its own order
    pub nodes: Vec<ModuleUse>,
    /// the modules whose `not_next_to` names it, by id
    pub named_by: Vec<String>,
}

/// A detail record of a railing's piece: it names its prop, not a module
/// (`railings_to_modules`), so it's never stale.
pub fn railing_record(content: &Content, p: &ModulePut) -> bool {
    p.layer == ModuleLayer::Detail && content.props.get(&p.module).is_some_and(|r| r.railing.is_some())
}

/// Whether a laid record names a module no module is (and isn't a railing's piece).
pub fn is_stale(content: &Content, p: &ModulePut) -> bool {
    !content.modules.contains(&p.module) && !railing_record(content, p)
}

/// Every id no module has that a map lays or a module's `not_next_to` names, by id; a chunked
/// map's records from `chunks_of` (its chunk files). The records are the ones the map's cells
/// keep (`Map::cells`), the ones the content check says.
pub fn stale_modules(content: &Content, chunks_of: &dyn Fn(&Entry<Map>) -> Vec<Chunk>) -> BTreeMap<String, StaleModule> {
    let mut out: BTreeMap<String, StaleModule> = BTreeMap::new();
    let mut maps: Vec<&Entry<Map>> = content.maps.entries().iter().collect();
    maps.sort_by(|a, b| a.value.id.cmp(&b.value.id));
    for e in maps {
        let m = &e.value;
        let modules = if m.chunked() {
            m.cells(&chunks_of(e)).modules
        } else if m.modules.iter().any(|p| is_stale(content, p)) {
            m.cells(&[]).modules
        } else {
            continue;
        };
        for p in modules.iter().filter(|p| is_stale(content, p)) {
            let used = ModuleUse { map: m.id.clone(), space: e.space, layer: p.layer, at: p.at, slab: p.slab };
            out.entry(p.module.clone()).or_default().nodes.push(used);
        }
    }
    for m in content.modules.iter() {
        for n in m.not_next_to.iter().filter(|n| **n != m.id && !content.modules.contains(n)) {
            let named_by = &mut out.entry(n.clone()).or_default().named_by;
            if !named_by.contains(&m.id) {
                named_by.push(m.id.clone());
            }
        }
    }
    for s in out.values_mut() {
        s.named_by.sort();
    }
    out
}

/// What to do about a laid record naming a module no module is, after the content check's
/// "no such module": the module renamed, or deleted.
pub fn stale_module_hint(id: &str) -> String {
    format!("renamed: `bake-maps --rename {id}=<new id>` names it anew on every map; deleted: `bake-maps --rename {id}=` lays its nodes again")
}

/// One line for each id some map lays that no module has: every map laying it with its nodes
/// (the first `NODES_SAID` of a map, then how many more), the modules naming it in their
/// `not_next_to`, and what to do. Ids in order, maps by id.
pub fn stale_module_lines(stale: &BTreeMap<String, StaleModule>) -> Vec<String> {
    let mut out = vec![];
    for (id, s) in stale.iter().filter(|(_, s)| !s.nodes.is_empty()) {
        let mut maps: Vec<String> = vec![];
        for nodes in s.nodes.chunk_by(|a, b| a.map == b.map) {
            let mut said: Vec<String> = nodes.iter().take(NODES_SAID).map(ModuleUse::node).collect();
            if nodes.len() > NODES_SAID {
                said.push(format!("and {} more", nodes.len() - NODES_SAID));
            }
            maps.push(format!("{} ({})", nodes[0].map, said.join(", ")));
        }
        let n = maps.len();
        let mut line = format!("modules/{id}: no such module, and {n} map{} lay{} it: {}", if n == 1 { "" } else { "s" }, if n == 1 { "s" } else { "" }, maps.join(", "));
        if !s.named_by.is_empty() {
            line += &format!("; the not_next_to of {} names it", s.named_by.join(", "));
        }
        line += &format!(" ({})", stale_module_hint(id));
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Prop, RailingPiece};
    use crate::module::Module;

    fn put(layer: ModuleLayer, module: &str, x: i32) -> ModulePut {
        ModulePut { layer, at: [x, 1], slab: 0, module: module.into(), turn: 0, flip: false, by_hand: false }
    }

    /// A railing's piece (a detail record of its prop) and the kit's own modules aren't stale;
    /// an id only a `not_next_to` names is kept for its module but gets no line of maps; a map's
    /// nodes past the first 8 are counted.
    #[test]
    fn railings_and_the_kits_modules_are_never_stale_and_long_lists_are_counted() {
        let mut c = Content::default();
        c.modules.put(Module { id: "wall_run".into(), not_next_to: vec!["arch".into()], ..Default::default() }, Space::Content);
        c.props.put(Prop { id: "rail_post".into(), railing: Some(RailingPiece { style: "wood".into(), part: "post".into(), ..Default::default() }), ..Default::default() }, Space::Content);
        let mut modules = vec![put(ModuleLayer::Detail, "rail_post", 1), put(ModuleLayer::Volume, "wall_run", 0)];
        // a railing piece's id on the volume layer is stale: only detail records are a prop's
        modules.extend((1..11).map(|x| put(ModuleLayer::Volume, "rail_post", x)));
        c.maps.put(Map { id: "field".into(), width: 12, height: 2, modules, ..Default::default() }, Space::Content);
        let stale = stale_modules(&c, &|_| vec![]);
        assert_eq!(stale.keys().collect::<Vec<_>>(), ["arch", "rail_post"]);
        assert_eq!(stale["arch"], StaleModule { nodes: vec![], named_by: vec!["wall_run".into()] });
        assert_eq!(stale["rail_post"].nodes.len(), 10);
        assert!(stale["rail_post"].nodes.iter().all(|n| n.layer == ModuleLayer::Volume && n.map == "field" && n.space == Space::Content));
        let nodes: Vec<String> = (1..9).map(|x| format!("volume node [{x}, 1] slab 0")).collect();
        assert_eq!(
            stale_module_lines(&stale),
            [format!("modules/rail_post: no such module, and 1 map lays it: field ({}, and 2 more) ({})", nodes.join(", "), stale_module_hint("rail_post"))]
        );
    }
}
