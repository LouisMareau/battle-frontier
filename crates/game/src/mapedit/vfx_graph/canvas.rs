//! The graph's canvas: a grid that pans and zooms, the graph drawn on it, and what the pointer
//! and the keys do there, handed back as `Intent`s (the caller applies them, with Undo). The
//! canvas is one widget: what's under the pointer is found by its geometry (`hit`), so the same
//! sums draw it and pick from it, at any zoom.
//!
//! - The wheel (or a pinch) zooms about the pointer; a middle or right drag, or a left one with
//!   Space held, pans.
//! - A click picks a node, a note or a link (Shift adds or takes away); a click on nothing picks
//!   nothing. A left drag on nothing draws a box round what to pick.
//! - Dragging a node or a note moves what's picked (a group takes what it holds), snapped to
//!   the grid; a group's corner resizes it.
//! - Dragging from a pin draws a link, let go on a pin it fits (the caller's `fits`, its reason
//!   shown when it doesn't); dragging a linked input's end takes its link off, to elsewhere or
//!   nowhere.
//! - A node double-clicked opens (`Intent::Open`); a note double-clicked is typed into.
//! - With the canvas focused (any press on it): Delete or Backspace deletes what's picked,
//!   Ctrl+Z undoes, Ctrl+Shift+Z or Ctrl+Y redoes, Ctrl+A picks everything, Escape nothing.
//!
//! Marks for the checks, in the window's pixels: `<prefix>Canvas`, `<prefix>Node_<id>` (its
//! title bar), `<prefix>Pin_<node>_<pin>`, `<prefix>Note_<id>`, `<prefix>Corner_<id>`.

use std::collections::BTreeSet;

use egui::{epaint::CubicBezierShape, Align2, Color32, CornerRadius, FontId, Key, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use super::{grid_pos, snap, type_colour, zoom_about, Graph, Intent, Item, Link, Note, Pin, PinRef, CORNER, GRID, GROUP_BAR, HEADER, ROW};

/// What's picked on the canvas, and how the user looks at it.
pub(in crate::mapedit) struct View {
    pub pan: Vec2,
    pub zoom: f32,
    pub selected: BTreeSet<Item>,
    /// why the last link let go wasn't made
    pub refused: Option<String>,
    /// the canvas's size, last drawn
    pub size: Vec2,
    /// fit what's drawn next frame (a graph opened, Fit)
    pub fit_next: bool,
    drag: Option<Drag>,
    /// a note being typed into: its id and text
    editing: Option<(String, String)>,
}

impl Default for View {
    fn default() -> Self {
        View { pan: Vec2::splat(24.0), zoom: 1.0, selected: BTreeSet::new(), refused: None, size: Vec2::ZERO, fit_next: true, drag: None, editing: None }
    }
}

impl View {
    /// What's picked and no longer there let go (after a change).
    pub fn prune(&mut self, graph: &Graph) {
        self.selected.retain(|i| graph.has(i));
    }
}

/// What a drag is doing.
enum Drag {
    Pan,
    /// these, so far (pixels at zoom 1)
    Move { items: Vec<Item>, by: Vec2 },
    /// a link drawn from this pin (an output, or an input); when an input's link was picked
    /// up, that link (taken off when it's let go elsewhere)
    Link { from: PinRef, was: Option<Link> },
    /// a box drawn from here (pixels at zoom 1)
    Band { from: Pos2 },
    Resize { id: String, by: Vec2 },
}

/// What's at a point of the canvas.
#[derive(Debug, PartialEq)]
enum Hit {
    Pin(PinRef),
    Node(String),
    Note(String),
    Corner(String),
    Link(Link),
    Nothing,
}

/// How near (window pixels) a pin or a link is hit.
const PIN_HIT: f32 = 8.0;
const LINK_HIT: f32 = 5.0;
/// A pin's radius at zoom 1.
const PIN_R: f32 = 4.5;
/// Below this zoom rows show their pins, not their words.
const WORDS_FROM: f32 = 0.45;
const PICKED: Color32 = Color32::from_rgb(255, 200, 90);
/// A node the content check says something of: its edge, its count, its rows' labels.
const WRONG: Color32 = Color32::from_rgb(230, 90, 80);

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A link's curve, from an output's point to an input's (window pixels).
fn curve(a: Pos2, b: Pos2, zoom: f32) -> [Pos2; 4] {
    let dx = ((b.x - a.x).abs() / 2.0).max(40.0 * zoom);
    [a, a + Vec2::new(dx, 0.0), b - Vec2::new(dx, 0.0), b]
}

fn near_curve(c: [Pos2; 4], p: Pos2, d: f32) -> bool {
    let at = |t: f32| {
        let u = 1.0 - t;
        (c[0].to_vec2() * (u * u * u) + c[1].to_vec2() * (3.0 * u * u * t) + c[2].to_vec2() * (3.0 * u * t * t) + c[3].to_vec2() * (t * t * t)).to_pos2()
    };
    let mut last = c[0];
    (1..=24).any(|i| {
        let next = at(i as f32 / 24.0);
        let seg = next - last;
        let t = if seg.length_sq() > 0.0 { ((p - last).dot(seg) / seg.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
        let hit = (last + seg * t).distance(p) <= d;
        last = next;
        hit
    })
}

/// Where the canvas's pixels at zoom 1 are in the window, and back.
#[derive(Clone, Copy)]
struct Frame {
    origin: Pos2,
    pan: Vec2,
    zoom: f32,
}

impl Frame {
    fn screen(&self, p: Pos2) -> Pos2 {
        self.origin + self.pan + p.to_vec2() * self.zoom
    }

    fn scene(&self, p: Pos2) -> Pos2 {
        ((p - self.origin - self.pan) / self.zoom).to_pos2()
    }

    fn rect(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.screen(r.min), self.screen(r.max))
    }
}

/// What's at window point `p`: pins first, then nodes (the last drawn on top), comments,
/// groups' corners and title bars, links.
fn hit(graph: &Graph, f: Frame, p: Pos2) -> Hit {
    let s = f.scene(p);
    for n in graph.nodes.iter().rev() {
        for row in &n.rows {
            for pin in row.input.iter().chain(row.output.iter()) {
                if let Some((at, _)) = n.pin_pos(&pin.id) {
                    if f.screen(at).distance(p) <= PIN_HIT {
                        return Hit::Pin(PinRef::new(&n.id, &pin.id));
                    }
                }
            }
        }
    }
    if let Some(n) = graph.nodes.iter().rev().find(|n| n.rect().contains(s)) {
        return Hit::Node(n.id.clone());
    }
    if let Some(n) = graph.notes.iter().rev().find(|n| !n.is_group() && n.rect().contains(s)) {
        return Hit::Note(n.id.clone());
    }
    for n in graph.notes.iter().rev().filter(|n| n.is_group()) {
        let r = n.rect();
        if Rect::from_min_max(r.max - Vec2::splat(CORNER), r.max).contains(s) {
            return Hit::Corner(n.id.clone());
        }
        if Rect::from_min_max(r.min, Pos2::new(r.max.x, r.min.y + GROUP_BAR)).contains(s) {
            return Hit::Note(n.id.clone());
        }
    }
    for l in &graph.links {
        if let (Some(a), Some(b)) = (graph.node(&l.from.node).and_then(|n| n.pin_pos(&l.from.pin)), graph.node(&l.to.node).and_then(|n| n.pin_pos(&l.to.pin))) {
            if near_curve(curve(f.screen(a.0), f.screen(b.0), f.zoom), p, LINK_HIT) {
                return Hit::Link(l.clone());
            }
        }
    }
    Hit::Nothing
}

/// Picks `item`: alone, or (Shift) added or taken away.
fn pick(sel: &mut BTreeSet<Item>, item: Item, shift: bool) {
    if !shift {
        sel.clear();
        sel.insert(item);
    } else if !sel.remove(&item) {
        sel.insert(item);
    }
}

fn set_mark(name: &str, at: Pos2) {
    crate::platform::set_hook(&mark_name(name), &format!("{:.0},{:.0}", at.x, at.y));
}

/// A mark's name as the page can keep it: a node's id may hold `/` and `#` (an emitter's lists'
/// entries), which a data attribute can't, so they're `_`.
pub(in crate::mapedit) fn mark_name(name: &str) -> String {
    name.replace(['/', '#'], "_")
}

/// The canvas, filling what's left of `ui`: the graph drawn and the user's changes to it.
/// Whether the canvas has the keyboard is its response's `has_focus`.
pub(in crate::mapedit) fn show(ui: &mut egui::Ui, salt: &str, graph: &Graph, view: &mut View, fits: impl Fn(&Pin, &Pin) -> Result<(), String>, prefix: &str) -> (Vec<Intent>, egui::Response) {
    let size = ui.available_size().max(Vec2::new(160.0, 120.0));
    let (_, outer) = ui.allocate_space(size);
    let resp = ui.interact(outer, ui.id().with(salt), Sense::click_and_drag());
    view.size = size;
    if std::mem::take(&mut view.fit_next) {
        if let Some(b) = graph.bounds() {
            (view.pan, view.zoom) = super::fit(b, size);
        }
    }
    let mut out = vec![];
    let (shift, space) = ui.input(|i| (i.modifiers.shift, i.key_down(Key::Space)));
    let pointer = ui.input(|i| i.pointer.interact_pos());
    if resp.is_pointer_button_down_on() || resp.clicked() || resp.drag_started() {
        resp.request_focus();
    }

    // zoom: the wheel or a pinch, about the pointer
    if let (true, Some(at)) = (resp.hovered(), ui.input(|i| i.pointer.hover_pos())) {
        let factor = ui.input(|i| {
            i.events.iter().fold(1.0f32, |f, e| match e {
                egui::Event::MouseWheel { unit, delta, .. } => {
                    let steps = match unit {
                        egui::MouseWheelUnit::Point => delta.y / 50.0,
                        egui::MouseWheelUnit::Line => delta.y,
                        egui::MouseWheelUnit::Page => delta.y * 4.0,
                    };
                    f * 1.1f32.powf(steps)
                }
                egui::Event::Zoom(z) => f * z,
                _ => f,
            })
        });
        if factor != 1.0 {
            (view.pan, view.zoom) = zoom_about(view.pan, view.zoom, view.zoom * factor, at - outer.min);
        }
        ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
    }
    let f = Frame { origin: outer.min, pan: view.pan, zoom: view.zoom };

    // a drag begun: what it does is what's where it began
    if resp.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin()).or(pointer).unwrap_or(outer.center());
        let primary = resp.drag_started_by(PointerButton::Primary);
        view.refused = None;
        view.drag = Some(if !primary || space {
            Drag::Pan
        } else {
            match hit(graph, f, origin) {
                Hit::Pin(p) => match graph.pin(&p) {
                    Some((_, false)) => match graph.link_into(&p) {
                        Some(l) => Drag::Link { from: l.from.clone(), was: Some(l.clone()) },
                        None => Drag::Link { from: p, was: None },
                    },
                    _ => Drag::Link { from: p, was: None },
                },
                Hit::Node(id) => {
                    let item = Item::Node(id);
                    if !view.selected.contains(&item) {
                        pick(&mut view.selected, item, shift);
                    }
                    Drag::Move { items: graph.moved_with(&view.selected), by: Vec2::ZERO }
                }
                Hit::Note(id) => {
                    let item = Item::Note(id);
                    if !view.selected.contains(&item) {
                        pick(&mut view.selected, item, shift);
                    }
                    Drag::Move { items: graph.moved_with(&view.selected), by: Vec2::ZERO }
                }
                Hit::Corner(id) => Drag::Resize { id, by: Vec2::ZERO },
                Hit::Link(_) | Hit::Nothing => {
                    if !shift {
                        view.selected.clear();
                    }
                    Drag::Band { from: f.scene(origin) }
                }
            }
        });
    }
    if resp.dragged() {
        let d = resp.drag_delta();
        match &mut view.drag {
            Some(Drag::Pan) => view.pan += d,
            Some(Drag::Move { by, .. }) | Some(Drag::Resize { by, .. }) => *by += d / view.zoom,
            _ => {}
        }
    }
    let f = Frame { origin: outer.min, pan: view.pan, zoom: view.zoom };
    if resp.drag_stopped() {
        match view.drag.take() {
            Some(Drag::Move { items, by }) => {
                let by = snap(by);
                if by != [0, 0] {
                    out.push(Intent::Move { items, by });
                }
            }
            Some(Drag::Resize { id, by }) => {
                if let Some(n) = graph.note(&id) {
                    let by = snap(by);
                    out.push(Intent::ResizeNote { id, size: [n.size[0] + by[0], n.size[1] + by[1]] });
                }
            }
            Some(Drag::Link { from, was }) => {
                let target = pointer.map(|p| hit(graph, f, p));
                match target {
                    Some(Hit::Pin(to)) if was.as_ref().is_some_and(|w| w.to == to) => {}
                    Some(Hit::Pin(to)) => match graph.can_link(&from, &to, &fits) {
                        Ok(l) => {
                            out.extend(was.map(Intent::Unlink));
                            out.push(Intent::Link(l));
                        }
                        Err(why) => view.refused = Some(why),
                    },
                    _ => out.extend(was.map(Intent::Unlink)),
                }
            }
            Some(Drag::Band { from }) => {
                if let Some(p) = pointer {
                    let band = Rect::from_two_pos(from, f.scene(p));
                    view.selected.extend(graph.nodes.iter().filter(|n| band.intersects(n.rect())).map(|n| Item::Node(n.id.clone())));
                    view.selected.extend(graph.notes.iter().filter(|n| if n.is_group() { band.contains_rect(n.rect()) } else { band.intersects(n.rect()) }).map(|n| Item::Note(n.id.clone())));
                }
            }
            Some(Drag::Pan) | None => {}
        }
    }

    // clicks: pick; double clicks: open a node, type into a note
    if resp.clicked() {
        if let Some(p) = pointer {
            match hit(graph, f, p) {
                Hit::Node(id) => pick(&mut view.selected, Item::Node(id), shift),
                Hit::Note(id) | Hit::Corner(id) => pick(&mut view.selected, Item::Note(id), shift),
                Hit::Link(l) => pick(&mut view.selected, Item::Link(l), shift),
                Hit::Pin(_) => {}
                Hit::Nothing => {
                    if !shift {
                        view.selected.clear();
                    }
                }
            }
        }
    }
    if resp.double_clicked() {
        if let Some(p) = pointer {
            match hit(graph, f, p) {
                Hit::Node(id) => out.push(Intent::Open(id)),
                Hit::Note(id) => {
                    let text = graph.note(&id).map(|n| n.text.clone()).unwrap_or_default();
                    view.editing = Some((id, text));
                }
                _ => {}
            }
        }
    }

    // the keys, while the canvas has them
    if resp.has_focus() {
        let keys: Vec<(Key, egui::Modifiers)> = ui.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, modifiers, .. } = e { Some((*key, *modifiers)) } else { None }).collect());
        for (key, m) in keys {
            match key {
                Key::Delete | Key::Backspace if !view.selected.is_empty() => out.push(Intent::Delete(view.selected.iter().cloned().collect())),
                Key::Z if m.command && m.shift => out.push(Intent::Redo),
                Key::Z if m.command => out.push(Intent::Undo),
                Key::Y if m.command => out.push(Intent::Redo),
                Key::A if m.command => {
                    view.selected = graph.nodes.iter().map(|n| Item::Node(n.id.clone())).chain(graph.notes.iter().map(|n| Item::Note(n.id.clone()))).collect();
                }
                Key::Escape => view.selected.clear(),
                _ => {}
            }
        }
    }

    paint(ui, outer, graph, view, f, pointer, &fits);
    marks(graph, f, outer, prefix);
    // what the content check says of the node under the pointer, by the pointer
    if let (Some(ptr), None) = (pointer, &view.drag) {
        let over = match hit(graph, f, ptr) {
            Hit::Node(id) => Some(id),
            Hit::Pin(p) => Some(p.node),
            _ => None,
        };
        if let Some(said) = over.and_then(|id| graph.problems.get(&id)).filter(|s| !s.is_empty()) {
            resp.clone().on_hover_text_at_pointer(said.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join("\n"));
        }
    }

    // a note typed into, over the canvas
    if let Some((id, mut text)) = view.editing.take() {
        if let Some(n) = graph.note(&id) {
            let r = f.rect(n.rect());
            let r = if n.is_group() { Rect::from_min_size(r.min, Vec2::new(r.width().min(320.0), 24.0)) } else { Rect::from_min_size(r.min, Vec2::new(r.width().max(200.0), r.height().max(48.0))) };
            let edit = ui.put(r, egui::TextEdit::multiline(&mut text).id_salt((salt, "note", id.as_str())));
            if edit.lost_focus() {
                out.push(Intent::EditNote { id, text });
            } else {
                if !edit.has_focus() {
                    edit.request_focus();
                }
                view.editing = Some((id, text));
            }
        }
    }
    (out, resp)
}

/// Draws the grid and the graph (a drag's preview with it).
fn paint(ui: &egui::Ui, outer: Rect, graph: &Graph, view: &View, f: Frame, pointer: Option<Pos2>, fits: &impl Fn(&Pin, &Pin) -> Result<(), String>) {
    let p = ui.painter_at(outer);
    let z = f.zoom;
    p.rect_filled(outer, 0.0, Color32::from_gray(24));
    // the grid: a line every 4 units, darker every 16
    let step = 4.0 * GRID * z;
    if step >= 6.0 {
        let first = f.scene(outer.min);
        let (i0, j0) = ((first.x / (4.0 * GRID)).floor() as i32, (first.y / (4.0 * GRID)).floor() as i32);
        let n = ((outer.width() / step) as i32 + 2, (outer.height() / step) as i32 + 2);
        for i in i0..i0 + n.0 {
            let x = f.screen(Pos2::new(i as f32 * 4.0 * GRID, 0.0)).x;
            p.vline(x, outer.y_range(), Stroke::new(1.0, Color32::from_gray(if i % 4 == 0 { 40 } else { 31 })));
        }
        for j in j0..j0 + n.1 {
            let y = f.screen(Pos2::new(0.0, j as f32 * 4.0 * GRID)).y;
            p.hline(outer.x_range(), y, Stroke::new(1.0, Color32::from_gray(if j % 4 == 0 { 40 } else { 31 })));
        }
    }

    // what's moving, and by how much (snapped, as it'll be let go)
    let (moving, by): (BTreeSet<&Item>, Vec2) = match &view.drag {
        Some(Drag::Move { items, by }) => (items.iter().collect(), grid_pos(snap(*by)).to_vec2()),
        _ => (BTreeSet::new(), Vec2::ZERO),
    };
    let node_off = |id: &str| if moving.contains(&Item::Node(id.to_string())) { by } else { Vec2::ZERO };
    let note_rect = |n: &Note| {
        let mut r = n.rect().translate(if moving.contains(&Item::Note(n.id.clone())) { by } else { Vec2::ZERO });
        if let Some(Drag::Resize { id, by }) = &view.drag {
            if *id == n.id {
                let s = grid_pos(snap(*by)).to_vec2();
                r.max = (r.max + s).max(r.min + Vec2::splat(4.0 * GRID));
            }
        }
        f.rect(r)
    };
    let words = z >= WORDS_FROM;
    let font = |s: f32| FontId::proportional(s * z);

    // groups, then comments
    for n in graph.notes.iter().filter(|n| n.is_group()) {
        let r = note_rect(n);
        let c = rgb(n.colour);
        p.rect_filled(r, 6.0 * z, c.gamma_multiply(0.18));
        p.rect_filled(Rect::from_min_max(r.min, Pos2::new(r.max.x, r.min.y + GROUP_BAR * z)), CornerRadius { nw: (6.0 * z) as u8, ne: (6.0 * z) as u8, sw: 0, se: 0 }, c.gamma_multiply(0.55));
        let picked = view.selected.contains(&Item::Note(n.id.clone()));
        p.rect_stroke(r, 6.0 * z, Stroke::new(if picked { 2.0 } else { 1.0 }, if picked { PICKED } else { c }), StrokeKind::Inside);
        let corner = r.max - Vec2::splat(CORNER * z);
        p.line_segment([Pos2::new(corner.x, r.max.y - 2.0), Pos2::new(r.max.x - 2.0, corner.y)], Stroke::new(1.0, c));
        if words {
            p.text(r.min + Vec2::new(8.0, GROUP_BAR / 2.0) * z, Align2::LEFT_CENTER, &n.text, font(13.0), Color32::WHITE);
        }
    }
    for n in graph.notes.iter().filter(|n| !n.is_group()) {
        let r = note_rect(n);
        let picked = view.selected.contains(&Item::Note(n.id.clone()));
        p.rect_filled(r, 3.0 * z, Color32::from_rgba_unmultiplied(70, 66, 40, 220));
        p.rect_stroke(r, 3.0 * z, Stroke::new(if picked { 2.0 } else { 1.0 }, if picked { PICKED } else { Color32::from_rgb(140, 130, 80) }), StrokeKind::Inside);
        if words {
            p.text(r.min + Vec2::new(8.0, 4.0) * z, Align2::LEFT_TOP, &n.text, font(12.0), Color32::from_rgb(240, 230, 190));
        }
    }

    // links, under the nodes
    let pin_at = |r: &PinRef| graph.node(&r.node).and_then(|n| n.pin_pos(&r.pin)).map(|(at, _)| f.screen(at + node_off(&r.node)));
    let dragged_off = match &view.drag {
        Some(Drag::Link { was: Some(w), .. }) => Some(w),
        _ => None,
    };
    for l in &graph.links {
        if Some(l) == dragged_off {
            continue;
        }
        let (Some(a), Some(b)) = (pin_at(&l.from), pin_at(&l.to)) else { continue };
        let colour = graph.pin(&l.from).map_or(Color32::GRAY, |(pin, _)| rgb(type_colour(&pin.ty)));
        let picked = view.selected.contains(&Item::Link(l.clone()));
        if picked {
            p.add(CubicBezierShape::from_points_stroke(curve(a, b, z), false, Color32::TRANSPARENT, Stroke::new(5.0, PICKED)));
        }
        p.add(CubicBezierShape::from_points_stroke(curve(a, b, z), false, Color32::TRANSPARENT, Stroke::new(2.0, colour)));
    }

    // nodes
    let linked: BTreeSet<&PinRef> = graph.links.iter().flat_map(|l| [&l.from, &l.to]).collect();
    for n in &graph.nodes {
        let r = f.rect(n.rect().translate(node_off(&n.id)));
        let fade = |c: Color32| if n.ghost { c.gamma_multiply(0.45) } else { c };
        let round = (6.0 * z) as u8;
        p.rect_filled(r, round, fade(Color32::from_gray(46)));
        p.rect_filled(Rect::from_min_max(r.min, Pos2::new(r.max.x, r.min.y + HEADER * z)), CornerRadius { nw: round, ne: round, sw: 0, se: 0 }, fade(rgb(n.colour)));
        let picked = view.selected.contains(&Item::Node(n.id.clone()));
        let said = graph.problems.get(&n.id).filter(|s| !s.is_empty());
        let edge = if picked { PICKED } else if said.is_some() { WRONG } else { fade(Color32::from_gray(80)) };
        p.rect_stroke(r, round, Stroke::new(if picked || said.is_some() { 2.0 } else { 1.0 }, edge), StrokeKind::Outside);
        if let Some(said) = said {
            // how many things the check says of it, on its corner (hovered, what they are)
            let at = Pos2::new(r.max.x, r.min.y);
            p.circle_filled(at, 8.0 * z.max(0.6), WRONG);
            p.text(at, Align2::CENTER_CENTER, said.len().to_string(), FontId::proportional(11.0 * z.max(0.6)), Color32::WHITE);
        }
        if words {
            p.text(r.min + Vec2::new(8.0, HEADER / 2.0) * z, Align2::LEFT_CENTER, &n.title, font(13.0), fade(Color32::WHITE));
            if !n.badge.is_empty() {
                p.text(Pos2::new(r.max.x - 8.0 * z, r.min.y + HEADER / 2.0 * z), Align2::RIGHT_CENTER, &n.badge, font(11.0), fade(Color32::from_gray(220)));
            }
        }
        for (i, row) in n.rows.iter().enumerate() {
            let y = r.min.y + (HEADER + ROW * (i as f32 + 0.5)) * z;
            if words {
                let wrong = said.is_some_and(|s| row.input.as_ref().is_some_and(|pin| s.iter().any(|(p, _)| *p == pin.id)));
                p.text(Pos2::new(r.min.x + 12.0 * z, y), Align2::LEFT_CENTER, &row.label, font(12.0), if wrong { WRONG } else { fade(Color32::from_gray(210)) });
                p.text(Pos2::new(r.max.x - 12.0 * z, y), Align2::RIGHT_CENTER, &row.value, font(12.0), fade(Color32::from_gray(150)));
            }
            for (pin, x) in [(&row.input, r.min.x), (&row.output, r.max.x)] {
                let Some(pin) = pin else { continue };
                let c = fade(rgb(type_colour(&pin.ty)));
                let at = Pos2::new(x, y);
                if linked.contains(&PinRef::new(&n.id, &pin.id)) {
                    p.circle_filled(at, PIN_R * z, c);
                } else {
                    p.circle_filled(at, PIN_R * z, Color32::from_gray(30));
                    p.circle_stroke(at, PIN_R * z, Stroke::new(1.5, c));
                }
            }
        }
    }

    // the link being drawn, green over a pin it fits, red over one it doesn't
    if let (Some(Drag::Link { from, was }), Some(ptr)) = (&view.drag, pointer) {
        if let (Some(a), Some((pin, out))) = (pin_at(from), graph.pin(from)) {
            let colour = match hit(graph, f, ptr) {
                Hit::Pin(to) if was.as_ref().is_some_and(|w| w.to == to) => rgb(type_colour(&pin.ty)),
                Hit::Pin(to) => match graph.can_link(from, &to, fits) {
                    Ok(_) => Color32::from_rgb(120, 230, 120),
                    Err(_) => Color32::from_rgb(230, 90, 90),
                },
                _ => rgb(type_colour(&pin.ty)),
            };
            let c = if out { curve(a, ptr, z) } else { curve(ptr, a, z) };
            p.add(CubicBezierShape::from_points_stroke(c, false, Color32::TRANSPARENT, Stroke::new(2.0, colour)));
        }
    }
    if let (Some(Drag::Band { from }), Some(ptr)) = (&view.drag, pointer) {
        let r = Rect::from_two_pos(f.screen(*from), ptr);
        p.rect_filled(r, 0.0, PICKED.gamma_multiply(0.08));
        p.rect_stroke(r, 0.0, Stroke::new(1.0, PICKED), StrokeKind::Inside);
    }
    if let Some(why) = &view.refused {
        p.text(outer.left_bottom() + Vec2::new(10.0, -10.0), Align2::LEFT_BOTTOM, format!("Not linked: {why}"), FontId::proportional(13.0), Color32::from_rgb(240, 120, 110));
    }
}

/// Where everything is in the window, for the checks.
fn marks(graph: &Graph, f: Frame, outer: Rect, prefix: &str) {
    set_mark(&format!("{prefix}Canvas"), outer.center());
    for n in &graph.nodes {
        let r = f.rect(n.rect());
        set_mark(&format!("{prefix}Node_{}", n.id), Pos2::new(r.center().x, r.min.y + HEADER / 2.0 * f.zoom));
        for row in &n.rows {
            for pin in row.input.iter().chain(row.output.iter()) {
                if let Some((at, _)) = n.pin_pos(&pin.id) {
                    set_mark(&format!("{prefix}Pin_{}_{}", n.id, pin.id), f.screen(at));
                }
            }
        }
    }
    for n in &graph.notes {
        let r = f.rect(n.rect());
        if n.is_group() {
            set_mark(&format!("{prefix}Note_{}", n.id), Pos2::new(r.center().x, r.min.y + GROUP_BAR / 2.0 * f.zoom));
            set_mark(&format!("{prefix}Corner_{}", n.id), r.max - Vec2::splat(CORNER / 2.0 * f.zoom));
        } else {
            set_mark(&format!("{prefix}Note_{}", n.id), r.center());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Node, Row};
    use super::*;

    fn pin(id: &str, ty: &str) -> Option<Pin> {
        Some(Pin { id: id.into(), ty: ty.into() })
    }

    fn node(id: &str, at: [i32; 2], rows: Vec<Row>) -> Node {
        Node { id: id.into(), title: id.into(), badge: String::new(), at, width: 20, colour: [80, 80, 120], rows, fixed: false, ghost: false }
    }

    fn graph() -> Graph {
        let a = node("a", [0, 0], vec![Row { label: "x".into(), output: pin("x", "float"), ..Default::default() }]);
        let b = node("b", [40, 0], vec![Row { label: "in".into(), input: pin("in", "float"), ..Default::default() }, Row { label: "tint".into(), input: pin("tint", "color"), ..Default::default() }]);
        Graph { nodes: vec![a, b], ..Default::default() }
    }

    fn fits(out: &Pin, input: &Pin) -> Result<(), String> {
        if out.ty == input.ty {
            Ok(())
        } else {
            Err(format!("a {} doesn't go into a {}", out.ty, input.ty))
        }
    }

    struct Bench {
        ctx: egui::Context,
        graph: Graph,
        view: View,
        said: Vec<Intent>,
    }

    impl Bench {
        fn new() -> Bench {
            let ctx = egui::Context::default();
            crate::title::install_fonts(&ctx);
            let view = View { pan: Vec2::new(40.0, 40.0), fit_next: false, ..Default::default() };
            let mut b = Bench { ctx, graph: graph(), view, said: vec![] };
            b.frame(vec![]);
            b
        }

        /// A frame with these events; what the canvas said is kept, applied to the graph.
        fn frame(&mut self, events: Vec<egui::Event>) {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
            crate::platform::clear_hooks();
            let (graph, view) = (&self.graph, &mut self.view);
            let mut said = vec![];
            let mut out = self.ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), ..Default::default() }, |ui| {
                said = show(ui, "test", graph, view, fits, "t").0;
            });
            out.textures_delta.clear();
            for i in &said {
                self.graph.apply(i);
            }
            self.view.prune(&self.graph);
            self.said.extend(said);
        }

        fn at(&self, name: &str) -> Pos2 {
            let at = crate::platform::hook(name).unwrap_or_else(|| panic!("{name} isn't drawn"));
            let (x, y) = at.split_once(',').unwrap();
            Pos2::new(x.parse().unwrap(), y.parse().unwrap())
        }

        fn button(pos: Pos2, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
            egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers }
        }

        /// A left drag from one point to another, in a few steps.
        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![egui::Event::PointerMoved(from), Self::button(from, true, egui::Modifiers::NONE)]);
            for t in [0.25, 0.5, 0.75, 1.0] {
                self.frame(vec![egui::Event::PointerMoved(from + (to - from) * t)]);
            }
            self.frame(vec![Self::button(to, false, egui::Modifiers::NONE)]);
            self.frame(vec![]);
        }

        fn click(&mut self, at: Pos2, modifiers: egui::Modifiers) {
            self.frame(vec![egui::Event::PointerMoved(at), Self::button(at, true, modifiers)]);
            self.frame(vec![Self::button(at, false, modifiers)]);
        }

        fn key(&mut self, key: Key, modifiers: egui::Modifiers) {
            self.frame(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }, egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers }]);
        }
    }

    #[test]
    fn a_pin_dragged_onto_one_it_fits_links_them() {
        let mut b = Bench::new();
        let (from, to) = (b.at("tPin_a_x"), b.at("tPin_b_in"));
        b.drag(from, to);
        let want = Link { from: PinRef::new("a", "x"), to: PinRef::new("b", "in") };
        assert_eq!(b.said, [Intent::Link(want.clone())]);
        assert_eq!(b.graph.links, std::slice::from_ref(&want));
        // its input's end dragged off onto nothing takes it off
        let (from, nowhere) = (b.at("tPin_b_in"), b.at("tPin_b_in") + Vec2::new(0.0, 200.0));
        b.drag(from, nowhere);
        assert_eq!(b.said.last(), Some(&Intent::Unlink(want)));
        assert!(b.graph.links.is_empty());
    }

    #[test]
    fn a_pin_dragged_onto_one_it_does_not_fit_says_why() {
        let mut b = Bench::new();
        let (from, to) = (b.at("tPin_a_x"), b.at("tPin_b_tint"));
        b.drag(from, to);
        assert!(b.said.is_empty() && b.graph.links.is_empty());
        assert_eq!(b.view.refused.as_deref(), Some("a float doesn't go into a color"));
    }

    #[test]
    fn a_node_dragged_moves_once_snapped_to_the_grid() {
        let mut b = Bench::new();
        let from = b.at("tNode_a");
        b.drag(from, from + Vec2::new(83.0, 21.0));
        assert_eq!(b.said, [Intent::Move { items: vec![Item::Node("a".into())], by: [10, 3] }]);
        assert_eq!(b.graph.nodes[0].at, [10, 3]);
        assert!(b.view.selected.contains(&Item::Node("a".into())), "picked by the drag");
    }

    #[test]
    fn a_box_picks_and_delete_deletes_what_is_picked() {
        let mut b = Bench::new();
        // round both nodes, from the empty corner
        let (a, n) = (b.at("tNode_a"), b.at("tNode_b"));
        b.drag(a - Vec2::new(100.0, 32.0), n + Vec2::new(100.0, 80.0));
        assert_eq!(b.view.selected.len(), 2, "{:?}", b.view.selected);
        // a click on one picks it alone; Delete deletes it
        b.click(a, egui::Modifiers::NONE);
        assert_eq!(b.view.selected, [Item::Node("a".into())].into());
        b.key(Key::Delete, egui::Modifiers::NONE);
        assert_eq!(b.said.last(), Some(&Intent::Delete(vec![Item::Node("a".into())])));
        assert_eq!(b.graph.nodes.len(), 1);
        assert!(b.view.selected.is_empty(), "pruned");
        // Ctrl+Z and Ctrl+Y are the caller's
        b.click(b.at("tCanvas") + Vec2::new(0.0, 250.0), egui::Modifiers::NONE);
        b.key(Key::Z, egui::Modifiers::COMMAND);
        b.key(Key::Y, egui::Modifiers::COMMAND);
        assert_eq!(b.said[b.said.len() - 2..], [Intent::Undo, Intent::Redo]);
    }

    #[test]
    fn the_wheel_zooms_about_the_pointer() {
        let mut b = Bench::new();
        let at = b.at("tNode_b");
        let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: Vec2::new(0.0, 3.0), phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE };
        b.frame(vec![egui::Event::PointerMoved(at), wheel]);
        b.frame(vec![]);
        assert!((b.view.zoom - 1.1f32.powi(3)).abs() < 1e-4, "{}", b.view.zoom);
        assert!(b.at("tNode_b").distance(at) < 0.6, "the title under the pointer stays put");
    }

    #[test]
    fn a_double_clicked_node_opens() {
        let mut b = Bench::new();
        let at = b.at("tNode_b");
        b.click(at, egui::Modifiers::NONE);
        b.click(at, egui::Modifiers::NONE);
        assert_eq!(b.said, [Intent::Open("b".into())]);
    }

    #[test]
    fn a_group_dragged_by_its_bar_takes_what_it_holds() {
        let mut b = Bench::new();
        let g = b.graph.group_around(&[Item::Node("a".into())].into(), "g1".into(), "Sparks".into()).unwrap();
        b.graph.apply(&Intent::AddNote(g));
        b.frame(vec![]);
        let bar = b.at("tNote_g1");
        b.drag(bar, bar + Vec2::new(16.0, 0.0));
        assert_eq!(b.said, [Intent::Move { items: vec![Item::Node("a".into()), Item::Note("g1".into())], by: [2, 0] }]);
        assert_eq!(b.graph.nodes[0].at, [2, 0]);
        // its corner resizes it
        let size = b.graph.notes[0].size;
        let corner = b.at("tCorner_g1");
        b.drag(corner, corner + Vec2::new(40.0, 16.0));
        assert_eq!(b.graph.notes[0].size, [size[0] + 5, size[1] + 2]);
    }
}
