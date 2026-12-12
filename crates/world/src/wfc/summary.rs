//! Window summaries: what a local re-solve needs of the rest of a solution, frozen. A window
//! is the nodes solved again (inside) and its ring (the nodes outside them that share an
//! edge with them, either way), which the window problem keeps pinned to the solution; the
//! rest is outside and is seen only through a summary:
//! - Count: the outside nodes counted (`Window::count_outside`, then `Count::offset`);
//! - MaxRun: the runs reaching the window's stretch of the chain (`Window::run`, then
//!   `MaxRun::ends`);
//! - Connected: which ring nodes are joined out there and how many walkable pieces touch no
//!   ring node (`Connected::summary`, then `Connected::outside`).
//!
//! The promise (tested against the brute-force oracle): for a whole problem, one of its
//! solutions `s` and a window, the window problem (its nodes, the edges between them, the
//! tables, the pins on them, the ring pinned to `s`, the constraints with their summaries)
//! accepts exactly the window assignments that, put into `s`, solve the whole problem.

use super::graph::Graph;
use super::{Node, Variant};

/// Connectivity outside a window, in the window problem's nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// ring nodes joined outside (a chain per piece)
    pub links: Vec<(Node, Node)>,
    /// walkable pieces outside touching no ring node
    pub extra: u32,
}

/// A chain's part in a window: a line with what continues at its ends, or the whole ring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPart {
    /// in the window problem's nodes
    pub chain: Vec<Node>,
    pub head: u32,
    pub tail: u32,
    pub ring: bool,
}

const NONE: u32 = u32::MAX;

/// The nodes solved again and their ring; the window problem numbers them in ascending order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    nodes: Vec<Node>,
    local: Vec<u32>,
    inside: Vec<bool>,
}

impl Window {
    /// The window of these nodes of `graph` (others past its nodes left out).
    pub fn new(graph: &Graph, inside: &[Node]) -> Window {
        let n = graph.nodes() as usize;
        let mut is_in = vec![false; n];
        for &x in inside.iter().filter(|&&x| (x as usize) < n) {
            is_in[x as usize] = true;
        }
        let mut keep = is_in.clone();
        for a in 0..n {
            for e in graph.out(a as Node) {
                if is_in[a] || is_in[e.to as usize] {
                    (keep[a], keep[e.to as usize]) = (true, true);
                }
            }
        }
        let nodes: Vec<Node> = (0..n as Node).filter(|&x| keep[x as usize]).collect();
        let mut local = vec![NONE; n];
        for (i, &x) in nodes.iter().enumerate() {
            local[x as usize] = i as u32;
        }
        Window { nodes, local, inside: is_in }
    }

    /// The window problem's nodes (inside and ring), ascending: node `i` there is `nodes()[i]`.
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn inside(&self, x: Node) -> bool {
        self.inside.get(x as usize).copied().unwrap_or(false)
    }

    /// The node's number in the window problem, if it is in it.
    pub fn local(&self, x: Node) -> Option<Node> {
        self.local.get(x as usize).copied().filter(|&l| l != NONE)
    }

    /// The ring: nodes of the window problem not solved again.
    pub fn ring(&self) -> Vec<Node> {
        self.nodes.iter().copied().filter(|&x| !self.inside(x)).collect()
    }

    /// The window problem's graph: the edges between its nodes, renumbered.
    pub fn graph(&self, full: &Graph) -> Graph {
        let mut g = Graph::builder(self.nodes.len() as u32, full.dirs());
        for (i, &a) in self.nodes.iter().enumerate() {
            for e in full.out(a) {
                if let Some(b) = self.local(e.to) {
                    g.edge(i as Node, b, e.dir);
                }
            }
        }
        g.build().expect("the full graph's edges fit")
    }

    /// The ring pinned to the solution `a` (of every node), in the window problem's nodes.
    pub fn ring_pins(&self, a: &[Variant]) -> Vec<(Node, Variant)> {
        self.ring().into_iter().map(|x| (self.local(x).unwrap(), a[x as usize])).collect()
    }

    /// These nodes as the window problem's (those outside it left out).
    pub fn locals(&self, nodes: &[Node]) -> Vec<Node> {
        nodes.iter().filter_map(|&x| self.local(x)).collect()
    }

    /// How many of these nodes (repeats once) lie outside with a variant of `set` in `a`.
    pub fn count_outside(&self, nodes: &[Node], set: &[Variant], a: &[Variant]) -> u32 {
        let mut nodes = nodes.to_vec();
        nodes.sort_unstable();
        nodes.dedup();
        nodes.iter().filter(|&&x| self.local(x).is_none() && set.contains(&a[x as usize])).count() as u32
    }

    /// A MaxRun's chain (with its `head`, `tail` or `ring`) as the window problem sees it, the
    /// outside places standing as in `a`. `None` when its window places are not one stretch
    /// (one arc of a ring), or a ring's outside is all in the set: the runs would join two
    /// ends of the window, which no summary can freeze.
    pub fn run(&self, chain: &[Node], set: &[Variant], head: u32, tail: u32, ring: bool, a: &[Variant]) -> Option<RunPart> {
        let n = chain.len();
        let here: Vec<bool> = chain.iter().map(|&x| self.local(x).is_some()).collect();
        let is_in = |i: usize| set.contains(&a[chain[i] as usize]);
        let part = |pos: &[usize], head, tail, ring| RunPart { chain: pos.iter().map(|&i| self.local(chain[i]).unwrap()).collect(), head, tail, ring };
        if here.iter().all(|&h| h) {
            let (head, tail) = if ring { (0, 0) } else { (head, tail) };
            return Some(part(&(0..n).collect::<Vec<_>>(), head, tail, ring));
        }
        if !here.iter().any(|&h| h) {
            return Some(part(&[], 0, 0, false));
        }
        if ring {
            // from the start of the arc round the ring: the arc, then the outside
            let start = (0..n).find(|&i| here[i] && !here[(i + n - 1) % n]).unwrap();
            let order: Vec<usize> = (0..n).map(|k| (start + k) % n).collect();
            let arc = order.iter().take_while(|&&i| here[i]).count();
            let out = &order[arc..];
            if out.iter().any(|&i| here[i]) || out.iter().all(|&i| is_in(i)) {
                return None;
            }
            let head = out.iter().rev().take_while(|&&i| is_in(i)).count() as u32;
            let tail = out.iter().take_while(|&&i| is_in(i)).count() as u32;
            return Some(part(&order[..arc], head, tail, false));
        }
        let first = here.iter().position(|&h| h).unwrap();
        let end = n - here.iter().rev().position(|&h| h).unwrap();
        if here[first..end].iter().any(|&h| !h) {
            return None;
        }
        let before = (0..first).rev().take_while(|&i| is_in(i)).count();
        let after = (end..n).take_while(|&i| is_in(i)).count();
        let head = before as u32 + if before == first { head } else { 0 };
        let tail = after as u32 + if end + after == n { tail } else { 0 };
        Some(part(&(first..end).collect::<Vec<_>>(), head, tail, false))
    }
}
