//! The Blocks tool: the volume layer's blocks (`WorldMap::blocks`), put and taken away a cell
//! and a slab at a time. Add puts a block against the face under the pointer (a block's or the
//! ground's): on a top it goes up, on a side it goes out; a drag lays a run of them. Remove takes
//! out the block under the pointer, or each one a drag crosses. After each change the pieces
//! round it are laid again (`world::volume::window::relay`: a small window, the rest of the
//! map's pieces as they were) and drawn at once. When a window can't be laid (decision D2), its
//! old pieces stay, its nodes are marked in red, the status and the Solve section say why (the
//! culprit ringed) and Re-roll lays them again from the next seed. Pin marks the pieces round a
//! block as put by hand: the solves round them leave them be. A click or a drag is one undo
//! step; one that changed nothing makes none.

use std::collections::HashSet;
use std::sync::{Arc, Weak};

use content::{Content, Level, ModuleLayer};
use glam::Vec3;
use render::scene::{Shape, ShapeKind};
use world::kit::Kit;
use world::volume::window::{self, Rules};
use world::volume::DualNode;
use world::WorldMap;

use super::floors::UNSOLVED;
use super::solve::Layer;
use super::{hint, mark, section, warn, MapEditor};

/// Why Remove does nothing on the ground.
pub(super) const NOT_A_BLOCK: &str = "that's the ground, not a block";

/// The face of a block or of the ground under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Hit {
    /// the cell and slab hit
    pub at: (i32, i32, Level),
    /// it's a block (else the ground)
    pub block: bool,
    /// the face's way out: x, up, z (one of them 1 or -1)
    pub face: [i32; 3],
}

impl Hit {
    /// The cell and slab on the other side of the face: where Add puts a block.
    pub fn beside(&self) -> Option<(i32, i32, Level)> {
        let s = Level::try_from(self.at.2 as i32 + self.face[1]).ok()?;
        Some((self.at.0 + self.face[0], self.at.1 + self.face[2], s))
    }

    /// Where the tool works: the slab beside the face when adding, the block hit when removing.
    pub fn target(&self, remove: bool) -> Option<(i32, i32, Level)> {
        if remove {
            self.block.then_some(self.at)
        } else {
            self.beside()
        }
    }
}

/// The Blocks tool's state.
#[derive(Default)]
pub(super) struct BlockTool {
    /// takes blocks out (else puts them)
    pub remove: bool,
    /// pins the pieces round blocks, or unpins them (else Add or Remove)
    pub pin: bool,
    /// this stroke pins (else unpins): as the first block's pieces weren't (were)
    pin_to: bool,
    /// the face under the pointer
    pub hit: Option<Hit>,
    /// the nodes whose pieces couldn't be laid (their old ones stay): the editor's, not saved
    pub unsolved: Vec<DualNode>,
    /// the nodes of the window last laid: what Re-roll lays again when none is marked
    pub last: Vec<DualNode>,
    /// something changed in this stroke (else its undo step is taken back)
    changed: bool,
    /// the places this stroke tried: gone over again, they're passed by quietly
    pub done: HashSet<(i32, i32, Level)>,
    /// the face and mode the status line last spoke for while hovering (`ghost_says`)
    pub hover: Option<(Hit, bool, bool)>,
    /// what it said then, taken back when the pointer moves to a place that's fine
    pub said: Option<String>,
    /// the ghost as drawn, fading out once gone (`ghost_tick`)
    pub drawn: super::ghost::Drawn,
    /// whether there were unsaved changes before the stroke
    was_dirty: bool,
    /// the volume kit of the content it was made from
    kit: Option<(Weak<Content>, Arc<Kit>)>,
}

/// The first face a ray meets, of a block or of the ground (`WorldMap::solid`), walking the
/// grid of cells and slabs; none when it meets nothing or starts inside something.
pub(super) fn pick(map: &WorldMap, lh: f32, origin: Vec3, dir: Vec3) -> Option<Hit> {
    let tops = || map.level.iter().copied().filter(|&l| l != content::ABYSS);
    let lo = tops().min().unwrap_or(0).min(0) as f32 - 1.0;
    let high_block = map.blocks.iter().map(|b| b.slab as i32 + 1).max().unwrap_or(0);
    let hi = (tops().max().unwrap_or(0) as i32).max(high_block) as f32 + 1.0;
    // in slabs up, not world units
    let (mut p, d) = (Vec3::new(origin.x, origin.y / lh, origin.z), Vec3::new(dir.x, dir.y / lh, dir.z));
    if p.y > hi {
        if d.y >= 0.0 {
            return None;
        }
        p += d * ((p.y - hi) / -d.y);
    } else if p.y < lo && d.y <= 0.0 {
        return None;
    }
    let mut v = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
    let (pa, da) = ([p.x, p.y, p.z], [d.x, d.y, d.z]);
    let step = da.map(|c| if c > 0.0 { 1 } else { -1 });
    let mut next = [0.0f32; 3];
    let mut delta = [f32::INFINITY; 3];
    for a in 0..3 {
        if da[a] != 0.0 {
            delta[a] = 1.0 / da[a].abs();
            let edge = if da[a] > 0.0 { v[a] as f32 + 1.0 - pa[a] } else { pa[a] - v[a] as f32 };
            next[a] = edge * delta[a];
        } else {
            next[a] = f32::INFINITY;
        }
    }
    let mut face: Option<[i32; 3]> = None;
    for _ in 0..4096 {
        if let Ok(s) = Level::try_from(v[1]) {
            let (x, z) = (v[0], v[2]);
            let block = map.block_at(x, z, s).is_some();
            if block || (map.inside(x, z) && map.solid(x, z, s)) {
                return face.map(|face| Hit { at: (x, z, s), block, face });
            }
        }
        let a = (0..3).min_by(|&i, &j| next[i].total_cmp(&next[j])).unwrap();
        v[a] += step[a];
        next[a] += delta[a];
        let mut f = [0; 3];
        f[a] = -step[a];
        face = Some(f);
        if (v[1] as f32) < lo - 1.0 || v[1] as f32 > hi + 1.0 {
            return None;
        }
    }
    None
}

impl MapEditor {
    /// The Blocks panel: Add or Remove, what they do, and the marked pieces' Re-roll.
    pub(super) fn blocks_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Blocks");
        ui.horizontal(|ui| {
            let (add, remove, pin) = (!self.blocks.remove && !self.blocks.pin, self.blocks.remove && !self.blocks.pin, self.blocks.pin);
            let r = ui.selectable_label(add, "Add").on_hover_text("Put a block against the face under the pointer");
            mark("uiBlocksAdd", &r);
            if r.clicked() {
                (self.blocks.remove, self.blocks.pin) = (false, false);
            }
            let r = ui.selectable_label(remove, "Remove").on_hover_text("Take out the block under the pointer");
            mark("uiBlocksRemove", &r);
            if r.clicked() {
                (self.blocks.remove, self.blocks.pin) = (true, false);
            }
            let r = ui.selectable_label(pin, "Pin").on_hover_text("Keep the pieces round a block as they are, whatever a solve round them does (click again to unpin)");
            mark("uiBlocksPin", &r);
            if r.clicked() {
                (self.blocks.remove, self.blocks.pin) = (false, true);
            }
        });
        if self.blocks.pin {
            hint(ui, "Click a block to pin the pieces round it (put by hand: re-solves and re-rolls leave them as they are), or unpin them if they were; drag to do each block crossed. A piece whose own blocks change is laid again all the same. A stroke is one undo step.");
        } else if self.blocks.remove {
            hint(ui, "Click a block to take it out; drag to take out each block crossed, at the height the pointer is on. A stroke is one undo step.");
        } else {
            hint(ui, "Click a face, of a block or of the ground, to put a block against it: on a top it goes up, on a side it goes out. Drag to lay a run. A stroke is one undo step.");
        }
        hint(ui, "The pieces round each change are laid again from the kit (walls, corners, roofs, stairs), the rest stay as they were. Blocks don't go on water, ramps, buildings or the Abyss, nor where something stands.");
        if !self.blocks.unsolved.is_empty() {
            let n = self.blocks.unsolved.len();
            warn(ui, &format!("{n} piece{} couldn't be laid: the old ones stay, marked in red.", if n == 1 { "" } else { "s" }));
        }
        if !self.blocks.unsolved.is_empty() || !self.blocks.last.is_empty() {
            // offered only when another seed can help: not after a proof, nor with volumes off
            let proof = self.solve.reports.iter().find(|r| r.layer == window::LAYER).filter(|r| !r.rerolls() && !self.blocks.unsolved.is_empty());
            let why = match (self.solve.is_on(Layer::Volumes), proof) {
                (false, _) => Some("Volumes are off: switch them on to lay pieces".to_string()),
                (true, Some(r)) => Some(format!("No seed can lay them: {}", r.headline())),
                (true, None) => None,
            };
            let what = if self.blocks.unsolved.is_empty() { "Lay the pieces of the last change again from the next seed (one undo step)" } else { "Lay the marked pieces again from the next seed (one undo step)" };
            let r = ui.add_enabled(why.is_none(), egui::Button::new("Re-roll")).on_hover_text(what).on_disabled_hover_text(why.unwrap_or_default());
            mark("uiBlocksReroll", &r);
            if r.clicked() {
                self.reroll_blocks();
            }
        }
        self.detail_reroll_button(ui);
        self.solve_panel(ui);
    }

    /// The pointer on the map with the Blocks tool.
    pub(super) fn blocks_input(&mut self, origin: Vec3, dir: Vec3, hovered: bool, pressed: bool, down: bool) {
        // a stroke goes by the blocks as they were when it began (its undo step): a run laid
        // along a top stays on that top, not on the blocks it just put
        let was = if self.stroke { self.undo.last().unwrap_or(&self.map) } else { &self.map };
        self.blocks.hit = pick(was, self.level_height, origin, dir).filter(|h| self.map.inside(h.at.0, h.at.1));
        self.ghost_says();
        let Some(hit) = self.blocks.hit else { return };
        if pressed && hovered {
            self.blocks.was_dirty = self.dirty;
            self.blocks.changed = false;
            self.blocks.done.clear();
            self.checkpoint();
            self.stroke = true;
        }
        if !(self.stroke && down) {
            return;
        }
        let Some((x, z, s)) = hit.target(self.blocks.remove || self.blocks.pin) else {
            if pressed {
                self.status = format!("Blocks: {NOT_A_BLOCK}");
            }
            return;
        };
        let cells = self.line_to((x, z));
        if self.blocks.pin {
            if pressed {
                // a stroke pins, unless the first block's pieces all were
                let nodes = window::touched(&[(x, z, s)]);
                let theirs: Vec<bool> = self.map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume && nodes.contains(&DualNode { at: p.at, slab: p.slab })).map(|p| p.by_hand).collect();
                self.blocks.pin_to = !theirs.iter().all(|&h| h);
            }
            let crossed: Vec<(i32, i32, Level)> = cells.into_iter().map(|(cx, cz)| (cx, cz, s)).filter(|&(cx, cz, s)| self.map.block_at(cx, cz, s).is_some() && self.blocks.done.insert((cx, cz, s))).collect();
            if !crossed.is_empty() {
                let n = self.pin_volume(&crossed, self.blocks.pin_to);
                self.blocks.changed |= n > 0;
                let what = match crossed[..] {
                    [(x, z, s)] => format!("{x}, {z} level {s}"),
                    _ => format!("{} blocks", crossed.len()),
                };
                self.status = format!("Blocks: the pieces round {what} {}, {n} changed", if self.blocks.pin_to { "pinned" } else { "unpinned" });
            }
            return;
        }
        let mut changed = vec![];
        let last = cells.len() - 1;
        for (k, c) in cells.into_iter().enumerate() {
            if let Some(b) = self.block_cell(c, s, k == last) {
                changed.push(b);
            }
        }
        if !changed.is_empty() {
            let what = match changed[..] {
                [(x, z, s)] => format!("{x}, {z} level {s}"),
                _ => format!("{} blocks", changed.len()),
            };
            let verb = if self.blocks.remove { "taken out" } else { "added" };
            self.relay_blocks(&changed, &format!("{what} {verb}"));
        }
    }

    /// A block put in or taken out of slab `s` of a cell, as the tool's mode says: the place
    /// when it changed. A refusal is said when `say` (the pointer's own place; those between two
    /// frames pass quietly).
    fn block_cell(&mut self, (x, z): (i32, i32), s: Level, say: bool) -> Option<(i32, i32, Level)> {
        if !self.blocks.done.insert((x, z, s)) {
            return None;
        }
        let out = if self.blocks.remove {
            self.map.remove_block(x, z, s, &self.content)
        } else {
            let block = content::Block { at: [x, z], slab: s, style: String::new() };
            self.map.add_block(block, self.min_level, self.max_level, &self.content)
        };
        match out {
            Ok(_) => {
                self.blocks.changed = true;
                Some((x, z, s))
            }
            Err(why) => {
                if say {
                    self.status = format!("Blocks: {x}, {z} level {s} not {}, {}", if self.blocks.remove { "taken out" } else { "added" }, why.why());
                }
                None
            }
        }
    }

    /// The game's volume kit, made again only when the content changed.
    pub(super) fn block_kit(&mut self) -> Result<Arc<Kit>, world::wfc::BuildError> {
        if let Some((of, kit)) = &self.blocks.kit {
            if of.ptr_eq(&Arc::downgrade(&self.content)) {
                return Ok(kit.clone());
            }
        }
        let kit = Arc::new(world::volume::kit(&self.content)?);
        self.blocks.kit = Some((Arc::downgrade(&self.content), kit.clone()));
        Ok(kit)
    }

    /// The pieces round `changed` laid again and drawn; when they can't be, the old ones stay,
    /// the window's nodes are marked and the report said. With volumes off none is laid and the
    /// places left unfit are marked. `what` opens the status line.
    pub(super) fn relay_blocks(&mut self, changed: &[(i32, i32, Level)], what: &str) {
        self.need_buildings = true;
        let kit = match self.block_kit() {
            Ok(kit) => kit,
            Err(e) => {
                self.status = format!("Blocks: {what}, no piece laid: the content has no volume kit ({e})");
                return;
            }
        };
        if !self.solve.is_on(Layer::Volumes) {
            self.blocks.unsolved = window::unfit(&self.map, &kit).unwrap_or_default();
            let n = self.blocks.unsolved.len();
            self.status = format!("Blocks: {what}; volumes are off, so no pieces were laid ({n} place{} marked)", if n == 1 { "" } else { "s" });
        } else {
            let rules = Rules::new(&kit, &self.content);
            match window::relay(&mut self.map, &rules, changed) {
                Ok(Ok(laid)) => {
                    self.blocks.unsolved.retain(|&n| !laid.area.contains(n));
                    if self.blocks.unsolved.is_empty() {
                        self.solved(Layer::Volumes);
                    }
                    let n = laid.modules.len();
                    self.status = format!("Blocks: {what}, {n} piece{} round it laid", if n == 1 { "" } else { "s" });
                    self.blocks.last = laid.area.nodes;
                }
                Ok(Err(u)) => self.unsolved_blocks(u, &format!("Blocks: {what}, but the pieces round it can't be laid")),
                Err(e) => self.status = format!("Blocks: {what}, no piece laid: {e}"),
            }
        }
        // the detail round the blocks changed, in the same undo step
        if let Some(said) = self.relay_detail() {
            self.status.push_str(&said);
        }
    }

    /// A volume window that couldn't be laid: its nodes marked, its report said and kept.
    fn unsolved_blocks(&mut self, u: window::Unsolved, opening: &str) {
        for n in u.nodes {
            if !self.blocks.unsolved.contains(&n) {
                self.blocks.unsolved.push(n);
            }
        }
        self.blocks.unsolved.sort();
        self.status = format!("{opening}: {}; the old ones stay, marked", u.report.headline());
        self.said(u.report);
    }

    /// Re-roll: the marked nodes (else the window last laid) laid again from the volume seed's
    /// next value, the pieces put by hand left as they are; one undo step. When it can't be
    /// laid, nothing changed, the seed neither (no undo step).
    pub(super) fn reroll_blocks(&mut self) {
        let window = if self.blocks.unsolved.is_empty() { self.blocks.last.clone() } else { self.blocks.unsolved.clone() };
        if !self.solve.is_on(Layer::Volumes) {
            self.status = "Blocks: not re-rolled, volumes are off".into();
            return;
        }
        if window.is_empty() {
            self.status = "Blocks: nothing to re-roll: change a block first".into();
            return;
        }
        let kit = match self.block_kit() {
            Ok(kit) => kit,
            Err(e) => {
                self.status = format!("Blocks: not re-rolled: the content has no volume kit ({e})");
                return;
            }
        };
        let was_dirty = self.dirty;
        self.checkpoint();
        self.need_buildings = true;
        let rules = Rules::new(&kit, &self.content);
        let seed = self.map.wfc.get(window::LAYER).map_or(window::FIRST_SEED, |w| w.seed);
        match window::reroll(&mut self.map, &rules, &window) {
            Ok(Ok(r)) => {
                self.blocks.unsolved.retain(|&n| !r.laid.area.contains(n));
                if self.blocks.unsolved.is_empty() {
                    self.solved(Layer::Volumes);
                }
                let n = r.laid.modules.len();
                self.status = match r.same {
                    true => format!("Blocks: re-rolled (seed {}), the same pieces: this window has no other arrangement", r.seed),
                    false => format!("Blocks: re-rolled (seed {}), {n} piece{} laid", r.seed, if n == 1 { "" } else { "s" }),
                };
                self.blocks.last = r.laid.area.nodes;
                if let Some(said) = self.relay_detail() {
                    self.status.push_str(&said);
                }
            }
            Ok(Err(u)) => {
                self.undo.pop();
                self.dirty = was_dirty;
                self.unsolved_blocks(u, &format!("Blocks: not re-rolled (the seed stays {seed})"));
            }
            Err(e) => {
                self.undo.pop();
                self.dirty = was_dirty;
                self.status = format!("Blocks: not re-rolled: {e}");
            }
        }
    }

    /// The volume pieces round these blocks pinned (put by hand) or unpinned: how many changed.
    fn pin_volume(&mut self, blocks: &[(i32, i32, Level)], pin: bool) -> usize {
        let at: Vec<(i32, i32, Option<Level>)> = window::touched(blocks).into_iter().map(|n| (n.at[0], n.at[1], Some(n.slab))).collect();
        let n = self.pin_pieces(ModuleLayer::Volume, &at, pin);
        if n > 0 {
            self.need_buildings = true;
        }
        n
    }

    /// The volume pieces round these blocks pinned or unpinned as one undo step (none when
    /// nothing changed), said in the status line.
    pub(super) fn pin_blocks(&mut self, blocks: &[(i32, i32, Level)], pin: bool) -> usize {
        let was_dirty = self.dirty;
        self.checkpoint();
        let n = self.pin_volume(blocks, pin);
        if n == 0 {
            self.undo.pop();
            self.dirty = was_dirty;
        }
        self.status = format!("Blocks: {n} piece{} {}", if n == 1 { "" } else { "s" }, if pin { "pinned" } else { "unpinned" });
        n
    }

    /// A stroke ends: if it changed nothing, its undo step is taken back.
    pub(super) fn blocks_stroke_ends(&mut self) {
        if !self.blocks.changed && self.undo.pop().is_some() {
            self.dirty = self.blocks.was_dirty;
        }
        self.blocks.changed = false;
        self.blocks.done.clear();
    }

    /// The marked nodes (what's under the pointer is the ghost, `ghost_batches`).
    pub(super) fn blocks_shapes(&self, overlays: &mut Vec<Shape>) {
        let lh = self.level_height;
        // a node sits on the corner of its four cells, between its two slabs
        for n in &self.blocks.unsolved {
            let center = Vec3::new(n.at[0] as f32, (n.slab as f32 + 1.0) * lh, n.at[1] as f32);
            overlays.push(Shape { kind: ShapeKind::Rect { width: 0.45, depth: 0.45 }, center, color: UNSOLVED, additive: false });
        }
        self.solve_shapes(ModuleLayer::Volume, overlays);
    }

    /// What the checks read: the face under the pointer ("x,z,s;fx,fy,fz"), the blocks
    /// ("x,z,s;…"), the volume pieces laid, the marked nodes, and the ghost (`Ghost::hook`) with
    /// its drawn alpha.
    pub(super) fn blocks_hooks(&self) {
        let ghost = self.blocks_ghost();
        crate::platform::set_hook("ghost", &ghost.as_ref().map(|g| g.hook()).unwrap_or_default());
        crate::platform::set_hook("ghostalpha", &format!("{:.2}", self.blocks.drawn.alpha));
        let hit = self.blocks.hit.map(|h| format!("{},{},{};{},{},{}", h.at.0, h.at.1, h.at.2, h.face[0], h.face[1], h.face[2]));
        crate::platform::set_hook("blockhit", &hit.unwrap_or_default());
        crate::platform::set_hook("blocks", &self.map.blocks.iter().map(|b| format!("{},{},{}", b.at[0], b.at[1], b.slab)).collect::<Vec<_>>().join(";"));
        crate::platform::set_hook("volume", &self.map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).count().to_string());
        crate::platform::set_hook("blockunsolved", &self.blocks.unsolved.iter().map(|n| format!("{},{},{}", n.at[0], n.at[1], n.slab)).collect::<Vec<_>>().join(";"));
    }
}

impl MapEditor {
    /// The node a roof piece goes on: the corner of the block under the pointer nearest where
    /// the pointer meets its face, at the block's slab (a piece laid there is the one under the
    /// pointer); none off a block.
    pub(super) fn roof_target(&self) -> Option<DualNode> {
        let hit = self.blocks.hit.filter(|h| h.block)?;
        let (x, z, s) = hit.at;
        // where the ray meets the face: on its plane, along the face's axis
        let (o, d) = self.last_ray?;
        let lh = self.level_height;
        let lo = Vec3::new(x as f32, s as f32 * lh, z as f32);
        let hi = lo + Vec3::new(1.0, lh, 1.0);
        let axis = hit.face.iter().position(|&f| f != 0)?;
        let plane = if hit.face[axis] > 0 { hi[axis] } else { lo[axis] };
        let p = if d[axis].abs() > 1e-6 { o + d * ((plane - o[axis]) / d[axis]) } else { (lo + hi) / 2.0 };
        let cx = if p.x - x as f32 >= 0.5 { x + 1 } else { x };
        let cz = if p.z - z as f32 >= 0.5 { z + 1 } else { z };
        Some(DualNode { at: [cx, cz], slab: s })
    }

    /// The volume kit as last made for this content, else made now (not kept: `block_kit`
    /// keeps it).
    pub(super) fn volume_kit(&self) -> Option<Arc<Kit>> {
        match &self.blocks.kit {
            Some((of, kit)) if of.upgrade().is_some_and(|of| Arc::ptr_eq(&of, &self.content)) => Some(kit.clone()),
            _ => world::volume::kit(&self.content).ok().map(Arc::new),
        }
    }
}

/// The kit's pieces that fit a node's blocks (their occupancy is its code), in the kit's order.
pub(super) fn roof_fits(kit: &Kit, map: &WorldMap, node: DualNode) -> Vec<(String, u8, bool)> {
    let code = world::volume::code(map, node);
    kit.variants().iter().filter(|v| v.layer == ModuleLayer::Volume && v.occupancy == code).map(|v| (v.module.clone(), v.turn, v.flip)).collect()
}

/// The next piece for a node: of those that fit its blocks, the one after the piece laid
/// there, wrapping round (the first when none of them is laid); none when none fits.
pub(super) fn roof_next(kit: &Kit, map: &WorldMap, node: DualNode) -> Option<(String, u8, bool)> {
    let fits = roof_fits(kit, map, node);
    let laid = map.modules.iter().find(|p| p.layer == ModuleLayer::Volume && p.at == node.at && p.slab == node.slab);
    // the laid piece as the kit keeps it (a turn it dropped as the same as another's)
    let laid = laid.and_then(|p| kit.index_of(&p.module, p.turn, p.flip)).and_then(|v| kit.key(v)).map(|(m, t, f)| (m.to_string(), t, f));
    let at = laid.and_then(|l| fits.iter().position(|f| *f == l));
    let next = at.map_or(0, |i| (i + 1) % fits.len().max(1));
    fits.get(next).cloned()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::path::Path;

    pub(in super::super) fn game_content() -> Content {
        content::disk::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    /// An editor on the game's content (its starter kit), with a flat field of 12 by 10 open.
    pub(in super::super) fn editor(c: Content) -> MapEditor {
        let dir = std::env::temp_dir().join("battle-frontier-blocks");
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(dir.to_str().unwrap()));
        ed.map = WorldMap::new("blocks_field", "Blocks field", 12, 10, "grass");
        ed.tool = super::super::Tool::Blocks;
        ed
    }

    fn saved(ed: &MapEditor) -> String {
        content::to_text(&ed.map.records().0)
    }

    /// Straight down onto a cell, from high above.
    pub(in super::super) fn down(x: i32, z: i32) -> (Vec3, Vec3) {
        (Vec3::new(x as f32 + 0.5, 30.0, z as f32 + 0.5), Vec3::NEG_Y)
    }

    /// A press, a drag along the rays given, and the release, as the view gives them.
    pub(in super::super) fn stroke(ed: &mut MapEditor, rays: &[(Vec3, Vec3)]) {
        for (k, &(o, d)) in rays.iter().enumerate() {
            ed.blocks_input(o, d, true, k == 0, true);
        }
        ed.blocks_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    pub(in super::super) fn click(ed: &mut MapEditor, ray: (Vec3, Vec3)) {
        stroke(ed, &[ray]);
    }

    pub(in super::super) fn blocks(ed: &MapEditor) -> Vec<(i32, i32, Level)> {
        ed.map.blocks.iter().map(|b| (b.at[0], b.at[1], b.slab)).collect()
    }

    /// Every node holding a block has a laid piece filling exactly its blocks, and no piece
    /// is laid where no block is.
    fn fully_laid(ed: &MapEditor) -> bool {
        let kit = world::volume::kit(&ed.content).unwrap();
        let dual = world::volume::Dual::of(&ed.map).unwrap();
        let laid: Vec<_> = ed.map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).collect();
        laid.len() == dual.nodes.len()
            && dual.nodes.iter().zip(&dual.codes).all(|(n, &c)| {
                laid.iter().any(|p| p.at == n.at && p.slab == n.slab && kit.index_of(&p.module, p.turn, p.flip).is_some_and(|v| kit.variants()[v as usize].occupancy == c))
            })
    }

    #[test]
    fn the_pointer_finds_the_face_it_is_on() {
        let mut ed = editor(game_content());
        let lh = ed.level_height;
        let (o, d) = down(3, 4);
        assert_eq!(pick(&ed.map, lh, o, d), Some(Hit { at: (3, 4, -1), block: false, face: [0, 1, 0] }), "the ground's top");
        assert_eq!(pick(&ed.map, lh, o, d).unwrap().beside(), Some((3, 4, 0)));
        ed.map.blocks.push(content::Block { at: [3, 4], slab: 0, style: String::new() });
        assert_eq!(pick(&ed.map, lh, o, d), Some(Hit { at: (3, 4, 0), block: true, face: [0, 1, 0] }), "the block's top");
        // level, from the east, into the block's east side
        let side = (Vec3::new(8.5, 0.5 * lh, 4.5), Vec3::NEG_X);
        assert_eq!(pick(&ed.map, lh, side.0, side.1), Some(Hit { at: (3, 4, 0), block: true, face: [1, 0, 0] }));
        // from the north, slanting down, onto its north side
        let slant = (Vec3::new(3.5, 0.5 * lh + 3.0, -2.5), Vec3::new(0.0, -3.0, 6.6).normalize());
        let hit = pick(&ed.map, lh, slant.0, slant.1).unwrap();
        assert_eq!((hit.at, hit.face), ((3, 4, 0), [0, 0, -1]), "{hit:?}");
        assert_eq!(pick(&ed.map, lh, Vec3::new(3.5, 30.0, 4.5), Vec3::Y), None, "looking up at nothing");
    }

    /// A click puts a block against the face under the pointer and lays the pieces round it at
    /// once; a drag lays a run in one undo step; undo gives the map back byte for byte; a
    /// refused click makes no undo step and says why.
    #[test]
    fn a_click_puts_a_block_against_the_face_and_lays_round_it() {
        let mut ed = editor(game_content());
        let lh = ed.level_height;
        let empty = saved(&ed);
        click(&mut ed, down(3, 4));
        assert_eq!(blocks(&ed), [(3, 4, 0)]);
        assert!(fully_laid(&ed), "{:?}", ed.map.modules);
        assert_eq!(ed.map.modules.len(), 8, "a block's eight corners");
        assert!(ed.status.starts_with("Blocks: 3, 4 level 0 added, 8 pieces round it laid"), "{}", ed.status);
        assert!(ed.need_buildings, "drawn at once");
        // on its top: up; on its east side: out
        click(&mut ed, down(3, 4));
        click(&mut ed, (Vec3::new(8.5, 0.5 * lh, 4.5), Vec3::NEG_X));
        assert_eq!(blocks(&ed), [(3, 4, 0), (3, 4, 1), (4, 4, 0)]);
        assert!(fully_laid(&ed));
        assert_eq!(ed.undo.len(), 3, "one undo step a click");
        // a drag along the ground: a run of five in one undo step, all laid
        let before = saved(&ed);
        stroke(&mut ed, &[down(2, 7), down(4, 7), down(6, 7)]);
        assert_eq!(blocks(&ed).iter().filter(|b| b.1 == 7).count(), 5, "{:?}", blocks(&ed));
        assert!(fully_laid(&ed));
        assert_eq!(ed.undo.len(), 4);
        // a drag over its top: a second course, laid on what the stroke began on (not a stack)
        stroke(&mut ed, &[down(2, 7), down(6, 7)]);
        assert_eq!(blocks(&ed).iter().filter(|b| b.1 == 7).map(|b| b.2).collect::<Vec<_>>(), [0, 1, 0, 1, 0, 1, 0, 1, 0, 1]);
        ed.undo();
        ed.undo();
        assert_eq!(saved(&ed), before, "undone a drag at a time, byte for byte");
        // refused: past the world's levels, no undo step
        ed.max_level = 2;
        click(&mut ed, down(3, 4));
        assert_eq!(ed.undo.len(), 3);
        assert!(ed.status.ends_with("3, 4 level 2 not added, outside the world's levels"), "{}", ed.status);
        for _ in 0..3 {
            ed.undo();
        }
        assert_eq!(saved(&ed), empty);
    }

    /// On ground at 59, a level under the world's top (60): a block in the top slab is added
    /// and laid round, and the map saved so says nothing to the content check; one higher is
    /// refused. At the bottom likewise: a block on ground at -20, the world's lowest.
    #[test]
    fn blocks_reach_the_worlds_top_and_bottom_and_the_check_takes_them() {
        for (ground, name) in [(59, "the top"), (-20, "the bottom")] {
            let mut ed = editor(game_content());
            assert_eq!((ed.min_level, ed.max_level), (-20, 60));
            ed.map.level.iter_mut().for_each(|l| *l = ground);
            let lh = ed.level_height;
            let above = |x: i32, z: i32| (Vec3::new(x as f32 + 0.5, 100.0 * lh, z as f32 + 0.5), Vec3::NEG_Y);
            click(&mut ed, above(3, 4));
            assert_eq!(blocks(&ed), [(3, 4, ground)], "{name}: {}", ed.status);
            assert!(fully_laid(&ed), "{name}: {:?}", ed.map.modules);
            let mut c = (*ed.content).clone();
            c.maps.put(ed.map.records().0, content::Space::Content);
            let said: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("maps/blocks_field")).collect();
            assert!(said.is_empty(), "{name}: {said:?}");
            if ground == 59 {
                // on its top: slab 60, past the world's top
                click(&mut ed, above(3, 4));
                assert_eq!(blocks(&ed), [(3, 4, 59)]);
                assert!(ed.status.ends_with("3, 4 level 60 not added, outside the world's levels"), "{}", ed.status);
            }
        }
    }

    /// The game's content and a lip along block tops, a detail piece (with its post).
    fn with_lips() -> Content {
        let mut c = game_content();
        for (id, slot, needs, sockets) in [("lip", "edge", vec!["block_top"], vec![("start", "lip|none"), ("end", "lip|none")]), ("lip_post", "vertex", vec![], vec![("join", "lip")])] {
            let m = content::Module {
                id: id.into(),
                layer: ModuleLayer::Detail,
                slot: slot.into(),
                mesh: format!("models/{id}.glb"),
                weight: 2,
                needs: needs.into_iter().map(String::from).collect(),
                sockets: content::Faces(sockets.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
                ..Default::default()
            };
            c.modules.put(m, content::Space::Content);
        }
        c
    }

    fn detail(ed: &MapEditor) -> Vec<content::ModulePut> {
        ed.map.modules.iter().filter(|p| p.layer == ModuleLayer::Detail).cloned().collect()
    }

    /// A block put lays the detail round it in the same undo step: one undo takes the block,
    /// its pieces and its detail back together. Re-roll detail is one undo step of its own, and
    /// leaves the blocks and their pieces as they were.
    #[test]
    fn a_block_lays_its_detail_and_reroll_moves_only_detail() {
        let mut ed = editor(with_lips());
        let empty = saved(&ed);
        click(&mut ed, down(3, 4));
        assert!(detail(&ed).iter().any(|p| p.module == "lip"), "{:?} / {}", detail(&ed), ed.status);
        ed.undo();
        assert_eq!(saved(&ed), empty, "one undo: the block, its pieces and its detail");
        stroke(&mut ed, &[down(3, 4), down(6, 4)]);
        let laid = saved(&ed);
        let volume: Vec<content::ModulePut> = ed.map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).cloned().collect();
        let (blocks_were, steps) = (blocks(&ed), ed.undo.len());
        let lips = detail(&ed);
        let mut rolls = vec![];
        for k in 1..=3 {
            ed.reroll_detail();
            assert_eq!(ed.undo.len(), steps + k, "one undo step a re-roll");
            assert_eq!(ed.map.detail_seed(), k as u32);
            assert!(ed.status.starts_with("Detail: re-rolled"), "{}", ed.status);
            assert_eq!(blocks(&ed), blocks_were);
            assert_eq!(ed.map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).cloned().collect::<Vec<_>>(), volume, "the walls stay");
            rolls.push(detail(&ed));
        }
        assert!(std::iter::once(&lips).chain(&rolls).collect::<Vec<_>>().windows(2).any(|w| w[0] != w[1]), "a re-roll lays the detail otherwise");
        for _ in 0..3 {
            ed.undo();
        }
        assert_eq!(saved(&ed), laid, "undone: as laid before the re-rolls");
    }

    /// Remove takes the block under the pointer out and lays its corner again; on the ground it
    /// does nothing and makes no undo step; undo puts the block and its pieces back exactly.
    #[test]
    fn remove_takes_a_block_out_and_undo_puts_it_back() {
        let mut ed = editor(game_content());
        stroke(&mut ed, &[down(2, 3), down(5, 3)]);
        stroke(&mut ed, &[down(2, 3), down(5, 3)]);
        let house = saved(&ed);
        let steps = ed.undo.len();
        ed.blocks.remove = true;
        click(&mut ed, down(3, 3));
        assert_eq!(blocks(&ed).len(), 7);
        assert!(ed.map.block_at(3, 3, 1).is_none());
        assert!(fully_laid(&ed));
        assert!(ed.status.starts_with("Blocks: 3, 3 level 1 taken out"), "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 1);
        click(&mut ed, down(9, 9));
        assert_eq!((ed.undo.len(), ed.status.as_str()), (steps + 1, "Blocks: that's the ground, not a block"));
        ed.undo();
        assert_eq!(saved(&ed), house, "undone: the block and its pieces as they were");
        // a drag along the top takes out each block crossed at that height
        stroke(&mut ed, &[down(2, 3), down(5, 3)]);
        assert_eq!(blocks(&ed), [(2, 3, 0), (3, 3, 0), (4, 3, 0), (5, 3, 0)]);
        assert!(fully_laid(&ed));
    }

    /// The game's content without the pieces for one block's corner (a kit with a hole).
    fn lacking_corners() -> Content {
        let mut lacking = game_content();
        let corner: Vec<String> = lacking.modules.iter().filter(|m| m.occupancy.as_ref().is_some_and(|o| format!("{}{}", o.low, o.high).matches('1').count() == 1)).map(|m| m.id.clone()).collect();
        assert!(!corner.is_empty());
        for id in &corner {
            lacking.modules.remove(id);
        }
        lacking
    }

    /// A kit lacking the piece for one block's corner can't lay round a lone block: the block
    /// is put, no piece is, its nodes are marked, the status and the Solve section say which
    /// place no piece fits (no debug text) and Re-roll isn't offered. A re-roll then changes
    /// nothing, the seed neither, and makes no undo step; with the whole kit back it lays them
    /// from the next seed and the marks and the report go. Undo marks again what doesn't fit the
    /// map it goes back to, from the map alone.
    #[test]
    fn a_window_that_cant_be_laid_keeps_the_old_pieces_and_is_marked() {
        let mut ed = editor(lacking_corners());
        click(&mut ed, down(3, 4));
        assert_eq!(blocks(&ed), [(3, 4, 0)], "the block is put");
        assert!(ed.map.modules.is_empty(), "no piece breaking the rules");
        assert!(ed.status.starts_with("Blocks: 3, 4 level 0 added, but the pieces round it can't be laid: the kit has no volume piece for the shape at "), "{}", ed.status);
        assert!(ed.status.ends_with("change the blocks or the kit; the old ones stay, marked"), "{}", ed.status);
        for debug in ["{", "Some(", "Conflict", "DualNode"] {
            assert!(!ed.status.contains(debug), "{}", ed.status);
        }
        assert!(ed.blocks.unsolved.contains(&DualNode { at: [3, 4], slab: 0 }), "{:?}", ed.blocks.unsolved);
        let report = ed.solve.reports.first().expect("said in the Solve section").clone();
        assert_eq!(report.kind, world::solve_report::Kind::NoFit);
        assert!(!report.rerolls(), "a proof: no seed helps");
        let culprit = report.culprit.expect("the place no piece fits");
        assert_eq!(report.cells[0], culprit, "the culprit first");
        assert!(ed.blocks.unsolved.iter().any(|&n| window::place(n) == culprit));
        let (steps, was) = (ed.undo.len(), saved(&ed));
        ed.reroll_blocks();
        assert_eq!(ed.undo.len(), steps, "nothing changed: no undo step");
        assert_eq!(saved(&ed), was, "the map and its seed as they were");
        assert!(ed.status.starts_with(&format!("Blocks: not re-rolled (the seed stays {})", window::FIRST_SEED)), "{}", ed.status);
        ed.content = Arc::new(game_content());
        ed.reroll_blocks();
        assert!(fully_laid(&ed), "{}", ed.status);
        assert_eq!(ed.map.wfc.get(window::LAYER).map(|w| w.seed), Some(window::FIRST_SEED + 1), "laid: the next seed");
        assert!(ed.blocks.unsolved.is_empty() && ed.solve.reports.is_empty(), "{:?} {:?}", ed.blocks.unsolved, ed.solve.reports);
        ed.undo();
        assert_eq!(ed.blocks.unsolved, window::touched(&[(3, 4, 0)]), "the block with no piece, marked again from the map");
        assert!(ed.solve.reports.is_empty(), "what was said of another map goes");
        ed.undo();
        assert!(ed.blocks.unsolved.is_empty(), "the empty field: nothing to mark");
    }

    /// A map opened with blocks whose pieces aren't laid (or don't fit) has them marked at once,
    /// from the map alone; no mark is ever saved.
    #[test]
    fn opening_a_map_marks_the_pieces_that_dont_fit() {
        let mut ed = editor(game_content());
        stroke(&mut ed, &[down(2, 3), down(4, 3)]);
        assert!(fully_laid(&ed));
        let mut map = ed.map.clone();
        map.modules.retain(|p| p.at[0] != 2);
        ed.map = map;
        ed.after_load();
        assert!(!ed.blocks.unsolved.is_empty());
        assert!(ed.blocks.unsolved.iter().all(|n| n.at[0] == 2), "{:?}", ed.blocks.unsolved);
        assert!(!saved(&ed).contains("unsolved"));
        // the next edit lays them too
        click(&mut ed, down(8, 8));
        assert!(fully_laid(&ed) && ed.blocks.unsolved.is_empty(), "{}", ed.status);
    }

    /// Volumes off: a block is put, no piece is laid, its places are marked and the status says
    /// so; Re-roll says why it can't. On again: the pieces left are laid in one undo step, and
    /// the marks go; undone, the map is as it was with volumes off.
    #[test]
    fn volumes_off_puts_blocks_and_lays_them_when_on_again() {
        let mut ed = editor(game_content());
        ed.solve_command("off,volumes");
        click(&mut ed, down(3, 4));
        assert_eq!(blocks(&ed), [(3, 4, 0)]);
        assert!(ed.map.modules.is_empty());
        assert!(ed.status.starts_with("Blocks: 3, 4 level 0 added; volumes are off, so no pieces were laid (8 places marked)"), "{}", ed.status);
        assert_eq!(ed.blocks.unsolved, window::touched(&[(3, 4, 0)]));
        ed.reroll_blocks();
        assert_eq!(ed.status, "Blocks: not re-rolled, volumes are off");
        let (steps, off) = (ed.undo.len(), saved(&ed));
        ed.solve_command("on,volumes");
        assert!(fully_laid(&ed), "{}", ed.status);
        assert!(ed.blocks.unsolved.is_empty());
        assert_eq!(ed.undo.len(), steps + 1, "one undo step");
        // on with nothing left to lay: no undo step
        ed.solve_command("off,volumes");
        ed.solve_command("on,volumes");
        assert_eq!(ed.undo.len(), steps + 1);
        ed.undo();
        assert_eq!(saved(&ed), off);
        assert_eq!(ed.blocks.unsolved, window::touched(&[(3, 4, 0)]), "marked again: the pieces aren't laid");
    }

    /// Detail off: a block lays its walls but no detail; on again, the detail round everything
    /// changed meanwhile is laid in one undo step, round each block, and nothing is left to lay.
    #[test]
    fn detail_off_lays_no_detail_till_it_is_on_again() {
        let mut ed = editor(with_lips());
        ed.solve_command("off,detail");
        click(&mut ed, down(3, 4));
        click(&mut ed, down(6, 4));
        assert!(detail(&ed).is_empty(), "{:?}", detail(&ed));
        assert!(fully_laid(&ed));
        assert!(ed.status.ends_with("; detail is off, so none was laid"), "{}", ed.status);
        ed.reroll_detail();
        assert_eq!(ed.status, "Detail: not re-rolled, detail is off");
        let steps = ed.undo.len();
        ed.solve_command("on,detail");
        assert_eq!(ed.undo.len(), steps + 1);
        // (half cells: a block's top is from 2x to 2x + 2)
        let round = |x: i32| detail(&ed).iter().any(|p| (2 * x..=2 * x + 2).contains(&p.at[0]) && p.module == "lip");
        assert!(round(3) && round(6), "{:?} / {}", detail(&ed), ed.status);
        let before = world::auto_detail::slots(&ed.map, &ed.content);
        let again = world::detail_layer::relay(&mut ed.map, &ed.content, &before).unwrap();
        assert_eq!((again.put, again.taken, again.unlaid.len()), (0, 0, 0), "nothing left to lay");
    }

    /// Pinned pieces round a block stay as they are through re-rolls and edits round them; the
    /// pin is saved (`by_hand`), one undo step; unpinned, a re-roll may lay them otherwise.
    #[test]
    fn pinned_pieces_survive_rerolls_and_edits_round_them() {
        let mut ed = editor(game_content());
        stroke(&mut ed, &[down(2, 4), down(6, 4)]);
        stroke(&mut ed, &[down(2, 4), down(6, 4)]);
        let steps = ed.undo.len();
        ed.solve_command("pin,4,4,0");
        assert_eq!(ed.undo.len(), steps + 1, "one undo step");
        assert!(ed.status.starts_with("Blocks: 8 pieces pinned"), "{}", ed.status);
        let pinned: Vec<content::ModulePut> = ed.map.modules.iter().filter(|p| p.by_hand).cloned().collect();
        assert_eq!(pinned.len(), 8);
        assert!(saved(&ed).contains("by_hand"), "the pin is saved");
        ed.solve_command("pin,4,4,0");
        assert_eq!(ed.undo.len(), steps + 1, "pinned again: nothing changed, no undo step");
        let kept = |ed: &MapEditor| pinned.iter().all(|p| ed.map.modules.contains(p));
        let mut seeds = vec![];
        for k in 0..6 {
            // a re-roll of the window last laid, and a block put and taken away round it
            ed.reroll_blocks();
            assert!(ed.status.starts_with("Blocks: re-rolled (seed "), "{}", ed.status);
            assert!(kept(&ed), "re-roll {k}: {}", ed.status);
            seeds.push(ed.map.wfc[window::LAYER].seed);
            ed.blocks.remove = k % 2 == 1;
            click(&mut ed, down(4, 7));
            assert!(kept(&ed) && fully_laid(&ed), "edit {k}: {}", ed.status);
        }
        assert!(seeds.windows(2).all(|w| w[1] == w[0] + 1), "{seeds:?}");
        // in Pin mode, a click on a block (the top course's) pins the pieces round it, a second
        // unpins them all
        (ed.blocks.remove, ed.blocks.pin) = (false, true);
        let steps = ed.undo.len();
        let round = window::touched(&[(4, 4, 1)]);
        let theirs = |ed: &MapEditor| ed.map.modules.iter().filter(|p| round.contains(&DualNode { at: p.at, slab: p.slab })).map(|p| p.by_hand).collect::<Vec<_>>();
        click(&mut ed, down(4, 4));
        assert!(ed.status.starts_with("Blocks: the pieces round 4, 4 level 1 pinned"), "{}", ed.status);
        assert!(theirs(&ed).iter().all(|&h| h));
        click(&mut ed, down(4, 4));
        assert!(ed.status.starts_with("Blocks: the pieces round 4, 4 level 1 unpinned"), "{}", ed.status);
        assert!(theirs(&ed).iter().all(|&h| !h));
        assert_eq!(ed.undo.len(), steps + 2, "one undo step a click");
        click(&mut ed, down(9, 9));
        assert_eq!(ed.undo.len(), steps + 2, "the ground: nothing to pin");
    }
}
