//! Everything a search changes, in one `Vec<u64>` with one undo trail: the domains' words,
//! each node's size, weight sum `S` and `T = sum of w * L(w)`, then the propagators' slots.
//! Undoing the trail puts back all of it, the propagators' counters with the domains.

use std::collections::VecDeque;

use super::bits::{self, Ones};
use super::{Fail, Node, Problem};

pub(super) struct Store {
    pub(super) data: Vec<u64>,
    trail: Vec<(u32, u64)>,
}

impl Store {
    pub(super) fn new(data: Vec<u64>) -> Store {
        Store { data, trail: vec![] }
    }

    pub(super) fn get(&self, i: usize) -> u64 {
        self.data[i]
    }

    /// The one way to change the store during a search: the old value goes on the trail.
    pub(super) fn set(&mut self, i: usize, v: u64) {
        let old = self.data[i];
        if old != v {
            self.trail.push((i as u32, old));
            self.data[i] = v;
        }
    }

    pub(super) fn mark(&self) -> usize {
        self.trail.len()
    }

    /// Puts back everything past `mark`; `undone` hears each index restored.
    fn undo_with(&mut self, mark: usize, mut undone: impl FnMut(usize)) {
        while self.trail.len() > mark {
            let (i, old) = self.trail.pop().unwrap();
            self.data[i as usize] = old;
            undone(i as usize);
        }
    }

    /// `len` more values, all 0, before the search (not on the trail); where they start.
    pub(super) fn alloc(&mut self, len: usize) -> usize {
        self.data.resize(self.data.len() + len, 0);
        self.data.len() - len
    }
}

/// Why the search must back up: the node that emptied, the propagator that failed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Cause {
    pub(super) node: Option<Node>,
    pub(super) constraint: Option<usize>,
}

/// The store and the work it is waiting on: nodes to revise, propagators to wake, a failure.
pub(super) struct Core {
    pub(super) store: Store,
    pub(super) n: usize,
    pub(super) w: usize,
    pub(super) queue: VecDeque<Node>,
    in_queue: Vec<bool>,
    /// node -> the propagators watching it, ascending (CSR)
    watch_start: Vec<u32>,
    watch: Vec<u32>,
    /// per propagator, the watched nodes changed since it last ran (unsorted, repeats)
    pub(super) pending: Vec<Vec<Node>>,
    /// a failure waiting for the next backtrack step
    pub(super) failed: Option<Cause>,
    /// the first node emptied since this was last cleared (even if a propagator let it pass)
    pub(super) emptied: Option<Node>,
    /// nodes whose size, `S` or `T` changed since the solver last looked (for its pick queue)
    pub(super) dirty: Vec<Node>,
    is_dirty: Vec<bool>,
}

impl Core {
    /// Every domain full, nothing queued; `watches` is each propagator's watched nodes.
    pub(super) fn new(p: &Problem) -> Core {
        let (n, m) = (p.graph.nodes() as usize, p.compat.variants());
        let w = bits::words(m);
        let full = bits::full(m);
        let s: u64 = p.weights.iter().map(|&w| w as u64).sum();
        let t: u64 = p.wl.iter().sum();
        let mut data = Vec::with_capacity(n * (w + 3));
        for _ in 0..n {
            data.extend_from_slice(&full);
        }
        data.extend(std::iter::repeat_n(m as u64, n));
        data.extend(std::iter::repeat_n(s, n));
        data.extend(std::iter::repeat_n(t, n));
        Core { store: Store::new(data), n, w, queue: VecDeque::new(), in_queue: vec![false; n], watch_start: vec![0; n + 1], watch: vec![], pending: vec![], failed: None, emptied: None, dirty: vec![], is_dirty: vec![false; n] }
    }

    /// The one way to undo during a search: the store goes back to `mark`, and every node
    /// whose size changed back is noted dirty (a change to its domain always changes its size).
    pub(super) fn undo_to(&mut self, mark: usize) {
        let (sizes, n) = (self.n * self.w, self.n);
        let (dirty, is_dirty) = (&mut self.dirty, &mut self.is_dirty);
        self.store.undo_with(mark, |i| {
            if (sizes..sizes + n).contains(&i) {
                let x = i - sizes;
                if !is_dirty[x] {
                    is_dirty[x] = true;
                    dirty.push(x as Node);
                }
            }
        });
    }

    fn note(&mut self, node: Node) {
        if !self.is_dirty[node as usize] {
            self.is_dirty[node as usize] = true;
            self.dirty.push(node);
        }
    }

    /// The dirty nodes, handed over in `into` (emptied first) and forgotten.
    pub(super) fn take_dirty(&mut self, into: &mut Vec<Node>) {
        for &x in &self.dirty {
            self.is_dirty[x as usize] = false;
        }
        into.clear();
        std::mem::swap(&mut self.dirty, into);
    }

    /// Learns who watches what (each list sorted and unique).
    pub(super) fn watchers(&mut self, lists: &[&[Node]]) {
        let mut pairs: Vec<(Node, u32)> = lists.iter().enumerate().flat_map(|(p, l)| l.iter().map(move |&x| (x, p as u32))).collect();
        pairs.sort();
        self.watch_start = vec![0; self.n + 1];
        for &(x, _) in &pairs {
            self.watch_start[x as usize + 1] += 1;
        }
        for i in 0..self.n {
            self.watch_start[i + 1] += self.watch_start[i];
        }
        self.watch = pairs.iter().map(|&(_, p)| p).collect();
        self.pending = vec![vec![]; lists.len()];
    }

    pub(super) fn domain(&self, node: Node) -> &[u64] {
        &self.store.data[node as usize * self.w..(node as usize + 1) * self.w]
    }

    pub(super) fn size(&self, node: Node) -> u64 {
        self.store.get(self.n * self.w + node as usize)
    }

    /// The node's weight sum `S` and `T`.
    pub(super) fn sums(&self, node: Node) -> (u64, u64) {
        let at = self.n * self.w + node as usize;
        (self.store.get(at + self.n), self.store.get(at + 2 * self.n))
    }

    /// Takes from a node's domain the variants in `mask` (`keep`: the ones not in it), on the
    /// trail, keeping size, `S` and `T`. A change queues the node and wakes its watchers; an
    /// emptied domain is `Err` (and noted in `emptied`). `Ok(true)` when something went.
    pub(super) fn cut(&mut self, p: &Problem, node: Node, mask: &[u64], keep: bool) -> Result<bool, Fail> {
        let base = node as usize * self.w;
        let size_at = self.n * self.w + node as usize;
        let (mut size, (mut s, mut t)) = (self.size(node), self.sums(node));
        let mut changed = false;
        for (i, &mw) in mask.iter().enumerate().take(self.w) {
            let old = self.store.get(base + i);
            let gone = old & if keep { !mw } else { mw };
            if gone == 0 {
                continue;
            }
            for k in Ones(gone) {
                let v = i * 64 + k as usize;
                size -= 1;
                s -= p.weights[v] as u64;
                t -= p.wl[v];
            }
            self.store.set(base + i, old & !gone);
            changed = true;
        }
        if !changed {
            return Ok(false);
        }
        self.store.set(size_at, size);
        self.store.set(size_at + self.n, s);
        self.store.set(size_at + 2 * self.n, t);
        if size == 0 {
            self.emptied.get_or_insert(node);
            return Err(Fail { node: Some(node) });
        }
        if size > 1 {
            self.note(node);
        }
        self.touch(node);
        Ok(true)
    }

    /// Queues a node and wakes the propagators watching it.
    pub(super) fn touch(&mut self, node: Node) {
        self.push(node);
        for i in self.watch_start[node as usize]..self.watch_start[node as usize + 1] {
            self.pending[self.watch[i as usize] as usize].push(node);
        }
    }

    /// Queues a node without waking anyone (the root step wakes them all itself).
    pub(super) fn push(&mut self, node: Node) {
        if !self.in_queue[node as usize] {
            self.in_queue[node as usize] = true;
            self.queue.push_back(node);
        }
    }

    pub(super) fn pop(&mut self) -> Option<Node> {
        let a = self.queue.pop_front()?;
        self.in_queue[a as usize] = false;
        Some(a)
    }

    /// Drops all waiting work (on a failure, an undo, a restart).
    pub(super) fn clear_work(&mut self) {
        while self.pop().is_some() {}
        for l in &mut self.pending {
            l.clear();
        }
        self.emptied = None;
    }

    /// Notes a failure: the work waiting is moot.
    pub(super) fn fail(&mut self, cause: Cause) {
        self.clear_work();
        self.failed.get_or_insert(cause);
    }
}
