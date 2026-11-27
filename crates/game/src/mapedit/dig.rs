//! The Dig tool: a click takes out the tile of ground under the pointer (one level of it, a
//! slab: `WorldMap::dig`), and the level of the tile taken, its floor, is the one the tool
//! digs at from then on: dragging digs every cell the pointer crosses at that level, which is
//! how tunnels and caverns are made in a hill. The top tile of a cell lowers it a level; one
//! under it opens a hollow there. Alt+click picks the level again, Escape or a right click
//! forgets it, `+` / `-` move it a level. A stroke is one undo step.

use std::collections::HashSet;

use content::Level;
use glam::Vec3;
use render::scene::{Shape, ShapeKind};
use world::{Dug, NoDig, WorldMap};

use super::{hint, section, MapEditor};

/// The Dig tool's state.
#[derive(Default)]
pub(super) struct DigTool {
    /// the level dug at (the floor of the tile first taken), till it's forgotten
    pub level: Option<Level>,
    /// the tile under the pointer: its cell and its slab
    pub hit: Option<(i32, i32, Level)>,
    /// something was dug in this stroke (else its undo step is taken back)
    dug: bool,
    /// the cells this stroke dug: gone over again, they're passed by quietly
    dug_cells: HashSet<(i32, i32)>,
    /// whether there were unsaved changes before the stroke
    was_dirty: bool,
}

/// The first tile of solid ground a ray meets on a map: its cell and its slab (`WorldMap::solid`).
/// A cell's top is hit on its slab under the top, a cliff face or a hollow's wall on the slab
/// it's in, a hollow's floor on the slab under it and its ceiling on the one over it.
pub(super) fn pick(map: &WorldMap, lh: f32, origin: Vec3, dir: Vec3) -> Option<(i32, i32, Level)> {
    let tops = || map.level.iter().copied().filter(|&l| l != content::ABYSS);
    let top = tops().max().unwrap_or(0) as f32 * lh;
    let low = (tops().min().unwrap_or(0).min(0) as f32 - 1.0) * lh;
    // start where the ray comes down to the highest ground
    let mut t = if origin.y > top && dir.y < 0.0 { (origin.y - top) / -dir.y } else { 0.0 };
    for _ in 0..12000 {
        let p = origin + dir * t;
        if p.y < low {
            return None;
        }
        let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
        if let Some(l) = map.ground_at(x, z) {
            if p.y <= map.ground_y(p.x, p.z, l, lh) + 0.001 {
                let s = ((p.y / lh).floor() as Level).min(l - 1);
                if map.solid(x, z, s) {
                    return Some((x, z, s));
                }
            }
        }
        t += 0.025;
    }
    None
}

impl MapEditor {
    /// The Dig panel: what it does, and the level it digs at.
    pub(super) fn dig_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Dig");
        hint(ui, "Click the ground to take out the tile under the pointer: the level of its floor is the one the tool digs at from then on. Drag to dig on at that level, through hills: holes, tunnels and caverns. The top tile of a cell lowers it a level; one under it leaves the ground above as a roof.");
        hint(ui, "Alt+click: pick the level again. Escape or a right click: forget it. + / -: dig a level up or down. Water, ramps, buildings and the Abyss aren't dug; a top with something on it isn't lowered.");
        match self.dig.level {
            Some(l) => {
                ui.label(egui::RichText::new(format!("Digging at level {l}")).strong());
                if ui.button("Pick another level").on_hover_text("The next click picks the level again (Escape)").clicked() {
                    self.forget_dig_level();
                }
            }
            None => hint(ui, "No level yet: the first click picks it."),
        }
    }

    /// The pointer on the map with the Dig tool.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn dig_input(&mut self, origin: Vec3, dir: Vec3, hovered: bool, alt: bool, pressed: bool, down: bool, secondary: bool) {
        if secondary {
            self.forget_dig_level();
        }
        // a stroke goes by the ground as it was when it began (its undo step): what it dug
        // isn't what the pointer is over
        let was = if self.stroke { self.undo.last().unwrap_or(&self.map) } else { &self.map };
        self.dig.hit = pick(was, self.level_height, origin, dir).filter(|h| self.map.inside(h.0, h.1));
        let Some((x, z, s)) = self.dig.hit else { return };
        if pressed && hovered {
            if self.dig.level.is_none() || alt {
                self.dig.level = Some(s);
            }
            self.dig.was_dirty = self.dirty;
            self.dig.dug = false;
            self.dig.dug_cells.clear();
            self.checkpoint();
            self.stroke = true;
        }
        if self.stroke && down {
            for c in self.line_to((x, z)) {
                self.dig_cell(c);
            }
        }
    }

    /// Digs a cell at the tool's level, and says what came of it.
    pub(super) fn dig_cell(&mut self, (x, z): (i32, i32)) {
        let Some(l) = self.dig.level else { return };
        // held over a cell it dug, or back over it: the stroke's done with it
        if self.dig.dug_cells.contains(&(x, z)) {
            return;
        }
        match self.map.dig(x, z, l, self.min_level, &self.content) {
            Ok(dug) => {
                self.dig.dug = true;
                self.dig.dug_cells.insert((x, z));
                self.need_cells = true;
                self.need_ground = true;
                self.stroke_ground = true;
                if dug == Dug::Lowered {
                    self.need_trees = true;
                }
                let what = if dug == Dug::Lowered { "lowered a level" } else { "hollowed" };
                self.status = format!("Digging at level {l}: {x}, {z} {what}");
            }
            // gone over again in the same stroke: nothing to say
            Err(NoDig::Open) if self.dig.dug => {}
            Err(why) => self.status = format!("Digging at level {l}: {x}, {z} not dug, {}", why.why()),
        }
    }

    /// A stroke ends: if it dug nothing, its undo step is taken back.
    pub(super) fn dig_stroke_ends(&mut self) {
        if !self.dig.dug && self.undo.pop().is_some() {
            self.dirty = self.dig.was_dirty;
        }
        self.dig.dug = false;
        self.dig.dug_cells.clear();
    }

    /// The next click picks the level again.
    pub(super) fn forget_dig_level(&mut self) {
        if self.dig.level.take().is_some() {
            self.status = "Dig: the next click picks the level".into();
        }
    }

    /// `+` / `-` with a level picked: dig a level up or down (under the world's highest).
    pub(super) fn step_dig_level(&mut self, up: bool) {
        if let Some(l) = self.dig.level {
            let l = (l as i32 + if up { 1 } else { -1 }).clamp(self.min_level as i32, self.max_level as i32 - 1) as Level;
            self.dig.level = Some(l);
            self.status = format!("Digging at level {l}");
        }
    }

    /// The tile under the pointer, outlined at the level it'd be dug at.
    pub(super) fn dig_shapes(&self, shapes: &mut Vec<Shape>) {
        let Some((x, z, s)) = self.dig.hit else { return };
        let l = self.dig.level.unwrap_or(s);
        let ok = self.map.solid(x, z, l) && self.map.diggable(x, z, &self.content).is_ok() && l >= self.min_level;
        let color = if ok { [1.0, 0.8, 0.4, 0.45] } else { [1.0, 0.35, 0.3, 0.45] };
        let (cx, cz, y, t) = (x as f32 + 0.5, z as f32 + 0.5, (l + 1) as f32 * self.level_height + 0.04, 0.08);
        for (ox, oz, w, d) in [(0.0, -0.5, 1.0 + t, t), (0.0, 0.5, 1.0 + t, t), (-0.5, 0.0, t, 1.0 - t), (0.5, 0.0, t, 1.0 - t)] {
            shapes.push(Shape { kind: ShapeKind::Rect { width: w, depth: d }, center: Vec3::new(cx + ox, y, cz + oz), color, additive: false });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::jumps::tests::editor;
    use super::*;

    /// Straight down onto a cell, from high above.
    fn down(x: i32, z: i32) -> (Vec3, Vec3) {
        (Vec3::new(x as f32 + 0.5, 30.0, z as f32 + 0.5), Vec3::NEG_Y)
    }

    /// A press on the map, a drag over the cells given, and the release, as the view gives them.
    fn stroke(ed: &mut MapEditor, cells: &[(i32, i32)], alt: bool) {
        for (k, &(x, z)) in cells.iter().enumerate() {
            let (o, d) = down(x, z);
            ed.dig_input(o, d, true, alt && k == 0, k == 0, true, false);
        }
        ed.dig_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    /// A press on one cell, the button held there for more frames, and the release.
    fn hold(ed: &mut MapEditor, (x, z): (i32, i32), frames: usize) {
        let (o, d) = down(x, z);
        for k in 0..frames {
            ed.dig_input(o, d, true, false, k == 0, true, false);
        }
        ed.dig_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    /// A click held over the cell it lowered still says so: the frames after the first go over
    /// the same cell again, which the stroke already dug.
    #[test]
    fn a_held_click_still_says_the_cell_was_lowered() {
        let mut ed = editor();
        hold(&mut ed, (2, 2), 2);
        assert_eq!((ed.dig.level, ed.map.level_at(2, 2), ed.undo.len()), (Some(0), Some(0), 1));
        assert!(ed.status.ends_with("2, 2 lowered a level"), "{}", ed.status);
    }

    /// A cell the stroke never dug still says why it wasn't: dragged from a cell it lowered
    /// onto one whose top is already at the level dug at.
    #[test]
    fn a_cell_the_stroke_did_not_dig_says_why() {
        let mut ed = editor();
        stroke(&mut ed, &[(4, 4), (5, 4)], false);
        assert_eq!((ed.dig.level, ed.map.level_at(4, 4), ed.map.level_at(5, 4), ed.undo.len()), (Some(0), Some(0), Some(0), 1));
        assert!(ed.status.ends_with("5, 4 not dug, above the ground"), "{}", ed.status);
    }

    /// The pointer finds the top's tile, a cliff face's, a hollow's floor and ceiling.
    #[test]
    fn the_pointer_finds_the_tile_it_is_on() {
        let mut ed = editor();
        let lh = ed.level_height;
        let (o, d) = down(2, 2);
        assert_eq!(pick(&ed.map, lh, o, d), Some((2, 2, 0)), "the top of a cell a level up");
        assert_eq!(pick(&ed.map, lh, down(6, 6).0, d), Some((6, 6, 1)), "two levels up");
        // across, level, into the face of the cell two levels up from the one west of it
        let side = (Vec3::new(5.5, 1.5 * lh, 6.5), Vec3::X);
        assert_eq!(pick(&ed.map, lh, side.0, side.1), Some((6, 6, 1)));
        // from inside a hollow: its floor, its ceiling
        ed.map.level[3 * 12 + 3] = 5;
        ed.map.voids.push(content::Void { at: [3, 3], from: 1, to: 3 });
        let inside = Vec3::new(3.5, 2.0 * lh, 3.5);
        assert_eq!(pick(&ed.map, lh, inside, Vec3::NEG_Y), Some((3, 3, 0)));
        assert_eq!(pick(&ed.map, lh, inside, Vec3::Y), Some((3, 3, 3)));
    }

    /// The first click takes the top tile and sets the level to its floor; the drag digs on at
    /// that level, under the cells that are higher (a tunnel) and lowers those level with it;
    /// each stroke is one undo step, and a stroke that digs nothing makes none.
    #[test]
    fn a_stroke_digs_at_the_level_of_the_first_tile() {
        let mut ed = editor();
        // a hill five levels up in the east
        for z in 0..10 {
            for x in 7..12 {
                ed.map.level[z * 12 + x] = 5;
            }
        }
        // the first tile: the top of 7, 4 (slab 4): it goes down a level, the level is 4
        stroke(&mut ed, &[(7, 4)], false);
        assert_eq!((ed.dig.level, ed.map.level_at(7, 4), ed.undo.len()), (Some(4), Some(4), 1));
        // three levels down (the level keys), then a drag east under the hill's top
        for _ in 0..3 {
            ed.step_dig_level(false);
        }
        stroke(&mut ed, &[(7, 4), (8, 4), (9, 4)], false);
        assert_eq!(ed.dig.level, Some(1));
        assert_eq!((ed.map.level_at(7, 4), ed.map.voids_at(7, 4).len()), (Some(4), 1), "under its top this time");
        assert_eq!((ed.map.level_at(8, 4), ed.map.voids_at(8, 4)), (Some(5), &[content::Void { at: [8, 4], from: 1, to: 2 }][..]));
        assert_eq!(ed.map.voids_at(9, 4).len(), 1);
        assert_eq!(ed.undo.len(), 2, "one undo step for the stroke");
        assert!(ed.status.contains("9, 4 hollowed"), "{}", ed.status);
        // a level up over the same cells: the tunnel grows to two levels high
        ed.step_dig_level(true);
        stroke(&mut ed, &[(8, 4), (9, 4)], false);
        assert_eq!(ed.map.voids_at(8, 4), &[content::Void { at: [8, 4], from: 1, to: 3 }][..]);
        // water isn't dug, nor anything already open: no undo step
        let before = ed.undo.len();
        ed.dig.level = Some(0);
        stroke(&mut ed, &[(8, 2)], false);
        assert_eq!(ed.undo.len(), before);
        assert!(ed.status.contains("water"), "{}", ed.status);
        // undo takes the whole stroke back, redo brings it again
        ed.undo();
        assert_eq!(ed.map.voids_at(8, 4)[0].to, 2);
        ed.undo();
        assert!(ed.map.voids_at(8, 4).is_empty());
        assert_eq!((ed.map.level_at(7, 4), ed.map.voids_at(7, 4).len()), (Some(4), 0));
        ed.redo();
        assert_eq!(ed.map.voids_at(9, 4).len(), 1);
        // Alt+click picks the level again, Escape-like forgetting clears it
        stroke(&mut ed, &[(10, 7)], true);
        assert_eq!((ed.dig.level, ed.map.level_at(10, 7)), (Some(4), Some(4)));
        ed.forget_dig_level();
        assert_eq!(ed.dig.level, None);
    }
}
