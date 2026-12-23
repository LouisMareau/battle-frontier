//! The curves layer solved: each style's strokes as one chain graph (`curves::Chains`), a
//! module of the style's kit laid in every cell they go through. The solver's graph has the
//! four sides of a cell as its directions (0 north, 1 east, 2 south, 3 west); a cell may take
//! only the pieces open exactly on the sides its links go (so its junction kind and its turn
//! come with it), sockets mate strictly along every link, a style with `max_run` (a fence) has
//! a post at least every so many cells along each run between junctions (`MaxRun`), and a path
//! with `anchors` must join them (checked on its links first, then `Connected` in the solve).
//!
//! What comes out is the map's stroke-layer `modules`: one record a cell, `at` the cell. The
//! game draws them (`laid`) and never solves; only the editor calls `lay` and `relay`. A
//! refusal is a `Report`, and nothing changes: the caller keeps its previous bake.

use std::collections::BTreeMap;
use std::fmt;

use content::{Content, ModuleLayer, ModulePut, PathAnchor, Stroke};

use crate::curves::{by_style, Cell, Chains};
use crate::kit::Kit;
use crate::solve_report::{piece_name, Place, SolveReport};
use crate::wfc::local::{hops, resolve, Global, Growth, LayerSeed, Whole, Why};
use crate::wfc::{solve, Budgets, BuildError, Dice, Graph, Node, Sockets, Variant, Window};
use crate::WorldMap;

/// The steps to a cell's four sides, by direction: north, east, south, west.
pub const STEPS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

/// The direction of a step to a 4-neighbour.
fn dir_of(step: (i32, i32)) -> Option<u8> {
    STEPS.iter().position(|&s| s == step).map(|d| d as u8)
}

/// Why a style's strokes couldn't be laid. Nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// a path's anchor isn't on the map, or no cell of its style is on it or beside it
    Anchor { style: String, from: [i32; 2], anchor: String, why: &'static str },
    /// two anchors of a path are on pieces that don't meet: the nearest two cells of the two
    /// pieces and the cells between them
    Gap { style: String, from: [i32; 2], a: String, b: String, near: (Cell, Cell), gap: u32 },
    /// the ground climbs or drops between two cells of a stroke (the pieces are flat)
    Cliff { style: String, at: Cell, to: Cell },
    /// no piece of the style's kit fits a cell's junction
    NoPiece { style: String, at: Cell, kind: &'static str },
    /// two styles lay a piece in one cell (one stroke-layer module a cell)
    Shared { at: Cell, styles: [String; 2] },
    /// the solver refused the style's kit or graph
    Build { style: String, why: BuildError },
    /// no answer in the widest window tried, round these cells: the previous bake stays;
    /// `report` says why (the culprit cell first, the constraint); `steps` the solver's over
    /// every window tried
    Unsolved { style: String, cells: Vec<Cell>, report: Box<SolveReport>, steps: u64 },
}

impl Report {
    /// The solver's steps spent before the report: 0 for one given before any solve.
    pub fn steps(&self) -> u64 {
        match self {
            Report::Unsolved { steps, .. } => *steps,
            _ => 0,
        }
    }
}

/// The map's modules after a lay, and the solver's steps spent on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Laid {
    pub modules: Vec<ModulePut>,
    pub steps: u64,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Report::Anchor { style, from, anchor, why } => write!(f, "The {style} from {}, {}: its anchor \"{anchor}\" {why}", from[0], from[1]),
            Report::Gap { style, from, a, b, near: (p, q), gap } => write!(
                f,
                "The {style} from {}, {} can't join \"{a}\" and \"{b}\": a gap of {gap} cell{} between {}, {} and {}, {}",
                from[0],
                from[1],
                if *gap == 1 { "" } else { "s" },
                p.0,
                p.1,
                q.0,
                q.1
            ),
            Report::Cliff { style, at, to } => write!(f, "The {style} climbs or drops between {}, {} and {}, {}: its pieces are flat", at.0, at.1, to.0, to.1),
            Report::NoPiece { style, at, kind } => write!(f, "The {style} has no {kind} piece for {}, {}", at.0, at.1),
            Report::Shared { at, styles } => write!(f, "A {} and a {} both go through {}, {}: one stroke piece a cell", styles[0], styles[1], at.0, at.1),
            Report::Build { style, why } => write!(f, "The {style} pieces can't be solved: {why}"),
            Report::Unsolved { report, .. } => write!(f, "{report}; the previous ones stay"),
        }
    }
}

/// One style's strokes as the solver takes them.
pub struct Layer {
    pub style: String,
    /// the strokes of the style, as indices in the map's `strokes`
    pub strokes: Vec<usize>,
    pub chains: Chains,
    pub kit: Kit,
    pub whole: Whole,
}

/// A style's kit: its stroke modules (`Module::style`); none for a style with none (a river
/// lays no pieces, only its ground).
pub fn style_kit(content: &Content, style: &str) -> Option<Result<Kit, BuildError>> {
    let mine: Vec<_> = content.modules.iter().filter(|m| m.layer == ModuleLayer::Stroke && m.style == style).collect();
    (!mine.is_empty()).then(|| Kit::new(mine, ModuleLayer::Stroke))
}

/// The sides a variant is open on (a socket there), as bits by direction.
fn open_mask(kit: &Kit, v: usize) -> u8 {
    kit.variants()[v].faces.iter().enumerate().filter(|(_, s)| s.is_some()).fold(0, |m, (d, _)| m | 1 << d)
}

/// The sides a node's links go to, as bits by direction.
fn link_mask(chains: &Chains, n: usize) -> u8 {
    chains.steps(n).into_iter().filter_map(dir_of).fold(0, |m, d| m | 1 << d)
}

/// The pieces of one stroke of the style, then the map's: a stroke's first point, for reports.
fn first(s: &Stroke) -> [i32; 2] {
    s.points.first().copied().unwrap_or([0, 0])
}

/// The links' pieces: each node's group (by the links), for the anchors.
fn pieces(chains: &Chains) -> Vec<usize> {
    let mut up: Vec<usize> = (0..chains.nodes.len()).collect();
    fn root(up: &mut [usize], mut x: usize) -> usize {
        while up[x] != x {
            up[x] = up[up[x]];
            x = up[x];
        }
        x
    }
    for &(a, b) in &chains.links {
        let (ra, rb) = (root(&mut up, a), root(&mut up, b));
        up[ra.max(rb)] = ra.min(rb);
    }
    (0..up.len()).map(|x| root(&mut up, x)).collect()
}

/// The runs of a chain graph between its junctions and ends (nodes not of two links), each in
/// order along its links with its two ends, and whether it is a ring (a loop with no such node).
pub fn runs(chains: &Chains) -> Vec<(Vec<usize>, bool)> {
    let n = chains.nodes.len();
    let mut next: Vec<Vec<usize>> = vec![vec![]; n];
    for &(a, b) in &chains.links {
        next[a].push(b);
        next[b].push(a);
    }
    let mut used = std::collections::BTreeSet::new();
    let mut out = vec![];
    let link = |a: usize, b: usize| (a.min(b), a.max(b));
    for start in (0..n).filter(|&x| next[x].len() != 2) {
        for &step in &next[start] {
            if used.contains(&link(start, step)) {
                continue;
            }
            let (mut run, mut prev, mut at) = (vec![start], start, step);
            used.insert(link(start, step));
            loop {
                run.push(at);
                if next[at].len() != 2 {
                    break;
                }
                let go = if next[at][0] == prev { next[at][1] } else { next[at][0] };
                used.insert(link(at, go));
                (prev, at) = (at, go);
            }
            out.push((run, false));
        }
    }
    // what's left is loops of two-link nodes
    for start in 0..n {
        if next[start].len() != 2 || used.contains(&link(start, next[start][0])) {
            continue;
        }
        let (mut ring, mut prev, mut at) = (vec![start], start, next[start][0]);
        used.insert(link(start, at));
        while at != start {
            ring.push(at);
            let go = if next[at][0] == prev { next[at][1] } else { next[at][0] };
            used.insert(link(at, go));
            (prev, at) = (at, go);
        }
        out.push((ring, true));
    }
    out
}

/// One style's strokes on the map as a whole problem, or why not; none where the style has no
/// strokes or no pieces.
pub fn layer(map: &WorldMap, content: &Content, style: &str) -> Result<Option<Layer>, Report> {
    let mut graphs = by_style(&map.strokes);
    let Some((strokes, chains)) = graphs.remove(style) else {
        return Ok(None);
    };
    let Some(kit) = style_kit(content, style) else {
        return Ok(None);
    };
    let build = |why| Report::Build { style: style.into(), why };
    let kit = kit.map_err(build)?;
    let n = chains.nodes.len();
    let mut g = Graph::builder(n as u32, 4);
    for &(a, b) in &chains.links {
        let (p, q) = (chains.nodes[a], chains.nodes[b]);
        let d = dir_of((q.0 - p.0, q.1 - p.1)).expect("a chain's links are 4-neighbours");
        g.edge(a as Node, b as Node, d);
        g.edge(b as Node, a as Node, (d + 2) % 4);
        // the pieces are flat: both cells on one level
        if map.ground_at(p.0, p.1) != map.ground_at(q.0, q.1) {
            return Err(Report::Cliff { style: style.into(), at: p, to: q });
        }
    }
    let graph = g.build().map_err(build)?;
    let masks: Vec<u8> = (0..kit.variants().len()).map(|v| open_mask(&kit, v)).collect();
    let mut pins = vec![];
    for x in 0..n {
        let want = link_mask(&chains, x);
        let fit: Vec<Variant> = (0..masks.len()).filter(|&v| masks[v] == want).map(|v| v as Variant).collect();
        if fit.is_empty() {
            return Err(Report::NoPiece { style: style.into(), at: chains.nodes[x], kind: chains.kind(x) });
        }
        pins.push((x as Node, fit));
    }
    let mut globals = vec![];
    let world = content.world();
    let max_run = world.strokes.0.get(style).map_or(0, |s| s.max_run);
    if max_run > 0 {
        let post = |v: usize| content.modules.get(&kit.variants()[v].module).is_some_and(|m| m.post);
        let set: Vec<Variant> = (0..masks.len()).filter(|&v| !post(v)).map(|v| v as Variant).collect();
        for (run, ring) in runs(&chains) {
            let chain = run.into_iter().map(|x| x as Node).collect();
            globals.push(Global::MaxRun { chain, set: set.clone(), max_len: max_run as u32, head: 0, tail: 0, ring });
        }
    }
    let anchors = anchor_nodes(map, &world.start, style, &strokes, &chains)?;
    if !anchors.is_empty() {
        let mut sockets = Sockets::new(vec![2, 3, 0, 1]);
        for (v, &m) in masks.iter().enumerate() {
            let open: Vec<u8> = (0..4).filter(|d| m >> d & 1 == 1).collect();
            sockets.open(v as Variant, &open);
        }
        // one piece of the link graph a constraint: strokes of the style apart from the
        // anchored ones (or anchored apart) never have to join them
        let piece = pieces(&chains);
        let mut held: Vec<usize> = anchors.iter().map(|&x| piece[x as usize]).collect();
        held.sort_unstable();
        held.dedup();
        for p in held {
            globals.push(Global::Connected {
                scope: (0..n).filter(|&x| piece[x] == p).map(|x| x as Node).collect(),
                member: (0..masks.len() as Variant).collect(),
                sockets: sockets.clone(),
                anchors: anchors.iter().copied().filter(|&x| piece[x as usize] == p).collect(),
            });
        }
    }
    let whole = Whole { graph, compat: kit.compat().clone(), weights: kit.weights().to_vec(), pins, globals, fallback: kit.fallbacks().to_vec() };
    Ok(Some(Layer { style: style.into(), strokes, chains, kit, whole }))
}

/// The nodes a style's anchors stand on (sorted, each once), each anchor on its cell or the
/// first cell of the style beside it (north, east, south, west); a report when one isn't on the
/// map or near the strokes, or when two of one stroke are on pieces that don't meet.
fn anchor_nodes(map: &WorldMap, start: &content::Start, style: &str, strokes: &[usize], chains: &Chains) -> Result<Vec<Node>, Report> {
    let piece = pieces(chains);
    let mut out = vec![];
    for &i in strokes {
        let s = &map.strokes[i];
        let report = |anchor: &str, why| Report::Anchor { style: style.into(), from: first(s), anchor: anchor.into(), why };
        let mut mine: Vec<(&str, usize)> = vec![];
        for a in &s.anchors {
            let cell = PathAnchor::parse(a).and_then(|p| p.cell(&map.id, &map.actors, start)).ok_or_else(|| report(a, "isn't on this map"))?;
            let near = std::iter::once((0, 0)).chain(STEPS).find_map(|(dx, dz)| chains.node((cell[0] + dx, cell[1] + dz)));
            // an anchor on a cell of the style's strokes or beside one
            let node = near.ok_or_else(|| report(a, "isn't on the stroke or beside it"))?;
            mine.push((a, node));
        }
        if let Some(&(a, x)) = mine.first() {
            if let Some(&(b, y)) = mine.iter().find(|(_, y)| piece[*y] != piece[x]) {
                let (pr, nodes) = (&piece, &chains.nodes);
                let cells = move |p: usize| (0..nodes.len()).filter(move |&z| pr[z] == p).map(move |z| nodes[z]);
                let near = cells(piece[x])
                    .flat_map(|p| cells(piece[y]).map(move |q| (p, q)))
                    .min_by_key(|(p, q)| ((p.0 - q.0).abs() + (p.1 - q.1).abs(), (p.1, p.0, q.1, q.0)))
                    .expect("both pieces have cells");
                let gap = ((near.0 .0 - near.1 .0).abs() + (near.0 .1 - near.1 .1).abs() - 1) as u32;
                return Err(Report::Gap { style: style.into(), from: first(s), a: a.into(), b: b.into(), near, gap });
            }
        }
        out.extend(mine.into_iter().map(|(_, x)| x as Node));
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The seeds of a style's solves: the map's stroke-layer seed (`wfc.stroke`), the style's name
/// and the `seed_salt`s of its strokes through `nodes`; each window adds its origin.
pub fn seed(map: &WorldMap, layer: &Layer, nodes: &[Node]) -> LayerSeed {
    let map_seed = map.wfc.get(ModuleLayer::Stroke.name()).map_or(0, |w| w.seed) as u64;
    let name = layer.style.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let mut salts: Vec<u32> = layer
        .strokes
        .iter()
        .zip(&layer.chains.chains)
        .filter(|(_, ch)| ch.iter().any(|&x| nodes.binary_search(&(x as Node)).is_ok()))
        .map(|(&i, _)| map.strokes[i].seed_salt)
        .collect();
    salts.sort_unstable();
    let salt = salts.into_iter().fold(0u64, |h, s| Dice::new(h ^ s as u64).next_u64());
    LayerSeed { layer: Dice::new(map_seed << 32 ^ name).next_u64() ^ salt, version: content::WFC_VERSION }
}

/// A layer's answer as records, one a cell, those `by_hand` marked so again.
fn puts(layer: &Layer, a: &[Variant], by_hand: &[bool]) -> Vec<ModulePut> {
    layer
        .chains
        .nodes
        .iter()
        .zip(a)
        .zip(by_hand)
        .map(|((&(x, z), &v), &by_hand)| {
            let (module, turn, flip) = layer.kit.key(v).expect("a solved variant is the kit's");
            ModulePut { layer: ModuleLayer::Stroke, at: [x, z], slab: 0, module: module.into(), turn, flip, by_hand }
        })
        .collect()
}

/// What a failed solve of a style's window says: `inside` the window's nodes as `resolve`
/// cut it (so its local nodes are the conflict's), after `steps` of the solver.
fn unsolved(layer: &Layer, inside: &[Node], why: &Why, r: u32, steps: u64) -> Report {
    let w = Window::new(&layer.whole.graph, inside);
    let place = |x: Node| {
        let (cx, cz) = layer.chains.nodes[x as usize];
        Place::cell(cx, cz)
    };
    let piece = |v: Variant| layer.kit.key(v).map_or(format!("piece {v}"), |(m, t, f)| piece_name(m, t, f));
    let report = SolveReport::of(&layer.style, why, r, &w, inside, &place, &piece, &layer.whole.globals);
    Report::Unsolved { style: layer.style.clone(), cells: inside.iter().map(|&x| layer.chains.nodes[x as usize]).collect(), report: Box::new(report), steps }
}

/// The style's laid pieces per node (the variant, where a record of the style stands in the
/// cell and is the kit's), and whether each was put by hand and still fits its cell's links:
/// those are pinned in every solve of the layer (D-4).
fn baked(map: &WorldMap, content: &Content, l: &Layer) -> (Vec<Option<Variant>>, Vec<bool>) {
    let at: BTreeMap<(i32, i32), &ModulePut> = map.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke && content.modules.get(&p.module).is_some_and(|m| m.style == l.style)).map(|p| ((p.at[0], p.at[1]), p)).collect();
    let fits = |x: usize, v: Variant| l.whole.pins.get(x).is_some_and(|(_, fit)| fit.contains(&v));
    let vs: Vec<Option<Variant>> = l.chains.nodes.iter().map(|c| at.get(c).and_then(|p| l.kit.index_of(&p.module, p.turn, p.flip))).collect();
    let by_hand = l.chains.nodes.iter().enumerate().map(|(x, c)| at.get(c).is_some_and(|p| p.by_hand) && vs[x].is_some_and(|v| fits(x, v))).collect();
    (vs, by_hand)
}

/// The map's modules with the stroke layer's replaced by `stroke` (each style's own), in order;
/// a report where two styles lay a piece in one cell.
fn with_stroke(map: &WorldMap, content: &Content, stroke: Vec<ModulePut>) -> Result<Vec<ModulePut>, Report> {
    let mut out: Vec<ModulePut> = map.modules.iter().filter(|p| p.layer != ModuleLayer::Stroke).cloned().chain(stroke).collect();
    out.sort_by(|a, b| a.key().cmp(&b.key()));
    let style = |p: &ModulePut| content.modules.get(&p.module).map_or(String::new(), |m| m.style.clone());
    if let Some(w) = out.windows(2).find(|w| w[0].key() == w[1].key()) {
        let mut styles = [style(&w[0]), style(&w[1])];
        styles.sort();
        return Err(Report::Shared { at: (w[0].at[0], w[0].at[1]), styles });
    }
    Ok(out)
}

/// Every style's strokes laid afresh, the whole graph solved at once: the map's modules with
/// the stroke layer's new (a style with no pieces lays none). For a first bake and the tests;
/// an edit lays only its window (`relay`). Its steps are the sum of the styles' solves.
pub fn lay(map: &WorldMap, content: &Content) -> Result<Laid, Report> {
    let styles: std::collections::BTreeSet<&str> = map.strokes.iter().map(|s| s.style.as_str()).collect();
    let mut stroke = vec![];
    let mut steps = 0;
    for style in styles {
        let Some(l) = layer(map, content, style)? else {
            continue;
        };
        let all: Vec<Node> = (0..l.chains.nodes.len() as Node).collect();
        let problem = l.whole.problem().map_err(|why| Report::Build { style: style.into(), why })?;
        match solve(problem, seed(map, &l, &all).at(0), Budgets::default()).map_err(|why| Report::Build { style: style.into(), why })? {
            Ok(s) => {
                steps += s.stats.steps;
                stroke.extend(puts(&l, &s.variants, &vec![false; all.len()]));
            }
            Err(c) => {
                steps += c.stats.steps;
                return Err(unsolved(&l, &all, &Why::Conflict(c), 0, steps));
            }
        }
    }
    Ok(Laid { modules: with_stroke(map, content, stroke)?, steps })
}

/// A style's pieces laid again round `edit` (the cells whose links changed, old or new; cells
/// no stroke goes through any more lose their piece), the map's baked pieces standing outside
/// the window: the map's modules after it. A cell of the style with no baked piece is in the
/// edit too. A piece put by hand (`by_hand`) whose cell's links it still fits stays as it is,
/// pinned at every width of the window, and keeps its mark; one that no longer fits is laid
/// again. On a report nothing changed and the previous bake stays. Its steps are the window
/// re-solve's, every width tried (0 when no node is laid again).
pub fn relay(map: &WorldMap, content: &Content, style: &str, edit: &[Cell]) -> Result<Laid, Report> {
    relay_with(map, content, style, edit, &Growth::default())
}

/// `relay` with the window grown as `growth` says (from `r` 0, only the edit's cells are laid
/// again, everything round them pinned).
pub fn relay_with(map: &WorldMap, content: &Content, style: &str, edit: &[Cell], growth: &Growth) -> Result<Laid, Report> {
    let mine = |p: &ModulePut| p.layer == ModuleLayer::Stroke && content.modules.get(&p.module).is_some_and(|m| m.style == style);
    let others: Vec<ModulePut> = map.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke && !mine(p)).cloned().collect();
    let Some(mut l) = layer(map, content, style)? else {
        return Ok(Laid { modules: with_stroke(map, content, others)?, steps: 0 });
    };
    let (laid, by_hand) = baked(map, content, &l);
    let mut edits: Vec<Node> = edit.iter().filter_map(|&c| l.chains.node(c)).map(|x| x as Node).collect();
    edits.extend((0..laid.len()).filter(|&x| laid[x].is_none()).map(|x| x as Node));
    edits.sort_unstable();
    edits.dedup();
    let mut baked: Vec<Variant> = laid.iter().map(|v| v.unwrap_or(0)).collect();
    for (x, _) in by_hand.iter().enumerate().filter(|(_, &h)| h) {
        l.whole.pins[x].1 = vec![baked[x]];
    }
    let mut steps = 0;
    if !edits.is_empty() {
        let dilate = |e: &[Node], r: u32| hops(&l.whole.graph, e, r);
        match resolve(&l.whole, &baked, &edits, seed(map, &l, &edits), growth, &dilate) {
            Err(why) => return Err(Report::Build { style: style.into(), why }),
            Ok(Err(u)) => return Err(unsolved(&l, &u.inside, &u.why, u.r, u.spent)),
            Ok(Ok(patch)) => {
                patch.apply(&mut baked);
                steps = patch.spent;
            }
        }
    }
    let mut stroke = others;
    stroke.extend(puts(&l, &baked, &by_hand));
    Ok(Laid { modules: with_stroke(map, content, stroke)?, steps })
}

/// The cells of a style's strokes whose laid piece doesn't fit (none, not the style's kit's,
/// not open on the sides its links go) and the style's pieces in cells no stroke of it goes
/// through any more, sorted: what its next relay lays whatever the edit (D-2), from the map
/// alone.
pub fn unfit(map: &WorldMap, content: &Content, style: &str) -> Result<Vec<Cell>, Report> {
    let mine = |p: &&ModulePut| p.layer == ModuleLayer::Stroke && content.modules.get(&p.module).is_some_and(|m| m.style == style);
    let Some(l) = layer(map, content, style)? else {
        let mut out: Vec<Cell> = map.modules.iter().filter(mine).map(|p| (p.at[0], p.at[1])).collect();
        out.sort();
        return Ok(out);
    };
    let (laid, _) = baked(map, content, &l);
    let fits = |x: usize| laid[x].is_some_and(|v| l.whole.pins[x].1.contains(&v));
    let mut out: Vec<Cell> = (0..laid.len()).filter(|&x| !fits(x)).map(|x| l.chains.nodes[x]).collect();
    out.extend(map.modules.iter().filter(mine).map(|p| (p.at[0], p.at[1])).filter(|&c| l.chains.node(c).is_none()));
    out.sort();
    out.dedup();
    Ok(out)
}

/// A style's pieces round `cells` laid again from new salts (D-3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rerolled {
    /// the map's strokes, those of the style through the cells with their `seed_salt` one more
    pub strokes: Vec<Stroke>,
    /// the map's modules after it
    pub modules: Vec<ModulePut>,
    /// whether the pieces came out as they were
    pub same: bool,
}

/// The style's pieces in `cells` (and a window round them) laid again: each stroke of the
/// style through one of them takes the next `seed_salt`, so only those strokes' seeds move.
/// Pieces put by hand stay. `map` is never changed: on success the caller writes the new
/// strokes and modules (one undo step); on a report it keeps both, its salts too.
pub fn reroll(map: &WorldMap, content: &Content, style: &str, cells: &[Cell]) -> Result<Rerolled, Report> {
    let mut next = map.clone();
    for s in next.strokes.iter_mut().filter(|s| s.style == style && crate::curves::chain(&s.points).iter().any(|c| cells.contains(c))) {
        s.seed_salt = s.seed_salt.wrapping_add(1);
    }
    next.strokes.sort();
    let modules = relay(&next, content, style, cells)?.modules;
    Ok(Rerolled { same: modules == map.modules, strokes: next.strokes, modules })
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{Module, Space, Wfc};

    fn content() -> Content {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        content::disk::load(root)
    }

    fn stroke(style: &str, points: &[[i32; 2]]) -> Stroke {
        Stroke { style: style.into(), points: points.to_vec(), ..Default::default() }
    }

    fn map(strokes: Vec<Stroke>) -> WorldMap {
        let mut m = WorldMap::new("t", "Test", 32, 12, "grass");
        m.strokes = strokes;
        m.strokes.sort();
        m.wfc.insert("stroke".into(), Wfc { seed: 5, v: 1 });
        m
    }

    /// Every cell's piece is open exactly where its links go, and the two pieces of every link
    /// meet there.
    fn mated(map: &WorldMap, content: &Content, puts: &[ModulePut]) {
        for (style, (_, chains)) in by_style(&map.strokes) {
            let Some(Ok(kit)) = style_kit(content, style) else { continue };
            let at: BTreeMap<Cell, Variant> = puts
                .iter()
                .filter_map(|p| Some(((p.at[0], p.at[1]), kit.index_of(&p.module, p.turn, p.flip)?)))
                .collect();
            for (x, &c) in chains.nodes.iter().enumerate() {
                assert_eq!(open_mask(&kit, at[&c] as usize), link_mask(&chains, x), "{style} at {c:?}");
            }
            for &(a, b) in &chains.links {
                let (p, q) = (chains.nodes[a], chains.nodes[b]);
                let d = dir_of((q.0 - p.0, q.1 - p.1)).unwrap() as usize;
                let (va, vb) = (&kit.variants()[at[&p] as usize], &kit.variants()[at[&q] as usize]);
                assert!(va.mates(d, vb) && vb.mates((d + 2) % 4, va), "{style}: {p:?} {q:?}");
            }
        }
    }

    fn a_bit_of_everything() -> Vec<Stroke> {
        vec![
            // a path: a row, a branch off it (a tee), a crossing (a cross), a bend (a corner)
            stroke("path", &[[1, 1], [15, 1], [15, 9]]),
            stroke("path", &[[5, 1], [5, 11]]),
            stroke("path", &[[1, 7], [11, 7]]),
            // a wall round a yard, a loop
            stroke("wall", &[[19, 3], [27, 3], [27, 11], [19, 11], [19, 3]]),
            // a long fence: posts every few cells
            stroke("fence", &[[1, 21], [31, 21]]),
        ]
    }

    #[test]
    fn every_kind_is_laid_and_sockets_mate_along_every_chain() {
        let c = content();
        let m = map(a_bit_of_everything());
        let puts = lay(&m, &c).unwrap().modules;
        mated(&m, &c, &puts);
        let ids: std::collections::BTreeSet<&str> = puts.iter().map(|p| p.module.as_str()).collect();
        for id in ["path_end", "path_line", "path_corner", "path_tee", "path_cross", "wall_corner", "wall_line", "fence_end", "fence_post", "fence_run"] {
            assert!(ids.contains(id), "{id} not laid: {ids:?}");
        }
        assert!(!ids.contains("wall_end"), "a loop has no end");
        // one record a cell, in the map's order
        assert!(puts.windows(2).all(|w| w[0].key() < w[1].key()));
        assert_eq!(puts.len(), by_style(&m.strokes).values().map(|(_, g)| g.nodes.len()).sum::<usize>());
    }

    #[test]
    fn the_same_strokes_and_seed_give_the_same_pieces() {
        let c = content();
        let m = map(a_bit_of_everything());
        let a = lay(&m, &c).unwrap().modules;
        assert_eq!(a, lay(&m, &c).unwrap().modules);
        // drawn the other way round, the strokes give the same cells and the same pieces
        let mut back = a_bit_of_everything();
        back.iter_mut().for_each(|s| s.points.reverse());
        assert_eq!(lay(&map(back), &c).unwrap().modules, a);
        // another salt may lay the fence's posts elsewhere, never break a rule
        let mut salted = a_bit_of_everything();
        salted[4].seed_salt = 99;
        let m2 = map(salted);
        mated(&m2, &c, &lay(&m2, &c).unwrap().modules);
    }

    /// Along a fence no more than `max_run` cells without a post (3 in the world's styles).
    #[test]
    fn a_fence_has_a_post_every_few_cells() {
        let c = content();
        let max = c.world().strokes.0["fence"].max_run as usize;
        assert_eq!(max, 3);
        for seed in 0..20 {
            let mut s = stroke("fence", &[[1, 1], [29, 1], [29, 15]]);
            s.seed_salt = seed;
            let m = map(vec![s]);
            let puts = lay(&m, &c).unwrap().modules;
            mated(&m, &c, &puts);
            let along: Vec<bool> = by_style(&m.strokes)["fence"].1.chains[0]
                .iter()
                .map(|&x| {
                    let cell = by_style(&m.strokes)["fence"].1.nodes[x];
                    let p = puts.iter().find(|p| (p.at[0], p.at[1]) == cell).unwrap();
                    c.modules.get(&p.module).unwrap().post
                })
                .collect();
            let longest = along.split(|&post| post).map(<[bool]>::len).max().unwrap();
            assert!(longest <= max, "{longest} cells without a post: {along:?}");
            assert!(along[0] && *along.last().unwrap(), "posts at the ends");
        }
    }

    /// The fence kit without a lone post piece: a run longer than `max_run` has no answer, and
    /// the solver says so exactly when trying every piece in every cell finds none.
    #[test]
    fn small_chains_agree_with_trying_everything() {
        let full = content();
        let mut no_post = full.clone();
        no_post.modules.remove("fence_post");
        for c in [&full, &no_post] {
            for len in 1..=8 {
                let m = map(vec![stroke("fence", &[[1, 1], [2 * len - 1, 1]])]);
                let l = layer(&m, c, "fence").unwrap().unwrap();
                // every way of laying the pinned pieces, held to the sockets and the runs
                let doms: Vec<&Vec<Variant>> = l.whole.pins.iter().map(|(_, v)| v).collect();
                let max = c.world().strokes.0["fence"].max_run as usize;
                let post = |v: Variant| c.modules.get(&l.kit.variants()[v as usize].module).unwrap().post;
                let mut any = false;
                let total: usize = doms.iter().map(|d| d.len()).product();
                for k in 0..total {
                    let mut rest = k;
                    let a: Vec<Variant> = doms
                        .iter()
                        .map(|d| {
                            let v = d[rest % d.len()];
                            rest /= d.len();
                            v
                        })
                        .collect();
                    let socketed = l.chains.links.iter().all(|&(x, y)| {
                        let (p, q) = (l.chains.nodes[x], l.chains.nodes[y]);
                        let d = dir_of((q.0 - p.0, q.1 - p.1)).unwrap() as usize;
                        l.kit.variants()[a[x] as usize].mates(d, &l.kit.variants()[a[y] as usize])
                    });
                    let order: Vec<Variant> = l.chains.chains[0].iter().map(|&x| a[x]).collect();
                    let runs_ok = order.split(|&v| post(v)).all(|r| r.len() <= max);
                    any |= socketed && runs_ok;
                }
                let laid = lay(&m, c);
                assert_eq!(laid.is_ok(), any, "length {len}, kit with post: {}", c.modules.contains("fence_post"));
                if let Ok(p) = laid {
                    mated(&m, c, &p.modules);
                }
            }
        }
    }

    #[test]
    fn a_path_joins_its_anchors_or_says_where_the_gap_is() {
        let c = content();
        let mut joined = stroke("path", &[[1, 1], [11, 1], [11, 9]]);
        joined.anchors = vec!["cell:0,0".into(), "cell:5,5".into()];
        let m = map(vec![joined.clone()]);
        mated(&m, &c, &lay(&m, &c).unwrap().modules);
        let l = layer(&m, &c, "path").unwrap().unwrap();
        assert!(l.whole.globals.iter().any(|g| matches!(g, Global::Connected { anchors, .. } if anchors.len() == 2)));
        // an anchor beside the stroke counts as on it
        let mut beside = joined.clone();
        beside.anchors = vec!["cell:0,1".into()];
        assert!(lay(&map(vec![beside]), &c).is_ok());
        // a second stroke of the path, apart from the first: anchors on both can't be joined
        let mut apart = stroke("path", &[[1, 1], [7, 1]]);
        apart.anchors = vec!["cell:0,0".into(), "cell:6,4".into()];
        let m = map(vec![apart, stroke("path", &[[13, 9], [13, 13]])]);
        let r = lay(&m, &c).unwrap_err();
        assert_eq!(r, Report::Gap { style: "path".into(), from: [1, 1], a: "cell:0,0".into(), b: "cell:6,4".into(), near: ((3, 0), (6, 4)), gap: 6 });
        assert_eq!(r.to_string(), "The path from 1, 1 can't join \"cell:0,0\" and \"cell:6,4\": a gap of 6 cells between 3, 0 and 6, 4");
        // an anchor far from the stroke, or not on the map
        let mut far = stroke("path", &[[1, 1], [7, 1]]);
        far.anchors = vec!["cell:9,9".into()];
        assert!(matches!(lay(&map(vec![far.clone()]), &c), Err(Report::Anchor { why: "isn't on the stroke or beside it", .. })));
        far.anchors = vec!["actor:nobody".into()];
        assert!(matches!(lay(&map(vec![far]), &c), Err(Report::Anchor { why: "isn't on this map", .. })));
    }

    #[test]
    fn what_cant_be_laid_is_reported() {
        let c = content();
        // a path over a step in the ground
        let mut m = map(vec![stroke("path", &[[1, 1], [9, 1]])]);
        let i = m.index(3, 0).unwrap();
        m.level[i] = 1;
        assert_eq!(lay(&m, &c).unwrap_err(), Report::Cliff { style: "path".into(), at: (2, 0), to: (3, 0) });
        // a kit without a tee
        let mut no_tee = c.clone();
        no_tee.modules.remove("path_tee");
        let m = map(vec![stroke("path", &[[1, 1], [9, 1]]), stroke("path", &[[5, 1], [5, 9]])]);
        assert_eq!(lay(&m, &no_tee).unwrap_err(), Report::NoPiece { style: "path".into(), at: (2, 0), kind: "tee" });
        // a wall across a path
        let m = map(vec![stroke("path", &[[1, 5], [9, 5]]), stroke("wall", &[[5, 1], [5, 9]])]);
        assert_eq!(lay(&m, &c).unwrap_err(), Report::Shared { at: (2, 2), styles: ["path".into(), "wall".into()] });
        // a river lays no pieces
        let m = map(vec![stroke("river", &[[1, 5], [9, 5]])]);
        assert!(lay(&m, &c).unwrap().modules.is_empty());
        // a style the kit doesn't know lays nothing; a module of the style can be added
        let mut c2 = c.clone();
        c2.modules.put(Module { id: "moat_dot".into(), layer: ModuleLayer::Stroke, style: "moat".into(), mesh: "m.glb".into(), ..Default::default() }, Space::Content);
        let m = map(vec![stroke("moat", &[[1, 1], [1, 1]])]);
        assert_eq!(lay(&m, &c2).unwrap().modules.len(), 1);
    }

    /// Relaying round an edit changes only the window's pieces: a fence made longer keeps its
    /// far end as it was, and relaying with nothing edited changes nothing.
    #[test]
    fn a_relay_changes_only_its_window() {
        let c = content();
        let mut m = map(vec![stroke("fence", &[[1, 1], [41, 1]]), stroke("path", &[[1, 9], [9, 9]])]);
        m.modules = lay(&m, &c).unwrap().modules;
        assert_eq!(relay(&m, &c, "fence", &[]).unwrap().modules, m.modules);
        // the fence goes on two cells to the east: the old end and the new cells are the edit
        let before = m.modules.clone();
        m.strokes[0].points[1] = [45, 1];
        m.strokes.sort();
        let after = relay(&m, &c, "fence", &[(20, 0), (21, 0), (22, 0)]).unwrap().modules;
        mated(&m, &c, &after);
        let far: Vec<&ModulePut> = before.iter().filter(|p| p.at[0] < 20 - 8 || p.at[1] > 0).collect();
        for p in far {
            assert!(after.contains(p), "{p:?} changed, outside the window");
        }
        assert!(after.iter().any(|p| p.at == [22, 0] && p.module == "fence_end"));
        // the fence made shorter: its cut cells lose their pieces
        m.strokes[0].points[1] = [11, 1];
        m.strokes.sort();
        m.modules = after;
        let short = relay(&m, &c, "fence", &[(5, 0)]).unwrap().modules;
        mated(&m, &c, &short);
        assert!(!short.iter().any(|p| p.layer == ModuleLayer::Stroke && p.at[1] == 0 && p.at[0] > 5));
        assert!(short.iter().any(|p| p.module == "path_end"), "the path's pieces stay");
    }

    /// A lay and a relay say the solver's steps: some for a window laid again, none for an
    /// edit with no node to lay again, and those of the failed windows in a report.
    #[test]
    fn a_lay_says_its_steps() {
        let c = content();
        let mut m = map(vec![stroke("fence", &[[1, 1], [41, 1]]), stroke("path", &[[1, 9], [9, 9]])]);
        let whole = lay(&m, &c).unwrap();
        assert!(whole.steps > 0);
        m.modules = whole.modules;
        let same = relay(&m, &c, "fence", &[]).unwrap();
        assert_eq!((same.steps, &same.modules), (0, &m.modules));
        m.strokes[0].points[1] = [45, 1];
        m.strokes.sort();
        assert!(relay(&m, &c, "fence", &[(20, 0), (21, 0), (22, 0)]).unwrap().steps > 0);
        let mut no_post = c.clone();
        no_post.modules.remove("fence_post");
        let r = relay(&m, &no_post, "fence", &[(5, 0)]).unwrap_err();
        assert!(matches!(r, Report::Unsolved { .. }) && r.steps() > 0, "{r:?}");
        assert_eq!(Report::Cliff { style: "path".into(), at: (0, 0), to: (1, 0) }.steps(), 0);
    }

    /// An anchored path needn't join the style's other strokes apart from it: each anchored
    /// piece of the link graph is its own `Connected`, whole and in a window.
    #[test]
    fn an_anchored_path_beside_a_separate_path_lays() {
        let c = content();
        let mut anchored = stroke("path", &[[1, 1], [11, 1]]);
        anchored.anchors = vec!["cell:0,0".into(), "cell:5,0".into()];
        let mut m = map(vec![anchored.clone(), stroke("path", &[[1, 9], [11, 9]])]);
        let l = layer(&m, &c, "path").unwrap().unwrap();
        let scopes: Vec<usize> = l.whole.globals.iter().filter_map(|g| if let Global::Connected { scope, .. } = g { Some(scope.len()) } else { None }).collect();
        assert_eq!(scopes, [6], "only the anchored stroke's cells");
        m.modules = lay(&m, &c).unwrap().modules;
        mated(&m, &c, &m.modules);
        assert_eq!(m.modules.iter().filter(|p| p.module.starts_with("path_")).count(), 12);
        // the other path edited: its window re-solves with the anchored one beside it
        m.strokes.iter_mut().find(|s| s.anchors.is_empty()).unwrap().points[1] = [15, 9];
        m.strokes.sort();
        let after = relay(&m, &c, "path", &[(5, 4), (6, 4), (7, 4)]).unwrap().modules;
        mated(&m, &c, &after);
        // two anchored paths apart: one constraint each, and both lay
        let mut other = stroke("path", &[[1, 9], [11, 9]]);
        other.anchors = vec!["cell:0,4".into(), "cell:5,4".into()];
        let m = map(vec![anchored, other]);
        let l = layer(&m, &c, "path").unwrap().unwrap();
        assert_eq!(l.whole.globals.iter().filter(|g| matches!(g, Global::Connected { .. })).count(), 2);
        mated(&m, &c, &lay(&m, &c).unwrap().modules);
    }

    /// A piece put by hand stays, its mark too, through every re-roll and relay round it
    /// (D-4), while the pieces beside it are laid again.
    #[test]
    fn a_piece_put_by_hand_stays_through_relays_and_rerolls() {
        let c = content();
        let mut m = map(vec![stroke("fence", &[[1, 1], [41, 1]])]);
        m.modules = lay(&m, &c).unwrap().modules;
        let i = m.modules.iter().position(|p| p.at == [10, 0]).unwrap();
        m.modules[i].by_hand = true;
        let kept = m.modules[i].clone();
        let cells: Vec<Cell> = (6..15).map(|x| (x, 0)).collect();
        let salt = m.strokes[0].seed_salt;
        let mut moved = 0;
        for k in 0..30 {
            let r = reroll(&m, &c, "fence", &cells).unwrap();
            assert!(r.modules.contains(&kept), "re-roll {k}: the piece put by hand moved or lost its mark");
            m.strokes = r.strokes;
            mated(&m, &c, &r.modules);
            moved += (!r.same) as u32;
            m.modules = r.modules;
            let again = relay(&m, &c, "fence", &[(9, 0), (11, 0)]).unwrap().modules;
            assert!(again.contains(&kept), "relay {k}");
        }
        assert_eq!(m.strokes[0].seed_salt, salt + 30, "one salt more a re-roll");
        assert!(moved > 5, "the pieces round it are laid again: {moved}");
        // whole strokes laid again from scratch (`lay`) keep no mark: that is a first bake
        assert!(lay(&m, &c).unwrap().modules.iter().all(|p| !p.by_hand));
    }

    /// A fence kit with no post can't keep a long fence's rule: the report names the rule and
    /// the cells in plain words, and the map's pieces are left as they were.
    #[test]
    fn a_fence_kit_with_no_post_says_which_rule() {
        let full = content();
        let mut no_post = full.clone();
        no_post.modules.remove("fence_post");
        let mut m = map(vec![stroke("fence", &[[1, 1], [21, 1]])]);
        m.modules = lay(&m, &full).unwrap().modules;
        let before = m.clone();
        for r in [lay(&m, &no_post).unwrap_err(), relay(&m, &no_post, "fence", &[(5, 0)]).unwrap_err()] {
            let Report::Unsolved { report, cells, .. } = &r else { panic!("{r:?}") };
            assert!(report.constraint.as_deref().is_some_and(|c| c.contains("no more than 3") && c.contains("in a row")), "{report:?}");
            assert!(!report.rerolls());
            assert_eq!(report.cells.len(), cells.len());
            let text = r.to_string();
            assert!(text.contains("fence") && text.contains("the previous ones stay"), "{text}");
            for bad in ["{", "Some(", "Conflict", "?"] {
                assert!(!text.contains(bad), "{bad} in {text}");
            }
        }
        assert_eq!(content::to_text(&m.to_record()), content::to_text(&before.to_record()));
    }

    /// `unfit` is read off the map: a cell whose piece went is listed, and a relay with no edit
    /// lays it.
    #[test]
    fn unfit_lists_cells_with_no_fitting_piece() {
        let c = content();
        let mut m = map(vec![stroke("fence", &[[1, 1], [21, 1]])]);
        m.modules = lay(&m, &c).unwrap().modules;
        assert_eq!(unfit(&m, &c, "fence").unwrap(), vec![]);
        m.modules.retain(|p| p.at != [4, 0]);
        // and a piece with the wrong sides open
        let end = m.modules.iter().position(|p| p.at == [7, 0]).unwrap();
        m.modules[end].module = "fence_end".into();
        assert_eq!(unfit(&m, &c, "fence").unwrap(), vec![(4, 0), (7, 0)]);
        m.modules = relay(&m, &c, "fence", &[(7, 0)]).unwrap().modules;
        assert_eq!(unfit(&m, &c, "fence").unwrap(), vec![]);
        mated(&m, &c, &m.modules);
    }
}
