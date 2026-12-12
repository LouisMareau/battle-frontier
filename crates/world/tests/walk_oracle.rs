//! The walkability oracle: `WorldMap::unreached_floors` against the solver's own connectivity
//! (`wfc::Connected`, the rule a kit's walkable pieces are held to), over every committed map
//! and over random maps of blocks (blocks roof floors no one can get under). The map's floors
//! are a graph, a step (`step_on`) its edges, with one node for the sky joined to every floor
//! under it. Then:
//! - the floors `unreached_floors` leaves out are one piece with the sky by `Connected`;
//! - an unreached floor joins that piece only by a step one way (from it, never back to it),
//!   which a walk from the sky can't take, so the two agree on what a walk reaches.

use std::collections::BTreeMap;

use content::{Content, Level};
use world::wfc::{Connected, Graph, Node, Propagator, Sockets};
use world::WorldMap;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The oracle on one map: what's wrong, said.
fn agrees(m: &WorldMap, content: &Content, name: &str) -> Vec<String> {
    let blocked = m.blocked(content);
    let mut floors: Vec<(i32, i32, Level)> = vec![];
    let mut sky: Vec<usize> = vec![];
    for z in 0..m.height as i32 {
        for x in 0..m.width as i32 {
            if blocked[m.index(x, z).unwrap()] {
                continue;
            }
            for f in m.footings(x, z).filter(|f| f.walkable()) {
                if f.room.is_none() {
                    sky.push(floors.len());
                }
                floors.push((x, z, f.level));
            }
        }
    }
    let index: BTreeMap<(i32, i32, Level), usize> = floors.iter().enumerate().map(|(i, &f)| (f, i)).collect();
    // node 0 the sky, floor i node i + 1; one direction, its own opposite (a step either way)
    let mut g = Graph::builder(floors.len() as u32 + 1, 1);
    let mut one_way_from: Vec<Vec<usize>> = vec![vec![]; floors.len()];
    let mut steps = std::collections::BTreeSet::new();
    for (i, &(x, z, l)) in floors.iter().enumerate() {
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(&j) = m.step_on(&blocked, (x, z), l, (x + dx, z + dz)).and_then(|g| index.get(&(x + dx, z + dz, g))) {
                steps.insert((i, j));
            }
        }
    }
    for &(i, j) in &steps {
        g.edge(i as Node + 1, j as Node + 1, 0);
        g.edge(j as Node + 1, i as Node + 1, 0);
        if !steps.contains(&(j, i)) {
            one_way_from[i].push(j);
        }
    }
    for &s in &sky {
        g.edge(0, s as Node + 1, 0);
        g.edge(s as Node + 1, 0, 0);
    }
    let graph = g.build().unwrap();
    let mut sockets = Sockets::new(vec![0]);
    sockets.open(0, &[0]);
    let all: Vec<Node> = (0..graph.nodes()).collect();
    let rule = Connected::new(&graph, all, &[0], sockets).anchors(&[0]);
    let unreached = m.unreached_floors(&blocked);
    let mut out = vec![];
    // the reached floors (variant 0, walkable) and the sky: one piece
    let mut a: Vec<u32> = std::iter::once(0).chain(floors.iter().map(|f| u32::from(unreached.contains(f)))).collect();
    if !rule.holds(&a) {
        out.push(format!("{name}: the floors a walk reaches aren't one piece with the sky"));
    }
    let reached = |j: usize| !unreached.contains(&floors[j]);
    for f in &unreached {
        let Some(&i) = index.get(f) else {
            out.push(format!("{name}: unreached {f:?} isn't a walkable floor"));
            continue;
        };
        a[i + 1] = 0;
        let joins = rule.holds(&a);
        a[i + 1] = 1;
        // joining is fine only through a one-way step from it (or from floors only it reaches)
        if joins && !one_way_from[i].iter().any(|&j| reached(j)) {
            out.push(format!("{name}: unreached {f:?} joins the reached floors both ways"));
        }
    }
    out
}

#[test]
fn unreached_floors_agree_with_the_solvers_connectivity_on_every_committed_map() {
    let content = content::disk::load(&root());
    let ids: Vec<String> = content.maps.iter().map(|m| m.id.clone()).collect();
    assert!(ids.len() >= 5, "{ids:?}");
    let mut wrong = vec![];
    for id in &ids {
        let m = world::load_map(&root(), &content, id).unwrap();
        wrong.extend(agrees(&m, &content, id));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Random blocks on random ground: roofed floors, some walled in. The oracle agrees on each,
/// and it isn't vacuous: some maps have unreached floors.
#[test]
fn unreached_floors_agree_with_the_solvers_connectivity_on_random_blocks() {
    let content = Content::default();
    let mut dice = world::wfc::Dice::new(0x0a11_ab1e);
    let (mut wrong, mut walled) = (vec![], 0);
    for k in 0..60 {
        let (w, d) = (6 + dice.below(8) as usize, 6 + dice.below(8) as usize);
        let mut m = WorldMap::new("walk", "Walk", w, d, "grass");
        for l in m.level.iter_mut() {
            *l = dice.below(2) as _;
        }
        for z in 0..d as i32 {
            for x in 0..w as i32 {
                for s in 0..4 {
                    if dice.below(3) == 0 {
                        m.blocks.push(content::Block { at: [x, z], slab: s, style: String::new() });
                    }
                }
            }
        }
        m.blocks.sort_by_key(content::Block::key);
        walled += usize::from(!m.unreached_floors(&m.blocked(&content)).is_empty());
        wrong.extend(agrees(&m, &content, &format!("random map {k}")));
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(walled > 5, "maps with unreached floors: {walled}");
}
