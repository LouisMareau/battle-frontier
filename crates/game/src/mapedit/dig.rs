//! The Dig tool: a click takes out the block of ground under the pointer (one slab of one
//! cell: `WorldMap::dig`). The top block of a cell lowers it a level; a block under the top (a
//! cliff face, the wall, floor or ceiling of a hollow) opens a hollow there and leaves the
//! ground above as a roof. Dragging takes one block from each cell the pointer crosses, at the
//! height the pointer is on. The tool remembers nothing between clicks; a stroke is one undo
//! step.

use std::collections::HashSet;

use content::Level;
use glam::Vec3;
use render::scene::{Shape, ShapeKind};
use world::{Dug, WorldMap};

use super::{hint, section, MapEditor};

/// The Dig tool's state.
#[derive(Default)]
pub(super) struct DigTool {
    /// the block under the pointer: its cell and its slab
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
    /// The Dig panel: what it does.
    pub(super) fn dig_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Dig");
        hint(ui, "Click the ground to take out the block under the pointer. The top of a cell lowers it a level; a block under the top (a cliff face, the wall, floor or ceiling of a hollow) opens a hollow there and leaves the ground above as a roof. Drag to take one block from each cell crossed. A stroke is one undo step.");
        hint(ui, "To tunnel into a hill, click its face, then the wall at the back of the hole, and on. The sea's floor is dug too: the cell stays water and the sea gets deeper there, but no hollow opens under water. A lake's water, ramps, buildings and the Abyss aren't dug; a top with something on it isn't lowered.");
    }

    /// The pointer on the map with the Dig tool.
    pub(super) fn dig_input(&mut self, origin: Vec3, dir: Vec3, hovered: bool, pressed: bool, down: bool) {
        // a stroke goes by the ground as it was when it began (its undo step): what it dug
        // isn't what the pointer is over
        let was = if self.stroke { self.undo.last().unwrap_or(&self.map) } else { &self.map };
        self.dig.hit = pick(was, self.level_height, origin, dir).filter(|h| self.map.inside(h.0, h.1));
        let Some((x, z, s)) = self.dig.hit else { return };
        if pressed && hovered {
            self.dig.was_dirty = self.dirty;
            self.dig.dug = false;
            self.dig.dug_cells.clear();
            self.checkpoint();
            self.stroke = true;
        }
        if self.stroke && down {
            for c in self.line_to((x, z)) {
                self.dig_cell(c, s);
            }
        }
    }

    /// Digs a cell's block at the slab the pointer is on, and says what came of it. A cell the
    /// pointer passed over between two frames has no pick of its own: it loses the block at that
    /// slab when there's one, else its top.
    pub(super) fn dig_cell(&mut self, (x, z): (i32, i32), s: Level) {
        // held over a cell it dug, or back over it: the stroke's done with it
        if self.dig.dug_cells.contains(&(x, z)) {
            return;
        }
        let was = if self.stroke { self.undo.last().unwrap_or(&self.map) } else { &self.map };
        let s = if was.solid(x, z, s) { s } else { was.ground_at(x, z).map_or(s, |top| top - 1) };
        match self.map.dig(x, z, s, self.min_level, &self.content) {
            Ok(dug) => {
                self.dig.dug = true;
                self.dig.dug_cells.insert((x, z));
                self.need_cells = true;
                self.need_ground = true;
                self.stroke_ground = true;
                if dug == Dug::Lowered {
                    self.need_trees = true;
                    self.status = format!("Dig: {x}, {z} lowered a level");
                } else {
                    self.status = format!("Dig: {x}, {z} hollowed at level {s}");
                }
            }
            // gone over again in the same stroke: nothing to say
            Err(world::NoDig::Open) if self.dig.dug => {}
            Err(why) => self.status = format!("Dig: {x}, {z} not dug, {}", why.why()),
        }
    }

    /// A stroke ends: the detail round what it dug laid again, in its undo step; if it dug
    /// nothing, its undo step is taken back.
    pub(super) fn dig_stroke_ends(&mut self) {
        if self.dig.dug {
            self.need_buildings = true;
            if let Some(said) = self.relay_detail() {
                self.status.push_str(&said);
            }
        } else if self.undo.pop().is_some() {
            self.dirty = self.dig.was_dirty;
        }
        self.dig.dug = false;
        self.dig.dug_cells.clear();
    }

    /// The block under the pointer, outlined at its slab.
    pub(super) fn dig_shapes(&self, shapes: &mut Vec<Shape>) {
        let Some((x, z, s)) = self.dig.hit else { return };
        // the sea's floor is dug, but only its top: no hollows under water (`WorldMap::dig`)
        let water = self.map.diggable(x, z, &self.content) == Err(world::NoDig::Water);
        let top = self.map.level_at(x, z).unwrap_or(s + 1);
        let ok = self.map.solid(x, z, s) && self.map.dig_floor(x, z, &self.content).is_ok() && s >= self.min_level && (!water || s == top - 1);
        let color = if ok { [1.0, 0.8, 0.4, 0.45] } else { [1.0, 0.35, 0.3, 0.45] };
        let (cx, cz, y, t) = (x as f32 + 0.5, z as f32 + 0.5, (s + 1) as f32 * self.level_height + 0.04, 0.08);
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
    fn stroke(ed: &mut MapEditor, cells: &[(i32, i32)]) {
        for (k, &(x, z)) in cells.iter().enumerate() {
            let (o, d) = down(x, z);
            ed.dig_input(o, d, true, k == 0, true);
        }
        ed.dig_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    /// A click along a ray (into a face, or inside a hollow), and the release.
    fn click(ed: &mut MapEditor, origin: Vec3, dir: Vec3) {
        ed.dig_input(origin, dir, true, true, true);
        ed.dig_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    /// A press on one cell, the button held there for more frames, and the release.
    fn hold(ed: &mut MapEditor, (x, z): (i32, i32), frames: usize) {
        let (o, d) = down(x, z);
        for k in 0..frames {
            ed.dig_input(o, d, true, k == 0, true);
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
        assert_eq!((ed.map.level_at(2, 2), ed.undo.len()), (Some(0), 1));
        assert!(ed.status.ends_with("2, 2 lowered a level"), "{}", ed.status);
    }

    /// A cell the stroke never dug still says why it wasn't: dragged from a cell it lowered
    /// onto a lake (water above the sea, whose surface digging would lower).
    #[test]
    fn a_cell_the_stroke_did_not_dig_says_why() {
        let mut ed = editor();
        stroke(&mut ed, &[(7, 2), (8, 2)]);
        assert_eq!((ed.map.level_at(7, 2), ed.map.level_at(8, 2), ed.undo.len()), (Some(0), Some(1), 1));
        assert!(ed.status.ends_with("8, 2 not dug, a lake's water isn't dug, only the sea's"), "{}", ed.status);
    }

    /// The sea's floor digs as dry ground does: a stroke over seabed at -3 and -8 lowers each
    /// a level in one undo step, the cells stay water and the sea's surface stays 0; undo
    /// brings the floor back and redo digs it again. The pointer's outline says so, and is red
    /// on a slab under the seabed's top (no hollows under water).
    #[test]
    fn a_stroke_over_the_sea_digs_its_floor() {
        let mut ed = editor();
        let pond = ed.map.terrain_index("pond");
        for (x, l) in [(8, -3), (9, -8)] {
            ed.map.level[2 * 12 + x] = l;
            ed.map.terrain[2 * 12 + x] = pond;
        }
        let surfaces = ed.map.water_surfaces(&ed.content);
        assert_eq!((ed.map.surface_at(&ed.content, 8, 2), ed.map.surface_at(&ed.content, 9, 2)), (Some(0), Some(0)));
        // the outline over the seabed's top: dug (orange); a slab under it: red
        let (o, d) = down(8, 2);
        ed.dig_input(o, d, true, false, false);
        assert_eq!(ed.dig.hit, Some((8, 2, -4)));
        let color = |ed: &MapEditor| {
            let mut shapes = vec![];
            ed.dig_shapes(&mut shapes);
            shapes[0].color
        };
        assert_eq!(color(&ed), [1.0, 0.8, 0.4, 0.45]);
        ed.dig.hit = Some((8, 2, -6));
        assert_eq!(color(&ed), [1.0, 0.35, 0.3, 0.45]);
        stroke(&mut ed, &[(8, 2), (9, 2)]);
        assert_eq!((ed.map.level_at(8, 2), ed.map.level_at(9, 2), ed.undo.len()), (Some(-4), Some(-9), 1));
        assert_eq!((ed.map.terrain_at(8, 2), ed.map.terrain_at(9, 2)), (Some("pond"), Some("pond")));
        assert_eq!(ed.map.water_surfaces(&ed.content), surfaces, "the sea's surface doesn't move");
        assert!(ed.status.ends_with("9, 2 lowered a level"), "{}", ed.status);
        ed.undo();
        assert_eq!((ed.map.level_at(8, 2), ed.map.level_at(9, 2)), (Some(-3), Some(-8)));
        ed.redo();
        assert_eq!((ed.map.level_at(8, 2), ed.map.level_at(9, 2)), (Some(-4), Some(-9)));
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

    /// Each click takes out the block under the pointer and nothing more: a top lowers the cell,
    /// a face opens a hollow, the wall at the back of that hollow carries the tunnel on; a drag
    /// takes one block from every cell crossed and is one undo step; a stroke that digs nothing
    /// makes none; undo and redo go a stroke at a time.
    #[test]
    fn a_click_takes_the_block_under_the_pointer() {
        let mut ed = editor();
        let lh = ed.level_height;
        // a hill five levels up in the east
        for z in 0..10 {
            for x in 7..12 {
                ed.map.level[z * 12 + x] = 5;
            }
        }
        // the hill's top at 7, 4: down a level, and no level is remembered anywhere
        stroke(&mut ed, &[(7, 4)]);
        assert_eq!((ed.map.level_at(7, 4), ed.undo.len()), (Some(4), 1));
        // its west face, on slab 1: a hollow a level high under the top, which stays
        click(&mut ed, Vec3::new(6.5, 1.5 * lh, 4.5), Vec3::X);
        assert_eq!((ed.map.level_at(7, 4), ed.map.voids_at(7, 4)), (Some(4), &[content::Void { at: [7, 4], from: 1, to: 2 }][..]));
        assert!(ed.status.ends_with("7, 4 hollowed at level 1"), "{}", ed.status);
        // from inside that hole, the wall at its back: the tunnel grows a cell
        click(&mut ed, Vec3::new(7.5, 1.5 * lh, 4.5), Vec3::X);
        assert_eq!(ed.map.voids_at(8, 4), &[content::Void { at: [8, 4], from: 1, to: 2 }][..]);
        assert_eq!(ed.undo.len(), 3, "one undo step per click");
        // a drag over the hill's top: each cell crossed loses its top, in one undo step
        stroke(&mut ed, &[(9, 2), (10, 2), (11, 2)]);
        assert_eq!((ed.map.level_at(9, 2), ed.map.level_at(10, 2), ed.map.level_at(11, 2)), (Some(4), Some(4), Some(4)));
        assert_eq!(ed.undo.len(), 4);
        assert!(ed.status.ends_with("11, 2 lowered a level"), "{}", ed.status);
        // a fast drag: the cells the pointer skipped are dug too, at the pointer's slab where
        // there's ground there, else at their own top (the ditch at x 5 goes down with the rest)
        stroke(&mut ed, &[(7, 0), (3, 0)]);
        assert_eq!(ed.map.level_at(7, 0), Some(4));
        assert_eq!([6, 5, 4, 3].map(|x| ed.map.level_at(x, 0)), [Some(0), Some(-1), Some(0), Some(0)]);
        assert_eq!(ed.undo.len(), 5);
        // a lake's water isn't dug: no undo step
        stroke(&mut ed, &[(8, 2)]);
        assert_eq!(ed.undo.len(), 5);
        assert!(ed.status.contains("water"), "{}", ed.status);
        // undo takes a stroke back at a time, redo brings it again
        ed.undo();
        assert_eq!(ed.map.level_at(5, 0), Some(0));
        ed.undo();
        assert_eq!(ed.map.level_at(10, 2), Some(5));
        ed.undo();
        assert!(ed.map.voids_at(8, 4).is_empty());
        assert_eq!(ed.map.voids_at(7, 4).len(), 1);
        ed.redo();
        assert_eq!(ed.map.voids_at(8, 4).len(), 1);
    }
}
