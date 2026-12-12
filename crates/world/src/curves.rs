//! The curves layer's rasteriser: a stroke's points (half cells, `content::Stroke`) to an
//! ordered chain of cells, each the 4-neighbour of the one before, and the strokes of one
//! style to a chain graph whose nodes are the cells they touch, linked where a stroke goes
//! from one to the next, each node of a junction kind (end, line, corner, tee, cross).
//!
//! Cell `[x, z]` is the half-open square `[2x, 2x + 2) x [2z, 2z + 2)` in half cells, so a
//! point is in cell `floor(p / 2)` (a point on an edge or corner: the cell south-east of it).
//! A segment goes through every cell it touches, in exact integers; where it passes through
//! a cell corner going east it goes through the east cell first, and going west the
//! half-open squares put it through the south one first, so no two cells of a chain are
//! diagonal. A segment is walked from its end first in (z, x) order: a stroke drawn the other
//! way round goes through the same cells.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use content::Stroke;

/// A cell, `(x, z)`.
pub type Cell = (i32, i32);

/// The cell a point (half cells) is in.
pub fn cell(p: [i32; 2]) -> Cell {
    (p[0].div_euclid(2), p[1].div_euclid(2))
}

/// The cells the segment `a` to `b` (half cells) goes through, in order from `a`'s.
pub fn segment(a: [i32; 2], b: [i32; 2]) -> Vec<Cell> {
    let swap = (b[1], b[0]) < (a[1], a[0]);
    let (p, q) = if swap { (b, a) } else { (a, b) };
    let (dx, dz) = (q[0] as i64 - p[0] as i64, q[1] as i64 - p[1] as i64);
    let (mut c, end) = (cell(p), cell(q));
    let mut out = vec![c];
    // dz >= 0, and dx >= 0 where dz == 0: the walk goes south, or east along a row
    while c != end {
        let x_first = if dx == 0 {
            false
        } else if dz == 0 {
            true
        } else {
            // the distance (in half cells) to the line where x next changes, and to z's: the
            // first one crossed goes first (as fractions of the segment, cross-multiplied)
            let nx = if dx > 0 { 2 * c.0 as i64 + 2 - p[0] as i64 } else { p[0] as i64 - 2 * c.0 as i64 };
            let nz = 2 * c.1 as i64 + 2 - p[1] as i64;
            match (nx * dz).cmp(&(nz * dx.abs())) {
                Ordering::Less => true,
                Ordering::Greater => false,
                // through a corner: east, the east cell first; west, the line x = 2 c.0 is
                // still this cell's own, so z goes first
                Ordering::Equal => dx > 0,
            }
        };
        if x_first {
            c.0 += dx.signum() as i32;
        } else {
            c.1 += 1;
        }
        out.push(c);
    }
    if swap {
        out.reverse();
    }
    out
}

/// A stroke's chain: the cells its points' segments go through, in order, a cell the same as
/// the one before it once. A stroke of one point is its cell; of none, nothing.
pub fn chain(points: &[[i32; 2]]) -> Vec<Cell> {
    let mut out: Vec<Cell> = points.first().map(|&p| vec![cell(p)]).unwrap_or_default();
    for pair in points.windows(2) {
        out.extend(segment(pair[0], pair[1]));
        out.dedup();
    }
    out
}

/// The chain graph of some strokes (one style's): the cells they go through, the links
/// between cells one stroke goes from one to the other, and each stroke's chain in nodes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chains {
    /// the cells, in (z, x) order: a node is its index here
    pub nodes: Vec<Cell>,
    /// the links, each from the lower node to the higher one, sorted, each once
    pub links: Vec<(usize, usize)>,
    /// each stroke's chain, as nodes, in the strokes' order
    pub chains: Vec<Vec<usize>>,
}

impl Chains {
    /// The chain graph of these strokes: strokes meet where they go through one cell.
    pub fn new<'a>(strokes: impl IntoIterator<Item = &'a Stroke>) -> Chains {
        let cells: Vec<Vec<Cell>> = strokes.into_iter().map(|s| chain(&s.points)).collect();
        let set: BTreeSet<(i32, i32)> = cells.iter().flatten().map(|&(x, z)| (z, x)).collect();
        let nodes: Vec<Cell> = set.into_iter().map(|(z, x)| (x, z)).collect();
        let index = |c: &Cell| nodes.binary_search_by_key(&(c.1, c.0), |n| (n.1, n.0)).unwrap();
        let chains: Vec<Vec<usize>> = cells.iter().map(|ch| ch.iter().map(index).collect()).collect();
        let links: BTreeSet<(usize, usize)> = chains.iter().flat_map(|ch| ch.windows(2).map(|w| (w[0].min(w[1]), w[0].max(w[1])))).collect();
        Chains { nodes, links: links.into_iter().collect(), chains }
    }

    /// The node of a cell, if a stroke goes through it.
    pub fn node(&self, c: Cell) -> Option<usize> {
        self.nodes.binary_search_by_key(&(c.1, c.0), |n| (n.1, n.0)).ok()
    }

    /// The steps from a node to the cells it is linked with, in the links' order.
    pub fn steps(&self, n: usize) -> Vec<(i32, i32)> {
        let at = self.nodes[n];
        self.links
            .iter()
            .filter_map(|&(a, b)| match () {
                _ if a == n => Some(b),
                _ if b == n => Some(a),
                _ => None,
            })
            .map(|m| (self.nodes[m].0 - at.0, self.nodes[m].1 - at.1))
            .collect()
    }

    /// A node's junction kind: "end" (one link, or none: a stroke of one cell), "line" (two
    /// opposite), "corner" (two others), "tee" (three) or "cross" (four), as a railing's.
    pub fn kind(&self, n: usize) -> &'static str {
        crate::railings::junction(&self.steps(n), false)
    }

    /// Every node's kind, by node.
    pub fn kinds(&self) -> Vec<&'static str> {
        (0..self.nodes.len()).map(|n| self.kind(n)).collect()
    }
}

/// The chain graph of each style's strokes, by style, with the strokes' indices in `strokes`
/// (a graph's `chains` are in that order): strokes of two styles never meet.
pub fn by_style(strokes: &[Stroke]) -> BTreeMap<&str, (Vec<usize>, Chains)> {
    let mut mine: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, s) in strokes.iter().enumerate() {
        mine.entry(s.style.as_str()).or_default().push(i);
    }
    mine.into_iter()
        .map(|(style, idx)| {
            let g = Chains::new(idx.iter().map(|&i| &strokes[i]));
            (style, (idx, g))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(style: &str, points: &[[i32; 2]]) -> Stroke {
        Stroke { style: style.into(), points: points.to_vec(), ..Default::default() }
    }

    fn four_connected(ch: &[Cell]) -> bool {
        ch.windows(2).all(|w| (w[0].0 - w[1].0).abs() + (w[0].1 - w[1].1).abs() == 1)
    }

    /// A small dice for the property tests (xorshift), so they need no crate.
    fn dice(seed: u64) -> impl FnMut(i32) -> i32 {
        let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        move |n| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % n as u64) as i32
        }
    }

    #[test]
    fn a_point_is_in_the_cell_south_east_of_an_edge_or_corner() {
        assert_eq!([cell([0, 0]), cell([1, 1]), cell([2, 1]), cell([2, 2]), cell([3, 4])], [(0, 0), (0, 0), (1, 0), (1, 1), (1, 2)]);
    }

    #[test]
    fn rows_through_centres_and_along_an_edge() {
        assert_eq!(chain(&[[1, 1], [9, 1]]), [(0, 0), (1, 0), (2, 0), (3, 0), (4, 0)]);
        // on the line between rows 0 and 1: row 1, its end's cell included
        assert_eq!(chain(&[[2, 2], [10, 2]]), [(1, 1), (2, 1), (3, 1), (4, 1), (5, 1)]);
        assert_eq!(chain(&[[1, 9], [1, 1]]), [(0, 4), (0, 3), (0, 2), (0, 1), (0, 0)]);
        assert_eq!(chain(&[[3, 3], [3, 3]]), [(1, 1)]);
        assert_eq!(chain(&[[3, 3]]), [(1, 1)]);
        assert!(chain(&[]).is_empty());
    }

    #[test]
    fn a_diagonal_goes_through_a_cell_at_each_corner() {
        // corner to corner, south-east: the east cell at each corner it passes
        let se = [(0, 0), (1, 0), (1, 1), (2, 1), (2, 2), (3, 2), (3, 3), (4, 3), (4, 4)];
        assert_eq!(chain(&[[0, 0], [8, 8]]), se);
        let mut back = se.to_vec();
        back.reverse();
        assert_eq!(chain(&[[8, 8], [0, 0]]), back);
        // centre to centre, south-west: through the corners, the south cell first
        assert_eq!(chain(&[[7, 1], [1, 7]]), [(3, 0), (3, 1), (2, 1), (2, 2), (1, 2), (1, 3), (0, 3)]);
        // a shallow one: no two cells diagonal
        let ch = chain(&[[1, 1], [13, 4]]);
        assert!(four_connected(&ch), "{ch:?}");
        assert_eq!((ch[0], *ch.last().unwrap()), ((0, 0), (6, 2)));
    }

    #[test]
    fn chains_are_four_connected_go_from_first_to_last_and_reverse_to_the_same_cells() {
        let mut roll = dice(7);
        for _ in 0..2000 {
            let n = 2 + roll(5) as usize;
            let points: Vec<[i32; 2]> = (0..n).map(|_| [roll(41), roll(41)]).collect();
            let ch = chain(&points);
            assert!(four_connected(&ch), "{points:?}: {ch:?}");
            assert!(ch.windows(2).all(|w| w[0] != w[1]), "{points:?}");
            assert_eq!((ch[0], *ch.last().unwrap()), (cell(points[0]), cell(points[n - 1])), "{points:?}");
            // every point's cell is on it, in order
            let mut from = 0;
            for &p in &points {
                from += ch[from..].iter().position(|&c| c == cell(p)).unwrap_or_else(|| panic!("{points:?}: {p:?} not on {ch:?}"));
            }
            let mut rev = points.clone();
            rev.reverse();
            let mut back = chain(&rev);
            back.reverse();
            assert_eq!(back, ch, "{points:?}");
            // the same stroke, the same chain
            assert_eq!(chain(&points), ch);
        }
    }

    #[test]
    fn a_segment_goes_through_every_cell_it_touches_inside() {
        // sampled along the segment (in 400ths of a half cell, exactly), every point strictly
        // inside a cell is in the chain
        let mut roll = dice(11);
        for _ in 0..500 {
            let (a, b) = ([roll(30), roll(30)], [roll(30), roll(30)]);
            let ch = segment(a, b);
            for k in 0..=400 {
                let x = a[0] * 400 + (b[0] - a[0]) * k;
                let z = a[1] * 400 + (b[1] - a[1]) * k;
                if x % 800 == 0 || z % 800 == 0 {
                    continue;
                }
                let c = (x.div_euclid(800), z.div_euclid(800));
                assert!(ch.contains(&c), "{a:?} {b:?}: {c:?} not on {ch:?}");
            }
        }
    }

    fn kinds_at(strokes: &[Stroke]) -> BTreeMap<Cell, &'static str> {
        let g = Chains::new(strokes);
        g.nodes.iter().copied().zip(g.kinds()).collect()
    }

    #[test]
    fn junction_kinds_on_hand_drawn_strokes() {
        let row = stroke("path", &[[1, 1], [7, 1]]);
        let k = kinds_at(std::slice::from_ref(&row));
        assert_eq!(k.values().copied().collect::<Vec<_>>(), ["end", "line", "line", "end"]);

        let ell = stroke("path", &[[1, 1], [5, 1], [5, 5]]);
        let k = kinds_at(&[ell]);
        assert_eq!((k[&(0, 0)], k[&(2, 0)], k[&(2, 2)]), ("end", "corner", "end"));
        assert_eq!(k.values().filter(|&&v| v == "corner").count(), 1);

        // a second stroke from the row's middle cell, going south: a tee there
        let down = stroke("path", &[[3, 1], [3, 7]]);
        let k = kinds_at(&[row.clone(), down.clone()]);
        assert_eq!((k[&(0, 0)], k[&(1, 0)], k[&(2, 0)], k[&(3, 0)], k[&(1, 3)]), ("end", "tee", "line", "end", "end"));

        // two strokes crossing in a cell
        let across = stroke("path", &[[3, 7], [3, 1], [3, 0]]);
        let up = stroke("path", &[[1, 3], [5, 3]]);
        let k = kinds_at(&[across, up]);
        assert_eq!(k[&(1, 1)], "cross");

        // a loop has no end
        let ring = stroke("path", &[[1, 1], [5, 1], [5, 5], [1, 5], [1, 1]]);
        assert!(kinds_at(&[ring]).values().all(|&v| v == "corner" || v == "line"));

        // there and back: each link once
        let back = stroke("path", &[[1, 1], [5, 1], [1, 1]]);
        let g = Chains::new([&back]);
        assert_eq!(g.links, [(0, 1), (1, 2)]);
        assert_eq!(g.kinds(), ["end", "line", "end"]);
        assert_eq!(g.chains, [vec![0, 1, 2, 1, 0]]);

        // a stroke of one cell is an end with no link
        let dot = Chains::new([&stroke("path", &[[1, 1], [0, 0]])]);
        assert_eq!((dot.nodes.clone(), dot.kinds()), (vec![(0, 0)], vec!["end"]));

        // a diagonal's corner cells make corners, never a diagonal link
        let k = kinds_at(&[stroke("path", &[[0, 0], [6, 6]])]);
        assert_eq!(k.values().copied().collect::<Vec<_>>(), ["end", "corner", "corner", "corner", "corner", "corner", "end"]);
    }

    #[test]
    fn styles_make_their_own_graphs_and_a_cell_next_to_a_stroke_does_not_join_it() {
        let strokes = [stroke("fence", &[[3, 1], [3, 7]]), stroke("path", &[[1, 1], [7, 1]]), stroke("path", &[[1, 3], [7, 3]])];
        let g = by_style(&strokes);
        assert_eq!(g.keys().copied().collect::<Vec<_>>(), ["fence", "path"]);
        let (idx, path) = &g["path"];
        assert_eq!(idx, &[1, 2]);
        // two rows side by side: no link between them, every end an end
        assert_eq!(path.links.len(), 6);
        assert_eq!(path.kinds().iter().filter(|&&k| k == "end").count(), 4);
        // the fence crosses both rows, and is a line of its own
        assert_eq!(g["fence"].1.kinds(), ["end", "line", "line", "end"]);
        assert_eq!(path.node((1, 1)), Some(5));
        assert_eq!(path.node((1, 2)), None);
    }

    #[test]
    fn the_same_strokes_give_the_same_graph_in_any_order() {
        let a = stroke("path", &[[1, 1], [9, 1]]);
        let b = stroke("path", &[[5, 9], [5, 0], [11, 6]]);
        let one = Chains::new([&a, &b]);
        let two = Chains::new([&b, &a]);
        assert_eq!((&one.nodes, &one.links), (&two.nodes, &two.links));
        assert_eq!(one, Chains::new([&a, &b]));
    }
}
