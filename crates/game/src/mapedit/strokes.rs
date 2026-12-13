//! The Strokes tool: paths, rivers, walls and fences drawn as lines on the map (`WorldMap::strokes`).
//! Draw clicks points, each snapped to the nearest middle, edge or corner of a cell (the half-cell
//! lattice of a stroke's `points`), and Enter, a double click or Finish ends the stroke. Edit
//! picks a stroke by a cell it goes through; dragging one of its points moves it, Delete takes
//! it away, and its width, salt and anchors are changed in the panel. Every change is one undo
//! step (`edit_stroke`): its ground, and its pieces laid again round it only. When the pieces
//! can't be laid (design decision D2), the old ones stay, the panel says why and the cells the
//! report names are marked in red. Re-roll lays a stroke's pieces from its next salt, and Pin
//! keeps them as they are through the solves round them.

use content::Stroke;
use glam::Vec3;
use render::scene::{Shape, ShapeKind};
use world::curves::{self, Cell};
use world::WorldMap;

use super::floors::UNSOLVED;
use super::solve::Layer;
use super::stroke_edit::StrokeEdit;
use super::{hint, mark, section, warn, MapEditor};

/// The Strokes tool's state.
#[derive(Default)]
pub(super) struct StrokeTool {
    /// Edit (else Draw)
    pub edit: bool,
    /// the style drawn with, and its width in cells
    pub style: String,
    pub width: u8,
    /// the points of the stroke being drawn (half cells)
    pub drawing: Vec<[i32; 2]>,
    /// the lattice point under the pointer
    pub hover: Option<[i32; 2]>,
    /// the stroke picked in Edit
    pub selected: Option<usize>,
    /// the point of the picked stroke being dragged, and where it is now
    pub grab: Option<(usize, [i32; 2])>,
    /// the picked stroke's anchors as typed (one a line)
    pub anchors: String,
    /// by style, the report of the last time its pieces couldn't be laid and the cells it names:
    /// the editor's, not saved
    pub marks: std::collections::BTreeMap<String, (String, Vec<Cell>)>,
}

/// The lattice point (half cells) nearest a place on the ground, kept on the map.
pub(super) fn snap(map: &WorldMap, x: f32, z: f32) -> [i32; 2] {
    let half = |v: f32, cells: usize| ((v * 2.0).round() as i32).clamp(0, 2 * cells as i32);
    [half(x, map.width), half(z, map.height)]
}

/// Where a ray first meets the ground of a map (the top of a cell).
pub(super) fn ground_point(map: &WorldMap, lh: f32, origin: Vec3, dir: Vec3) -> Option<Vec3> {
    let tops = || map.level.iter().copied().filter(|&l| l != content::ABYSS);
    let top = tops().max().unwrap_or(0) as f32 * lh;
    let low = (tops().min().unwrap_or(0).min(0) as f32 - 1.0) * lh;
    let mut t = if origin.y > top && dir.y < 0.0 { (origin.y - top) / -dir.y } else { 0.0 };
    for _ in 0..12000 {
        let p = origin + dir * t;
        if p.y < low {
            return None;
        }
        let l = map.level_at(p.x.floor() as i32, p.z.floor() as i32).unwrap_or(content::ABYSS);
        let y = if l == content::ABYSS { low } else { map.ground_y(p.x, p.z, l, lh) };
        if map.inside(p.x.floor() as i32, p.z.floor() as i32) && p.y <= y + 0.001 {
            return Some(p);
        }
        t += 0.025;
    }
    None
}

/// The points with none twice in a row.
fn deduped(points: &[[i32; 2]]) -> Vec<[i32; 2]> {
    let mut out = points.to_vec();
    out.dedup();
    out
}

impl MapEditor {
    /// The world's stroke styles, by name.
    fn stroke_styles(&self) -> Vec<(String, content::StrokeStyle)> {
        self.content.world().strokes.0.into_iter().collect()
    }

    /// The style drawn with, picked or the first; and its widths.
    fn stroke_style(&self) -> (String, [u8; 2]) {
        let styles = self.stroke_styles();
        let found = styles.iter().find(|(n, _)| *n == self.strokes.style).or(styles.first());
        found.map_or((String::new(), [1, 1]), |(n, s)| (n.clone(), s.width))
    }

    /// The Strokes panel: Draw or Edit, the style and width, the picked stroke's settings, and
    /// what couldn't be laid.
    pub(super) fn strokes_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Strokes");
        ui.horizontal(|ui| {
            let r = ui.selectable_label(!self.strokes.edit, "Draw").on_hover_text("Click points on the map, Enter or a double click to finish");
            mark("uiStrokesDraw", &r);
            if r.clicked() {
                self.strokes.edit = false;
                self.strokes.selected = None;
            }
            let r = ui.selectable_label(self.strokes.edit, "Edit").on_hover_text("Pick a stroke, drag its points, delete it");
            mark("uiStrokesEdit", &r);
            if r.clicked() {
                self.strokes.edit = true;
                self.strokes.drawing.clear();
            }
        });
        if self.strokes.edit {
            self.stroke_edit_panel(ui);
        } else {
            self.stroke_draw_panel(ui);
        }
        hint(ui, "Points snap to the middle, an edge or a corner of a cell, and a stroke goes through whole cells: it follows the grid, it doesn't curve freely. A path paints its cells, a river digs a flat bed and fills it with water; walls and fences leave the ground alone. Each change lays the pieces round it again, the rest stay as they were, and is one undo step.");
        for (style, (said, cells)) in &self.strokes.marks {
            warn(ui, &format!("The {style} pieces weren't laid ({} cell{} marked): {said}", cells.len(), if cells.len() == 1 { "" } else { "s" }));
        }
        self.detail_reroll_button(ui);
        self.solve_panel(ui);
    }

    fn stroke_draw_panel(&mut self, ui: &mut egui::Ui) {
        let (style, _) = self.stroke_style();
        let styles = self.stroke_styles();
        egui::ComboBox::from_label("Style").selected_text(&style).show_ui(ui, |ui| {
            for (name, _) in styles {
                if ui.selectable_label(name == style, &name).clicked() {
                    self.strokes.style = name;
                }
            }
        });
        let (style, widths) = self.stroke_style();
        self.strokes.style = style;
        self.strokes.width = self.strokes.width.clamp(widths[0], widths[1]);
        if widths[0] < widths[1] {
            ui.add(egui::Slider::new(&mut self.strokes.width, widths[0]..=widths[1]).text("Width"));
        }
        let n = self.strokes.drawing.len();
        if n == 0 {
            hint(ui, "Click the map to start a stroke.");
            return;
        }
        ui.label(format!("{n} point{} so far", if n == 1 { "" } else { "s" }));
        ui.horizontal(|ui| {
            let r = ui.add_enabled(n >= 2, egui::Button::new("Finish")).on_hover_text("Enter, or a double click");
            mark("uiStrokesFinish", &r);
            if r.clicked() {
                self.finish_stroke();
            }
            if ui.button("Cancel").on_hover_text("Esc").clicked() {
                self.strokes.drawing.clear();
            }
        });
    }

    fn stroke_edit_panel(&mut self, ui: &mut egui::Ui) {
        let Some(i) = self.strokes.selected.filter(|&i| i < self.map.strokes.len()) else {
            hint(ui, "Click a cell a stroke goes through to pick it.");
            return;
        };
        let s = self.map.strokes[i].clone();
        let widths = self.content.world().strokes.0.get(&s.style).map_or([1, 1], |st| st.width);
        ui.label(format!("A {} of {} points, {} cell{} wide", s.style, s.points.len(), s.width, if s.width == 1 { "" } else { "s" }));
        hint(ui, "Drag one of its points (the white marks) to move it.");
        ui.horizontal(|ui| {
            if ui.add_enabled(s.width > widths[0], egui::Button::new("Narrower")).clicked() {
                self.edit_stroke(StrokeEdit::Change(i, Stroke { width: s.width - 1, ..s.clone() }));
            }
            if ui.add_enabled(s.width < widths[1], egui::Button::new("Wider")).clicked() {
                self.edit_stroke(StrokeEdit::Change(i, Stroke { width: s.width + 1, ..s.clone() }));
            }
            let on = self.solve.is_on(Layer::Curves);
            let r = ui
                .add_enabled(on, egui::Button::new("Re-roll"))
                .on_hover_text("Lay its pieces again with the next salt; pieces pinned stay (one undo step)")
                .on_disabled_hover_text("Curves are off: switch them on to lay pieces");
            mark("uiStrokesReroll", &r);
            if r.clicked() {
                self.reroll_stroke(i);
            }
        });
        let chain = curves::chain(&s.points);
        let theirs: Vec<bool> = self.map.modules.iter().filter(|p| p.layer == content::ModuleLayer::Stroke && chain.contains(&(p.at[0], p.at[1]))).map(|p| p.by_hand).collect();
        let pinned = !theirs.is_empty() && theirs.iter().all(|&h| h);
        let r = ui
            .add_enabled(!theirs.is_empty(), egui::Button::new(if pinned { "Unpin its pieces" } else { "Pin its pieces" }))
            .on_hover_text("Pinned pieces are kept as they are by every solve round them, while they still fit the stroke's links (one undo step)");
        mark("uiStrokesPin", &r);
        if r.clicked() {
            self.pin_stroke(i, !pinned);
        }
        if self.content.world().strokes.0.get(&s.style).is_some_and(|st| st.kind == "path") {
            ui.label("Anchors, one a line (cell:x,z, actor:<id>, start): the path must join them");
            ui.text_edit_multiline(&mut self.strokes.anchors);
            let typed: Vec<String> = self.strokes.anchors.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
            if typed != s.anchors && ui.button("Set the anchors").clicked() {
                self.edit_stroke(StrokeEdit::Change(i, Stroke { anchors: typed, ..s.clone() }));
            }
        }
        let r = ui.button("Delete").on_hover_text("Delete (its ground given back)");
        mark("uiStrokesDelete", &r);
        if r.clicked() {
            self.delete_stroke();
        }
    }

    /// The pointer on the map with the Strokes tool.
    pub(super) fn strokes_input(&mut self, origin: Vec3, dir: Vec3, hovered: bool, pressed: bool, double: bool) {
        let p = ground_point(&self.map, self.level_height, origin, dir);
        self.strokes.hover = p.map(|p| snap(&self.map, p.x, p.z));
        let Some(at) = self.strokes.hover else { return };
        if let Some((k, _)) = self.strokes.grab {
            self.strokes.grab = Some((k, at));
            return;
        }
        if !(pressed && hovered) {
            return;
        }
        if !self.strokes.edit {
            if self.strokes.drawing.last() != Some(&at) {
                self.strokes.drawing.push(at);
            }
            if double {
                self.finish_stroke();
            }
            return;
        }
        // Edit: a point of the picked stroke grabbed, else the stroke through the cell picked
        if let Some(s) = self.strokes.selected.and_then(|i| self.map.strokes.get(i)) {
            if let Some(k) = s.points.iter().position(|q| (q[0] - at[0]).abs() <= 1 && (q[1] - at[1]).abs() <= 1) {
                self.strokes.grab = Some((k, at));
                return;
            }
        }
        let cell = p.map(|p| (p.x.floor() as i32, p.z.floor() as i32));
        self.pick_stroke(cell);
    }

    /// The stroke through a cell picked (the last drawn first), or none.
    pub(super) fn pick_stroke(&mut self, cell: Option<Cell>) {
        let found = cell.and_then(|c| self.map.strokes.iter().rposition(|s| curves::chain(&s.points).contains(&c)));
        self.strokes.selected = found;
        self.strokes.anchors = found.map(|i| self.map.strokes[i].anchors.join("\n")).unwrap_or_default();
    }

    /// The button let go: a dragged point moved (one undo step).
    pub(super) fn strokes_released(&mut self) {
        let Some((k, to)) = self.strokes.grab.take() else { return };
        let Some(i) = self.strokes.selected.filter(|&i| i < self.map.strokes.len()) else { return };
        let mut s = self.map.strokes[i].clone();
        if s.points[k] == to {
            return;
        }
        s.points[k] = to;
        s.points = deduped(&s.points);
        if s.points.len() < 2 {
            self.status = "Strokes: a stroke keeps two points or more (Delete takes it away)".into();
            return;
        }
        self.edit_stroke(StrokeEdit::Change(i, s));
    }

    /// The stroke being drawn ends: drawn (one undo step), or why not.
    pub(super) fn finish_stroke(&mut self) {
        let points = deduped(&std::mem::take(&mut self.strokes.drawing));
        if points.len() < 2 {
            self.status = "Strokes: a stroke takes two points or more".into();
            return;
        }
        let (style, widths) = self.stroke_style();
        let s = Stroke { style, points, width: self.strokes.width.clamp(widths[0], widths[1]), ..Default::default() };
        self.edit_stroke(StrokeEdit::Draw(s));
    }

    /// The picked stroke deleted (one undo step).
    pub(super) fn delete_stroke(&mut self) {
        if let Some(i) = self.strokes.selected.take() {
            self.edit_stroke(StrokeEdit::Delete(i));
        }
    }

    /// Esc: the stroke being drawn dropped, else the picked one let go; whether it did anything.
    pub(super) fn strokes_escape(&mut self) -> bool {
        if !self.strokes.drawing.is_empty() {
            self.strokes.drawing.clear();
        } else if self.strokes.selected.take().is_none() {
            return false;
        }
        self.strokes.grab = None;
        true
    }

    /// The stroke being drawn (its points and cells, and the line on to the pointer), the picked
    /// one with its points, the point under the pointer, and the marked cells.
    pub(super) fn strokes_shapes(&self, overlays: &mut Vec<Shape>) {
        let lh = self.level_height;
        let y = |x: f32, z: f32| self.map.level_at(x.floor() as i32, z.floor() as i32).filter(|&l| l != content::ABYSS).unwrap_or(0) as f32 * lh + 0.06;
        let cell = |(x, z): Cell, color, size: f32, out: &mut Vec<Shape>| {
            let (cx, cz) = (x as f32 + 0.5, z as f32 + 0.5);
            out.push(Shape { kind: ShapeKind::Rect { width: size, depth: size }, center: Vec3::new(cx, y(cx, cz), cz), color, additive: false });
        };
        let point = |p: [i32; 2], color, out: &mut Vec<Shape>| {
            let (x, z) = (p[0] as f32 / 2.0, p[1] as f32 / 2.0);
            out.push(Shape { kind: ShapeKind::Rect { width: 0.22, depth: 0.22 }, center: Vec3::new(x, y(x, z) + 0.02, z), color, additive: false });
        };
        for (_, cells) in self.strokes.marks.values() {
            for &c in cells {
                cell(c, UNSOLVED, 0.9, overlays);
            }
        }
        self.solve_shapes(content::ModuleLayer::Stroke, overlays);
        if let Some(s) = self.strokes.selected.and_then(|i| self.map.strokes.get(i)) {
            let mut points = s.points.clone();
            if let Some((k, to)) = self.strokes.grab {
                points[k] = to;
            }
            for c in curves::chain(&points) {
                cell(c, [0.45, 0.85, 1.0, 0.35], 0.8, overlays);
            }
            for &p in &points {
                point(p, [1.0, 1.0, 1.0, 0.85], overlays);
            }
        }
        if !self.strokes.drawing.is_empty() {
            let mut points = self.strokes.drawing.clone();
            points.extend(self.strokes.hover);
            for c in curves::chain(&deduped(&points)) {
                cell(c, [1.0, 0.85, 0.4, 0.35], 0.8, overlays);
            }
            for &p in &self.strokes.drawing {
                point(p, [1.0, 0.85, 0.4, 0.9], overlays);
            }
        }
        if let Some(p) = self.strokes.hover {
            point(p, [1.0, 1.0, 1.0, 0.6], overlays);
        }
    }

    /// What the checks read: the strokes ("style,width,salt:x,z x,z…" by "/"), the stroke pieces
    /// laid, the points being drawn, the point under the pointer, the picked stroke, the marked
    /// cells ("x,z;…") and the reports.
    pub(super) fn strokes_hooks(&self) {
        let list: Vec<String> = self
            .map
            .strokes
            .iter()
            .map(|s| format!("{},{},{}:{}", s.style, s.width, s.seed_salt, s.points.iter().map(|p| format!("{},{}", p[0], p[1])).collect::<Vec<_>>().join(" ")))
            .collect();
        crate::platform::set_hook("strokes", &list.join("/"));
        let pieces = self.map.modules.iter().filter(|p| p.layer == content::ModuleLayer::Stroke).count();
        crate::platform::set_hook("strokepieces", &pieces.to_string());
        crate::platform::set_hook("strokedraft", &self.strokes.drawing.iter().map(|p| format!("{},{}", p[0], p[1])).collect::<Vec<_>>().join(" "));
        crate::platform::set_hook("strokehover", &self.strokes.hover.map(|p| format!("{},{}", p[0], p[1])).unwrap_or_default());
        crate::platform::set_hook("strokesel", &self.strokes.selected.map(|i| i.to_string()).unwrap_or_default());
        let marked: Vec<String> = self.strokes.marks.values().flat_map(|(_, cells)| cells.iter().map(|c| format!("{},{}", c.0, c.1))).collect();
        crate::platform::set_hook("strokeunsolved", &marked.join(";"));
        crate::platform::set_hook("strokereport", &self.strokes.marks.values().map(|(r, _)| r.as_str()).collect::<Vec<_>>().join(" | "));
    }

    /// The checks' stroke edits (`stroke:` commands), each one undo step as the tool's:
    /// `draw,<style>,<width>,x,z,x,z…`, `change,<i>,<width>,x,z,x,z…`, `delete,<i>`,
    /// `salt,<i>,<n>`, `anchors,<i>,<a>|<b>…`, `pick,<x>,<z>` (the stroke through a cell),
    /// `reroll,<i>` (its Re-roll), `pin,<i>` and `unpin,<i>` (its pieces). None while playing:
    /// the game never edits nor solves its map.
    pub fn stroke_command(&mut self, arg: &str) {
        if self.play {
            self.status = "Strokes: not while playing".into();
            return;
        }
        let mut parts = arg.splitn(3, ',');
        let (verb, a, rest) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let nums = |t: &str| t.split(',').filter_map(|n| n.trim().parse::<i32>().ok()).collect::<Vec<_>>();
        let points = |t: &str| {
            let n = nums(t);
            n.as_chunks::<2>().0.to_vec()
        };
        let stroke = |i: &str| i.parse::<usize>().ok().filter(|&i| i < self.map.strokes.len());
        match verb {
            "draw" => {
                let (width, pts) = rest.split_once(',').unwrap_or((rest, ""));
                let s = Stroke { style: a.into(), width: width.parse().unwrap_or(1), points: points(pts), ..Default::default() };
                self.edit_stroke(StrokeEdit::Draw(s));
            }
            "change" => {
                if let Some(i) = stroke(a) {
                    let (width, pts) = rest.split_once(',').unwrap_or((rest, ""));
                    let s = Stroke { width: width.parse().unwrap_or(1), points: points(pts), ..self.map.strokes[i].clone() };
                    self.edit_stroke(StrokeEdit::Change(i, s));
                }
            }
            "delete" => {
                if let Some(i) = stroke(a) {
                    self.edit_stroke(StrokeEdit::Delete(i));
                }
            }
            "salt" => {
                if let Some(i) = stroke(a) {
                    let s = Stroke { seed_salt: rest.parse().unwrap_or(0), ..self.map.strokes[i].clone() };
                    self.edit_stroke(StrokeEdit::Change(i, s));
                }
            }
            "anchors" => {
                if let Some(i) = stroke(a) {
                    let anchors = rest.split('|').map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect();
                    let s = Stroke { anchors, ..self.map.strokes[i].clone() };
                    self.edit_stroke(StrokeEdit::Change(i, s));
                }
            }
            "pick" => {
                let n = nums(&format!("{a},{rest}"));
                self.pick_stroke((n.len() == 2).then(|| (n[0], n[1])));
            }
            "reroll" => {
                if let Some(i) = stroke(a) {
                    self.reroll_stroke(i);
                }
            }
            "pin" | "unpin" => {
                if let Some(i) = stroke(a) {
                    self.pin_stroke(i, verb == "pin");
                }
            }
            _ => self.status = format!("Strokes: no such command \"{verb}\""),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::sync::Arc;

    use content::{ModuleLayer, ModulePut, Wfc};
    use world::stroke_ground::footprint;

    use super::*;

    /// An editor on the game's content (its stroke styles and pieces) with the Strokes tool, on
    /// a field of grass two levels up, 40 by 24.
    fn editor() -> MapEditor {
        let c = content::disk::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let root = std::env::temp_dir().join("battle-frontier-stroke-tool");
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(root.to_str().unwrap()));
        let mut map = WorldMap::new("field", "Field", 40, 24, "grass");
        map.level.iter_mut().for_each(|l| *l = 2);
        map.wfc.insert("stroke".into(), Wfc { seed: 7, v: 1 });
        ed.map = map;
        ed.tool = super::super::Tool::Strokes;
        ed
    }

    /// Straight down onto a place on the map, from high above.
    fn down(x: f32, z: f32) -> (Vec3, Vec3) {
        (Vec3::new(x, 30.0, z), Vec3::NEG_Y)
    }

    /// A click (pressed and let go) at a place; `double` for a double click.
    fn click(ed: &mut MapEditor, x: f32, z: f32, double: bool) {
        let (o, d) = down(x, z);
        ed.strokes_input(o, d, true, true, double);
        ed.strokes_released();
    }

    /// A drag from one place to another, let go there.
    fn drag(ed: &mut MapEditor, from: (f32, f32), to: (f32, f32)) {
        let (o, d) = down(from.0, from.1);
        ed.strokes_input(o, d, true, true, false);
        let (o, d) = down(to.0, to.1);
        ed.strokes_input(o, d, true, false, false);
        ed.strokes_released();
    }

    fn stroke_pieces(ed: &MapEditor) -> Vec<ModulePut> {
        ed.map.modules.iter().filter(|p| p.layer == ModuleLayer::Stroke).cloned().collect()
    }

    /// Each cell's ground as saved: its terrain, top and voids.
    fn ground(m: &WorldMap, (x, z): Cell) -> String {
        format!("{:?} {:?} {:?}", m.terrain_at(x, z), m.level_at(x, z), m.voids_at(x, z))
    }

    #[test]
    fn points_snap_to_the_half_cell_lattice() {
        let ed = editor();
        assert_eq!(snap(&ed.map, 3.5, 4.5), [7, 9], "a cell's middle");
        assert_eq!(snap(&ed.map, 3.1, 4.9), [6, 10], "its corner");
        assert_eq!(snap(&ed.map, 3.3, 4.6), [7, 9]);
        assert_eq!(snap(&ed.map, 3.0, 4.26), [6, 9], "an edge");
        assert_eq!(snap(&ed.map, -3.0, 99.0), [0, 48], "kept on the map");
        let p = ground_point(&ed.map, ed.level_height, Vec3::new(3.3, 30.0, 4.6), Vec3::NEG_Y).unwrap();
        assert!((p.y - 2.0 * ed.level_height).abs() < 0.05, "on the ground two levels up: {p}");
    }

    /// Clicked points snapped and a double click finish a path: one undo step, its cells
    /// painted and its pieces laid; Esc drops a stroke being drawn, one point draws nothing.
    #[test]
    fn clicks_draw_a_stroke_and_a_double_click_finishes_it() {
        let mut ed = editor();
        click(&mut ed, 1.4, 2.6, false);
        click(&mut ed, 8.6, 2.4, false);
        assert_eq!(ed.strokes.drawing, [[3, 5], [17, 5]]);
        assert!(ed.map.strokes.is_empty() && ed.undo.is_empty(), "nothing's drawn till it ends");
        click(&mut ed, 8.6, 8.4, true);
        assert_eq!(ed.map.strokes.len(), 1, "{}", ed.status);
        assert_eq!(ed.map.strokes[0].points, [[3, 5], [17, 5], [17, 17]]);
        assert_eq!(ed.map.strokes[0].style, "fence", "the first style");
        assert_eq!(ed.undo.len(), 1);
        assert_eq!(stroke_pieces(&ed).len(), curves::chain(&ed.map.strokes[0].points).len());
        assert!(ed.strokes.drawing.is_empty());
        // a path, two cells wide
        ed.strokes.style = "path".into();
        ed.strokes.width = 2;
        click(&mut ed, 1.5, 12.5, false);
        click(&mut ed, 12.5, 12.5, false);
        ed.finish_stroke();
        assert_eq!(ed.map.strokes[1].width, 2);
        assert_eq!(ed.map.terrain_at(6, 12), Some("dirt"));
        assert_eq!(ed.undo.len(), 2);
        // Esc drops the one being drawn; a single point draws nothing
        click(&mut ed, 20.5, 20.5, false);
        assert!(ed.strokes_escape());
        assert!(ed.strokes.drawing.is_empty());
        click(&mut ed, 20.5, 20.5, false);
        click(&mut ed, 20.5, 20.5, true);
        assert_eq!((ed.map.strokes.len(), ed.undo.len()), (2, 2));
        assert!(ed.status.contains("two points"), "{}", ed.status);
    }

    /// Edit: a click on a cell picks the stroke through it, a drag moves its point (one undo
    /// step, the ground and pieces following), Delete takes it away and gives the ground back.
    #[test]
    fn a_picked_stroke_is_moved_and_deleted() {
        let mut ed = editor();
        let bare = ground(&ed.map, (5, 2));
        ed.stroke_command("draw,path,1,3,5,17,5");
        ed.strokes.edit = true;
        click(&mut ed, 30.5, 20.5, false);
        assert_eq!(ed.strokes.selected, None, "nothing there");
        click(&mut ed, 5.5, 2.5, false);
        assert_eq!(ed.strokes.selected, Some(0));
        // the east end dragged south
        drag(&mut ed, (8.5, 2.5), (8.5, 6.5));
        assert_eq!(ed.map.strokes[0].points, [[3, 5], [17, 13]], "{}", ed.status);
        assert_eq!(ed.undo.len(), 2);
        assert_eq!(ed.map.terrain_at(8, 6), Some("dirt"));
        assert_eq!(stroke_pieces(&ed).len(), curves::chain(&ed.map.strokes[0].points).len());
        ed.delete_stroke();
        assert!(ed.map.strokes.is_empty() && stroke_pieces(&ed).is_empty());
        assert_eq!(ground(&ed.map, (5, 2)), bare, "the ground given back");
        assert_eq!(ed.undo.len(), 3);
        assert!(ed.map.under.is_empty());
    }

    /// The same strokes with the same seed and salts lay the same pieces, in another editor or
    /// drawn again after a delete; another salt is another roll, never another rule.
    #[test]
    fn the_same_stroke_and_seed_give_the_same_result() {
        let draw = |ed: &mut MapEditor| {
            ed.stroke_command("draw,fence,1,1,1,59,1,59,29");
            ed.stroke_command("draw,path,1,1,9,41,9");
            ed.stroke_command("draw,path,1,21,3,21,21");
        };
        let (mut a, mut b) = (editor(), editor());
        draw(&mut a);
        draw(&mut b);
        assert_eq!(stroke_pieces(&a), stroke_pieces(&b));
        assert_eq!(a.map.records().0, b.map.records().0);
        let fence = stroke_pieces(&a).into_iter().filter(|p| p.module.starts_with("fence")).collect::<Vec<_>>();
        a.stroke_command("delete,0");
        a.stroke_command("draw,fence,1,1,1,59,1,59,29");
        let again: Vec<_> = stroke_pieces(&a).into_iter().filter(|p| p.module.starts_with("fence")).collect();
        assert_eq!(again, fence, "drawn again, laid the same");
    }

    /// The window: after any edit, every cell away from the stroke as it was and as it is (its
    /// footprint, and the reach of the solver's window round its chain) keeps its ground and its
    /// piece byte for byte, for a draw, a point moved, a width, a salt and a delete.
    #[test]
    fn cells_outside_the_window_stay_byte_identical() {
        let mut ed = editor();
        // far from the edits: a fence round the south, a river in the east, a path in the north
        ed.stroke_command("draw,fence,1,1,45,77,45");
        ed.stroke_command("draw,river,1,69,1,69,29");
        ed.stroke_command("draw,path,1,1,3,41,3");
        assert_eq!(ed.map.strokes.len(), 3, "{}", ed.status);
        // the far fence's posts as another salt laid them: what a solve of the whole map would
        // lay now differs, so only a re-solve kept to its window leaves them be
        ed.stroke_command("salt,0,5");
        ed.map.strokes[0].seed_salt = 0;
        let fence = |m: &[ModulePut]| m.iter().filter(|p| p.module.starts_with("fence")).cloned().collect::<Vec<_>>();
        assert_ne!(fence(&world::stroke_layer::lay(&ed.map, &ed.content).unwrap().modules),fence(&ed.map.modules));
        let edits = [
            "draw,path,1,9,21,41,21",
            "change,3,1,9,21,41,21,41,33",
            "change,3,2,9,21,41,21,41,33",
            "salt,3,9",
            "draw,wall,1,25,25,25,35",
            "draw,fence,1,9,39,41,39",
            "salt,5,3",
            "delete,3",
        ];
        for cmd in edits {
            let before = ed.map.clone();
            ed.stroke_command(cmd);
            assert!(ed.strokes.marks.is_empty(), "{cmd}: {}", ed.status);
            // the strokes the edit changed, as they were and as they are
            let (old, new): (BTreeSet<_>, BTreeSet<_>) = (before.strokes.iter().cloned().collect(), ed.map.strokes.iter().cloned().collect());
            let changed: Vec<&Stroke> = old.symmetric_difference(&new).collect();
            assert!(!changed.is_empty(), "{cmd}");
            let size = (ed.map.width, ed.map.height);
            let print: BTreeSet<Cell> = changed.iter().flat_map(|s| footprint(s, size)).collect();
            let chain: Vec<Cell> = changed.iter().flat_map(|s| curves::chain(&s.points)).collect();
            // the widest window: 8 links round the chain, never more than 8 cells away
            let near = |c: Cell| chain.iter().any(|e| (e.0 - c.0).abs() + (e.1 - c.1).abs() <= 8);
            for z in 0..ed.map.height as i32 {
                for x in 0..ed.map.width as i32 {
                    if !print.contains(&(x, z)) {
                        assert_eq!(ground(&ed.map, (x, z)), ground(&before, (x, z)), "{cmd}: ground at {x}, {z}");
                    }
                }
            }
            let piece = |m: &WorldMap, c: Cell| m.modules.iter().find(|p| p.layer == ModuleLayer::Stroke && p.at == [c.0, c.1]).cloned();
            for p in before.modules.iter().chain(&ed.map.modules) {
                let c = (p.at[0], p.at[1]);
                if !near(c) {
                    assert_eq!(piece(&ed.map, c), piece(&before, c), "{cmd}: the piece at {c:?}");
                }
            }
        }
    }

    /// Every stroke edit through the tool is one undo step: undone, the map is as it was byte
    /// for byte; redone, as it was after.
    #[test]
    fn stroke_edits_are_one_undo_step_each() {
        let mut ed = editor();
        let mut steps = vec![ed.map.records()];
        for cmd in ["draw,path,1,3,5,17,5", "draw,river,2,3,21,29,21", "change,0,1,3,5,17,5,17,15", "salt,0,4", "delete,1"] {
            ed.stroke_command(cmd);
            steps.push(ed.map.records());
        }
        assert_eq!(ed.undo.len(), 5);
        for k in (0..5).rev() {
            ed.undo();
            assert_eq!(ed.map.records(), steps[k], "undone to step {k}");
        }
        for (k, step) in steps.iter().enumerate().skip(1) {
            ed.redo();
            assert_eq!(&ed.map.records(), step, "redone to step {k}");
        }
    }

    /// A path whose anchors can't be joined: its ground is laid, its old pieces stay, the panel
    /// and the status say where the gap is and its cells are marked; joined, the marks go.
    #[test]
    fn a_path_whose_anchors_cannot_be_joined_shows_its_report() {
        let mut ed = editor();
        ed.stroke_command("draw,path,1,1,1,7,1");
        ed.stroke_command("draw,path,1,13,9,13,13");
        let pieces = stroke_pieces(&ed);
        ed.stroke_command("anchors,0,cell:0,0|cell:6,4");
        assert_eq!(ed.map.strokes[0].anchors, ["cell:0,0", "cell:6,4"]);
        let (said, cells) = ed.strokes.marks.get("path").expect("a report").clone();
        assert_eq!(said, "The path from 1, 1 can't join \"cell:0,0\" and \"cell:6,4\": a gap of 6 cells between 3, 0 and 6, 4");
        assert_eq!(cells, [(3, 0), (6, 4)]);
        assert!(ed.status.contains(&said), "{}", ed.status);
        assert_eq!(stroke_pieces(&ed), pieces, "the previous pieces stay");
        // undone, the marks go with what they were marked against
        ed.undo();
        assert!(ed.strokes.marks.is_empty() && ed.map.strokes[0].anchors.is_empty());
        ed.redo();
        // the path drawn on to the second anchor: joined, laid, the marks gone
        ed.stroke_command("anchors,0,cell:0,0|cell:6,4");
        assert!(ed.strokes.marks.contains_key("path"));
        ed.stroke_command("draw,path,1,7,1,13,1,13,9");
        assert!(ed.strokes.marks.is_empty(), "{}", ed.status);
        assert_eq!(stroke_pieces(&ed).len(), curves::Chains::new(&ed.map.strokes).nodes.len());
    }

    /// Curves off: a stroke drawn lays no piece, its cells are marked and the status says so;
    /// Re-roll says why it can't. On again: its pieces are laid in one undo step, the marks go.
    #[test]
    fn curves_off_draws_strokes_and_lays_them_when_on_again() {
        let mut ed = editor();
        ed.solve_command("off,curves");
        ed.stroke_command("draw,fence,1,3,5,17,5");
        assert_eq!(ed.map.strokes.len(), 1);
        assert!(stroke_pieces(&ed).is_empty());
        let n = curves::chain(&ed.map.strokes[0].points).len();
        assert!(ed.status.contains(&format!("curves are off, so no pieces were laid ({n} cells marked)")), "{}", ed.status);
        assert_eq!(ed.strokes.marks["fence"].1.len(), n);
        ed.stroke_command("reroll,0");
        assert_eq!(ed.status, "Stroke: not re-rolled, curves are off");
        let steps = ed.undo.len();
        ed.solve_command("on,curves");
        assert_eq!(stroke_pieces(&ed).len(), n, "{}", ed.status);
        assert!(ed.strokes.marks.is_empty());
        assert_eq!(ed.undo.len(), steps + 1, "one undo step");
        // undone: the fence with no piece, marked again from the map
        ed.undo();
        assert_eq!(ed.strokes.marks["fence"].1.len(), n);
    }

    /// Re-roll lays a stroke's pieces from the next salt, one undo step each; a stroke's pinned
    /// pieces stay through its re-rolls and through a stroke drawn on from its end and re-rolled,
    /// all but the one whose links changed (the end that became a corner); the pin is saved.
    #[test]
    fn a_strokes_pinned_pieces_survive_rerolls_and_edits_next_to_it() {
        let mut ed = editor();
        ed.stroke_command("draw,fence,1,3,5,41,5");
        let steps = ed.undo.len();
        ed.stroke_command("pin,0");
        assert_eq!(ed.undo.len(), steps + 1);
        let pinned = stroke_pieces(&ed);
        assert!(pinned.iter().all(|p| p.by_hand), "{}", ed.status);
        assert!(ed.status.starts_with(&format!("Stroke: {} pieces of the fence pinned", pinned.len())), "{}", ed.status);
        assert!(content::to_text(&ed.map.records().0).contains("by_hand"), "the pin is saved");
        for _ in 0..3 {
            ed.stroke_command("reroll,0");
            assert!(ed.status.starts_with("Stroke: a fence re-rolled (salt "), "{}", ed.status);
            assert_eq!(stroke_pieces(&ed), pinned, "all pinned: the same pieces");
        }
        assert_eq!(ed.map.strokes[0].seed_salt, 3);
        assert_eq!(ed.undo.len(), steps + 4, "one undo step a re-roll");
        // a fence on from its east end: that end becomes a corner, the rest stay pinned
        ed.stroke_command("draw,fence,1,41,5,41,21");
        let corner = |p: &ModulePut| p.at == [20, 2];
        let kept = |ed: &MapEditor| pinned.iter().filter(|p| !corner(p)).all(|p| ed.map.modules.contains(p));
        assert!(kept(&ed), "{}", ed.status);
        assert!(!ed.map.modules.iter().any(|p| corner(p) && p.by_hand), "the corner laid again");
        let south = ed.map.strokes.iter().position(|s| s.points == [[41, 5], [41, 21]]).unwrap();
        for k in 0..4 {
            ed.stroke_command(&format!("reroll,{south}"));
            assert!(ed.status.starts_with("Stroke: a fence re-rolled"), "{k}: {}", ed.status);
            assert!(kept(&ed), "re-roll {k}");
        }
        ed.stroke_command("unpin,0");
        assert!(stroke_pieces(&ed).iter().all(|p| !p.by_hand), "{}", ed.status);
    }
}
