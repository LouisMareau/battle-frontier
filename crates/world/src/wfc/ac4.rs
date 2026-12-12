//! Tests only: bitset AC-3 (the solver's way: a node's domain changed, each edge out of it
//! revised by the union of what its variants allow) against an AC-4 prototype (a support
//! count for each variant along each edge, decremented as supports go). Both keep the same
//! arc-consistent domains, so the same decisions (the first node with a choice, a drawn
//! variant) give the same runs: the test checks that on small grids, and the ignored
//! benchmark times both on the benchmark's grids (`cargo test --release -p engine-world --lib
//! ac4 -- --ignored --nocapture`).

use super::bits;
use super::{Compat, Dice, Graph, Node, Variant};

fn remove(b: &mut [u64], v: Variant) {
    b[v as usize / 64] &= !(1u64 << (v % 64));
}

/// What both engines do: a node kept to one variant, propagated; false on a wipeout.
trait Engine {
    fn fix(&mut self, x: Node, v: Variant) -> bool;
    fn domain(&self, x: Node) -> &[u64];
}

/// Bitset AC-3.
struct Ac3<'a> {
    graph: &'a Graph,
    compat: &'a Compat,
    w: usize,
    dom: Vec<u64>,
    queue: Vec<Node>,
    queued: Vec<bool>,
    scratch: Vec<u64>,
}

impl<'a> Ac3<'a> {
    fn new(graph: &'a Graph, compat: &'a Compat) -> (Ac3<'a>, bool) {
        let (n, w) = (graph.nodes() as usize, compat.words());
        let full = bits::full(compat.variants());
        let mut e = Ac3 { graph, compat, w, dom: full.repeat(n), queue: (0..n as Node).collect(), queued: vec![true; n], scratch: vec![0; w] };
        let ok = e.settle();
        (e, ok)
    }

    fn settle(&mut self) -> bool {
        while let Some(a) = self.queue.pop() {
            self.queued[a as usize] = false;
            for edge in self.graph.out(a) {
                self.scratch.fill(0);
                for m in bits::ones(&self.dom[a as usize * self.w..][..self.w]) {
                    for (s, &c) in self.scratch.iter_mut().zip(self.compat.allowed(edge.dir, m)) {
                        *s |= c;
                    }
                }
                let b = edge.to as usize;
                let mut changed = false;
                let mut any = false;
                for (d, &s) in self.dom[b * self.w..][..self.w].iter_mut().zip(&self.scratch) {
                    let k = *d & s;
                    changed |= k != *d;
                    any |= k != 0;
                    *d = k;
                }
                if !any {
                    return false;
                }
                if changed && !self.queued[b] {
                    self.queued[b] = true;
                    self.queue.push(b as Node);
                }
            }
        }
        true
    }
}

impl Engine for Ac3<'_> {
    fn fix(&mut self, x: Node, v: Variant) -> bool {
        let d = &mut self.dom[x as usize * self.w..][..self.w];
        d.fill(0);
        bits::insert(d, v);
        if !self.queued[x as usize] {
            self.queued[x as usize] = true;
            self.queue.push(x);
        }
        self.settle()
    }

    fn domain(&self, x: Node) -> &[u64] {
        &self.dom[x as usize * self.w..][..self.w]
    }
}

/// AC-4: `count[e * m + w]`, how many variants left at edge `e`'s start allow `w` at its end.
struct Ac4<'a> {
    graph: &'a Graph,
    compat: &'a Compat,
    w: usize,
    m: usize,
    dom: Vec<u64>,
    /// each node's first edge index (edges numbered in `graph.out` order)
    first: Vec<usize>,
    count: Vec<u16>,
    removed: Vec<(Node, Variant)>,
}

impl<'a> Ac4<'a> {
    fn new(graph: &'a Graph, compat: &'a Compat) -> (Ac4<'a>, bool) {
        let (n, w, m) = (graph.nodes() as usize, compat.words(), compat.variants() as usize);
        // each direction's column counts: how many variants allow `b` beyond them
        let cols: Vec<Vec<u16>> = (0..compat.dirs())
            .map(|d| {
                let mut c = vec![0u16; m];
                for a in 0..m as Variant {
                    for b in bits::ones(compat.allowed(d, a)) {
                        c[b as usize] += 1;
                    }
                }
                c
            })
            .collect();
        let mut first = vec![0; n + 1];
        let mut count = vec![];
        for (a, f) in first.iter_mut().take(n).enumerate() {
            *f = count.len() / m;
            for e in graph.out(a as Node) {
                count.extend_from_slice(&cols[e.dir as usize]);
            }
        }
        first[n] = count.len() / m;
        let mut e = Ac4 { graph, compat, w, m, dom: bits::full(m as u32).repeat(n), first, count, removed: vec![] };
        // what nothing supports goes
        for a in 0..n {
            for (k, edge) in graph.out(a as Node).iter().enumerate() {
                let i = (e.first[a] + k) * m;
                for v in 0..m {
                    if e.count[i + v] == 0 && bits::contains(e.domain(edge.to), v as Variant) {
                        remove(&mut e.dom[edge.to as usize * w..][..w], v as Variant);
                        e.removed.push((edge.to, v as Variant));
                    }
                }
            }
        }
        let ok = e.settle();
        (e, ok)
    }

    fn settle(&mut self) -> bool {
        while let Some((a, v)) = self.removed.pop() {
            for (k, edge) in self.graph.out(a).iter().enumerate() {
                let i = (self.first[a as usize] + k) * self.m;
                let b = edge.to as usize;
                for t in bits::ones(self.compat.allowed(edge.dir, v)) {
                    let c = &mut self.count[i + t as usize];
                    *c -= 1;
                    if *c == 0 && bits::contains(&self.dom[b * self.w..][..self.w], t) {
                        let d = &mut self.dom[b * self.w..][..self.w];
                        remove(d, t);
                        if d.iter().all(|&x| x == 0) {
                            return false;
                        }
                        self.removed.push((b as Node, t));
                    }
                }
            }
        }
        true
    }
}

impl Engine for Ac4<'_> {
    fn fix(&mut self, x: Node, v: Variant) -> bool {
        let others: Vec<Variant> = bits::ones(self.domain(x)).filter(|&o| o != v).collect();
        for o in others {
            remove(&mut self.dom[x as usize * self.w..][..self.w], o);
            self.removed.push((x, o));
        }
        self.settle()
    }

    fn domain(&self, x: Node) -> &[u64] {
        &self.dom[x as usize * self.w..][..self.w]
    }
}

/// The decisions both make: the first node with a choice, a variant drawn among its own;
/// how many were made and whether it ended without a wipeout.
fn decide_all(e: &mut dyn Engine, n: u32, seed: u64) -> (u32, bool) {
    let mut dice = Dice::new(seed);
    let mut made = 0;
    let mut from = 0;
    loop {
        let Some(x) = (from..n).find(|&x| bits::count(e.domain(x)) > 1) else { return (made, true) };
        from = x;
        let left: Vec<Variant> = bits::ones(e.domain(x)).collect();
        let v = left[dice.below(left.len() as u64) as usize];
        made += 1;
        if !e.fix(x, v) {
            return (made, false);
        }
    }
}

#[test]
fn ac3_and_ac4_keep_the_same_domains() {
    for i in 0..60u64 {
        let graph = crate::wfc_bench::grid(4, 3, 2);
        let (compat, _) = crate::wfc_bench::kit(2 + (i % 20) as u32, 20 + (i * 7) % 60, i);
        let (mut a, ok3) = Ac3::new(&graph, &compat);
        let (mut b, ok4) = Ac4::new(&graph, &compat);
        assert_eq!(ok3, ok4, "case {i}: the start");
        let mut dice = Dice::new(i);
        for _ in 0..graph.nodes() {
            let open: Vec<Node> = (0..graph.nodes()).filter(|&x| bits::count(a.domain(x)) > 1).collect();
            if open.is_empty() || !ok3 {
                break;
            }
            let x = open[dice.below(open.len() as u64) as usize];
            let left: Vec<Variant> = bits::ones(a.domain(x)).collect();
            let v = left[dice.below(left.len() as u64) as usize];
            let (r3, r4) = (a.fix(x, v), b.fix(x, v));
            assert_eq!(r3, r4, "case {i}: a wipeout in one only");
            if !r3 {
                break;
            }
            for y in 0..graph.nodes() {
                assert_eq!(a.domain(y), b.domain(y), "case {i}: node {y}");
            }
        }
    }
}

#[test]
#[ignore]
fn ac3_against_ac4_timed() {
    use std::time::Instant;
    println!("| grid | variants | density | decisions | ended | AC-3 ms (set-up) | AC-4 ms (set-up) | AC-4 / AC-3 |");
    println!("| --- | ---: | ---: | ---: | --- | ---: | ---: | ---: |");
    for (w, d) in [(16, 16), (32, 32)] {
        for (m, density) in [(16, 50), (64, 50), (256, 50), (64, 20)] {
            let graph = crate::wfc_bench::grid(w, d, 4);
            let (compat, _) = crate::wfc_bench::kit(m, density, 1);
            let (mut t3, mut t4, mut s3, mut s4) = (0.0, 0.0, 0.0, 0.0);
            let mut out = (0, true);
            for seed in 0..3 {
                let t = Instant::now();
                let (mut a, _) = Ac3::new(&graph, &compat);
                s3 += t.elapsed().as_secs_f64() * 1000.0;
                let r3 = decide_all(&mut a, graph.nodes(), seed);
                t3 += t.elapsed().as_secs_f64() * 1000.0;
                let t = Instant::now();
                let (mut b, _) = Ac4::new(&graph, &compat);
                s4 += t.elapsed().as_secs_f64() * 1000.0;
                let r4 = decide_all(&mut b, graph.nodes(), seed);
                t4 += t.elapsed().as_secs_f64() * 1000.0;
                assert_eq!(r3, r4, "the same run");
                out = r3;
            }
            println!("| {w}x{d}x4 | {m} | {density} | {} | {} | {:.2} ({:.2}) | {:.2} ({:.2}) | {:.2} |", out.0, if out.1 { "solved" } else { "wipeout" }, t3 / 3.0, s3 / 3.0, t4 / 3.0, s4 / 3.0, t4 / t3);
        }
    }
}
