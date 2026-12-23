//! The volume layer laid again round an edit of blocks, the rest of its bake standing (design
//! section 5): the dual nodes the changed blocks touch, dilated by `r` cells across and
//! `(r + 1) / 2` slabs up and down (2 and 1 at first), are solved again; the nodes just outside
//! (the ring) stay pinned to the modules laid there, `by_hand` modules stay as they are, and
//! the kit's global constraints, if it has any, see the rest through their summaries
//! (`wfc::local::Whole::window`). A window that fails grows by `step` up to `r_max`; past that
//! nothing is laid (decision D2): the bake stays as it was and the window's nodes are reported
//! unsolved, never a module breaking the rules. The kit's global constraints are those its
//! records declare (`count`, `walk`: `Kit::declared_globals`) and any the rules add
//! (`Rules::globals`). With the starter kit (no global constraint) a window can't fail: the
//! plain module of every code mates with whatever stands round it.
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
use crate::solve_report::{piece_name, Place, SolveReport};
use crate::wfc::local::{Global, Growth, Whole, Why};
use crate::wfc::{bits, solve, BuildError, Budgets, Conflict, ConflictKind, Node, Stats, Variant, Window};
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
    /// global constraints over a map's nodes (`Dual::of`) on top of those the kit's records
    /// declare (`Kit::declared_globals`); none for the starter kit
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
/// why, also said in words (`report`: the cells, the culprit first, and the constraint). The
/// bake stays as it was (D2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsolved {
    pub r: u32,
    pub nodes: Vec<DualNode>,
    /// the node the solver emptied last (or that no piece of the kit fits), when it says
    pub at: Option<DualNode>,
    pub why: Why,
    pub report: SolveReport,
}

/// A window laid again from the next seed (`reroll`): what was laid, the header's new seed
/// (written only now it laid), and whether the pieces came out as they were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rerolled {
    pub laid: Laid,
    pub seed: u32,
    pub same: bool,
}

/// A dual node's place in a report.
pub fn place(n: DualNode) -> Place {
    Place::node(n.at[0], n.at[1], n.slab)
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
/// each tag a recipe forces there, when some of the variants filling them carry it (those a
/// recipe keeps for where it forces their tag too; else that recipe is passed over).
fn narrowed(kit: &Kit, map: &WorldMap, recipes: &[&Recipe], node: DualNode, c: u8) -> Vec<u64> {
    let mut mask = super::domain(kit, c);
    for tag in forced(map, recipes, node) {
        let fill = (0..kit.variants().len() as Variant).filter(|&v| kit.variants()[v as usize].occupancy == c && (bits::contains(&mask, v) || kit.recipe_only(v)));
        let with: Vec<Variant> = fill.filter(|&v| kit.variants()[v as usize].faces.iter().flatten().any(|t| t.name == tag)).collect();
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
    let header = map.wfc.get(LAYER).map_or(FIRST_SEED, |w| w.seed);
    solve_nodes(map, rules, &touched(changed), &[], header)
}

/// The volume records in order, with their nodes.
fn laid_of(map: &WorldMap) -> Vec<(DualNode, &ModulePut)> {
    map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).map(|p| (DualNode { at: p.at, slab: p.slab }, p)).collect()
}

/// Each node's laid variant, when it still fits its blocks.
fn baked_of(kit: &Kit, dual: &Dual, laid: &[(DualNode, &ModulePut)]) -> Vec<Option<Variant>> {
    let laid_at = |n: DualNode| laid.binary_search_by(|(m, _)| m.cmp(&n)).ok().map(|i| laid[i].1);
    dual.nodes
        .iter()
        .zip(&dual.codes)
        .map(|(&n, &c)| laid_at(n).and_then(|p| kit.index_of(&p.module, p.turn, p.flip)).filter(|&v| kit.variants()[v as usize].occupancy == c))
        .collect()
}

/// The nodes whose laid module doesn't fit (none laid, a module the kit hasn't, one that no
/// longer fills its blocks) and those with a module where no block is left, sorted: what the
/// next solve lays whatever the edit (D-2). A pure function of the map and the kit, so the
/// editor can mark them unsolved again on opening a map, an undo, or a layer turned back on.
pub fn unfit(map: &WorldMap, kit: &Kit) -> Result<Vec<DualNode>, BuildError> {
    let dual = Dual::of(map)?;
    let laid = laid_of(map);
    let mut out: Vec<DualNode> = dual.nodes.iter().zip(baked_of(kit, &dual, &laid)).filter(|(_, b)| b.is_none()).map(|(&n, _)| n).collect();
    out.extend(laid.iter().map(|&(n, _)| n).filter(|&n| dual.index(n).is_none()));
    out.sort();
    out.dedup();
    Ok(out)
}

/// `solve_window` on nodes: `freed` (whose blocks changed: a piece put by hand there can't
/// stay) and `also` (laid again, but a piece put by hand there stays), from the header's
/// seed `header`. The unfit nodes (`unfit`) are freed too.
fn solve_nodes(map: &WorldMap, rules: &Rules, freed: &[DualNode], also: &[DualNode], header: u32) -> Result<Result<Laid, Unsolved>, BuildError> {
    let kit = rules.kit;
    let dual = Dual::of(map)?;
    let laid = laid_of(map);
    let laid_at = |n: DualNode| laid.binary_search_by(|(m, _)| m.cmp(&n)).ok().map(|i| laid[i].1);
    let baked = baked_of(kit, &dual, &laid);
    let mut freed = freed.to_vec();
    freed.extend(dual.nodes.iter().zip(&baked).filter(|(_, b)| b.is_none()).map(|(&n, _)| n));
    freed.extend(laid.iter().map(|&(n, _)| n).filter(|&n| dual.index(n).is_none()));
    freed.sort();
    freed.dedup();
    let mut edit = freed.clone();
    edit.extend_from_slice(also);
    edit.sort();
    edit.dedup();
    let baked: Vec<Variant> = baked.iter().map(|b| b.unwrap_or(0)).collect();
    // the kit's own constraints (its records' `count` and `walk`), then the rules' extra ones
    let mut globals = kit.declared_globals(&dual);
    globals.extend((rules.globals)(&dual));
    let whole = Whole { graph: dual.graph.clone(), compat: kit.compat().clone(), weights: kit.weights().to_vec(), pins: vec![], globals, fallback: kit.fallbacks().to_vec() };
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
        let unsolved = |why: Why, r: u32| {
            let at = match &why {
                Why::Conflict(c) => c.node.map(|l| dual.nodes[w.nodes()[l as usize] as usize]),
                Why::NoSummary => None,
            };
            let place_of = |x: Node| place(dual.nodes[x as usize]);
            let piece = |v: Variant| kit.key(v).map_or(format!("piece {v}"), |(m, t, f)| piece_name(m, t, f));
            let report = SolveReport::of(LAYER, &why, r, &w, &inside, &place_of, &piece, &whole.globals);
            Unsolved { r, nodes: inside.iter().map(|&x| dual.nodes[x as usize]).collect(), at, why, report }
        };
        // a node no piece of the kit fills: no window, however wide, lays it
        if let Some(&x) = inside.iter().find(|&&x| super::domain(kit, dual.codes[x as usize]).iter().all(|&b| b == 0)) {
            let c = Conflict { kind: ConflictKind::Initial, node: w.local(x), constraint: None, decisions: vec![], stats: Stats::default() };
            let mut u = unsolved(Why::Conflict(c), r);
            u.report = SolveReport::no_fit(LAYER, place(dual.nodes[x as usize]), u.nodes.iter().map(|&n| place(n)).collect(), r);
            return Ok(Err(u));
        }
        let why = match whole.window(&w, &baked)? {
            None => Why::NoSummary,
            Some(mut p) => {
                // (the ring is pinned to what's laid there already)
                for (l, &x) in w.nodes().iter().enumerate().filter(|&(_, &x)| w.inside(x)) {
                    let (n, c) = (dual.nodes[x as usize], dual.codes[x as usize]);
                    match laid_at(n).filter(|p| p.by_hand) {
                        // put by hand and still fitting its blocks: it stays, at every r
                        Some(_) if freed.binary_search(&n).is_err() => p.pin(l as Node, &[baked[x as usize]])?,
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
            return Ok(Err(unsolved(why, r)));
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

/// The pieces round `nodes` laid again as an edit's, from the header's seed, though their
/// blocks stay as they were: a piece put by hand there stays (a piece picked for a node, the
/// neighbours following it). Unsolved, the map's modules stay as they were.
pub fn relay_round(map: &mut WorldMap, rules: &Rules, nodes: &[DualNode]) -> Result<Result<Laid, Unsolved>, BuildError> {
    let header = map.wfc.get(LAYER).map_or(FIRST_SEED, |w| w.seed);
    let out = solve_nodes(map, rules, &[], nodes, header)?;
    if let Ok(laid) = &out {
        commit(map, laid);
    }
    Ok(out)
}

/// The pieces of `window` (and round it, as an edit's) laid again from the header's next
/// seed (D-3): pieces put by hand stay, as everything outside the window does. Laid, the
/// window is committed and the header gets the new seed; unsolved, the map is as it was, its
/// seed too, so the next re-roll tries the same one again.
pub fn reroll(map: &mut WorldMap, rules: &Rules, window: &[DualNode]) -> Result<Result<Rerolled, Unsolved>, BuildError> {
    let seed = map.wfc.get(LAYER).map_or(FIRST_SEED, |w| w.seed).wrapping_add(1);
    let out = solve_nodes(map, rules, &[], window, seed)?;
    Ok(out.map(|laid| {
        let was: Vec<&ModulePut> = map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume && laid.area.contains(DualNode { at: p.at, slab: p.slab })).collect();
        let same = was.len() == laid.modules.len() && was.iter().zip(&laid.modules).all(|(a, b)| *a == b);
        commit(map, &laid);
        map.wfc.get_mut(LAYER).expect("commit puts the header").seed = seed;
        Rerolled { laid, seed, same }
    }))
}

#[cfg(test)]
mod tests;
