//! Railings put together from a style's pieces (props of category "railing": see
//! `content::RailingPiece`): a span along each edge given railing, and a post on each point
//! where spans meet or end. The pieces are picked by the shared solver (`crate::wfc`): each
//! span and each point a post may stand on is a node, joined both ways (a span to the post at
//! its first end, at its second end, and back); a span's variants are its style's spans
//! (either way round, when their ends differ), a point's the posts that stand on its kind of
//! point (`junction`), weighted in integers (`floors::int_weight`). The word a span's end
//! says must be one the post there takes; the solver decides from a seed: the same railing
//! every time. When no railing fits, or the solver gives up, nothing is put together: the
//! `Unrailed` says where.

use std::collections::BTreeMap;
use std::fmt;

use content::{Content, RailingPiece};
use glam::Vec3;

use crate::floors::{int_weight, Why};
use crate::wfc::{self, Budgets, Compat, Graph, Problem};

/// What one style's railing may spend: the solver's measured default.
pub const BUDGETS: Budgets = Budgets::DEFAULT;

/// A unit edge given railing, between two grid points (from the building's `at`), and the
/// railing's style.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub a: (i32, i32),
    pub b: (i32, i32),
    pub style: String,
}

/// A piece where it goes: its prop, its foot (from the building's `at`, on the floor) and
/// its turn (degrees, as `mesh::placement` takes it): a span's +x along its edge, a post's
/// +x away from its point along one of its spans.
#[derive(Clone, Debug, PartialEq)]
pub struct Put {
    pub prop: String,
    pub at: Vec3,
    pub turn: f32,
}

/// Where a railing couldn't be put together: a span (its two points) or a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RailAt {
    Span((i32, i32), (i32, i32)),
    Point((i32, i32)),
}

/// A style's railing that couldn't be put together: nothing of it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unrailed {
    pub style: String,
    pub why: Why,
    pub at: Option<RailAt>,
}

impl fmt::Display for Unrailed {
    /// "The iron railing can't be put together at the point 3,1: no post there takes what
    /// its spans end with"
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let style = self.style.replace('_', " ");
        let at = match self.at {
            Some(RailAt::Span(a, b)) => format!(" at the span {},{} to {},{}", a.0, a.1, b.0, b.1),
            Some(RailAt::Point(p)) => format!(" at the point {},{}", p.0, p.1),
            None => String::new(),
        };
        match &self.why {
            Why::Conflict(c) if c.is_proof() => write!(f, "The {style} railing can't be put together{at}: no post there takes what its spans end with"),
            Why::Conflict(c) => write!(f, "The {style} railing gave up{at} after {} steps", c.stats.steps),
            Why::Build(e) => write!(f, "The {style} railing can't be put together ({e:?})"),
        }
    }
}

/// A span from its lower point to its higher one.
pub type Span = ((i32, i32), (i32, i32));

/// A style's pieces: each prop's id and its piece.
pub type Pieces<'a> = Vec<(&'a str, &'a RailingPiece)>;

/// Each point: the spans there (index, whether it's their first point), and the steps away
/// from it along them.
type Points = BTreeMap<(i32, i32), (Vec<(usize, bool)>, Vec<(i32, i32)>)>;

/// The turn that points a piece's +x along a step.
fn turn_of(d: (i32, i32)) -> f32 {
    match d {
        (1, 0) => 0.0,
        (0, 1) => 90.0,
        (-1, 0) => 180.0,
        _ => 270.0,
    }
}

/// What kind of point it is (`content::JUNCTIONS`), from the steps away from it along its
/// spans and whether it's on the outside wall.
pub fn junction(steps: &[(i32, i32)], at_wall: bool) -> &'static str {
    match steps.len() {
        0 | 1 if at_wall => "wall",
        0 | 1 => "end",
        2 if steps[0].0 == -steps[1].0 && steps[0].1 == -steps[1].1 => "line",
        2 => "corner",
        3 => "tee",
        _ => "cross",
    }
}

/// A style's edges each from its lower point to its higher one, sorted, each once.
pub fn spans(edges: &[&Edge]) -> Vec<Span> {
    let mut out: Vec<Span> = edges.iter().map(|e| if e.a <= e.b { (e.a, e.b) } else { (e.b, e.a) }).collect();
    out.sort();
    out.dedup();
    out
}

/// Each point of these spans (as `spans` gives them): the spans there (index, whether it's
/// their first point) and the steps away from it along them, in the spans' order.
fn points(spans: &[Span]) -> Points {
    let mut out: Points = BTreeMap::new();
    for (i, &(a, b)) in spans.iter().enumerate() {
        for (p, q, first) in [(a, b, true), (b, a, false)] {
            let e = out.entry(p).or_default();
            e.0.push((i, first));
            e.1.push(((q.0 - p.0).signum(), (q.1 - p.1).signum()));
        }
    }
    out
}

/// Each point of a style's railing and its kind (`junction`).
pub fn junctions(spans: &[Span], at_wall: &dyn Fn((i32, i32)) -> bool) -> BTreeMap<(i32, i32), &'static str> {
    points(spans).into_iter().map(|(p, (_, steps))| (p, junction(&steps, at_wall(p)))).collect()
}

/// A style's pieces, by id: its spans, then its posts.
pub fn pieces<'a>(content: &'a Content, style: &str) -> (Pieces<'a>, Pieces<'a>) {
    let mut all: Pieces = content.props.iter().filter_map(|p| p.railing.as_ref().filter(|r| r.style == style).map(|r| (p.id.as_str(), r))).collect();
    all.sort_by(|a, b| a.0.cmp(b.0));
    all.into_iter().partition(|(_, r)| r.is_span())
}

/// The railing for these edges, each style's from its own pieces (in style order, the
/// `k`-th style from `seed + k * 7919`). `at_wall`: is a point on the outside wall; `inset`:
/// how far a post that ends a railing against that wall stands off it (the wall's
/// thickness). Edges of a style no span piece has come back as they are, for the caller to
/// draw plainly. The first style that can't be put together fails it all.
pub fn assemble(edges: &[Edge], content: &Content, at_wall: &dyn Fn((i32, i32)) -> bool, inset: f32, seed: u64) -> Result<(Vec<Put>, Vec<Edge>), Unrailed> {
    let mut puts = vec![];
    let mut unknown = vec![];
    for (k, (style, mine)) in by_style(edges).into_iter().enumerate() {
        match one_style(style, &mine, content, at_wall, inset, style_seed(seed, k))? {
            Some(p) => puts.extend(p),
            None => unknown.extend(mine.into_iter().cloned()),
        }
    }
    Ok((puts, unknown))
}

/// The edges by style, the styles in order (the `k` of `style_seed`).
pub fn by_style(edges: &[Edge]) -> BTreeMap<&str, Vec<&Edge>> {
    let mut out: BTreeMap<&str, Vec<&Edge>> = BTreeMap::new();
    for e in edges {
        out.entry(e.style.as_str()).or_default().push(e);
    }
    out
}

/// The seed of the `k`-th style of a railing seeded `seed`.
pub fn style_seed(seed: u64, k: usize) -> u64 {
    seed.wrapping_add(k as u64 * 7919)
}

/// One style's railing on its edges: `None` when the style has no span piece (drawn plainly).
pub fn one_style(style: &str, edges: &[&Edge], content: &Content, at_wall: &dyn Fn((i32, i32)) -> bool, inset: f32, seed: u64) -> Result<Option<Vec<Put>>, Unrailed> {
    let (spans_of, posts) = pieces(content, style);
    if spans_of.is_empty() {
        return Ok(None);
    }
    let edges = spans(edges);
    if edges.is_empty() {
        return Ok(Some(vec![]));
    }
    crate::solves::RAILINGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // the variants: each span unturned, and turned round when its ends differ; then the posts
    let mut choices: Vec<(usize, bool)> = vec![];
    for (k, (_, r)) in spans_of.iter().enumerate() {
        choices.push((k, false));
        if r.ends.first() != r.ends.get(1) {
            choices.push((k, true));
        }
    }
    let n_spans = choices.len() as u32;
    let m = n_spans + posts.len() as u32;
    let mut weights: Vec<u32> = choices.iter().map(|&(k, _)| int_weight(spans_of[k].1.weight, 1)).collect();
    weights.extend(posts.iter().map(|(_, r)| int_weight(r.weight, 1)));
    // the word a span says at one of its ends: its -x end's when unturned at its first point
    let end_word = |v: u32, first: bool| -> &str {
        let (k, flipped) = choices[v as usize];
        spans_of[k].1.ends.get(if first != flipped { 0 } else { 1 }).map(String::as_str).unwrap_or("rail")
    };
    // the nodes: the spans, then the points some post stands on
    let points = points(&edges);
    let mut nodes: Vec<RailAt> = edges.iter().map(|&(a, b)| RailAt::Span(a, b)).collect();
    let mut stands: Vec<(u32, Vec<u32>)> = vec![];
    let mut ties: Vec<(u32, u32, bool)> = vec![];
    for (&p, (here, steps)) in &points {
        let kind = junction(steps, at_wall(p));
        let fit: Vec<u32> = posts.iter().enumerate().filter(|(_, (_, r))| r.at.iter().any(|a| a == kind)).map(|(k, _)| n_spans + k as u32).collect();
        // no post stands on such a point: none there, nothing to agree with
        if fit.is_empty() {
            continue;
        }
        let node = nodes.len() as u32;
        nodes.push(RailAt::Point(p));
        stands.push((node, fit));
        ties.extend(here.iter().map(|&(i, first)| (i as u32, node, first)));
    }
    let mut graph = Graph::builder(nodes.len() as u32, 4);
    // 0: a span to the post at its first end, 1: at its second; 2 and 3 back
    for &(span, post, first) in &ties {
        let d = if first { 0 } else { 1 };
        graph.edge(span, post, d).edge(post, span, d + 2);
    }
    let mut compat = Compat::builder(m, 4);
    for s in 0..n_spans {
        for p in n_spans..m {
            for (d, first) in [(0u8, true), (1, false)] {
                if posts[(p - n_spans) as usize].1.takes.iter().any(|t| t == end_word(s, first)) {
                    compat.allow(d, s, p).allow(d + 2, p, s);
                }
            }
        }
    }
    let span_variants: Vec<u32> = (0..n_spans).collect();
    let solved = (|| {
        let mut problem = Problem::new(graph.build()?, compat.build()?, weights)?;
        for i in 0..edges.len() as u32 {
            problem.pin(i, &span_variants)?;
        }
        for (node, fit) in &stands {
            problem.pin(*node, fit)?;
        }
        wfc::solve(problem, seed, BUDGETS)
    })();
    let unrailed = |why: Why, at: Option<u32>| Unrailed { style: style.to_string(), why, at: at.map(|n| nodes[n as usize]) };
    let variants = match solved {
        Err(e) => return Err(unrailed(Why::Build(e), None)),
        Ok(Err(c)) => {
            let at = c.node;
            return Err(unrailed(Why::Conflict(Box::new(c)), at));
        }
        Ok(Ok(s)) => s.variants,
    };
    let mut out = vec![];
    for (i, &(a, b)) in edges.iter().enumerate() {
        let (k, flipped) = choices[variants[i] as usize];
        let at = Vec3::new((a.0 + b.0) as f32 / 2.0, 0.0, (a.1 + b.1) as f32 / 2.0);
        let turn = turn_of(((b.0 - a.0).signum(), (b.1 - a.1).signum())) + if flipped { 180.0 } else { 0.0 };
        out.push(Put { prop: spans_of[k].0.to_string(), at, turn });
    }
    for (node, _) in &stands {
        let RailAt::Point(p) = nodes[*node as usize] else { continue };
        let steps = &points[&p].1;
        let k = (variants[*node as usize] - n_spans) as usize;
        let away = steps[0];
        let mut at = Vec3::new(p.0 as f32, 0.0, p.1 as f32);
        if junction(steps, at_wall(p)) == "wall" {
            at += Vec3::new(away.0 as f32, 0.0, away.1 as f32) * inset;
        }
        out.push(Put { prop: posts[k].0.to_string(), at, turn: turn_of(away) });
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{Prop, Space};

    fn piece(id: &str, r: RailingPiece) -> Prop {
        Prop { id: id.into(), name: id.into(), category: "railing".into(), footprint: [1, 1], height: 0.9, railing: Some(r), ..Default::default() }
    }

    fn span(ends: [&str; 2], weight: f64) -> RailingPiece {
        RailingPiece { style: "t".into(), part: "span".into(), ends: ends.iter().map(|e| e.to_string()).collect(), weight, ..Default::default() }
    }

    fn post(takes: &[&str], at: &[&str], weight: f64) -> RailingPiece {
        RailingPiece { style: "t".into(), part: "post".into(), ends: vec![], takes: takes.iter().map(|e| e.to_string()).collect(), at: at.iter().map(|e| e.to_string()).collect(), weight }
    }

    /// A style "t": a plain span, a panel that needs posts at both ends, a post for any
    /// point, a joint (no post) only where two spans are in a line, a bracket against walls.
    fn style() -> Content {
        let mut c = Content::default();
        c.props.put(piece("plain", span(["rail", "rail"], 2.0)), Space::Content);
        c.props.put(piece("panel", span(["post", "post"], 2.0)), Space::Content);
        c.props.put(piece("post", post(&["rail", "post"], &["end", "line", "corner", "tee", "cross"], 1.0)), Space::Content);
        c.props.put(piece("joint", post(&["rail"], &["line"], 3.0)), Space::Content);
        c.props.put(piece("bracket", post(&["rail", "post"], &["wall"], 1.0)), Space::Content);
        c
    }

    /// The edges round cells x 1-2, z 1 (a hole two cells long), and one from a wall.
    fn edges() -> Vec<Edge> {
        let e = |a: (i32, i32), b: (i32, i32)| Edge { a, b, style: "t".into() };
        vec![e((1, 1), (2, 1)), e((2, 1), (3, 1)), e((1, 2), (2, 2)), e((2, 2), (3, 2)), e((1, 1), (1, 2)), e((3, 1), (3, 2)), e((5, 0), (5, 1))]
    }

    #[test]
    fn the_pieces_agree_at_every_point() {
        let content = style();
        let wall = |p: (i32, i32)| p.1 == 0;
        for seed in 0..40 {
            let (puts, unknown) = assemble(&edges(), &content, &wall, 0.12, seed).unwrap();
            assert!(unknown.is_empty());
            let at = |x: f32, z: f32| puts.iter().find(|p| (p.at.x - x).abs() < 1e-4 && (p.at.z - z).abs() < 1e-4).map(|p| p.prop.as_str());
            // a span on each edge; corners and the free end posts; the wall end a bracket
            assert_eq!(puts.len(), 7 + 4 + 2 + 2, "{puts:?}");
            for corner in [(1.0, 1.0), (3.0, 1.0), (1.0, 2.0), (3.0, 2.0)] {
                assert_eq!(at(corner.0, corner.1), Some("post"), "seed {seed}: {corner:?}");
            }
            assert_eq!(at(5.0, 1.0), Some("post"), "a free end");
            assert_eq!(at(5.0, 0.12), Some("bracket"), "off the wall by its thickness");
            // a panel never meets a joint: posts at both its ends
            for p in puts.iter().filter(|p| p.prop == "panel") {
                let (dx, dz) = if p.turn % 180.0 == 0.0 { (0.5, 0.0) } else { (0.0, 0.5) };
                for end in [(p.at.x - dx, p.at.z - dz), (p.at.x + dx, p.at.z + dz)] {
                    assert_ne!(at(end.0, end.1), Some("joint"), "seed {seed}: a panel at {:?} ends at a joint", p.at);
                }
            }
        }
        // the same railing from the same seed; others vary
        let one = assemble(&edges(), &content, &wall, 0.12, 7).unwrap().0;
        assert_eq!(one, assemble(&edges(), &content, &wall, 0.12, 7).unwrap().0);
        assert!((0..40).any(|s| assemble(&edges(), &content, &wall, 0.12, s).unwrap().0 != one), "the seed changes it");
        // the order the edges come in, or either way round, changes nothing
        let mut turned: Vec<Edge> = edges().into_iter().rev().map(|e| Edge { a: e.b, b: e.a, style: e.style }).collect();
        turned.push(turned[0].clone());
        assert_eq!(assemble(&turned, &content, &wall, 0.12, 7).unwrap().0, one);
        // both line points see joints and posts over the seeds, and both kinds of span
        let all: Vec<Put> = (0..40).flat_map(|s| assemble(&edges(), &content, &wall, 0.12, s).unwrap().0).collect();
        for kind in ["joint", "panel", "plain"] {
            assert!(all.iter().any(|p| p.prop == kind), "{kind} somewhere");
        }
    }

    #[test]
    fn a_style_without_pieces_comes_back() {
        let mut odd = edges();
        odd[0].style = "nothing".into();
        let (puts, unknown) = assemble(&odd, &style(), &|_| false, 0.12, 1).unwrap();
        assert_eq!(unknown.len(), 1);
        assert_eq!(puts.iter().filter(|p| p.prop == "plain" || p.prop == "panel").count(), 6);
    }

    #[test]
    fn a_style_whose_posts_take_no_span_end_reports_a_conflict() {
        // spans that end in "rail", posts that take only "post": no post fits any point
        let mut c = Content::default();
        c.props.put(piece("plain", span(["rail", "rail"], 1.0)), Space::Content);
        c.props.put(piece("post", post(&["post"], &["end", "line", "corner", "tee", "cross", "wall"], 1.0)), Space::Content);
        let e = assemble(&edges(), &c, &|p| p.1 == 0, 0.12, 1).unwrap_err();
        assert_eq!(e.style, "t");
        let Why::Conflict(conflict) = &e.why else { panic!("{e:?}") };
        assert!(conflict.is_proof(), "{conflict:?}");
        assert!(e.at.is_some(), "{e:?}");
        assert!(e.to_string().starts_with("The t railing can't be put together at the "), "{e}");
        // a point no post stands on binds nothing: panels needing posts, posts only for ends,
        // the line point between two panels left bare
        let mut c = Content::default();
        c.props.put(piece("panel", span(["post", "post"], 1.0)), Space::Content);
        c.props.put(piece("end_post", post(&["post"], &["end", "corner", "wall"], 1.0)), Space::Content);
        let line = vec![Edge { a: (0, 1), b: (1, 1), style: "t".into() }, Edge { a: (1, 1), b: (2, 1), style: "t".into() }];
        let (puts, _) = assemble(&line, &c, &|_| false, 0.12, 1).unwrap();
        assert_eq!(puts.len(), 2 + 2, "two spans, the two end posts: {puts:?}");
    }

    #[test]
    fn integer_weights_pick_as_the_authored_ones_say() {
        // a span weighted 3 to 1 against another: picked about three times as often
        let mut c = Content::default();
        c.props.put(piece("heavy", span(["rail", "rail"], 3.0)), Space::Content);
        c.props.put(piece("light", span(["rail", "rail"], 1.0)), Space::Content);
        c.props.put(piece("post", post(&["rail"], &["end", "line"], 1.0)), Space::Content);
        let line: Vec<Edge> = (0..40).map(|x| Edge { a: (x, 0), b: (x + 1, 0), style: "t".into() }).collect();
        let heavy: usize = (0..10).map(|s| assemble(&line, &c, &|_| false, 0.12, s).unwrap().0.iter().filter(|p| p.prop == "heavy").count()).sum();
        assert!((240..360).contains(&heavy), "{heavy} of 400 heavy");
    }
}
