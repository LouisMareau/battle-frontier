//! The volume layer laid again round an edit of blocks, the rest of its bake standing (design
//! section 5): the dual nodes the changed blocks touch, dilated by `r` cells across and
//! `(r + 1) / 2` slabs up and down (2 and 1 at first), are solved again; the nodes just outside
//! (the ring) stay pinned to the modules laid there, `by_hand` modules stay as they are, and
//! the kit's global constraints, if it has any, see the rest through their summaries
//! (`wfc::local::Whole::window`). A window that fails grows by `step` up to `r_max`; past that
//! nothing is laid (decision D2): the bake stays as it was and the window's nodes are reported
//! unsolved, never a module breaking the rules. With the starter kit (no global constraint)
//! a window can't fail: the plain module of every code mates with whatever stands round it.
//!
//! What's laid replaces the volume records inside the window only (`commit`), in their order,
//! all at once: a record outside it is never touched, and one inside whose module stays is
//! written back as it was, so a saved diff shows the window's changes and nothing else.
//!
//! Before each solve the map's recipes (`content::Recipe`) narrow the window's nodes: where
//! the blocks show a recipe's pattern, its tagged nodes may only take a module with that tag.
//!
//! A window's seed comes from the map's id, the layer, the `wfc` header's seed (a re-roll
//! changes it), the window's origin (its first node) and the solver's version: the same edit
//! of the same map lays the same modules, on every target.

use std::collections::BTreeSet;

use content::socket::turn_code;
use content::{Level, ModuleLayer, ModulePut, Recipe};

use super::{code, Dual, DualNode};
use crate::kit::Kit;
use crate::wfc::local::{Global, Growth, Whole, Why};
use crate::wfc::{bits, solve, BuildError, Budgets, Node, Stats, Variant, Window};
use crate::WorldMap;

/// The layer's name in the map's `wfc` header.
pub const LAYER: &str = "volume";

/// The header's seed when a map has none yet (as the starter test house's).
pub const FIRST_SEED: u32 = 1;

/// How a block edit's window grows: 2 cells round it (and a slab up and down), then 4, 6, 8,
/// each under the solver's measured default budgets (a 17 by 17 by 4 window, 5 to 15 ms).
pub const GROWTH: Growth = Growth { r: 2, step: 2, r_max: 8, budgets: Budgets::DEFAULT };

/// What the volume layer lays with.
pub struct Rules<'a> {
    pub kit: &'a Kit,
    /// applied in id order
    pub recipes: Vec<&'a Recipe>,
    /// the kit's global constraints over a map's nodes (`Dual::of`; none for the starter kit)
    pub globals: &'a dyn Fn(&Dual) -> Vec<Global>,
    pub growth: Growth,
}

fn no_globals(_: &Dual) -> Vec<Global> {
    vec![]
}

impl<'a> Rules<'a> {
    /// The kit, the game's volume recipes, no global constraint, `GROWTH`.
    pub fn new(kit: &'a Kit, content: &'a content::Content) -> Rules<'a> {
        let mut recipes: Vec<&Recipe> = content.recipes.iter().filter(|r| r.layer == ModuleLayer::Volume).collect();
        recipes.sort_by(|a, b| a.id.cmp(&b.id));
        Rules { kit, recipes, globals: &no_globals, growth: GROWTH }
    }
}

/// The nodes of a window: those within `r` cells across and `(r + 1) / 2` slabs up or down of
/// one of the edit's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub r: u32,
    /// sorted, each once
    pub nodes: Vec<DualNode>,
}

impl Area {
    pub fn round(edit: &[DualNode], r: u32) -> Area {
        let (r, up) = (r as i32, r.div_ceil(2) as i32);
        let mut set = BTreeSet::new();
        for e in edit {
            for dz in -r..=r {
                for dx in -r..=r {
                    for ds in -up..=up {
                        if let Ok(slab) = Level::try_from(e.slab as i32 + ds) {
                            set.insert(DualNode { at: [e.at[0] + dx, e.at[1] + dz], slab });
                        }
                    }
                }
            }
        }
        Area { r: r as u32, nodes: set.into_iter().collect() }
    }

    pub fn contains(&self, n: DualNode) -> bool {
        self.nodes.binary_search(&n).is_ok()
    }
}

/// A window laid: its area and the volume records for the nodes in it holding blocks, in
/// order (those unchanged as they were).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Laid {
    pub area: Area,
    pub modules: Vec<ModulePut>,
    pub seed: u64,
    pub stats: Stats,
}

/// Nothing laid: the widest window tried, its nodes holding blocks (to mark unsolved), and
/// why. The bake stays as it was (D2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsolved {
    pub r: u32,
    pub nodes: Vec<DualNode>,
    /// the node the solver emptied last, when it says
    pub at: Option<DualNode>,
    pub why: Why,
}

/// The nodes holding one of these blocks: what a block put or taken away changes.
pub fn touched(blocks: &[(i32, i32, Level)]) -> Vec<DualNode> {
    let mut out = vec![];
    for &(x, z, s) in blocks {
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            for slab in [s.checked_sub(1), Some(s)].into_iter().flatten() {
                out.push(DualNode { at: [x + dx, z + dz], slab });
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// A pattern's place turned `t` quarters clockwise (seen from above) round its origin.
fn turned(at: [i32; 3], t: u8) -> [i32; 3] {
    (0..t).fold(at, |[x, z, y], _| [-z, x, y])
}

fn turned_code(code: u8, t: u8) -> u8 {
    (0..t).fold(code, |c, _| turn_code(c))
}

/// The tags the recipes force on a node, in the recipes' order, each once: a recipe's tagged
/// pattern node is there and the blocks round the rest of its pattern are as it says (in any
/// of its turns, if it turns).
pub fn forced<'r>(map: &WorldMap, recipes: &[&'r Recipe], node: DualNode) -> Vec<&'r str> {
    let mut out: Vec<&str> = vec![];
    for r in recipes {
        let Some(codes) = r.pattern.iter().map(|n| n.code()).collect::<Option<Vec<u8>>>() else { continue };
        for t in 0..if r.turns { 4 } else { 1 } {
            for anchor in r.pattern.iter().filter(|n| !n.tag.is_empty()) {
                let [ax, az, ay] = turned(anchor.at, t);
                let origin = [node.at[0] - ax, node.at[1] - az, node.slab as i32 - ay];
                let fits = r.pattern.iter().zip(&codes).all(|(n, &c)| {
                    let [dx, dz, dy] = turned(n.at, t);
                    Level::try_from(origin[2] + dy).is_ok_and(|slab| code(map, DualNode { at: [origin[0] + dx, origin[1] + dz], slab }) == turned_code(c, t))
                });
                if fits && !out.contains(&anchor.tag.as_str()) {
                    out.push(&anchor.tag);
                }
            }
        }
    }
    out
}

/// A node's choices before the solve: the variants filling its blocks (`super::domain`), then
/// each tag a recipe forces there, when some of them carry it (else that recipe is passed over).
fn narrowed(kit: &Kit, map: &WorldMap, recipes: &[&Recipe], node: DualNode, c: u8) -> Vec<u64> {
    let mut mask = super::domain(kit, c);
    for tag in forced(map, recipes, node) {
        let with: Vec<Variant> = bits::ones(&mask).filter(|&v| kit.variants()[v as usize].faces.iter().flatten().any(|t| t.name == tag)).collect();
        if !with.is_empty() {
            mask = bits::mask(kit.variants().len() as u32, &with);
        }
    }
    mask
}

/// FNV-1a over the seed's parts.
fn seed_of(map: &WorldMap, header: u32, origin: DualNode) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
    };
    eat(map.id.as_bytes());
    eat(&[0]);
    eat(LAYER.as_bytes());
    eat(&header.to_le_bytes());
    eat(&origin.at[0].to_le_bytes());
    eat(&origin.at[1].to_le_bytes());
    eat(&origin.slab.to_le_bytes());
    eat(&content::WFC_VERSION.to_le_bytes());
    h
}

/// The volume layer laid again round `changed` (the blocks put or taken away, already done on
/// `map`): see the module's doc. Nodes whose laid module no longer fits their blocks (none
/// laid, a module the kit hasn't, an old window left unsolved) join the edit, and so does a
/// module laid where no block is left. `map` is never changed: `commit` puts `Laid` in.
pub fn solve_window(map: &WorldMap, rules: &Rules, changed: &[(i32, i32, Level)]) -> Result<Result<Laid, Unsolved>, BuildError> {
    let kit = rules.kit;
    let dual = Dual::of(map)?;
    let laid: Vec<(DualNode, &ModulePut)> = map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).map(|p| (DualNode { at: p.at, slab: p.slab }, p)).collect();
    let laid_at = |n: DualNode| laid.binary_search_by(|(m, _)| m.cmp(&n)).ok().map(|i| laid[i].1);
    // each node's laid variant, when it still fits its blocks
    let baked: Vec<Option<Variant>> = dual
        .nodes
        .iter()
        .zip(&dual.codes)
        .map(|(&n, &c)| laid_at(n).and_then(|p| kit.index_of(&p.module, p.turn, p.flip)).filter(|&v| kit.variants()[v as usize].occupancy == c))
        .collect();
    let mut edit = touched(changed);
    edit.extend(dual.nodes.iter().zip(&baked).filter(|(_, b)| b.is_none()).map(|(&n, _)| n));
    edit.extend(laid.iter().map(|&(n, _)| n).filter(|&n| dual.index(n).is_none()));
    edit.sort();
    edit.dedup();
    let baked: Vec<Variant> = baked.iter().map(|b| b.unwrap_or(0)).collect();
    let header = map.wfc.get(LAYER).map_or(FIRST_SEED, |w| w.seed);
    let whole = Whole { graph: dual.graph.clone(), compat: kit.compat().clone(), weights: kit.weights().to_vec(), pins: vec![], globals: (rules.globals)(&dual) };
    let growth = &rules.growth;
    let mut r = growth.r;
    loop {
        let area = Area::round(&edit, r);
        let inside: Vec<Node> = area.nodes.iter().filter_map(|&n| dual.index(n)).collect();
        let Some(&first) = inside.first() else {
            // only blocks taken away: nothing left to lay, the old modules go
            return Ok(Ok(Laid { area, modules: vec![], seed: 0, stats: Stats::default() }));
        };
        let seed = seed_of(map, header, dual.nodes[first as usize]);
        let w = Window::new(&dual.graph, &inside);
        let why = match whole.window(&w, &baked)? {
            None => Why::NoSummary,
            Some(mut p) => {
                // (the ring is pinned to what's laid there already)
                for (l, &x) in w.nodes().iter().enumerate().filter(|&(_, &x)| w.inside(x)) {
                    let (n, c) = (dual.nodes[x as usize], dual.codes[x as usize]);
                    match laid_at(n).filter(|p| p.by_hand) {
                        // put by hand and still fitting: it stays
                        Some(_) if edit.binary_search(&n).is_err() => p.pin(l as Node, &[baked[x as usize]])?,
                        _ => p.pin_mask(l as Node, &narrowed(kit, map, &rules.recipes, n, c))?,
                    }
                }
                match solve(p, seed, growth.budgets)? {
                    Ok(s) => {
                        let modules = inside
                            .iter()
                            .map(|&x| {
                                let (n, v) = (dual.nodes[x as usize], s.variants[w.local(x).unwrap() as usize]);
                                match laid_at(n).filter(|p| kit.index_of(&p.module, p.turn, p.flip) == Some(v)) {
                                    Some(p) => p.clone(),
                                    None => {
                                        let (module, turn, flip) = kit.key(v).expect("a variant of the kit");
                                        ModulePut { layer: ModuleLayer::Volume, at: n.at, slab: n.slab, module: module.into(), turn, flip, by_hand: false }
                                    }
                                }
                            })
                            .collect();
                        return Ok(Ok(Laid { area, modules, seed, stats: s.stats }));
                    }
                    Err(c) => Why::Conflict(c),
                }
            }
        };
        if inside.len() == dual.nodes.len() || r >= growth.r_max || growth.step == 0 {
            let at = match &why {
                Why::Conflict(c) => c.node.map(|l| dual.nodes[w.nodes()[l as usize] as usize]),
                Why::NoSummary => None,
            };
            return Ok(Err(Unsolved { r, nodes: inside.iter().map(|&x| dual.nodes[x as usize]).collect(), at, why }));
        }
        r = (r + growth.step).min(growth.r_max);
    }
}

/// Puts a laid window into the map, all at once: the volume records inside its area are
/// replaced by its modules, every other record stays as it was, the order kept; the `wfc`
/// header gets the layer (seed `FIRST_SEED`) if it had none, and the solver's version.
pub fn commit(map: &mut WorldMap, laid: &Laid) {
    let mut modules: Vec<ModulePut> = map.modules.iter().filter(|p| p.layer != ModuleLayer::Volume || !laid.area.contains(DualNode { at: p.at, slab: p.slab })).cloned().collect();
    modules.extend(laid.modules.iter().cloned());
    modules.sort_by(|a, b| a.key().cmp(&b.key()));
    map.modules = modules;
    map.wfc.entry(LAYER.to_string()).or_insert(content::Wfc { seed: FIRST_SEED, v: content::WFC_VERSION }).v = content::WFC_VERSION;
}

/// One edit's solve: `solve_window` and, when it lays, `commit`. Unsolved, the map's modules
/// stay as they were (D2) and the window's nodes are given back to mark.
pub fn relay(map: &mut WorldMap, rules: &Rules, changed: &[(i32, i32, Level)]) -> Result<Result<Laid, Unsolved>, BuildError> {
    let out = solve_window(map, rules, changed)?;
    if let Ok(laid) = &out {
        commit(map, laid);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
