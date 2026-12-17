//! A node graph, as the VFX editor draws it and the user changes it: nodes (a title, rows of
//! label and value, a typed pin on either side of a row), links from an output pin to an input
//! pin, and notes (a comment, or a group's box round what it holds). Nothing here knows a VFX
//! record: what a pin's type fits is the caller's to say (`Graph::can_link`), and what a node is
//! made from and goes back to is the next layer's. A change is an `Intent` the canvas
//! (`canvas.rs`) hands back; the editor carries it out on the record (`vfx_view`) and draws the
//! graph anew, undone by snapshots (`undo.rs`). Places are in grid units of `GRID` pixels, as a
//! record's layout keeps them.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Pos2, Rect, Vec2};

pub(super) mod canvas;
pub(super) mod undo;

/// A grid unit, in pixels at zoom 1.
pub(super) const GRID: f32 = 8.0;
/// How far the canvas zooms out and in.
pub(super) const ZOOM_MIN: f32 = 0.25;
pub(super) const ZOOM_MAX: f32 = 2.0;
/// A node's title bar, each of its rows and the room under them, in pixels at zoom 1.
pub(super) const HEADER: f32 = 24.0;
pub(super) const ROW: f32 = 20.0;
const FOOT: f32 = 6.0;
/// A group's title bar (what drags it) and its resize corner.
pub(super) const GROUP_BAR: f32 = 22.0;
pub(super) const CORNER: f32 = 12.0;

/// A pin: its id (unique in its node) and its type's name.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Pin {
    pub id: String,
    pub ty: String,
}

/// A row of a node: what it is, its value as text, and its pins.
#[derive(Clone, Debug, PartialEq, Default)]
pub(super) struct Row {
    pub label: String,
    pub value: String,
    pub input: Option<Pin>,
    pub output: Option<Pin>,
}

/// A node: its id, title (a `badge` beside it), where it is and how wide (grid units), its
/// header's colour and its rows. A `fixed` one can't be deleted (what the record must have); a
/// `ghost` is drawn dimmed (what's inherited, read only).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Node {
    pub id: String,
    pub title: String,
    pub badge: String,
    pub at: [i32; 2],
    pub width: i32,
    pub colour: [u8; 3],
    pub rows: Vec<Row>,
    pub fixed: bool,
    pub ghost: bool,
}

impl Node {
    /// Where it is drawn, in the canvas's pixels at zoom 1.
    pub fn rect(&self) -> Rect {
        Rect::from_min_size(grid_pos(self.at), Vec2::new(self.width as f32 * GRID, HEADER + self.rows.len() as f32 * ROW + FOOT))
    }

    /// Where one of its pins is, and whether it's an output.
    pub fn pin_pos(&self, pin: &str) -> Option<(Pos2, bool)> {
        let r = self.rect();
        self.rows.iter().enumerate().find_map(|(i, row)| {
            let y = r.min.y + HEADER + ROW * (i as f32 + 0.5);
            if row.input.as_ref().is_some_and(|p| p.id == pin) {
                Some((Pos2::new(r.min.x, y), false))
            } else if row.output.as_ref().is_some_and(|p| p.id == pin) {
                Some((Pos2::new(r.max.x, y), true))
            } else {
                None
            }
        })
    }

    pub fn pin(&self, pin: &str) -> Option<&Pin> {
        self.rows.iter().flat_map(|r| r.input.iter().chain(r.output.iter())).find(|p| p.id == pin)
    }
}

/// A pin of a node.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct PinRef {
    pub node: String,
    pub pin: String,
}

impl PinRef {
    pub fn new(node: &str, pin: &str) -> PinRef {
        PinRef { node: node.into(), pin: pin.into() }
    }
}

/// A link, from an output to an input.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Link {
    pub from: PinRef,
    pub to: PinRef,
}

/// A note on the canvas: a comment (`size` zero: its text where it is) or a group (a box of
/// `size` grid units, its text the title; what's wholly inside moves with it).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Note {
    pub id: String,
    pub text: String,
    pub at: [i32; 2],
    pub size: [i32; 2],
    pub colour: [u8; 3],
}

impl Note {
    pub fn is_group(&self) -> bool {
        self.size != [0, 0]
    }

    /// Where it is drawn: a group's box, a comment's text as it would about take up.
    pub fn rect(&self) -> Rect {
        let size = if self.is_group() {
            Vec2::new(self.size[0] as f32, self.size[1] as f32) * GRID
        } else {
            let lines = self.text.lines().count().max(1);
            let widest = self.text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
            Vec2::new((widest as f32 * 7.0 + 16.0).max(96.0), lines as f32 * 18.0 + 8.0)
        };
        Rect::from_min_size(grid_pos(self.at), size)
    }
}

/// What can be selected.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Item {
    Node(String),
    Note(String),
    Link(Link),
}

/// A change the canvas asks for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Intent {
    /// nodes and notes moved by so many grid units
    Move { items: Vec<Item>, by: [i32; 2] },
    Link(Link),
    Unlink(Link),
    Delete(Vec<Item>),
    AddNote(Note),
    EditNote { id: String, text: String },
    ResizeNote { id: String, size: [i32; 2] },
    /// a node double-clicked: what it stands for opened (the next layer's to say what)
    Open(String),
    Undo,
    Redo,
}

/// The graph drawn.
#[derive(Clone, Debug, PartialEq, Default)]
pub(super) struct Graph {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub notes: Vec<Note>,
    /// what's wrong with a node, by its id (the caller's words, each with the pin it's about, or
    /// ""): drawn on it, said when it's hovered
    pub problems: BTreeMap<String, Vec<(String, String)>>,
}

impl Graph {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn note(&self, id: &str) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    /// A pin, and whether it's an output.
    pub fn pin(&self, p: &PinRef) -> Option<(&Pin, bool)> {
        let node = self.node(&p.node)?;
        Some((node.pin(&p.pin)?, node.pin_pos(&p.pin)?.1))
    }

    /// Whether a link may go between `a` and `b` (dragged from either end): the link, from the
    /// output to the input, or why not. Two outputs, two inputs or one node's own pins never
    /// link; else `fits` (the output's pin, the input's) says, with its reason.
    pub fn can_link(&self, a: &PinRef, b: &PinRef, fits: impl Fn(&Pin, &Pin) -> Result<(), String>) -> Result<Link, String> {
        let (Some((pa, a_out)), Some((pb, b_out))) = (self.pin(a), self.pin(b)) else {
            return Err("no such pin".into());
        };
        if a.node == b.node {
            return Err("a node doesn't link to itself".into());
        }
        if a_out == b_out {
            return Err(if a_out { "two outputs don't link" } else { "two inputs don't link" }.into());
        }
        let (from, to, out_pin, in_pin) = if a_out { (a, b, pa, pb) } else { (b, a, pb, pa) };
        fits(out_pin, in_pin)?;
        Ok(Link { from: from.clone(), to: to.clone() })
    }

    /// The link into an input, if there is one.
    pub fn link_into(&self, to: &PinRef) -> Option<&Link> {
        self.links.iter().find(|l| l.to == *to)
    }

    /// Carries a change out: whether anything changed. One link goes into an input (a new one
    /// replaces it), as many as like out of an output. Deleting leaves `fixed` nodes and takes
    /// their links with the nodes it deletes. Undo, Redo and Open aren't the graph's to do. (The
    /// editor carries changes out on the record, `vfx_view::apply`, and draws the graph anew:
    /// this is what a change means to a graph on its own, kept for its tests.)
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn apply(&mut self, intent: &Intent) -> bool {
        match intent {
            Intent::Move { items, by } => {
                if *by == [0, 0] {
                    return false;
                }
                let mut moved = false;
                for item in items {
                    let at = match item {
                        Item::Node(id) => self.nodes.iter_mut().find(|n| n.id == *id).map(|n| &mut n.at),
                        Item::Note(id) => self.notes.iter_mut().find(|n| n.id == *id).map(|n| &mut n.at),
                        Item::Link(_) => None,
                    };
                    if let Some(at) = at {
                        *at = [at[0] + by[0], at[1] + by[1]];
                        moved = true;
                    }
                }
                moved
            }
            Intent::Link(l) => {
                if self.links.contains(l) || self.pin(&l.from).is_none_or(|p| !p.1) || self.pin(&l.to).is_none_or(|p| p.1) {
                    return false;
                }
                self.links.retain(|k| k.to != l.to);
                self.links.push(l.clone());
                true
            }
            Intent::Unlink(l) => {
                let n = self.links.len();
                self.links.retain(|k| k != l);
                self.links.len() != n
            }
            Intent::Delete(items) => {
                let nodes: BTreeSet<&str> = items.iter().filter_map(|i| if let Item::Node(id) = i { Some(id.as_str()) } else { None }).filter(|id| self.node(id).is_some_and(|n| !n.fixed)).collect();
                let notes: BTreeSet<&str> = items.iter().filter_map(|i| if let Item::Note(id) = i { Some(id.as_str()) } else { None }).collect();
                let links: BTreeSet<&Link> = items.iter().filter_map(|i| if let Item::Link(l) = i { Some(l) } else { None }).collect();
                let before = (self.nodes.len(), self.notes.len(), self.links.len());
                self.links.retain(|l| !links.contains(l) && !nodes.contains(l.from.node.as_str()) && !nodes.contains(l.to.node.as_str()));
                self.nodes.retain(|n| !nodes.contains(n.id.as_str()));
                self.notes.retain(|n| !notes.contains(n.id.as_str()));
                before != (self.nodes.len(), self.notes.len(), self.links.len())
            }
            Intent::AddNote(note) => {
                if self.note(&note.id).is_some() {
                    return false;
                }
                self.notes.push(note.clone());
                true
            }
            Intent::EditNote { id, text } => match self.notes.iter_mut().find(|n| n.id == *id) {
                Some(n) if n.text != *text => {
                    n.text = text.clone();
                    true
                }
                _ => false,
            },
            Intent::ResizeNote { id, size } => match self.notes.iter_mut().find(|n| n.id == *id && n.is_group()) {
                Some(n) if n.size != *size => {
                    n.size = [size[0].max(4), size[1].max(4)];
                    true
                }
                _ => false,
            },
            Intent::Open(_) | Intent::Undo | Intent::Redo => false,
        }
    }

    /// What a group holds: the nodes and groups wholly inside its box, the comments that start
    /// inside it (itself left out).
    pub fn members(&self, group: &str) -> Vec<Item> {
        let Some(g) = self.note(group).filter(|g| g.is_group()) else {
            return vec![];
        };
        let r = g.rect();
        let nodes = self.nodes.iter().filter(|n| r.contains_rect(n.rect())).map(|n| Item::Node(n.id.clone()));
        let notes = self.notes.iter().filter(|n| n.id != g.id && if n.is_group() { r.contains_rect(n.rect()) } else { r.contains(grid_pos(n.at)) }).map(|n| Item::Note(n.id.clone()));
        nodes.chain(notes).collect()
    }

    /// What dragging `items` moves: them, and what the groups among them hold.
    pub fn moved_with(&self, items: &BTreeSet<Item>) -> Vec<Item> {
        let mut all: BTreeSet<Item> = items.iter().filter(|i| !matches!(i, Item::Link(_))).cloned().collect();
        for i in items {
            if let Item::Note(id) = i {
                all.extend(self.members(id));
            }
        }
        all.into_iter().collect()
    }

    /// An id for a new note, `prefix` and the first number free.
    pub fn fresh_note_id(&self, prefix: &str) -> String {
        (1..).map(|n| format!("{prefix}{n}")).find(|id| self.note(id).is_none()).unwrap_or_default()
    }

    /// A group round `items` (their box, a margin round it and room for its title), or none
    /// when they're no nodes or notes.
    pub fn group_around(&self, items: &BTreeSet<Item>, id: String, text: String) -> Option<Note> {
        let r = items
            .iter()
            .filter_map(|i| match i {
                Item::Node(id) => self.node(id).map(Node::rect),
                Item::Note(id) => self.note(id).map(Note::rect),
                Item::Link(_) => None,
            })
            .reduce(|a, b| a.union(b))?;
        let min = snap_floor(r.min - Vec2::new(2.0 * GRID, GROUP_BAR + 2.0 * GRID));
        let max = snap_ceil(r.max + Vec2::splat(2.0 * GRID));
        Some(Note { id, text, at: min, size: [max[0] - min[0], max[1] - min[1]], colour: [90, 120, 170] })
    }

    /// The box round everything, if there's anything.
    pub fn bounds(&self) -> Option<Rect> {
        self.nodes.iter().map(Node::rect).chain(self.notes.iter().map(Note::rect)).reduce(|a, b| a.union(b))
    }

    /// Whether an item is still there (a selection is pruned after a change).
    pub fn has(&self, item: &Item) -> bool {
        match item {
            Item::Node(id) => self.node(id).is_some(),
            Item::Note(id) => self.note(id).is_some(),
            Item::Link(l) => self.links.contains(l),
        }
    }
}

/// A place on the grid, in pixels at zoom 1.
pub(super) fn grid_pos(at: [i32; 2]) -> Pos2 {
    Pos2::new(at[0] as f32 * GRID, at[1] as f32 * GRID)
}

/// Pixels at zoom 1 to the nearest grid place.
pub(super) fn snap(v: Vec2) -> [i32; 2] {
    [(v.x / GRID).round() as i32, (v.y / GRID).round() as i32]
}

fn snap_floor(p: Pos2) -> [i32; 2] {
    [(p.x / GRID).floor() as i32, (p.y / GRID).floor() as i32]
}

fn snap_ceil(p: Pos2) -> [i32; 2] {
    [(p.x / GRID).ceil() as i32, (p.y / GRID).ceil() as i32]
}

/// The pan that keeps the canvas point under `at` (screen, from the canvas's corner) where it
/// is as the zoom goes from `zoom` to `new_zoom` (kept within its bounds); and that zoom.
pub(super) fn zoom_about(pan: Vec2, zoom: f32, new_zoom: f32, at: Vec2) -> (Vec2, f32) {
    let z = new_zoom.clamp(ZOOM_MIN, ZOOM_MAX);
    let point = (at - pan) / zoom;
    (at - point * z, z)
}

/// The pan and zoom that show all of `bounds` in a canvas `size` big, a margin round it; never
/// closer than 1.
pub(super) fn fit(bounds: Rect, size: Vec2) -> (Vec2, f32) {
    let margin = 24.0;
    let room = (size - Vec2::splat(2.0 * margin)).max(Vec2::splat(1.0));
    let z = (room.x / bounds.width().max(1.0)).min(room.y / bounds.height().max(1.0)).clamp(ZOOM_MIN, 1.0);
    let pan = size / 2.0 - bounds.center().to_vec2() * z;
    (pan, z)
}

/// A type's colour, for its pins and links: the usual ones by name, any other from its name.
pub(super) fn type_colour(ty: &str) -> [u8; 3] {
    match ty {
        "float" => [140, 210, 120],
        "int" => [90, 200, 200],
        "bool" => [220, 90, 90],
        "vec2" => [230, 200, 90],
        "vec3" => [240, 170, 60],
        "color" => [230, 120, 200],
        "enum" => [150, 140, 230],
        "event" => [240, 240, 240],
        _ => {
            let h = ty.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
            [100 + (h & 0x7f) as u8, 100 + ((h >> 8) & 0x7f) as u8, 100 + ((h >> 16) & 0x7f) as u8]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(id: &str, ty: &str) -> Option<Pin> {
        Some(Pin { id: id.into(), ty: ty.into() })
    }

    fn node(id: &str, at: [i32; 2], rows: Vec<Row>) -> Node {
        Node { id: id.into(), title: id.into(), badge: String::new(), at, width: 20, colour: [80, 80, 80], rows, fixed: false, ghost: false }
    }

    /// a: outputs a float and an int; b: takes a float and a colour, gives a float
    fn graph() -> Graph {
        let a = node("a", [0, 0], vec![Row { label: "x".into(), output: pin("x", "float"), ..Default::default() }, Row { label: "n".into(), output: pin("n", "int"), ..Default::default() }]);
        let b = node("b", [40, 0], vec![Row { label: "in".into(), input: pin("in", "float"), output: pin("out", "float"), ..Default::default() }, Row { label: "tint".into(), input: pin("tint", "color"), ..Default::default() }]);
        Graph { nodes: vec![a, b], ..Default::default() }
    }

    /// same type, or a float taking an int
    fn fits(out: &Pin, input: &Pin) -> Result<(), String> {
        if out.ty == input.ty || (out.ty == "int" && input.ty == "float") {
            Ok(())
        } else {
            Err(format!("a {} doesn't go into a {}", out.ty, input.ty))
        }
    }

    #[test]
    fn links_go_from_an_output_to_an_input_that_fits() {
        let g = graph();
        let want = Link { from: PinRef::new("a", "x"), to: PinRef::new("b", "in") };
        assert_eq!(g.can_link(&PinRef::new("a", "x"), &PinRef::new("b", "in"), fits), Ok(want.clone()));
        // dragged from the input's end, the same link
        assert_eq!(g.can_link(&PinRef::new("b", "in"), &PinRef::new("a", "x"), fits), Ok(want));
        // an int into a float fits; a float into a colour doesn't, with the caller's reason
        assert!(g.can_link(&PinRef::new("a", "n"), &PinRef::new("b", "in"), fits).is_ok());
        assert_eq!(g.can_link(&PinRef::new("a", "x"), &PinRef::new("b", "tint"), fits), Err("a float doesn't go into a color".into()));
        // never two outputs, two inputs, a node to itself or a pin that isn't there
        assert_eq!(g.can_link(&PinRef::new("a", "x"), &PinRef::new("b", "out"), fits), Err("two outputs don't link".into()));
        assert_eq!(g.can_link(&PinRef::new("b", "in"), &PinRef::new("b", "tint"), fits), Err("a node doesn't link to itself".into()));
        let mut c = graph();
        c.nodes.push(node("c", [80, 0], vec![Row { input: pin("in", "float"), ..Default::default() }]));
        assert_eq!(c.can_link(&PinRef::new("b", "in"), &PinRef::new("c", "in"), fits), Err("two inputs don't link".into()));
        assert!(g.can_link(&PinRef::new("a", "nope"), &PinRef::new("b", "in"), fits).is_err());
    }

    #[test]
    fn an_input_takes_one_link_and_an_output_many() {
        let mut g = graph();
        g.nodes.push(node("c", [80, 0], vec![Row { input: pin("in", "float"), ..Default::default() }]));
        let x_b = Link { from: PinRef::new("a", "x"), to: PinRef::new("b", "in") };
        let n_b = Link { from: PinRef::new("a", "n"), to: PinRef::new("b", "in") };
        let x_c = Link { from: PinRef::new("a", "x"), to: PinRef::new("c", "in") };
        assert!(g.apply(&Intent::Link(x_b.clone())));
        assert!(!g.apply(&Intent::Link(x_b.clone())), "already there");
        assert!(g.apply(&Intent::Link(x_c.clone())));
        assert_eq!(g.links, [x_b.clone(), x_c.clone()], "an output fans out");
        assert!(g.apply(&Intent::Link(n_b.clone())));
        assert_eq!(g.links, [x_c.clone(), n_b.clone()], "the new link into b.in replaced the old");
        // backwards (input to output) isn't applied
        assert!(!g.apply(&Intent::Link(Link { from: PinRef::new("b", "in"), to: PinRef::new("a", "x") })));
        assert!(g.apply(&Intent::Unlink(x_c)));
        assert_eq!(g.links, [n_b]);
    }

    #[test]
    fn delete_keeps_fixed_nodes_and_takes_links_with_the_nodes() {
        let mut g = graph();
        g.nodes[0].fixed = true;
        g.apply(&Intent::Link(Link { from: PinRef::new("a", "x"), to: PinRef::new("b", "in") }));
        assert!(!g.apply(&Intent::Delete(vec![Item::Node("a".into())])), "a is fixed");
        assert!(g.apply(&Intent::Delete(vec![Item::Node("a".into()), Item::Node("b".into())])));
        assert_eq!(g.nodes.len(), 1);
        assert!(g.links.is_empty(), "b's link went with it");
    }

    #[test]
    fn places_snap_to_the_nearest_grid_point() {
        assert_eq!(snap(Vec2::new(11.9, -4.1)), [1, -1]);
        assert_eq!(snap(Vec2::new(3.9, 4.1)), [0, 1]);
        let mut g = graph();
        assert!(g.apply(&Intent::Move { items: vec![Item::Node("a".into()), Item::Link(Link { from: PinRef::new("a", "x"), to: PinRef::new("b", "in") })], by: [2, -3] }));
        assert_eq!(g.nodes[0].at, [2, -3]);
        assert!(!g.apply(&Intent::Move { items: vec![Item::Node("a".into())], by: [0, 0] }));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let (pan, zoom) = (Vec2::new(30.0, -20.0), 1.0);
        let at = Vec2::new(200.0, 150.0);
        let under = (at - pan) / zoom;
        let (pan2, zoom2) = zoom_about(pan, zoom, 1.5, at);
        assert_eq!(zoom2, 1.5);
        assert!((pan2 + under * zoom2 - at).length() < 1e-4);
        assert_eq!(zoom_about(pan, zoom, 9.0, at).1, ZOOM_MAX);
        assert_eq!(zoom_about(pan, zoom, 0.01, at).1, ZOOM_MIN);
        // fitting shows the whole box, centred, never closer than 1
        let b = Rect::from_min_size(Pos2::new(100.0, 100.0), Vec2::new(200.0, 100.0));
        let (pan, z) = fit(b, Vec2::new(800.0, 600.0));
        assert_eq!(z, 1.0);
        assert!((pan + b.center().to_vec2() * z - Vec2::new(400.0, 300.0)).length() < 1e-4);
        assert_eq!(fit(Rect::from_min_size(Pos2::ZERO, Vec2::splat(4000.0)), Vec2::new(800.0, 600.0)).1, ZOOM_MIN, "never farther than the least zoom");
    }

    #[test]
    fn a_group_holds_what_is_wholly_inside_it() {
        let mut g = graph();
        // round a (0..160 x 0..70 at zoom 1), not b (at 320)
        let group = g.group_around(&[Item::Node("a".into())].into(), "g1".into(), "Group".into()).unwrap();
        assert!(group.rect().contains_rect(g.nodes[0].rect()));
        g.apply(&Intent::AddNote(group));
        // a comment by its corner, a group inside it, one straddling its edge left out
        g.notes.push(Note { id: "c1".into(), text: "about a".into(), at: [1, 1], size: [0, 0], colour: [0; 3] });
        g.notes.push(Note { id: "g2".into(), text: String::new(), at: [0, 0], size: [4, 4], colour: [0; 3] });
        g.notes.push(Note { id: "g3".into(), text: String::new(), at: [10, 0], size: [40, 4], colour: [0; 3] });
        let m = g.members("g1");
        assert_eq!(m, [Item::Node("a".into()), Item::Note("c1".into()), Item::Note("g2".into())]);
        // dragging the group moves it and them
        let moved = g.moved_with(&[Item::Note("g1".into())].into());
        assert_eq!(moved.len(), 4);
        assert!(g.members("a").is_empty() && g.members("c1").is_empty(), "not groups");
        assert_eq!(g.fresh_note_id("g"), "g4");
    }

    #[test]
    fn a_resized_group_keeps_a_least_size() {
        let mut g = graph();
        g.notes.push(Note { id: "g".into(), text: String::new(), at: [0, 0], size: [10, 10], colour: [0; 3] });
        assert!(g.apply(&Intent::ResizeNote { id: "g".into(), size: [1, 30] }));
        assert_eq!(g.notes[0].size, [4, 30]);
        assert!(g.apply(&Intent::EditNote { id: "g".into(), text: "Sparks".into() }));
        assert!(!g.apply(&Intent::EditNote { id: "g".into(), text: "Sparks".into() }));
    }
}
