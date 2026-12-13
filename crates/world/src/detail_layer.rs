//! The auto-detail layer kept up with its map: after an edit to the blocks or the strokes the
//! detail pieces round what changed are laid again (`relay`), and a re-roll lays every detail
//! piece again from a new detail seed (`reroll`). Contract: `docs/research/auto-detail.md`
//! (findings 29 to 32, 34 and 35).
//!
//! - **What's dirty** is read off the map, never told: the slots (`auto_detail::slots`) before
//!   the edit and after it are compared, and a slot that's new, retagged or restyled, a slot
//!   beside one that went (sharing a grid point with it, in its group), or a slot whose laid
//!   piece no longer fits it, is dirty. So any edit path (a block, a stroke, an undo, a merge)
//!   is followed alike, and an edit that changes no slot lays nothing.
//! - **Where it's laid again**: each group (`detail_rules::group`, one source and style on one
//!   slab) with a dirty slot is solved again on a window of `RADIUS` hops of its graph round
//!   the dirty slots, the ring round it pinned to what's laid, growing 2, 4, 6, 8
//!   (`wfc::local::resolve`, `Growth::default()`); nothing outside the window moves. A window
//!   that can't be laid keeps what was there and says where (`Unlaid`). A slot holding a
//!   piece put by hand (`by_hand`) is never laid again, by a relay or a re-roll: it stays in
//!   the ring, and its neighbours are laid to meet it.
//! - **Seeds**: a group's own (`group_seed`: its source, style and slab, and the detail seed's
//!   salt, `bake::detail_salt`), each window adding its first node. The volume and stroke
//!   layers' seeds never come into it, and a re-roll changes the detail seed alone, so walls
//!   and strokes never move.
//! - **The records**: the detail layer's `modules` (`layer: detail`), placed in half cells
//!   (`ModulePut::per_cell`), turned by the slot's frame (an edge along z a quarter) plus the
//!   piece's own turn. A building's railings are kept on its floors (`WorldMap::from_chunks`)
//!   and laid by the bake (`bake::bake_buildings_with`); this module leaves them to it, but a
//!   re-roll lays them again too.

use std::collections::BTreeMap;

use content::{Content, Level, ModuleLayer, ModulePut};

use crate::auto_detail::{self, ends, Slot, SlotKind};
use crate::bake;
use crate::detail_rules::{group, Group, Rules, NONE};
use crate::solve_report::{piece_name, Place, SolveReport};
use crate::wfc::local::{hops, resolve, Growth, LayerSeed, Why};
use crate::wfc::{BuildError, Budgets, Dice, Variant, Window};
use crate::WorldMap;

/// How far round its dirty slots a group is laid again, in hops of its graph (one tie: a span
/// to the post at its end); the window grows from there (`Growth::default()`).
pub const RADIUS: u32 = 2;

/// A group's place: its source, style and slab.
type Key = (String, String, i32);

/// The slots this layer lays: all but a building's holes (its railings, the bake's), by group.
fn groups(slots: Vec<Slot>) -> BTreeMap<Key, Vec<Slot>> {
    let mut out: BTreeMap<Key, Vec<Slot>> = BTreeMap::new();
    for s in slots.into_iter().filter(|s| !s.source.starts_with("hole:")) {
        out.entry((s.source.clone(), s.style.clone(), s.slab)).or_default().push(s);
    }
    out
}

/// The seed a group is laid from: its source, style and slab (FNV-1a), and the detail seed's
/// salt (`bake::detail_salt`; nothing at 0).
pub fn group_seed(key: &Key, detail_seed: u32) -> u64 {
    let text = format!("{}|{}|{}", key.0, key.1, key.2);
    let fnv = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3));
    Dice::new(fnv).next_u64() ^ bake::detail_salt(detail_seed)
}

/// The quarter turns a slot's frame adds to a piece's own turn: an edge along z one (its +x
/// then runs along the edge, as a railing span's), every other slot none.
fn frame(s: &Slot) -> u8 {
    u8::from(s.kind == SlotKind::Edge && s.at[0].rem_euclid(2) == 0)
}

/// The grid points a slot touches: an edge its two ends, a vertex its point, a cell (and a
/// block face, at its cell) its four corners.
fn points(s: &Slot) -> Vec<(i32, i32)> {
    match s.kind {
        SlotKind::Edge => {
            let (a, b) = ends(s.at);
            vec![a, b]
        }
        SlotKind::Vertex => vec![(s.at[0].div_euclid(2), s.at[1].div_euclid(2))],
        SlotKind::Cell | SlotKind::Face => {
            let (x, z) = (s.at[0].div_euclid(2), s.at[1].div_euclid(2));
            vec![(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)]
        }
    }
}

/// The record of a piece laid in a slot.
fn record(s: &Slot, module: &str, turn: u8) -> ModulePut {
    ModulePut { layer: ModuleLayer::Detail, at: s.at, slab: s.slab.clamp(0, Level::MAX as i32) as Level, module: module.to_string(), turn: (frame(s) + turn) % 4, flip: false, by_hand: false }
}

/// A group's laid variant per node, from the records (and which records those are): the
/// variant a record standing in the node's slot says, where it fits; `NONE` elsewhere.
fn laid(rules: &Rules, g: &Group, records: &[ModulePut]) -> (Vec<Variant>, Vec<Option<usize>>) {
    let mut variants = vec![NONE; g.slots.len()];
    let mut whose = vec![None; g.slots.len()];
    for (n, s) in g.slots.iter().enumerate() {
        for (i, r) in records.iter().enumerate() {
            if r.at != s.at || r.slab as i32 != s.slab {
                continue;
            }
            let turn = (r.turn + 4 - frame(s)) % 4;
            if let Some(v) = rules.index_of(&r.module, turn).filter(|&v| rules.fits(v, s)) {
                variants[n] = v;
                whose[n] = Some(i);
                break;
            }
        }
    }
    (variants, whose)
}

/// A window that couldn't be laid: its group, the slots it held (the old pieces stay), and
/// why, in words (`report`, its places in half cells).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unlaid {
    pub source: String,
    pub style: String,
    pub slots: Vec<Slot>,
    pub report: SolveReport,
}

impl Unlaid {
    /// `inside` the group's nodes the window held, as `resolve` cut it (all of them for a whole
    /// group's solve).
    fn of(key: &Key, rules: &Rules, g: &Group, inside: &[u32], why: &Why, r: u32) -> Unlaid {
        let w = Window::new(&g.whole.graph, inside);
        let place = |x: u32| {
            let s = &g.slots[x as usize];
            Place { at: s.at, slab: Some(s.slab.clamp(0, Level::MAX as i32) as Level), half: true }
        };
        let piece = |v: Variant| rules.key(v).map_or("nothing".to_string(), |(m, t)| piece_name(m, t, false));
        let report = SolveReport::of(ModuleLayer::Detail.name(), why, r, &w, inside, &place, &piece, &g.whole.globals);
        Unlaid { source: key.0.clone(), style: key.1.clone(), slots: inside.iter().map(|&n| g.slots[n as usize].clone()).collect(), report }
    }
}

/// What a relay did: the groups it laid again, the records it wrote and took out, the
/// windows it couldn't lay, and the solver's steps over every window it tried (laid or not,
/// the narrower failed ones too; 0 when nothing was dirty, and from `reroll`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relaid {
    pub groups: usize,
    pub put: usize,
    pub taken: usize,
    pub unlaid: Vec<Unlaid>,
    pub steps: u64,
}

/// Lays again the detail pieces round what changed between `before` (the slots of the map as
/// it was, `auto_detail::slots`) and the map as it is: each dirty slot's group on a window of
/// `RADIUS` hops round it, the rest as it was, the records written all at once. Records whose
/// slot went are taken out. With no detail piece in the content and no record, nothing.
pub fn relay(map: &mut WorldMap, content: &Content, before: &[Slot]) -> Result<Relaid, BuildError> {
    relay_with(map, content, before, &Growth { r: RADIUS, ..Growth::default() })
}

/// `relay` with each group's window grown as `growth` says (from `r` 0, only the dirty slots
/// are laid again, everything round them pinned).
pub fn relay_with(map: &mut WorldMap, content: &Content, before: &[Slot], growth: &Growth) -> Result<Relaid, BuildError> {
    let rules = Rules::of(content);
    let had = map.modules.iter().any(|p| p.layer == ModuleLayer::Detail);
    if rules.is_empty() && !had {
        return Ok(Relaid::default());
    }
    let now = groups(auto_detail::slots(map, content));
    let was = groups(before.to_vec());
    let seed = map.detail_seed();
    let (mut records, others): (Vec<ModulePut>, Vec<ModulePut>) = map.modules.iter().cloned().partition(|p| p.layer == ModuleLayer::Detail);
    let mut out = Relaid::default();
    let mut keep = vec![true; records.len()];
    let mut add: Vec<ModulePut> = vec![];
    for (key, slots) in &now {
        let g = group(&rules, slots, &|_| false)?;
        let (baked, whose) = laid(&rules, &g, &records);
        let gone: Vec<&Slot> = was.get(key).map_or(vec![], |w| w.iter().filter(|s| !slots.contains(s)).collect());
        // a slot holding a piece put by hand is never laid again: never dirty, never inside a
        // window, so it stands in the ring with what it holds (none, when it doesn't fit)
        let by_hand: Vec<bool> = g.slots.iter().map(|s| records.iter().any(|r| r.by_hand && r.at == s.at && r.slab as i32 == s.slab)).collect();
        let dirty: Vec<u32> = (0..g.slots.len() as u32)
            .filter(|&n| !by_hand[n as usize])
            .filter(|&n| {
                let s = &g.slots[n as usize];
                let new = !was.get(key).is_some_and(|w| w.contains(s));
                let beside = gone.iter().any(|o| points(o).iter().any(|p| points(s).contains(p)));
                let unfit = whose[n as usize].is_none() && records.iter().any(|r| r.at == s.at && r.slab as i32 == s.slab);
                new || beside || unfit
            })
            .collect();
        if dirty.is_empty() {
            continue;
        }
        let dilate = |from: &[u32], r: u32| hops(&g.whole.graph, from, r).into_iter().filter(|&x| !by_hand[x as usize]).collect();
        match resolve(&g.whole, &baked, &dirty, LayerSeed { layer: group_seed(key, seed), version: content::WFC_VERSION }, growth, &dilate)? {
            Ok(patch) => {
                out.groups += 1;
                out.steps += patch.spent;
                for (&n, &v) in patch.inside.iter().zip(&patch.variants) {
                    let s = &g.slots[n as usize];
                    if let Some(i) = whose[n as usize] {
                        keep[i] = false;
                    }
                    // a record in the slot that didn't fit it goes too
                    for (i, r) in records.iter().enumerate() {
                        if r.at == s.at && r.slab as i32 == s.slab && !r.by_hand && whose.iter().all(|w| *w != Some(i)) {
                            keep[i] = false;
                        }
                    }
                    if let Some((module, turn)) = rules.key(v) {
                        add.push(record(s, module, turn));
                    }
                }
            }
            Err(u) => {
                out.steps += u.spent;
                out.unlaid.push(Unlaid::of(key, &rules, &g, &u.inside, &u.why, u.r));
            }
        }
    }
    // records standing in no slot of the layer any more, or in one they don't fit
    let standing = |r: &ModulePut| now.values().flatten().any(|s| s.at == r.at && s.slab == r.slab as i32 && rules.index_of(&r.module, (r.turn + 4 - frame(s)) % 4).is_some_and(|v| rules.fits(v, s)));
    for (i, r) in records.iter().enumerate() {
        if keep[i] && !r.by_hand && !standing(r) {
            keep[i] = false;
        }
    }
    out.taken = keep.iter().filter(|k| !**k).count();
    out.put = add.len();
    if out.taken == 0 && out.put == 0 {
        return Ok(out);
    }
    let mut kept: Vec<ModulePut> = records.drain(..).zip(keep).filter(|(_, k)| *k).map(|(r, _)| r).collect();
    kept.extend(add);
    let mut modules = others;
    modules.extend(kept);
    modules.sort_by(|a, b| a.place().cmp(&b.place()));
    modules.dedup_by(|a, b| a.place() == b.place());
    map.modules = modules;
    Ok(out)
}

/// Every detail piece laid again from a new detail seed (the next one, never 0): each group
/// whole from its seed, the records not laid by hand replaced; the buildings' railings put
/// together again with the new seed's salt. The volume and stroke layers' records, the blocks
/// and the strokes are left as they are. The groups that can't be laid keep their old pieces
/// and are said, as the railings that can't (`bake::Failed`, in the second part).
pub fn reroll(map: &mut WorldMap, content: &Content) -> Result<(Relaid, bake::Baked), BuildError> {
    let layer = ModuleLayer::Detail.name();
    let header = map.wfc.entry(layer.to_string()).or_insert(content::Wfc { seed: 0, v: content::WFC_VERSION });
    header.seed = header.seed.wrapping_add(1).max(1);
    header.v = content::WFC_VERSION;
    let seed = header.seed;
    let rules = Rules::of(content);
    let (records, mut modules): (Vec<ModulePut>, Vec<ModulePut>) = map.modules.iter().cloned().partition(|p| p.layer == ModuleLayer::Detail);
    let mut out = Relaid::default();
    let mut add: Vec<ModulePut> = records.iter().filter(|r| r.by_hand).cloned().collect();
    let by_hand = add.clone();
    if !rules.is_empty() {
        for (key, slots) in groups(auto_detail::slots(map, content)) {
            let g = group(&rules, &slots, &|_| false)?;
            match g.solve(group_seed(&key, seed), Budgets::default())? {
                Ok(vs) => {
                    out.groups += 1;
                    for (s, &v) in g.slots.iter().zip(&vs) {
                        let mine = |r: &ModulePut| r.at == s.at && r.slab as i32 == s.slab;
                        match rules.key(v) {
                            Some((module, turn)) if !by_hand.iter().any(mine) => add.push(record(s, module, turn)),
                            _ => {}
                        }
                    }
                }
                Err(c) => {
                    // the old pieces of the group stay
                    let theirs: Vec<ModulePut> = records.iter().filter(|r| !r.by_hand && g.slots.iter().any(|s| r.at == s.at && r.slab as i32 == s.slab)).cloned().collect();
                    add.extend(theirs);
                    let all: Vec<u32> = (0..g.slots.len() as u32).collect();
                    out.unlaid.push(Unlaid::of(&key, &rules, &g, &all, &Why::Conflict(c), 0));
                }
            }
        }
    }
    out.taken = records.len();
    out.put = add.len();
    modules.extend(add);
    modules.sort_by(|a, b| a.place().cmp(&b.place()));
    modules.dedup_by(|a, b| a.place() == b.place());
    map.modules = modules;
    // the railings, put together again from the new seed (what can't be keeps its old pieces)
    let old: Vec<Vec<Vec<content::RailingPut>>> = map.buildings.iter().map(|b| b.floors.iter().map(|f| f.railings.clone()).collect()).collect();
    for b in map.buildings.iter_mut() {
        for f in b.floors.iter_mut() {
            f.railings.clear();
        }
    }
    let baked = bake::bake_buildings_with(&mut map.buildings, content, bake::detail_salt(seed));
    for (b, floors) in map.buildings.iter_mut().zip(old) {
        for (f, was) in b.floors.iter_mut().zip(floors) {
            if f.railings.is_empty() && !was.is_empty() {
                f.railings = was;
            }
        }
    }
    Ok((out, baked))
}
