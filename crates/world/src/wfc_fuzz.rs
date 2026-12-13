//! The solver's fuzz and regression harness (docs/research/wfc-feedback-and-harness.md, D-6):
//! random maps, random edits of their blocks and strokes, each solved through the layers' own
//! entry points (`volume::window::relay` and `reroll`, `stroke_layer::relay`,
//! `detail_layer::relay` after either), and every result
//! checked by a checker of its own that never asks the solver: each piece fills its blocks or
//! its cell's links, every two side by side mate (`ModuleVariant::mates`, not the solver's
//! table), the kit's rule holds, pieces put by hand stay, nothing outside a window moves, a
//! failure leaves the map as it was, and an edit undone and done again comes out the same. Each
//! spec is a layer and a kind of kit; its numbers (rates, the 99th percentile of steps, the
//! total) are held to the limits committed in `tests/fixtures/wfc_thresholds.json`.
//!
//! Fixed seeds and the solver's own dice: a run is the same on every machine, so its numbers
//! are exact and the limits are the measured values with headroom. Budgets count steps, never
//! time: `max_total_steps` stands in for the run time.
//!
//! A new layer's cases are a new `Kind`, a `run_*` and a `check_*`, and a line in `SPECS` and
//! in the thresholds file (a spec missing there fails).
//!
//! `Fault` breaks the solve on purpose (chosen by the caller, never by the environment or a
//! feature): the tests run with it to prove the checker catches a solver bug.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use content::socket::{class_key, occupancy_strings, Dir};
use content::{Content, Level, Module, ModuleLayer, ModulePut, ModuleVariant, Occupancy, Space, Stroke, Wfc};

use crate::auto_detail::{self, ends, Slot, SlotKind};
use crate::curves::{by_style, chain, Cell};
use crate::detail_layer;
use crate::detail_rules;
use crate::kit::Kit;
use crate::stroke_layer::{self, Report, STEPS};
use crate::volume::window::{self, Area, Rules, GROWTH};
use crate::volume::{Dual, DualNode};
use crate::wfc::local::{Global, Growth, Why};
use crate::wfc::{Dice, Node, Variant};
use crate::WorldMap;

/// What a spec fuzzes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// blocks against the game's volume kit and recipes
    VolumeStarter,
    /// blocks against random kits: the plain modules and random tagged ones
    VolumeRandom,
    /// blocks against the plain modules and an untagged twin of one shape (`TWIN_CLASS`), the
    /// map held to exactly so many twins (`Twins`), half its nodes of that shape as it starts:
    /// a global rule, and windows kept at their first width (`COUNT_GROWTH`), so a window can
    /// fail (an edit takes twins away and its window has too few places of the shape left)
    VolumeCount,
    /// strokes of the game's styles against their kits
    Curves,
    /// the detail pieces (`detail_kit`) laid again after random block and stroke edits, on the
    /// game's committed volume and stroke kits
    Detail,
}

/// A solver bug put in on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    None,
    /// the kit's table lets every piece stand next to every other (`Kit::loosened`)
    LooseCompat,
    /// the kit's global rule is left out of the solve (its propagator never runs)
    SkipCount,
    /// the detail pieces the solve sees need no tag: any piece fits any slot of its kind and
    /// style (the checker reads the true pieces)
    LooseDetail,
}

/// One spec: a kind, how many maps and edits a map, and its seed.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub name: &'static str,
    pub kind: Kind,
    pub maps: u32,
    pub edits: u32,
    pub seed: u64,
}

/// The committed specs (counts measured to fit the check time: D-7).
pub const SPECS: [Spec; 5] = [
    Spec { name: "volume_starter", kind: Kind::VolumeStarter, maps: 30, edits: 25, seed: 0x5eed_0001 },
    Spec { name: "volume_random", kind: Kind::VolumeRandom, maps: 40, edits: 15, seed: 0x5eed_0002 },
    Spec { name: "volume_count", kind: Kind::VolumeCount, maps: 30, edits: 15, seed: 0x5eed_0003 },
    Spec { name: "curves_styles", kind: Kind::Curves, maps: 30, edits: 20, seed: 0x5eed_0004 },
    Spec { name: "detail_edits", kind: Kind::Detail, maps: 14, edits: 20, seed: 0x5eed_0005 },
];

/// The shape a `VolumeCount` kit has twins of: one block at a node's corner, the commonest.
pub const TWIN_CLASS: u8 = 0b0000_0001;
/// A `VolumeCount` window never grows: on these small maps a grown one is the whole map, which
/// can nearly always meet the rule.
pub const COUNT_GROWTH: Growth = Growth { r: 2, step: 0, r_max: 2, budgets: GROWTH.budgets };

/// What a spec's run did.
#[derive(Clone, Debug, Default)]
pub struct SpecReport {
    pub spec: String,
    /// edits tried (each one solve call of a layer, or one a style for strokes)
    pub edits: u64,
    pub laid: u64,
    /// ended unsolved: an explicit conflict, the map kept
    pub unsolved: u64,
    /// refused before solving (strokes: crossing styles, a junction with no piece)
    pub refused: u64,
    /// each solve's steps, laid or not (never a refused edit's): the last window's for volumes,
    /// every window tried for strokes (`stroke_layer::relay`), one a style re-laid, and for
    /// detail (`detail_layer::relay`, `Relaid::steps`), one a relay
    pub steps: Vec<u64>,
    /// what the checker found wrong, each with its case
    pub invalid: Vec<String>,
}

impl SpecReport {
    /// The nearest-rank percentile `p` (of 100) of the steps.
    pub fn percentile(&self, p: u64) -> u64 {
        let mut s = self.steps.clone();
        s.sort_unstable();
        match s.len() as u64 {
            0 => 0,
            n => s[((p * n).div_ceil(100)).max(1) as usize - 1],
        }
    }

    pub fn total_steps(&self) -> u64 {
        self.steps.iter().sum()
    }

    /// Unsolved edits, in thousandths of the edits (rounded up).
    pub fn unsolved_permille(&self) -> u64 {
        (self.unsolved * 1000).div_ceil(self.edits.max(1))
    }

    pub fn refused_permille(&self) -> u64 {
        (self.refused * 1000).div_ceil(self.edits.max(1))
    }

    /// One line of the report table.
    pub fn row(&self) -> String {
        format!(
            "{:<16} edits {:>5}  laid {:>5}  unsolved {:>4} ({:>3}‰)  refused {:>4} ({:>3}‰)  p50 {:>6}  p99 {:>6}  max {:>6}  total {:>9}  invalid {}",
            self.spec,
            self.edits,
            self.laid,
            self.unsolved,
            self.unsolved_permille(),
            self.refused,
            self.refused_permille(),
            self.percentile(50),
            self.percentile(99),
            self.percentile(100),
            self.total_steps(),
            self.invalid.len()
        )
    }

    /// The limits to commit from this run (D-6): 25 % more steps, 10 % more of a rate (at
    /// least one thousandth more where it isn't 0).
    pub fn proposed(&self) -> String {
        let rate = |r: u64| if r == 0 { 0 } else { (r * 11).div_ceil(10).max(r + 1) };
        format!(
            "{{ \"spec\": \"{}\", \"max_unsolved_permille\": {}, \"max_refused_permille\": {}, \"max_p99_steps\": {}, \"max_total_steps\": {} }}",
            self.spec,
            rate(self.unsolved_permille()),
            rate(self.refused_permille()),
            (self.percentile(99) * 5).div_ceil(4),
            (self.total_steps() * 5).div_ceil(4)
        )
    }
}

/// Runs a spec, its counts times `scale`, with `fault` put in.
pub fn run(spec: &Spec, content: &Content, fault: Fault, scale: u32) -> SpecReport {
    let mut out = SpecReport { spec: spec.name.into(), ..SpecReport::default() };
    // the detail spec's content: laid with (loosened under the fault), checked against
    let detail = (spec.kind == Kind::Detail).then(|| (detail_content(content, fault == Fault::LooseDetail), detail_content(content, false)));
    for i in 0..spec.maps * scale.max(1) {
        let mut dice = Dice::new(spec.seed ^ (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let case = format!("{} map {i}", spec.name);
        match spec.kind {
            Kind::Curves => run_curves(spec, content, &mut dice, &case, &mut out),
            Kind::Detail => {
                let (laying, checked) = detail.as_ref().expect("the detail spec's content");
                run_detail(spec, laying, checked, &mut dice, &case, &mut out)
            }
            _ => run_volume(spec, content, fault, &mut dice, &case, &mut out),
        }
    }
    out
}

/// The limits a spec is held to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    pub spec: String,
    pub max_unsolved_permille: u64,
    pub max_refused_permille: u64,
    pub max_p99_steps: u64,
    pub max_total_steps: u64,
}

/// The limits of the thresholds file (`{"specs": [{"spec", "max_...", "why"}...]}`).
pub fn limits(json: &str) -> Result<Vec<Limits>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("the thresholds aren't JSON: {e}"))?;
    let specs = v.get("specs").and_then(|s| s.as_array()).ok_or("no \"specs\" list")?;
    specs
        .iter()
        .map(|s| {
            let n = |k: &str| s.get(k).and_then(|x| x.as_u64()).ok_or(format!("a spec without \"{k}\": {s}"));
            let spec = s.get("spec").and_then(|x| x.as_str()).ok_or(format!("a spec without its name: {s}"))?.to_string();
            if s.get("why").and_then(|x| x.as_str()).is_none_or(str::is_empty) {
                return Err(format!("{spec}: a limit without its \"why\""));
            }
            Ok(Limits { spec, max_unsolved_permille: n("max_unsolved_permille")?, max_refused_permille: n("max_refused_permille")?, max_p99_steps: n("max_p99_steps")?, max_total_steps: n("max_total_steps")? })
        })
        .collect()
}

/// Every report held to its limits: each breach (or a report with no limits) named with its
/// spec and metric.
pub fn check_thresholds(reports: &[SpecReport], limits: &[Limits]) -> Result<(), Vec<String>> {
    let mut out = vec![];
    for r in reports {
        let Some(l) = limits.iter().find(|l| l.spec == r.spec) else {
            out.push(format!("{}: no limits in the thresholds file", r.spec));
            continue;
        };
        let mut over = |metric: &str, got: u64, max: u64| {
            if got > max {
                out.push(format!("{}: {metric} {got} over its limit {max}", r.spec));
            }
        };
        over("unsolved rate (thousandths)", r.unsolved_permille(), l.max_unsolved_permille);
        over("refused rate (thousandths)", r.refused_permille(), l.max_refused_permille);
        over("p99 steps", r.percentile(99), l.max_p99_steps);
        over("total steps", r.total_steps(), l.max_total_steps);
    }
    if out.is_empty() {
        Ok(())
    } else {
        Err(out)
    }
}

// --- volumes --------------------------------------------------------------------------------

/// A module of the volume layer filling `code`'s blocks.
fn module(id: &str, code: u8, mirror: bool, plain: bool, tags: &[(&str, String)]) -> Module {
    let (low, high) = occupancy_strings(code);
    Module {
        id: id.into(),
        layer: ModuleLayer::Volume,
        mesh: format!("models/{id}.glb"),
        weight: 1,
        mirror,
        plain,
        occupancy: Some(Occupancy { low, high }),
        tags: content::Faces(tags.iter().map(|(f, t)| (f.to_string(), t.clone())).collect()),
        ..Default::default()
    }
}

/// One plain, untagged module for every class of blocks.
fn plain_kit() -> Vec<Module> {
    (0..=255u8).filter(|&c| class_key(c, true) == c).map(|c| module(&format!("plain_{c:03}"), c, true, true, &[])).collect()
}

/// The plain modules and 20 to 60 random tagged ones (random blocks, faces, tags, signs).
fn random_kit(dice: &mut Dice) -> Kit {
    let mut modules = plain_kit();
    for i in 0..20 + dice.below(41) {
        let mut tags = vec![];
        for d in Dir::ALL {
            if dice.below(2) == 0 {
                continue;
            }
            let mut t = ["stone", "wood", "glass"][dice.below(3) as usize].to_string();
            t.push_str(["", "+", "-"][dice.below(3) as usize]);
            if !d.is_side() && dice.below(2) == 0 {
                t.push_str(&format!("@{}", dice.below(4)));
            }
            tags.push((d.name(), t));
        }
        modules.push(module(&format!("tagged_{i:02}"), dice.below(256) as u8, dice.below(2) == 0, false, &tags));
    }
    Kit::new(&modules, ModuleLayer::Volume).expect("a random kit builds")
}

/// A `VolumeCount` map's rule: exactly `exactly` of its nodes hold one of `set`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Twins {
    pub set: Vec<Variant>,
    pub exactly: u32,
}

/// The plain modules and an untagged twin of `TWIN_CLASS` (which mates anything too); the
/// twin's variants.
fn count_kit() -> (Kit, Vec<Variant>) {
    let mut modules = plain_kit();
    let c = class_key(TWIN_CLASS, true);
    modules.push(module(&format!("twin_{c:03}"), c, true, false, &[]));
    let kit = Kit::new(&modules, ModuleLayer::Volume).unwrap();
    let twins = (0..kit.variants().len() as Variant).filter(|&v| kit.variants()[v as usize].module.starts_with("twin_")).collect();
    (kit, twins)
}

/// The rule of a `VolumeCount` map over its nodes as they are.
fn count_rule(d: &Dual, twins: &Twins) -> Global {
    let n = d.nodes.len() as u32;
    Global::Count { nodes: (0..n as Node).collect(), set: twins.set.clone(), min: twins.exactly, max: twins.exactly, offset: 0 }
}

fn block(x: i32, z: i32, slab: Level) -> content::Block {
    content::Block { at: [x, z], slab, style: String::new() }
}

/// A flat map of 8 to 13 cells a side, a third of its first four slabs filled at random.
fn random_map(dice: &mut Dice) -> WorldMap {
    let (w, d) = (8 + dice.below(6) as usize, 8 + dice.below(6) as usize);
    let mut m = WorldMap::new("fuzz", "Fuzz", w, d, "grass");
    m.level.fill(0);
    for z in 0..d as i32 {
        for x in 0..w as i32 {
            for s in 0..4 {
                if dice.below(3) == 0 {
                    m.blocks.push(block(x, z, s));
                }
            }
        }
    }
    m.blocks.sort_by_key(content::Block::key);
    m
}

/// Puts a block in or takes it out.
fn toggle(m: &mut WorldMap, (x, z, s): (i32, i32, Level)) {
    match m.blocks.binary_search_by_key(&(z, x, s), content::Block::key) {
        Ok(i) => {
            m.blocks.remove(i);
        }
        Err(i) => m.blocks.insert(i, block(x, z, s)),
    }
}

/// A volume edit.
#[derive(Clone, Debug)]
enum Op {
    /// blocks toggled, then the layer laid round them
    Blocks(Vec<(i32, i32, Level)>),
    /// a window re-rolled
    Reroll(Vec<DualNode>),
}

/// What an edit did: laid (the window's area, the steps) or not (the steps, the message).
enum Done {
    Laid(Area, u64),
    Unsolved(u64, String),
}

fn apply(m: &mut WorldMap, rules: &Rules, op: &Op) -> Done {
    let out = match op {
        Op::Blocks(blocks) => {
            for &b in blocks {
                toggle(m, b);
            }
            window::relay(m, rules, blocks).expect("the solver takes the kit").map(|l| (l.area, l.stats.steps))
        }
        Op::Reroll(nodes) => window::reroll(m, rules, nodes).expect("the solver takes the kit").map(|r| (r.laid.area, r.laid.stats.steps)),
    };
    match out {
        Ok((area, steps)) => Done::Laid(area, steps),
        Err(u) => {
            let steps = match &u.why {
                Why::Conflict(c) => c.stats.steps,
                Why::NoSummary => 0,
            };
            Done::Unsolved(steps, u.report.to_string())
        }
    }
}

fn saved(m: &WorldMap) -> String {
    content::to_text(&m.to_record())
}

fn volume_of(m: &WorldMap) -> Vec<&ModulePut> {
    m.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).collect()
}

/// The volume layer of `m` checked against `kit`'s pieces, never its table: a piece at each
/// node holding a block and nowhere else, filling its blocks, every two side by side mating,
/// and the twins' rule held when there is one. What's wrong, each said.
pub fn check_volume(m: &WorldMap, kit: &Kit, twins: Option<&Twins>) -> Vec<String> {
    let Ok(dual) = Dual::of(m) else { return vec!["the blocks make no graph".into()] };
    let mut at: BTreeMap<DualNode, &ModulePut> = BTreeMap::new();
    let mut out = vec![];
    for p in volume_of(m) {
        let n = DualNode { at: p.at, slab: p.slab };
        if at.insert(n, p).is_some() {
            out.push(format!("two pieces at {n:?}"));
        }
        if dual.index(n).is_none() {
            out.push(format!("{} at {n:?}, where no block is", p.module));
        }
    }
    let mut vs: Vec<Option<(&ModuleVariant, Variant)>> = vec![];
    for (i, &n) in dual.nodes.iter().enumerate() {
        let v = at.get(&n).and_then(|p| kit.index_of(&p.module, p.turn, p.flip).map(|v| (&kit.variants()[v as usize], v)));
        match v {
            None => out.push(format!("no piece of the kit at {n:?}")),
            Some((mv, _)) if mv.occupancy != dual.codes[i] => out.push(format!("{} at {n:?} doesn't fill its blocks", mv.module)),
            _ => {}
        }
        vs.push(v);
    }
    for (i, v) in vs.iter().enumerate() {
        let Some((a, _)) = v else { continue };
        for e in dual.graph.out(i as Node) {
            if let Some((b, _)) = vs[e.to as usize] {
                if !a.mates(e.dir as usize, b) {
                    out.push(format!("{} at {:?} and {} beyond its face {} don't mate", a.module, dual.nodes[i], b.module, e.dir));
                }
            }
        }
    }
    if let Some(twins) = twins {
        let have = vs.iter().flatten().filter(|(_, v)| twins.set.contains(v)).count() as u32;
        if have != twins.exactly {
            out.push(format!("{have} twins, not the rule's {}", twins.exactly));
        }
    }
    out
}

fn run_volume(spec: &Spec, content: &Content, fault: Fault, dice: &mut Dice, case: &str, out: &mut SpecReport) {
    let mut m = random_map(dice);
    let (kit, twins) = match spec.kind {
        Kind::VolumeStarter => (crate::volume::kit(content).expect("the game's volume kit"), None),
        Kind::VolumeRandom => (random_kit(dice), None),
        _ => {
            let (k, set) = count_kit();
            // half the nodes of the twins' shape, on this map as it starts
            let shaped = Dual::of(&m).map_or(0, |d| d.codes.iter().filter(|&&c| class_key(c, true) == TWIN_CLASS).count() as u32);
            (k, Some(Twins { set, exactly: shaped / 2 }))
        }
    };
    let solving = if fault == Fault::LooseCompat { kit.loosened() } else { kit.clone() };
    let globals = |d: &Dual| match (&twins, fault) {
        (Some(t), f) if f != Fault::SkipCount => vec![count_rule(d, t)],
        _ => vec![],
    };
    let mut rules = Rules::new(&solving, content);
    if spec.kind != Kind::VolumeStarter {
        rules.recipes.clear();
    }
    rules.globals = &globals;
    if spec.kind == Kind::VolumeCount {
        rules.growth = COUNT_GROWTH;
    }
    let (w, d) = (m.width as u64, m.height as u64);
    // the first bake: every block an edit, so the window is the whole map
    let all: Vec<(i32, i32, Level)> = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
    m.wfc.insert(window::LAYER.into(), Wfc { seed: dice.below(1000) as u32, v: content::WFC_VERSION });
    if !catch_unwind(AssertUnwindSafe(|| window::relay(&mut m, &rules, &all).expect("the solver takes the kit").is_ok())).unwrap_or(false) {
        out.edits += 1;
        out.unsolved += 1;
        return;
    }
    // every ninth piece put by hand
    for p in m.modules.iter_mut().filter(|p| p.layer == ModuleLayer::Volume).step_by(9) {
        p.by_hand = true;
    }
    let mut pinned: Vec<ModulePut> = m.modules.iter().filter(|p| p.by_hand).cloned().collect();
    out.invalid.extend(check_volume(&m, &kit, twins.as_ref()).into_iter().map(|e| format!("{case} first bake: {e}")));
    let mut history: Vec<(WorldMap, Op, String)> = vec![];
    for e in 0..spec.edits {
        let case = format!("{case} edit {e}");
        let cell = |dice: &mut Dice| (dice.below(w) as i32, dice.below(d) as i32, dice.below(4) as Level);
        let op = match dice.below(10) {
            0..=5 => Op::Blocks(vec![cell(dice)]),
            6 | 7 => {
                let (x, z, s) = cell(dice);
                let (along_x, len) = (dice.below(2) == 0, 2 + dice.below(5) as i32);
                Op::Blocks((0..len).map(|k| if along_x { (x + k, z, s) } else { (x, z + k, s) }).filter(|&(x, z, _)| (x as u64) < w && (z as u64) < d).collect())
            }
            8 => {
                let (x, z, s) = cell(dice);
                Op::Reroll(Area::round(&[DualNode { at: [x, z], slab: s }], 1).nodes)
            }
            _ => {
                // undo the last edit: done again from the snapshot it comes out the same
                if let Some((before, op, after)) = history.pop() {
                    let mut again = before.clone();
                    match catch_unwind(AssertUnwindSafe(|| apply(&mut again, &rules, &op))) {
                        Ok(_) if saved(&again) == after => {}
                        Ok(_) => out.invalid.push(format!("{case}: the edit undone and done again came out otherwise")),
                        Err(_) => out.invalid.push(format!("{case}: a panic doing an edit again")),
                    }
                    m = before;
                    pinned = m.modules.iter().filter(|p| p.by_hand).cloned().collect();
                }
                continue;
            }
        };
        let before = m.clone();
        let before_text = saved(&m);
        out.edits += 1;
        let done = match catch_unwind(AssertUnwindSafe(|| apply(&mut m, &rules, &op))) {
            Ok(done) => done,
            Err(_) => {
                out.invalid.push(format!("{case}: a panic on {op:?}"));
                m = before;
                continue;
            }
        };
        // a piece put by hand whose own blocks changed can't stay (the one exception)
        if let Op::Blocks(blocks) = &op {
            let freed = window::touched(blocks);
            pinned.retain(|p| !freed.contains(&DualNode { at: p.at, slab: p.slab }));
        }
        match done {
            Done::Unsolved(steps, text) => {
                out.unsolved += 1;
                out.steps.push(steps);
                if steps > GROWTH.budgets.steps {
                    out.invalid.push(format!("{case}: {steps} steps, past the budget"));
                }
                let kept = match &op {
                    Op::Blocks(_) => m.modules == before.modules && m.wfc == before.wfc,
                    Op::Reroll(_) => saved(&m) == before_text,
                };
                if !kept {
                    out.invalid.push(format!("{case}: unsolved, but the bake changed"));
                }
                if text.is_empty() || text.contains('{') || text.contains("Some(") {
                    out.invalid.push(format!("{case}: the message isn't readable: {text}"));
                }
            }
            Done::Laid(area, steps) => {
                out.laid += 1;
                out.steps.push(steps);
                if steps > GROWTH.budgets.steps {
                    out.invalid.push(format!("{case}: {steps} steps, past the budget"));
                }
                let outside = |m: &WorldMap| -> Vec<ModulePut> { m.modules.iter().filter(|p| p.layer != ModuleLayer::Volume || !area.contains(DualNode { at: p.at, slab: p.slab })).cloned().collect() };
                if outside(&m) != outside(&before) {
                    out.invalid.push(format!("{case}: a record outside the window moved"));
                }
                for p in &pinned {
                    if !m.modules.contains(p) {
                        out.invalid.push(format!("{case}: {} put by hand at {:?} level {} moved", p.module, p.at, p.slab));
                    }
                }
                out.invalid.extend(check_volume(&m, &kit, twins.as_ref()).into_iter().map(|e| format!("{case}: {e}")));
                history.push((before, op, saved(&m)));
                if history.len() > 8 {
                    history.remove(0);
                }
            }
        }
    }
}

// --- curves ---------------------------------------------------------------------------------

/// The direction of a step to a 4-neighbour (`STEPS`).
fn dir_of(step: (i32, i32)) -> Option<usize> {
    STEPS.iter().position(|&s| s == step)
}

/// The stroke layer of `m` checked against the styles' pieces: every cell of a style's
/// strokes holds one piece of the style open exactly where its links go, the pieces of every
/// link mate, a style with `max_run` has no longer run of pieces that aren't posts, and no
/// piece stands where no stroke of its style goes.
pub fn check_curves(m: &WorldMap, content: &Content) -> Vec<String> {
    let mut out = vec![];
    let style_of = |p: &ModulePut| content.modules.get(&p.module).map_or(String::new(), |x| x.style.clone());
    let graphs = by_style(&m.strokes);
    for p in m.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke) {
        let s = style_of(p);
        if !graphs.get(s.as_str()).is_some_and(|(_, ch)| ch.node((p.at[0], p.at[1])).is_some()) {
            out.push(format!("{} at {:?}, where no {s} goes", p.module, p.at));
        }
    }
    for (style, (_, chains)) in &graphs {
        let Some(Ok(kit)) = stroke_layer::style_kit(content, style) else { continue };
        let at: BTreeMap<Cell, &ModulePut> = m.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke && style_of(p) == *style).map(|p| ((p.at[0], p.at[1]), p)).collect();
        let mut vs: Vec<Option<&ModuleVariant>> = vec![];
        for (n, c) in chains.nodes.iter().enumerate() {
            let v = at.get(c).and_then(|p| kit.index_of(&p.module, p.turn, p.flip)).map(|v| &kit.variants()[v as usize]);
            let links: u8 = chains.steps(n).into_iter().filter_map(dir_of).fold(0, |m, d| m | 1 << d);
            match v {
                None => out.push(format!("no {style} piece at {c:?}")),
                Some(v) => {
                    let open: u8 = v.faces.iter().enumerate().filter(|(_, f)| f.is_some()).fold(0, |m, (d, _)| m | 1 << d);
                    if open != links {
                        out.push(format!("{} at {c:?} is open on {open:04b}, its links go {links:04b}", v.module));
                    }
                }
            }
            vs.push(v);
        }
        for &(a, b) in &chains.links {
            let (p, q) = (chains.nodes[a], chains.nodes[b]);
            let Some(d) = dir_of((q.0 - p.0, q.1 - p.1)) else { continue };
            if let (Some(va), Some(vb)) = (vs[a], vs[b]) {
                if !va.mates(d, vb) || !vb.mates((d + 2) % 4, va) {
                    out.push(format!("{} at {p:?} and {} at {q:?} don't mate", va.module, vb.module));
                }
            }
        }
        let max = content.world().strokes.0.get(*style).map_or(0, |s| s.max_run) as usize;
        if max > 0 {
            let post = |x: usize| vs[x].is_some_and(|v| content.modules.get(&v.module).is_some_and(|m| m.post));
            for (run, ring) in stroke_layer::runs(chains) {
                let mut along: Vec<bool> = run.iter().map(|&x| post(x)).collect();
                if ring {
                    // round a ring: start after a post, if there is one
                    if let Some(i) = along.iter().position(|&p| p) {
                        along.rotate_left(i + 1);
                    }
                }
                if let Some(long) = along.split(|&p| p).map(<[bool]>::len).max().filter(|&l| l > max) {
                    out.push(format!("{long} {style} pieces without a post, more than {max}, from {:?}", chains.nodes[run[0]]));
                }
            }
        }
    }
    out
}

/// A stroke of 2 to 4 points, each turn along x or z, in the map's cells.
fn random_stroke(dice: &mut Dice, style: &str, w: u64, d: u64) -> Stroke {
    let point = |dice: &mut Dice| [1 + 2 * dice.below(w) as i32, 1 + 2 * dice.below(d) as i32];
    let mut points = vec![point(dice)];
    for _ in 0..1 + dice.below(3) {
        let [x, z] = *points.last().unwrap();
        let [nx, nz] = point(dice);
        points.push(if dice.below(2) == 0 { [nx, z] } else { [x, nz] });
    }
    points.dedup();
    if points.len() < 2 {
        points.push([points[0][0] + 2, points[0][1]]);
    }
    Stroke { style: style.into(), points, seed_salt: dice.below(100) as u32, ..Default::default() }
}

/// The most steps a stroke re-lay can spend: the budget of each window width it tries
/// (`stroke_layer::relay` grows by `Growth::default()` and counts every width).
fn curves_budget() -> u64 {
    let g = Growth::default();
    let widths = g.r_max.saturating_sub(g.r).checked_div(g.step).map_or(1, |n| n as u64 + 1);
    g.budgets.steps.saturating_mul(widths)
}

fn run_curves(spec: &Spec, content: &Content, dice: &mut Dice, case: &str, out: &mut SpecReport) {
    let styles = ["path", "wall", "fence"];
    let (w, d) = (16 + dice.below(10), 10 + dice.below(6));
    let mut m = WorldMap::new("fuzz", "Fuzz", w as usize, d as usize, "grass");
    m.level.fill(0);
    m.wfc.insert(ModuleLayer::Stroke.name().into(), Wfc { seed: dice.below(1000) as u32, v: content::WFC_VERSION });
    for e in 0..spec.edits {
        let case = format!("{case} edit {e}");
        let before = m.clone();
        let mut changed: Vec<Stroke> = vec![];
        match dice.below(10) {
            k if k < 5 || m.strokes.is_empty() => {
                let style = styles[dice.below(3) as usize];
                let s = random_stroke(dice, style, w / 2, d / 2);
                changed.push(s.clone());
                m.strokes.push(s);
            }
            5 | 6 => changed.push(m.strokes.remove(dice.below(m.strokes.len() as u64) as usize)),
            _ => {
                let i = dice.below(m.strokes.len() as u64) as usize;
                changed.push(m.strokes[i].clone());
                let j = dice.below(m.strokes[i].points.len() as u64) as usize;
                let [x, z] = m.strokes[i].points[j];
                let step = if dice.below(2) == 0 { [2, 0] } else { [0, 2] };
                m.strokes[i].points[j] = [(x + step[0]).min(w as i32 - 1), (z + step[1]).min(d as i32 - 1)];
                changed.push(m.strokes[i].clone());
            }
        }
        m.strokes.sort();
        let mut edits: BTreeMap<String, Vec<Cell>> = BTreeMap::new();
        for s in &changed {
            edits.entry(s.style.clone()).or_default().extend(chain(&s.points));
        }
        let mut failed = false;
        // one sample a style re-laid, as `edits` counts them (an edit here changes one stroke,
        // so one style); a refused one never reached the solver and gives none
        let spent = |out: &mut SpecReport, style: &str, steps: u64| {
            out.steps.push(steps);
            if steps > curves_budget() {
                out.invalid.push(format!("{case}: {steps} steps laying the {style}, past the budget"));
            }
        };
        for (style, cells) in &edits {
            out.edits += 1;
            let was = m.clone();
            match catch_unwind(AssertUnwindSafe(|| stroke_layer::relay(&m, content, style, cells))) {
                Err(_) => {
                    out.invalid.push(format!("{case}: a panic laying the {style}"));
                    failed = true;
                }
                Ok(Ok(stroke_layer::Laid { modules, steps })) => {
                    out.laid += 1;
                    spent(out, style, steps);
                    let others = |ms: &[ModulePut]| -> Vec<ModulePut> { ms.iter().filter(|p| p.layer != ModuleLayer::Stroke).cloned().collect() };
                    if others(&modules) != others(&was.modules) {
                        out.invalid.push(format!("{case}: laying the {style} moved another layer's records"));
                    }
                    m.modules = modules;
                }
                Ok(Err(r)) => {
                    failed = true;
                    match r {
                        Report::Unsolved { .. } => {
                            out.unsolved += 1;
                            spent(out, style, r.steps());
                        }
                        _ => out.refused += 1,
                    }
                    let text = r.to_string();
                    if text.contains('{') || text.contains("Some(") {
                        out.invalid.push(format!("{case}: the message isn't readable: {text}"));
                    }
                }
            }
        }
        // a refused edit is taken back (the harness keeps every map laid whole)
        if failed {
            m = before;
            continue;
        }
        out.invalid.extend(check_curves(&m, content).into_iter().map(|e| format!("{case}: {e}")));
    }
}

// --- detail ---------------------------------------------------------------------------------

/// A detail piece of the harness's kit.
fn detail_piece(id: &str, slot: &str, style: &str, needs: &[&str], sockets: &[(&str, &str)], weight: u32) -> Module {
    Module {
        id: id.into(),
        layer: ModuleLayer::Detail,
        slot: slot.into(),
        mesh: format!("models/{id}.glb"),
        weight,
        style: style.into(),
        needs: needs.iter().map(|s| s.to_string()).collect(),
        sockets: content::Faces(sockets.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
        ..Default::default()
    }
}

/// The harness's detail pieces (the game ships none yet): a lip along block tops in two
/// looks, a post where lips meet, a kerb along a path's sides, a tuft on grass beside a
/// stroke. No face piece: a face slot's record doesn't say which face it's on.
pub fn detail_kit() -> Vec<Module> {
    let lip = [("start", "lip|none"), ("end", "lip|none")];
    vec![
        detail_piece("fuzz_lip", "edge", "", &["block_top"], &lip, 2),
        detail_piece("fuzz_lip_alt", "edge", "", &["block_top"], &lip, 1),
        detail_piece("fuzz_lip_post", "vertex", "", &[], &[("join", "lip")], 1),
        detail_piece("fuzz_kerb", "edge", "path", &["path_side"], &[("start", "kerb|none"), ("end", "kerb|none")], 2),
        detail_piece("fuzz_tuft", "cell", "", &["grass_border"], &[], 2),
    ]
}

/// The game's committed modules (never the local placeholders, as `golden` lays with) and
/// `detail_kit`, whose pieces need no tag when `loose` (`Fault::LooseDetail`).
pub fn detail_content(content: &Content, loose: bool) -> Content {
    let mut out = content.clone();
    let temporary: Vec<String> = out.modules.entries().iter().filter(|e| e.space != Space::Content).map(|e| e.value.id.clone()).collect();
    for id in temporary {
        out.modules.remove(&id);
    }
    for mut m in detail_kit() {
        if loose {
            m.needs.clear();
        }
        out.modules.put(m, Space::Content);
    }
    out
}

/// The quarter turns a slot adds to a piece's own turn (as `detail_layer` writes its records):
/// an edge along z one, every other slot none.
fn frame(s: &Slot) -> u8 {
    u8::from(s.kind == SlotKind::Edge && s.at[0].rem_euclid(2) == 0)
}

/// Whether a piece may stand in a slot, read off the piece: made for the slot's kind, of its
/// style, each of its needs (any one of its words) among the slot's tags.
fn takes(m: &Module, s: &Slot) -> bool {
    let kind = match s.kind {
        SlotKind::Edge => "edge",
        SlotKind::Vertex => "vertex",
        SlotKind::Cell => "cell",
        SlotKind::Face => "face",
    };
    m.slot == kind && m.style == s.style && m.needs.iter().all(|n| n.split('|').any(|t| s.has(t)))
}

/// The detail layer of `m` checked against `content`'s pieces and the map's slots
/// (`auto_detail::slots`), never the solver: each record not put by hand stands in a slot whose
/// kind, style and tags its piece needs, turned by the slot's frame; no slot holds two; and at
/// each end of every edge slot its piece (or nothing) meets the post there (or nothing).
pub fn check_detail(m: &WorldMap, content: &Content) -> Vec<String> {
    let rules = detail_rules::Rules::of(content);
    let slots: Vec<Slot> = auto_detail::slots(m, content).into_iter().filter(|s| !s.source.starts_with("hole:")).collect();
    let mut out = vec![];
    let mut at: Vec<Option<Variant>> = vec![None; slots.len()];
    for r in m.modules.iter().filter(|p| p.layer == ModuleLayer::Detail) {
        let Some(piece) = content.modules.get(&r.module) else {
            out.push(format!("{} at {:?} level {}: no such piece", r.module, r.at, r.slab));
            continue;
        };
        let home = slots.iter().enumerate().find_map(|(i, s)| {
            let here = s.at == r.at && s.slab == r.slab as i32 && takes(piece, s);
            here.then(|| rules.index_of(&r.module, (r.turn + 4 - frame(s)) % 4).map(|v| (i, v))).flatten()
        });
        match home {
            Some((i, v)) => {
                if at[i].replace(v).is_some() {
                    out.push(format!("two pieces in the slot at {:?} level {}", r.at, r.slab));
                }
            }
            // a piece put by hand stays where it was put, fitting or not
            None if r.by_hand => {}
            None => out.push(format!("{} at {:?} level {} stands in no slot that takes it", r.module, r.at, r.slab)),
        }
    }
    let posts: BTreeMap<(&str, &str, i32, [i32; 2]), usize> =
        slots.iter().enumerate().filter(|(_, s)| s.kind == SlotKind::Vertex).map(|(i, s)| ((s.source.as_str(), s.style.as_str(), s.slab, s.at), i)).collect();
    let name = |v: Variant| rules.key(v).map_or("nothing".to_string(), |(m, _)| m.to_string());
    for (i, e) in slots.iter().enumerate().filter(|(_, s)| s.kind == SlotKind::Edge) {
        let (a, b) = ends(e.at);
        for (end, p) in [(0, a), (1, b)] {
            let post = posts.get(&(e.source.as_str(), e.style.as_str(), e.slab, [2 * p.0, 2 * p.1])).and_then(|&j| at[j]).unwrap_or(detail_rules::NONE);
            let edge = at[i].unwrap_or(detail_rules::NONE);
            if !rules.meet(edge, end, post) {
                out.push(format!("{} at {:?} and {} at the point {p:?} level {} don't meet", name(edge), e.at, name(post), e.slab));
            }
        }
    }
    out
}

/// The records of every layer but the detail's.
fn not_detail(m: &WorldMap) -> Vec<ModulePut> {
    m.modules.iter().filter(|p| p.layer != ModuleLayer::Detail).cloned().collect()
}

/// A random edit of the blocks (one toggled, or a line of 2 to 6) or the strokes (one added,
/// taken out or a point moved), laid again by its own layer; false when its layer refused it.
fn detail_edit(m: &mut WorldMap, rules: &Rules, content: &Content, dice: &mut Dice) -> bool {
    let (w, d) = (m.width as u64, m.height as u64);
    if dice.below(2) == 0 {
        let (x, z, s) = (dice.below(w) as i32, dice.below(d) as i32, dice.below(2) as Level);
        let blocks: Vec<(i32, i32, Level)> = if dice.below(3) == 0 {
            let (along_x, len) = (dice.below(2) == 0, 2 + dice.below(5) as i32);
            (0..len).map(|k| if along_x { (x + k, z, s) } else { (x, z + k, s) }).filter(|&(x, z, _)| (x as u64) < w && (z as u64) < d).collect()
        } else {
            vec![(x, z, s)]
        };
        for &b in &blocks {
            toggle(m, b);
        }
        return window::relay(m, rules, &blocks).expect("the solver takes the kit").is_ok();
    }
    let mut changed: Vec<Stroke> = vec![];
    match dice.below(10) {
        k if k < 5 || m.strokes.is_empty() => {
            let style = ["path", "wall", "fence"][dice.below(3) as usize];
            let s = random_stroke(dice, style, w, d);
            changed.push(s.clone());
            m.strokes.push(s);
        }
        5 | 6 => changed.push(m.strokes.remove(dice.below(m.strokes.len() as u64) as usize)),
        _ => {
            let i = dice.below(m.strokes.len() as u64) as usize;
            changed.push(m.strokes[i].clone());
            let j = dice.below(m.strokes[i].points.len() as u64) as usize;
            let [x, z] = m.strokes[i].points[j];
            let step = if dice.below(2) == 0 { [2, 0] } else { [0, 2] };
            m.strokes[i].points[j] = [(x + step[0]).min(2 * w as i32 - 1), (z + step[1]).min(2 * d as i32 - 1)];
            changed.push(m.strokes[i].clone());
        }
    }
    m.strokes.sort();
    let mut edits: BTreeMap<String, Vec<Cell>> = BTreeMap::new();
    for s in &changed {
        edits.entry(s.style.clone()).or_default().extend(chain(&s.points));
    }
    for (style, cells) in &edits {
        match stroke_layer::relay(m, content, style, cells) {
            Ok(l) => m.modules = l.modules,
            Err(_) => return false,
        }
    }
    true
}

/// Random maps of blocks and strokes laid with the game's committed kits, each edit followed
/// by `detail_layer::relay` with `detail_kit` (loosened under `Fault::LooseDetail`; checked
/// against the true pieces). An edit its own layer refuses is taken back and counted refused;
/// a relay leaving a window unlaid is unsolved and taken back too (the harness keeps every map
/// laid whole). Steps: `Relaid::steps`, every window tried.
fn run_detail(spec: &Spec, laying: &Content, checked: &Content, dice: &mut Dice, case: &str, out: &mut SpecReport) {
    let kit = crate::volume::kit(laying).expect("the game's volume kit");
    let rules = Rules::new(&kit, laying);
    let (w, d) = (12 + dice.below(6), 10 + dice.below(5));
    let mut m = WorldMap::new("fuzz", "Fuzz", w as usize, d as usize, "grass");
    m.level.fill(0);
    for z in 0..d as i32 {
        for x in 0..w as i32 {
            for s in 0..2 {
                if dice.below(6) == 0 {
                    m.blocks.push(block(x, z, s));
                }
            }
        }
    }
    m.blocks.sort_by_key(content::Block::key);
    for layer in [window::LAYER, ModuleLayer::Stroke.name(), ModuleLayer::Detail.name()] {
        m.wfc.insert(layer.into(), Wfc { seed: 1 + dice.below(1000) as u32, v: content::WFC_VERSION });
    }
    for _ in 0..1 + dice.below(3) {
        let style = ["path", "wall", "fence"][dice.below(3) as usize];
        let s = random_stroke(dice, style, w, d);
        m.strokes.push(s);
    }
    m.strokes.sort();
    // the first lay: every block, every stroke (none, if they can't all be laid), every slot
    let all: Vec<(i32, i32, Level)> = m.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect();
    let first = catch_unwind(AssertUnwindSafe(|| {
        if window::relay(&mut m, &rules, &all).expect("the solver takes the kit").is_err() {
            return false;
        }
        match stroke_layer::lay(&m, laying) {
            Ok(l) => m.modules = l.modules,
            Err(_) => m.strokes.clear(),
        }
        detail_layer::relay(&mut m, laying, &[]).expect("the detail pieces build").unlaid.is_empty()
    }));
    match first {
        Err(_) => {
            out.invalid.push(format!("{case} first lay: a panic"));
            return;
        }
        Ok(false) => {
            out.edits += 1;
            out.unsolved += 1;
            return;
        }
        Ok(true) => {}
    }
    // every ninth detail piece put by hand
    for p in m.modules.iter_mut().filter(|p| p.layer == ModuleLayer::Detail).step_by(9) {
        p.by_hand = true;
    }
    let pinned: Vec<ModulePut> = m.modules.iter().filter(|p| p.layer == ModuleLayer::Detail && p.by_hand).cloned().collect();
    out.invalid.extend(check_detail(&m, checked).into_iter().map(|e| format!("{case} first lay: {e}")));
    for e in 0..spec.edits {
        let case = format!("{case} edit {e}");
        let before = m.clone();
        let slots = auto_detail::slots(&m, laying);
        out.edits += 1;
        match catch_unwind(AssertUnwindSafe(|| detail_edit(&mut m, &rules, laying, dice))) {
            Ok(true) => {}
            Ok(false) => {
                out.refused += 1;
                m = before;
                continue;
            }
            Err(_) => {
                out.invalid.push(format!("{case}: a panic editing the blocks or the strokes"));
                m = before;
                continue;
            }
        }
        let was = m.clone();
        let relaid = match catch_unwind(AssertUnwindSafe(|| detail_layer::relay(&mut m, laying, &slots))) {
            Ok(Ok(r)) => r,
            Ok(Err(why)) => {
                out.invalid.push(format!("{case}: the detail pieces don't build: {why:?}"));
                m = before;
                continue;
            }
            Err(_) => {
                out.invalid.push(format!("{case}: a panic laying the detail"));
                m = before;
                continue;
            }
        };
        out.steps.push(relaid.steps);
        if relaid.steps > curves_budget() * (relaid.groups + relaid.unlaid.len()) as u64 {
            out.invalid.push(format!("{case}: {} steps over {} windows, past the budget", relaid.steps, relaid.groups + relaid.unlaid.len()));
        }
        if !relaid.unlaid.is_empty() {
            out.unsolved += 1;
            for u in &relaid.unlaid {
                let text = u.report.to_string();
                if text.is_empty() || text.contains('{') || text.contains("Some(") {
                    out.invalid.push(format!("{case}: the message isn't readable: {text}"));
                }
            }
            m = before;
            continue;
        }
        out.laid += 1;
        if not_detail(&m) != not_detail(&was) {
            out.invalid.push(format!("{case}: laying the detail moved another layer's records"));
        }
        for p in &pinned {
            if !m.modules.contains(p) {
                out.invalid.push(format!("{case}: {} put by hand at {:?} level {} moved", p.module, p.at, p.slab));
            }
        }
        // a group whose slots are as they were keeps its records byte for byte, except where a
        // slot of a changed group stands
        let now = auto_detail::slots(&m, laying);
        let key = |s: &Slot| (s.source.clone(), s.style.clone(), s.slab);
        let of = |slots: &[Slot], k: &(String, String, i32)| -> Vec<Slot> { slots.iter().filter(|s| key(s) == *k).cloned().collect() };
        let keys: std::collections::BTreeSet<(String, String, i32)> = slots.iter().chain(&now).map(key).collect();
        let dirty: std::collections::BTreeSet<([i32; 2], i32)> =
            keys.iter().filter(|k| of(&slots, k) != of(&now, k)).flat_map(|k| of(&slots, k).into_iter().chain(of(&now, k))).map(|s| (s.at, s.slab)).collect();
        let outside = |m: &WorldMap| -> Vec<ModulePut> { m.modules.iter().filter(|p| p.layer == ModuleLayer::Detail && !dirty.contains(&(p.at, p.slab as i32))).cloned().collect() };
        if outside(&m) != outside(&was) {
            out.invalid.push(format!("{case}: a detail record of a group no edit changed moved"));
        }
        out.invalid.extend(check_detail(&m, checked).into_iter().map(|e| format!("{case}: {e}")));
    }
}
