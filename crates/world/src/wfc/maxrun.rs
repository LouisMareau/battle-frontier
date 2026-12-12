//! MaxRun: along a chain of nodes (a line, a ring, an edge chain), no run of consecutive
//! nodes whose variants are in a set is longer than a most.

use super::bits;
use super::propagator::{Fail, InitCtx, Propagator, State};
use super::{Node, Variant};

/// No run longer than `max_len` of consecutive chain nodes with a variant in `set`. On a
/// line, a run touching the first node counts `head` more, one touching the last `tail`
/// more (what continues outside a re-solve window); a ring joins its ends instead.
///
/// It keeps nothing in the store: each call looks at every `max_len + 1` consecutive
/// places, the line's ends counted as `head` and `tail` places surely in the set. All of a
/// window's places surely in: a conflict; all but one: that one leaves the set.
pub struct MaxRun {
    chain: Vec<Node>,
    watch: Vec<Node>,
    set: Vec<u64>,
    max_len: u32,
    head: u32,
    tail: u32,
    ring: bool,
}

/// A chain place's class.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    In,
    Out,
    Maybe(Node),
}

impl MaxRun {
    /// Along a line of nodes, in order (a node may come back).
    pub fn line(chain: Vec<Node>, set: &[Variant], max_len: u32) -> MaxRun {
        let mut watch = chain.clone();
        watch.sort_unstable();
        watch.dedup();
        let words = set.iter().map(|&v| v as usize / 64 + 1).max().unwrap_or(1);
        let mut mask = vec![0; words];
        for &v in set {
            bits::insert(&mut mask, v);
        }
        MaxRun { chain, watch, set: mask, max_len, head: 0, tail: 0, ring: false }
    }

    /// Around a ring: the last node is followed by the first.
    pub fn ring(chain: Vec<Node>, set: &[Variant], max_len: u32) -> MaxRun {
        MaxRun { ring: true, ..MaxRun::line(chain, set, max_len) }
    }

    /// The run lengths already in the set just before the line's first node and after its
    /// last (a window's summary); a ring has none.
    pub fn ends(mut self, head: u32, tail: u32) -> MaxRun {
        if !self.ring {
            (self.head, self.tail) = (head, tail);
        }
        self
    }

    /// The places as the windows see them: the head's, the chain's, the tail's.
    fn places(&self, st: &State) -> Vec<Place> {
        let mut out = vec![Place::In; self.head as usize];
        for &x in &self.chain {
            let d = st.domain(x);
            out.push(if bits::is_subset(d, &self.set) {
                Place::In
            } else if bits::intersects(d, &self.set) {
                Place::Maybe(x)
            } else {
                Place::Out
            });
        }
        out.extend(std::iter::repeat_n(Place::In, self.tail as usize));
        out
    }
}

impl Propagator for MaxRun {
    fn watches(&self) -> &[Node] {
        &self.watch
    }

    fn init(&mut self, ctx: &mut InitCtx) -> Result<(), Fail> {
        let full = bits::full(ctx.compat().variants());
        self.set.resize(full.len(), 0);
        for (s, f) in self.set.iter_mut().zip(&full) {
            *s &= f;
        }
        Ok(())
    }

    fn propagate(&self, st: &mut State, _changed: &[Node]) -> Result<(), Fail> {
        let n = self.chain.len();
        let len = self.max_len as usize + 1;
        let places = self.places(st);
        // the windows: on a line, every one holding a chain place; around a ring, every
        // start, when the ring is longer than the most
        let starts: Vec<usize> = if self.ring {
            if len > n { vec![] } else { (0..n).collect() }
        } else if places.len() < len {
            vec![]
        } else {
            let head = self.head as usize;
            (0..=places.len() - len).filter(|&s| s < head + n && s + len > head).collect()
        };
        let mut out = vec![];
        for s in starts {
            let (mut maybe, mut one) = (0, None);
            for k in 0..len {
                match places[(s + k) % places.len()] {
                    Place::Out => {
                        maybe = 2;
                        break;
                    }
                    Place::Maybe(x) => {
                        maybe += 1;
                        one = Some(x);
                    }
                    Place::In => {}
                }
            }
            match (maybe, one) {
                (0, _) => return Err(Fail { node: None }),
                (1, Some(x)) => out.push(x),
                _ => {}
            }
        }
        for x in out {
            st.remove_set(x, &self.set)?;
        }
        Ok(())
    }

    fn holds(&self, a: &[Variant]) -> bool {
        let inside = |x: &Node| bits::contains(&self.set, a[*x as usize]);
        let n = self.chain.len();
        if self.ring {
            // twice round finds the runs over the join; all in, the run is the ring
            return longest(self.chain.iter().chain(&self.chain).map(inside)).min(n as u32) <= self.max_len;
        }
        let ends = std::iter::repeat_n(true, self.head as usize).chain(self.chain.iter().map(inside)).chain(std::iter::repeat_n(true, self.tail as usize));
        // a run of the ends' places alone is not the chain's
        n == 0 || runs_touching_chain(ends, self.head as usize, n) <= self.max_len
    }
}

/// The longest run of trues.
fn longest(seq: impl Iterator<Item = bool>) -> u32 {
    let (mut best, mut run) = (0, 0);
    for b in seq {
        run = if b { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

/// The longest run of trues holding at least one of the places `from..from + n`.
fn runs_touching_chain(seq: impl Iterator<Item = bool>, from: usize, n: usize) -> u32 {
    let (mut best, mut run, mut real) = (0, 0, false);
    for (i, b) in seq.enumerate() {
        if b {
            run += 1;
            real |= (from..from + n).contains(&i);
            if real {
                best = best.max(run);
            }
        } else {
            (run, real) = (0, false);
        }
    }
    best
}
