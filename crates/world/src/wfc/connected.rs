//! Connected: the walkable nodes of a scope make one piece. A node is walkable when its
//! variant is a member; two walkable nodes along an edge are joined when the edge's
//! walkability sockets meet: the first is open on the edge's direction, the second on the
//! opposite one. Which steps are legal at all (heights, levels) stays in the tables.
//!
//! Two phases. While searching (`propagate`), over the edges some variants left could still
//! walk: walkable-for-sure nodes (and anchors) in two pieces fail, and once one exists, a
//! node that cannot reach it is made unwalkable. On a full assignment (`check_final`, the
//! default: `holds`) the exact count of pieces; a failure there bans the last decision like
//! any other.

use super::bits;
use super::graph::Graph;
use super::propagator::{Fail, InitCtx, Propagator, State};
use super::summary::{Summary, Window};
use super::{Dir, Node, Variant};

/// Directions past this are never open.
const DIRS: u8 = 32;

/// Walkability sockets: per variant, the directions it is open on; per direction, the one
/// facing it (`opp[d]`). Directions 32 and up are never open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sockets {
    open: Vec<u32>,
    opp: Vec<Dir>,
}

impl Sockets {
    /// Nothing open yet.
    pub fn new(opp: Vec<Dir>) -> Sockets {
        Sockets { open: vec![], opp }
    }

    /// The variant is open on these directions too.
    pub fn open(&mut self, v: Variant, dirs: &[Dir]) -> &mut Self {
        if self.open.len() <= v as usize {
            self.open.resize(v as usize + 1, 0);
        }
        for &d in dirs.iter().filter(|&&d| d < DIRS) {
            self.open[v as usize] |= 1 << d;
        }
        self
    }

    pub fn opens(&self, v: Variant, d: Dir) -> bool {
        d < DIRS && self.open.get(v as usize).is_some_and(|o| (o >> d) & 1 == 1)
    }

    pub fn opposite(&self, d: Dir) -> Option<Dir> {
        self.opp.get(d as usize).copied()
    }

    /// A step from `a` to `b` through `d`: `a` open on `d`, `b` on its opposite.
    pub fn meet(&self, a: Variant, b: Variant, d: Dir) -> bool {
        self.opens(a, d) && self.opposite(d).is_some_and(|o| self.opens(b, o))
    }
}

/// The walkable nodes of `scope` (and the summary's pieces outside a window) are one piece
/// at most, and every anchor is walkable. Keeps nothing in the store: each call works from
/// the domains.
pub struct Connected {
    /// sorted, unique
    scope: Vec<Node>,
    member: Vec<u64>,
    sockets: Sockets,
    /// the graph's edges within the scope, as scope indexes (from, to, dir); no self-loops
    edges: Vec<(u32, u32, Dir)>,
    /// scope indexes
    anchors: Vec<u32>,
    /// scope indexes joined outside a window
    links: Vec<(u32, u32)>,
    /// walkable pieces outside a window touching none of its nodes
    extra: u32,
    /// per direction: the member variants open on it (from `init`)
    opens: Vec<Vec<u64>>,
}

impl Connected {
    /// Over these nodes of `graph` (sorted, repeats dropped), the `member` variants walkable.
    pub fn new(graph: &Graph, mut scope: Vec<Node>, member: &[Variant], sockets: Sockets) -> Connected {
        scope.sort_unstable();
        scope.dedup();
        let mut edges = vec![];
        for (i, &a) in scope.iter().enumerate().filter(|(_, &a)| a < graph.nodes()) {
            for e in graph.out(a).iter().filter(|e| e.to != a) {
                if let Ok(j) = scope.binary_search(&e.to) {
                    edges.push((i as u32, j as u32, e.dir));
                }
            }
        }
        let words = member.iter().map(|&v| v as usize / 64 + 1).max().unwrap_or(1);
        let mut mask = vec![0; words];
        for &v in member {
            bits::insert(&mut mask, v);
        }
        Connected { scope, member: mask, sockets, edges, anchors: vec![], links: vec![], extra: 0, opens: vec![] }
    }

    /// Nodes that must be walkable (those outside the scope are left out).
    pub fn anchors(mut self, anchors: &[Node]) -> Connected {
        self.anchors = anchors.iter().filter_map(|x| self.at(*x)).collect();
        self.anchors.sort_unstable();
        self.anchors.dedup();
        self
    }

    /// What lies outside a re-solve window (from `summary` of the whole constraint, in the
    /// window problem's nodes): links between scope nodes, pieces touching none.
    pub fn outside(mut self, summary: &Summary) -> Connected {
        self.links = summary.links.iter().filter_map(|&(a, b)| Some((self.at(a)?, self.at(b)?))).collect();
        self.extra = summary.extra;
        self
    }

    /// The summary of this whole constraint outside a window, the assignment `a` (of every
    /// node) standing outside: which ring nodes are joined out there (a chain of links per
    /// piece, in the window's nodes), and how many pieces out there touch no ring node.
    /// Anchors outside the window are taken as met by `a`.
    pub fn summary(&self, w: &Window, a: &[Variant]) -> Summary {
        assert!(self.links.is_empty() && self.extra == 0, "a window's constraint is summarised again");
        let k = self.scope.len();
        let out: Vec<bool> = self.scope.iter().map(|&x| !w.inside(x) && self.walkable(a[x as usize])).collect();
        let mut dsu = Dsu::new(k);
        for &(i, j, d) in &self.edges {
            let (x, y) = (self.scope[i as usize], self.scope[j as usize]);
            if out[i as usize] && out[j as usize] && self.sockets.meet(a[x as usize], a[y as usize], d) {
                dsu.join(i, j);
            }
        }
        // each piece's ring nodes chained in order; a piece with none is extra
        let mut last: Vec<Option<Node>> = vec![None; k];
        let mut links = vec![];
        for i in (0..k).filter(|&i| out[i]) {
            let r = dsu.find(i as u32) as usize;
            if let Some(l) = w.local(self.scope[i]) {
                if let Some(prev) = last[r] {
                    links.push((prev, l));
                }
                last[r] = Some(l);
            }
        }
        let extra = (0..k).filter(|&i| out[i] && dsu.find(i as u32) == i as u32 && last[i].is_none()).count() as u32;
        Summary { links, extra }
    }

    fn at(&self, x: Node) -> Option<u32> {
        self.scope.binary_search(&x).ok().map(|i| i as u32)
    }

    fn walkable(&self, v: Variant) -> bool {
        bits::contains(&self.member, v)
    }

    /// Whether some variants left could walk the edge `(i, j, d)`.
    fn possible(&self, st: &State, i: u32, j: u32, d: Dir) -> bool {
        let Some(o) = self.sockets.opposite(d).filter(|&o| o < DIRS && d < DIRS) else { return false };
        bits::intersects(st.domain(self.scope[i as usize]), &self.opens[d as usize]) && bits::intersects(st.domain(self.scope[j as usize]), &self.opens[o as usize])
    }
}

impl Propagator for Connected {
    fn watches(&self) -> &[Node] {
        &self.scope
    }

    fn init(&mut self, ctx: &mut InitCtx) -> Result<(), Fail> {
        let full = bits::full(ctx.compat().variants());
        self.member.resize(full.len(), 0);
        for (s, f) in self.member.iter_mut().zip(&full) {
            *s &= f;
        }
        let member = &self.member;
        self.opens = (0..DIRS).map(|d| bits::ones(member).filter(|&v| self.sockets.opens(v, d)).fold(vec![0; full.len()], |mut o, v| { bits::insert(&mut o, v); o })).collect();
        // two pieces out there already
        if self.extra > 1 {
            return Err(Fail { node: None });
        }
        Ok(())
    }

    fn propagate(&self, st: &mut State, _changed: &[Node]) -> Result<(), Fail> {
        for &i in &self.anchors {
            st.restrict(self.scope[i as usize], &self.member)?;
        }
        let k = self.scope.len();
        let (mut maybe, mut sure) = (vec![false; k], vec![false; k]);
        for (i, &x) in self.scope.iter().enumerate() {
            let d = st.domain(x);
            maybe[i] = bits::intersects(d, &self.member);
            sure[i] = maybe[i] && bits::is_subset(d, &self.member);
        }
        if self.extra > 0 {
            // a piece out there already: nothing in here may walk
            if let Some(i) = sure.iter().position(|&s| s) {
                return Err(Fail { node: Some(self.scope[i]) });
            }
            for i in (0..k).filter(|&i| maybe[i]) {
                st.remove_set(self.scope[i], &self.member)?;
            }
            return Ok(());
        }
        let Some(first) = sure.iter().position(|&s| s) else { return Ok(()) };
        let mut dsu = Dsu::new(k);
        for &(i, j, d) in &self.edges {
            if maybe[i as usize] && maybe[j as usize] && self.possible(st, i, j, d) {
                dsu.join(i, j);
            }
        }
        for &(i, j) in &self.links {
            if maybe[i as usize] && maybe[j as usize] {
                dsu.join(i, j);
            }
        }
        let root = dsu.find(first as u32);
        if let Some(i) = (0..k).find(|&i| sure[i] && dsu.find(i as u32) != root) {
            return Err(Fail { node: Some(self.scope[i]) });
        }
        for i in (0..k).filter(|&i| maybe[i] && !sure[i]) {
            if dsu.find(i as u32) != root {
                st.remove_set(self.scope[i], &self.member)?;
            }
        }
        Ok(())
    }

    fn holds(&self, a: &[Variant]) -> bool {
        if !self.anchors.iter().all(|&i| self.walkable(a[self.scope[i as usize] as usize])) {
            return false;
        }
        let k = self.scope.len();
        let walks: Vec<bool> = self.scope.iter().map(|&x| self.walkable(a[x as usize])).collect();
        let mut dsu = Dsu::new(k);
        for &(i, j, d) in &self.edges {
            let (x, y) = (self.scope[i as usize], self.scope[j as usize]);
            if walks[i as usize] && walks[j as usize] && self.sockets.meet(a[x as usize], a[y as usize], d) {
                dsu.join(i, j);
            }
        }
        for &(i, j) in &self.links {
            if walks[i as usize] && walks[j as usize] {
                dsu.join(i, j);
            }
        }
        let pieces = (0..k).filter(|&i| walks[i] && dsu.find(i as u32) == i as u32).count() as u64;
        pieces + self.extra as u64 <= 1
    }
}

/// Union-find over `0..n`; a piece's root is its least index.
pub(super) struct Dsu(Vec<u32>);

impl Dsu {
    pub(super) fn new(n: usize) -> Dsu {
        Dsu((0..n as u32).collect())
    }

    pub(super) fn find(&mut self, mut i: u32) -> u32 {
        while self.0[i as usize] != i {
            let up = self.0[self.0[i as usize] as usize];
            self.0[i as usize] = up;
            i = up;
        }
        i
    }

    pub(super) fn join(&mut self, a: u32, b: u32) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a.max(b) as usize] = a.min(b);
        }
    }
}
