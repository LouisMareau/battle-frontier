//! The brute-force oracle (tests only): small random instances as plain data, every
//! assignment that satisfies them listed by a naive search written apart from the solver.
//! Constraint items add their kinds to `Spec`, each with its own naive `holds`.

use super::*;

/// A whole instance, independent of the solver's types until `problem` builds them.
#[derive(Clone, Debug)]
pub(super) struct Instance {
    pub n: u32,
    pub dirs: u8,
    pub m: u32,
    /// (from, to, dir)
    pub edges: Vec<(u32, u32, u8)>,
    /// `allow[dir][a][b]`: `b` may be at the far end of an edge through `dir` from `a`
    pub allow: Vec<Vec<Vec<bool>>>,
    pub weights: Vec<u32>,
    /// (node, the variants it is pinned to)
    pub pins: Vec<(u32, Vec<u32>)>,
    pub specs: Vec<Spec>,
}

#[derive(Clone, Debug)]
pub(super) enum Spec {
    /// a test constraint: two nodes differ. `lazy` leaves it all to the final check
    NotEqual { a: u32, b: u32, lazy: bool },
    /// `min <= offset + #{x in nodes : s[x] in set} <= max`
    Count { nodes: Vec<u32>, set: Vec<u32>, min: u32, max: u32, offset: u32 },
    /// no run of chain places in `set` longer than `max_len`; a line's ends count `head`
    /// and `tail` more; a ring joins them
    MaxRun { chain: Vec<u32>, set: Vec<u32>, max_len: u32, head: u32, tail: u32, ring: bool },
    /// the scope's nodes with a `member` variant, joined along `edges` whose ends are open
    /// (`open[v]` bit `d`, the far end on `opp[d]`) and by `links`, are one piece with the
    /// `extra` pieces; every anchor is a member
    Connected { scope: Vec<u32>, member: Vec<u32>, open: Vec<u32>, opp: Vec<u8>, edges: Vec<(u32, u32, u8)>, anchors: Vec<u32>, links: Vec<(u32, u32)>, extra: u32 },
}

impl Spec {
    /// Naively: a counting loop, every stretch of the chain tried.
    pub fn holds(&self, s: &[u32]) -> bool {
        match self {
            Spec::NotEqual { a, b, .. } => s[*a as usize] != s[*b as usize],
            Spec::Count { nodes, set, min, max, offset } => {
                let mut k = *offset;
                for x in nodes {
                    if set.contains(&s[*x as usize]) {
                        k += 1;
                    }
                }
                *min <= k && k <= *max
            }
            Spec::MaxRun { chain, set, max_len, head, tail, ring } => {
                let n = chain.len();
                let inside = |i: usize| set.contains(&s[chain[i % n] as usize]);
                // every stretch: from i, `l` places (round the ring, or within the line)
                for i in 0..n {
                    for l in 1..=n {
                        if !*ring && i + l > n {
                            break;
                        }
                        if !(0..l).all(|k| inside(i + k)) {
                            continue;
                        }
                        let mut long = l as u32;
                        if !*ring && i == 0 {
                            long += head;
                        }
                        if !*ring && i + l == n {
                            long += tail;
                        }
                        if long > *max_len {
                            return false;
                        }
                    }
                }
                true
            }
            Spec::Connected { scope, member, open, opp, edges, anchors, links, extra } => {
                let walks = |x: u32| scope.contains(&x) && member.contains(&s[x as usize]);
                if !anchors.iter().all(|&x| walks(x)) {
                    return false;
                }
                let opens = |x: u32, d: u8| (open[s[x as usize] as usize] >> d) & 1 == 1;
                let step = |a: u32, b: u32, d: u8| a != b && walks(a) && walks(b) && opens(a, d) && opp.get(d as usize).is_some_and(|&o| opens(b, o));
                // a search from every walkable node not reached yet: one piece each
                let mut seen: Vec<u32> = vec![];
                let mut pieces = *extra;
                for &x in scope {
                    if !walks(x) || seen.contains(&x) {
                        continue;
                    }
                    pieces += 1;
                    seen.push(x);
                    let mut stack = vec![x];
                    while let Some(y) = stack.pop() {
                        let mut next = vec![];
                        for &(a, b, d) in edges {
                            if step(a, b, d) && (a == y || b == y) {
                                next.push(if a == y { b } else { a });
                            }
                        }
                        for &(a, b) in links {
                            if walks(a) && walks(b) && (a == y || b == y) {
                                next.push(if a == y { b } else { a });
                            }
                        }
                        for z in next {
                            if !seen.contains(&z) {
                                seen.push(z);
                                stack.push(z);
                            }
                        }
                    }
                }
                pieces <= 1
            }
        }
    }

    /// The code's Connected for this spec over `g`.
    pub fn connected(&self, g: &Graph) -> Connected {
        let Spec::Connected { scope, member, open, opp, anchors, links, extra, .. } = self else { panic!("not a Connected: {self:?}") };
        let mut sockets = Sockets::new(opp.clone());
        for (v, &o) in open.iter().enumerate() {
            sockets.open(v as u32, &(0..32).filter(|d| (o >> d) & 1 == 1).collect::<Vec<u8>>());
        }
        Connected::new(g, scope.clone(), member, sockets).anchors(anchors).outside(&Summary { links: links.clone(), extra: *extra })
    }

    fn propagator(&self, g: &Graph) -> Box<dyn Propagator> {
        match self.clone() {
            Spec::NotEqual { a, b, lazy } => Box::new(NotEqual { watch: vec![a.min(b), a.max(b)], a, b, lazy, slot: None }),
            Spec::Count { nodes, set, min, max, offset } => Box::new(Count::new(nodes, &set, min, max).offset(offset)),
            Spec::MaxRun { chain, set, max_len, ring: true, .. } => Box::new(MaxRun::ring(chain, &set, max_len)),
            Spec::MaxRun { chain, set, max_len, head, tail, .. } => Box::new(MaxRun::line(chain, &set, max_len).ends(head, tail)),
            Spec::Connected { .. } => Box::new(self.connected(g)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Class {
    /// 1 to 6 nodes, 1 to 4 variants, 1 to 3 directions, any digraph
    Tiny,
    /// 3 by 3 cells, 4 directions both ways, up to 3 variants
    Grid,
    /// up to 3 nodes with 65 to 70 variants, or 2 with 130: domains of two and three words
    Wide,
    /// tiny, with test propagators (some only checked at the end)
    Props,
    /// tiny or grid, with 1 to 2 Counts
    Count,
    /// tiny or grid, with 1 to 2 MaxRuns
    MaxRun,
    /// tiny or grid, with Counts, MaxRuns, test propagators and a Connected together
    Global,
    /// tiny or grid, with a Connected (anchors, links, extra pieces)
    Connected,
    /// tiny or grid, a Connected (no summary) and maybe a Count and a MaxRun: to cut windows
    Window,
}

impl Class {
    fn global(self) -> bool {
        matches!(self, Class::Count | Class::MaxRun | Class::Global | Class::Connected | Class::Window)
    }
}

impl Instance {
    pub fn problem(&self) -> Problem {
        self.problem_pinned(&[])
    }

    /// The problem with these (node, variant) pins on top of the instance's own.
    pub fn problem_pinned(&self, extra: &[(u32, u32)]) -> Problem {
        let mut g = Graph::builder(self.n, self.dirs);
        for &(a, b, d) in &self.edges {
            g.edge(a, b, d);
        }
        let mut c = Compat::builder(self.m, self.dirs);
        for (d, rows) in self.allow.iter().enumerate() {
            for (a, row) in rows.iter().enumerate() {
                for (b, &ok) in row.iter().enumerate() {
                    if ok {
                        c.allow(d as u8, a as u32, b as u32);
                    }
                }
            }
        }
        let mut p = Problem::new(g.build().unwrap(), c.build().unwrap(), self.weights.clone()).unwrap();
        for (x, vs) in &self.pins {
            p.pin(*x, vs).unwrap();
        }
        for &(x, v) in extra {
            p.pin(x, &[v]).unwrap();
        }
        for s in &self.specs {
            let c = s.propagator(p.graph());
            p.with(c).unwrap();
        }
        p
    }

    /// The window problem of `w` around the solution `s`: the window's nodes renumbered, the
    /// edges between them, the pins on them, the ring pinned to `s`, each constraint with its
    /// summary from the code under test. `None` when a MaxRun cannot be summarised.
    pub fn window(&self, w: &Window, s: &[u32]) -> Option<Instance> {
        let g = self.problem().graph().clone();
        let edges: Vec<(u32, u32, u8)> = self.edges.iter().filter_map(|&(a, b, d)| Some((w.local(a)?, w.local(b)?, d))).collect();
        let mut pins: Vec<(u32, Vec<u32>)> = self.pins.iter().filter_map(|(x, vs)| Some((w.local(*x)?, vs.clone()))).collect();
        pins.extend(w.ring_pins(s).into_iter().map(|(x, v)| (x, vec![v])));
        let mut specs = vec![];
        for spec in &self.specs {
            specs.push(match spec {
                Spec::NotEqual { .. } => return None,
                Spec::Count { nodes, set, min, max, offset } => Spec::Count { nodes: w.locals(nodes), set: set.clone(), min: *min, max: *max, offset: offset + w.count_outside(nodes, set, s) },
                Spec::MaxRun { chain, set, max_len, head, tail, ring } => {
                    let r = w.run(chain, set, *head, *tail, *ring, s)?;
                    Spec::MaxRun { chain: r.chain, set: set.clone(), max_len: *max_len, head: r.head, tail: r.tail, ring: r.ring }
                }
                Spec::Connected { scope, member, open, opp, anchors, .. } => {
                    let sum = spec.connected(&g).summary(w, s);
                    Spec::Connected { scope: w.locals(scope), member: member.clone(), open: open.clone(), opp: opp.clone(), edges: edges.clone(), anchors: w.locals(anchors), links: sum.links, extra: sum.extra }
                }
            });
        }
        Some(Instance { n: w.nodes().len() as u32, dirs: self.dirs, m: self.m, edges, allow: self.allow.clone(), weights: self.weights.clone(), pins, specs })
    }

    /// Every satisfying assignment, in lexicographic order.
    pub fn enumerate(&self) -> Vec<Vec<u32>> {
        let n = self.n as usize;
        let pinned: Vec<Vec<bool>> = (0..n).map(|x| (0..self.m).map(|v| self.pins.iter().filter(|p| p.0 as usize == x).all(|p| p.1.contains(&v))).collect()).collect();
        // each edge checked once both its ends have a value: at the later of them
        let mut at: Vec<Vec<(usize, usize, usize)>> = vec![vec![]; n];
        for &(a, b, d) in &self.edges {
            at[a.max(b) as usize].push((a as usize, b as usize, d as usize));
        }
        let mut out = vec![];
        let mut s = vec![0u32; n];
        self.walk(0, &pinned, &at, &mut s, &mut out);
        out
    }

    fn walk(&self, i: usize, pinned: &[Vec<bool>], at: &[Vec<(usize, usize, usize)>], s: &mut Vec<u32>, out: &mut Vec<Vec<u32>>) {
        if i == s.len() {
            if self.specs.iter().all(|c| c.holds(s)) {
                out.push(s.clone());
            }
            return;
        }
        for v in 0..self.m {
            if !pinned[i][v as usize] {
                continue;
            }
            s[i] = v;
            if at[i].iter().all(|&(a, b, d)| self.allow[d][s[a] as usize][s[b] as usize]) {
                self.walk(i + 1, pinned, at, s, out);
            }
        }
    }
}

/// A random instance of a class.
pub(super) fn random_instance(d: &mut Dice, class: Class) -> Instance {
    let chance = |d: &mut Dice, percent: u64| d.below(100) < percent;
    // the constraint classes take a grid's shape one time in four, else a tiny one's
    let shape = match class {
        c if c.global() => if chance(d, if c == Class::Window { 40 } else { 25 }) { Class::Grid } else { Class::Props },
        c => c,
    };
    let (n, m, dirs, mut edges) = match shape {
        Class::Tiny | Class::Props | Class::Count | Class::MaxRun | Class::Global | Class::Connected | Class::Window => {
            let n = 1 + d.below(6) as u32;
            let n = if shape == Class::Props { n.max(2) } else { n };
            (n, 1 + d.below(4) as u32, 1 + d.below(3) as u8, vec![])
        }
        Class::Grid => {
            let mut e = vec![];
            for z in 0..3 {
                for x in 0..3 {
                    let i = z * 3 + x;
                    if x < 2 {
                        e.extend([(i, i + 1, 0), (i + 1, i, 1)]);
                    }
                    if z < 2 {
                        e.extend([(i, i + 3, 2), (i + 3, i, 3)]);
                    }
                }
            }
            (9, 1 + d.below(3) as u32, 4, e)
        }
        Class::Wide => match d.below(4) {
            0 => (2, 130, 1 + d.below(2) as u8, vec![]),
            1 => (3, 65 + d.below(6) as u32, 1, vec![]),
            _ => (1 + d.below(2) as u32, 65 + d.below(6) as u32, 1 + d.below(2) as u8, vec![]),
        },
    };
    if shape != Class::Grid {
        let density = if class.global() { 10 + d.below(51) } else { 30 + d.below(61) };
        for a in 0..n {
            for b in 0..n {
                if chance(d, density) {
                    edges.push((a, b, d.below(dirs as u64) as u8));
                }
            }
        }
    }
    // three-node wide instances stay enumerable: every pair joined, sparse tables
    if class == Class::Wide && n == 3 {
        edges = (0..3).flat_map(|a| (0..3).filter(move |&b| b != a).map(move |b| (a, b, 0))).collect();
    }
    // with constraints, looser tables leave them more to decide
    let table = if class == Class::Wide && n == 3 {
        2 + d.below(20)
    } else if class.global() {
        50 + d.below(51)
    } else {
        30 + d.below(71)
    };
    let allow = (0..dirs).map(|_| (0..m).map(|_| (0..m).map(|_| chance(d, table)).collect()).collect()).collect();
    let at_limit = chance(d, 30);
    let weights = (0..m).map(|_| if at_limit { MAX_VARIANT_WEIGHT - d.below(1000) as u32 } else { 1 + d.below(5) as u32 }).collect();
    let mut pins = vec![];
    for x in 0..n {
        if chance(d, 25) {
            let keep = 20 + d.below(80);
            pins.push((x, (0..m).filter(|_| chance(d, keep)).collect()));
        }
    }
    let mut specs = vec![];
    if class == Class::Props {
        for _ in 0..1 + d.below(3) {
            let a = d.below(n as u64) as u32;
            let b = (a + 1 + d.below(n as u64 - 1) as u32) % n;
            specs.push(Spec::NotEqual { a, b, lazy: chance(d, 40) });
        }
    }
    let some = |d: &mut Dice, m: u32| -> Vec<u32> { (0..m).filter(|_| chance(d, 50)).collect() };
    if matches!(class, Class::Count | Class::Global) || (class == Class::Window && chance(d, 50)) {
        for _ in 0..1 + d.below(2) {
            let nodes: Vec<u32> = (0..n).filter(|_| chance(d, 60)).collect();
            let offset = if chance(d, 30) { d.below(3) as u32 } else { 0 };
            let k = nodes.len() as u64 + offset as u64;
            let min = d.below(k + 2) as u32;
            let max = if chance(d, 10) { min.saturating_sub(1) } else { min + d.below(k + 2) as u32 };
            specs.push(Spec::Count { set: some(d, m), nodes, min, max, offset });
        }
    }
    if matches!(class, Class::MaxRun | Class::Global) || (class == Class::Window && chance(d, 50)) {
        for _ in 0..1 + d.below(2) {
            let chain: Vec<u32> = if shape == Class::Grid && chance(d, 50) {
                // a row or a column, in order
                let r = d.below(3) as u32;
                if chance(d, 50) { (0..3).map(|x| r * 3 + x).collect() } else { (0..3).map(|z| z * 3 + r).collect() }
            } else {
                let mut left: Vec<u32> = (0..n).collect();
                let mut c = vec![];
                for _ in 0..1 + d.below(n as u64) {
                    c.push(left.remove(d.below(left.len() as u64) as usize));
                }
                if chance(d, 10) {
                    c.push(c[d.below(c.len() as u64) as usize]);
                }
                c
            };
            let set = if chance(d, 15) { (0..m).collect() } else { some(d, m) };
            let ring = chance(d, 25);
            let end = |d: &mut Dice| if !ring && chance(d, 30) { d.below(3) as u32 } else { 0 };
            let (head, tail) = (end(d), end(d));
            specs.push(Spec::MaxRun { chain, set, max_len: d.below(4) as u32, head, tail, ring });
        }
    }
    if class == Class::Global && chance(d, 50) {
        let a = d.below(n as u64) as u32;
        let b = (a + 1 + d.below(n as u64 - 1) as u32) % n;
        specs.push(Spec::NotEqual { a, b, lazy: chance(d, 40) });
    }
    if matches!(class, Class::Connected | Class::Window) || (class == Class::Global && chance(d, 50)) {
        let scope: Vec<u32> = if chance(d, 60) { (0..n).collect() } else { (0..n).filter(|_| chance(d, 70)).collect() };
        let member: Vec<u32> = if chance(d, 20) { (0..m).collect() } else { (0..m).filter(|_| chance(d, 60)).collect() };
        let open: Vec<u32> = (0..m).map(|_| if chance(d, 40) { (1 << dirs) - 1 } else { d.below(1 << dirs) as u32 }).collect();
        let opp: Vec<u8> = if shape == Class::Grid { vec![1, 0, 3, 2] } else { (0..dirs).map(|_| d.below(dirs as u64) as u8).collect() };
        let pick = |d: &mut Dice| scope[d.below(scope.len() as u64) as usize];
        let mut anchors = vec![];
        if !scope.is_empty() {
            for _ in 0..d.below(3) {
                anchors.push(pick(d));
            }
        }
        anchors.sort_unstable();
        anchors.dedup();
        let (mut links, mut extra) = (vec![], 0);
        if class == Class::Connected {
            if scope.len() >= 2 && chance(d, 30) {
                for _ in 0..1 + d.below(2) {
                    links.push((pick(d), pick(d)));
                }
            }
            if chance(d, 15) {
                extra = 1 + d.below(2) as u32;
            }
        }
        specs.push(Spec::Connected { scope, member, open, opp, edges: edges.clone(), anchors, links, extra });
    }
    Instance { n, dirs, m, edges, allow, weights, pins, specs }
}

/// Two nodes differ: the test propagator. Counts its removals in a slot, so the undo checks
/// see propagator state on the trail.
struct NotEqual {
    watch: Vec<Node>,
    a: Node,
    b: Node,
    lazy: bool,
    slot: Option<Slot>,
}

impl Propagator for NotEqual {
    fn watches(&self) -> &[Node] {
        &self.watch
    }

    fn init(&mut self, ctx: &mut InitCtx) -> Result<(), Fail> {
        self.slot = Some(ctx.alloc(1));
        Ok(())
    }

    fn propagate(&self, st: &mut State, _changed: &[Node]) -> Result<(), Fail> {
        if self.lazy {
            return Ok(());
        }
        let slot = self.slot.unwrap();
        for (x, y) in [(self.a, self.b), (self.b, self.a)] {
            if let Some(v) = st.fixed(x) {
                if st.remove(y, v)? {
                    let k = st.get(slot, 0);
                    st.set(slot, 0, k + 1);
                }
            }
        }
        Ok(())
    }

    fn holds(&self, s: &[Variant]) -> bool {
        s[self.a as usize] != s[self.b as usize]
    }
}
