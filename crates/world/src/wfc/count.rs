//! Count: how many of a set of nodes take a variant of a set, held between a least and a
//! most (`offset` more counted outside, from a window's summary).

use super::bits;
use super::propagator::{Fail, InitCtx, Propagator, Slot, State};
use super::{Node, Variant};

/// A node's class: its domain inside the set, outside it, or both ways.
const OUT: u64 = 0;
const IN: u64 = 1;
const MAYBE: u64 = 2;

/// `min <= offset + #{node : its variant is in set} <= max`. Its slots: the nodes IN, the
/// nodes MAYBE, then each node's class; only the nodes changed are looked at again.
pub struct Count {
    nodes: Vec<Node>,
    set: Vec<u64>,
    min: u32,
    max: u32,
    offset: u32,
    slot: Option<Slot>,
}

impl Count {
    /// Over these nodes (sorted, repeats dropped), the variants of `set` counted.
    pub fn new(mut nodes: Vec<Node>, set: &[Variant], min: u32, max: u32) -> Count {
        nodes.sort_unstable();
        nodes.dedup();
        let words = set.iter().map(|&v| v as usize / 64 + 1).max().unwrap_or(1);
        let mut mask = vec![0; words];
        for &v in set {
            bits::insert(&mut mask, v);
        }
        Count { nodes, set: mask, min, max, offset: 0, slot: None }
    }

    /// Counted already outside the nodes (a re-solve window's summary).
    pub fn offset(mut self, offset: u32) -> Count {
        self.offset = offset;
        self
    }

    fn class(&self, domain: &[u64]) -> u64 {
        if bits::is_subset(domain, &self.set) {
            IN
        } else if bits::intersects(domain, &self.set) {
            MAYBE
        } else {
            OUT
        }
    }
}

impl Propagator for Count {
    fn watches(&self) -> &[Node] {
        &self.nodes
    }

    fn init(&mut self, ctx: &mut InitCtx) -> Result<(), Fail> {
        // the set as the solver's words: variants past the tables never occur
        let words = bits::words(ctx.compat().variants());
        self.set.resize(words, 0);
        let full = bits::full(ctx.compat().variants());
        for (s, f) in self.set.iter_mut().zip(&full) {
            *s &= f;
        }
        let slot = ctx.alloc(2 + self.nodes.len() as u32);
        let class = self.class(&full);
        let k = self.nodes.len() as u64;
        ctx.put(slot, 0, if class == IN { k } else { 0 });
        ctx.put(slot, 1, if class == MAYBE { k } else { 0 });
        for i in 0..self.nodes.len() as u32 {
            ctx.put(slot, 2 + i, class);
        }
        self.slot = Some(slot);
        // never reachable whatever the domains
        if self.offset > self.max || (self.offset as u64 + k) < self.min as u64 {
            return Err(Fail { node: None });
        }
        Ok(())
    }

    fn propagate(&self, st: &mut State, changed: &[Node]) -> Result<(), Fail> {
        let slot = self.slot.unwrap();
        let (mut n_in, mut n_maybe) = (st.get(slot, 0), st.get(slot, 1));
        for &x in changed {
            let Ok(i) = self.nodes.binary_search(&x) else { continue };
            let (old, new) = (st.get(slot, 2 + i as u32), self.class(st.domain(x)));
            if old != new {
                n_in = n_in + (new == IN) as u64 - (old == IN) as u64;
                n_maybe = n_maybe + (new == MAYBE) as u64 - (old == MAYBE) as u64;
                st.set(slot, 2 + i as u32, new);
            }
        }
        st.set(slot, 0, n_in);
        st.set(slot, 1, n_maybe);
        let (least, most) = (self.offset as u64 + n_in, self.offset as u64 + n_in + n_maybe);
        if least > self.max as u64 || most < self.min as u64 {
            return Err(Fail { node: None });
        }
        if n_maybe == 0 || (least < self.max as u64 && most > self.min as u64) {
            return Ok(());
        }
        // at the most already: the others stay out; at the least only with all: they go in
        let full = least == self.max as u64;
        for (i, &x) in self.nodes.iter().enumerate() {
            if st.get(slot, 2 + i as u32) != MAYBE {
                continue;
            }
            if full {
                st.remove_set(x, &self.set)?;
            } else {
                st.restrict(x, &self.set)?;
            }
        }
        Ok(())
    }

    fn holds(&self, a: &[Variant]) -> bool {
        let n = self.offset as u64 + self.nodes.iter().filter(|&&x| bits::contains(&self.set, a[x as usize])).count() as u64;
        self.min as u64 <= n && n <= self.max as u64
    }
}
