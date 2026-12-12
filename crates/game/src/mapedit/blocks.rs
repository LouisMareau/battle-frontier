//! The Blocks tool: the volume layer's blocks (`WorldMap::blocks`), put and taken away a cell
//! and a slab at a time. Add puts a block against the face under the pointer (a block's or the
//! ground's): on a top it goes up, on a side it goes out; a drag lays a run of them. Remove takes
//! out the block under the pointer, or each one a drag crosses. After each change the pieces
//! round it are laid again (`world::volume::window::relay`: a small window, the rest of the
//! map's pieces as they were) and drawn at once. When a window can't be laid (decision D2), its
//! old pieces stay, its nodes are marked in red and Re-roll lays them again with another seed.
//! A click or a drag is one undo step; one that changed nothing makes none.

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
use super::{hint, mark, section, warn, MapEditor};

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
    fn target(&self, remove: bool) -> Option<(i32, i32, Level)> {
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
    /// the face under the pointer
    pub hit: Option<Hit>,
    /// the nodes whose pieces couldn't be laid (their old ones stay): the editor's, not saved
    pub unsolved: Vec<DualNode>,
    /// something changed in this stroke (else its undo step is taken back)
    changed: bool,
    /// the places this stroke tried: gone over again, they're passed by quietly
    done: HashSet<(i32, i32, Level)>,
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
            let r = ui.selectable_label(!self.blocks.remove, "Add").on_hover_text("Put a block against the face under the pointer");
            mark("uiBlocksAdd", &r);
            if r.clicked() {
                self.blocks.remove = false;
            }
            let r = ui.selectable_label(self.blocks.remove, "Remove").on_hover_text("Take out the block under the pointer");
            mark("uiBlocksRemove", &r);
            if r.clicked() {
                self.blocks.remove = true;
            }
        });
        if self.blocks.remove {
            hint(ui, "Click a block to take it out; drag to take out each block crossed, at the height the pointer is on. A stroke is one undo step.");
        } else {
            hint(ui, "Click a face, of a block or of the ground, to put a block against it: on a top it goes up, on a side it goes out. Drag to lay a run. A stroke is one undo step.");
        }
        hint(ui, "The pieces round each change are laid again from the kit (walls, corners, roofs, stairs), the rest stay as they were. Blocks don't go on water, ramps, buildings or the Abyss, nor where something stands.");
        if !self.blocks.unsolved.is_empty() {
            let n = self.blocks.unsolved.len();
            warn(ui, &format!("{n} piece{} couldn't be laid: the old ones stay, marked in red.", if n == 1 { "" } else { "s" }));
            let r = ui.button("Re-roll").on_hover_text("Lay the marked pieces again with another seed (one undo step)");
            mark("uiBlocksReroll", &r);
            if r.clicked() {
                self.reroll_blocks();
            }
        }
        self.detail_reroll_button(ui);
    }

    /// The pointer on the map with the Blocks tool.
    pub(super) fn blocks_input(&mut self, origin: Vec3, dir: Vec3, hovered: bool, pressed: bool, down: bool) {
        // a stroke goes by the blocks as they were when it began (its undo step): a run laid
        // along a top stays on that top, not on the blocks it just put
        let was = if self.stroke { self.undo.last().unwrap_or(&self.map) } else { &self.map };
        self.blocks.hit = pick(was, self.level_height, origin, dir).filter(|h| self.map.inside(h.at.0, h.at.1));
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
        let Some((x, z, s)) = hit.target(self.blocks.remove) else {
            if pressed {
                self.status = "Blocks: that's the ground, not a block".into();
            }
            return;
        };
        let mut changed = vec![];
        let cells = self.line_to((x, z));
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
            self.map.add_block(block, self.min_level, self.max_level as Level, &self.content)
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
    fn block_kit(&mut self) -> Result<Arc<Kit>, world::wfc::BuildError> {
        if let Some((of, kit)) = &self.blocks.kit {
            if of.ptr_eq(&Arc::downgrade(&self.content)) {
                return Ok(kit.clone());
            }
        }
        let kit = Arc::new(world::volume::kit(&self.content)?);
        self.blocks.kit = Some((Arc::downgrade(&self.content), kit.clone()));
        Ok(kit)
    }

    /// The pieces round `changed` laid again and drawn; when they can't be, the old ones stay
    /// and the window's nodes are marked. `what` opens the status line.
    fn relay_blocks(&mut self, changed: &[(i32, i32, Level)], what: &str) {
        self.need_buildings = true;
        let kit = match self.block_kit() {
            Ok(kit) => kit,
            Err(e) => {
                self.status = format!("Blocks: {what}, no piece laid: the content has no volume kit ({e:?})");
                return;
            }
        };
        let rules = Rules::new(&kit, &self.content);
        match window::relay(&mut self.map, &rules, changed) {
            Ok(Ok(laid)) => {
                self.blocks.unsolved.retain(|&n| !laid.area.contains(n));
                let n = laid.modules.len();
                self.status = format!("Blocks: {what}, {n} piece{} round it laid", if n == 1 { "" } else { "s" });
            }
            Ok(Err(u)) => {
                for n in u.nodes {
                    if !self.blocks.unsolved.contains(&n) {
                        self.blocks.unsolved.push(n);
                    }
                }
                self.blocks.unsolved.sort();
                self.status = format!("Blocks: {what}, but the pieces round it can't be laid: the old ones stay, marked (Re-roll tries another seed)");
            }
            Err(e) => self.status = format!("Blocks: {what}, no piece laid ({e:?})"),
        }
        // the detail round the blocks changed, in the same undo step
        if let Some(said) = self.relay_detail() {
            self.status.push_str(&said);
        }
    }

    /// Re-roll: the layer's seed changed and the pieces that don't fit their blocks laid again
    /// (the marked ones); one undo step.
    pub(super) fn reroll_blocks(&mut self) {
        self.checkpoint();
        let header = self.map.wfc.entry(window::LAYER.to_string()).or_insert(content::Wfc { seed: window::FIRST_SEED, v: content::WFC_VERSION });
        header.seed = header.seed.wrapping_add(1);
        let seed = header.seed;
        self.relay_blocks(&[], &format!("re-rolled (seed {seed})"));
    }

    /// A stroke ends: if it changed nothing, its undo step is taken back.
    pub(super) fn blocks_stroke_ends(&mut self) {
        if !self.blocks.changed && self.undo.pop().is_some() {
            self.dirty = self.blocks.was_dirty;
        }
        self.blocks.changed = false;
        self.blocks.done.clear();
    }

    /// The face under the pointer (red where the tool can't work), and the marked nodes.
    pub(super) fn blocks_shapes(&self, overlays: &mut Vec<Shape>) {
        let lh = self.level_height;
        // a node sits on the corner of its four cells, between its two slabs
        for n in &self.blocks.unsolved {
            let center = Vec3::new(n.at[0] as f32, (n.slab as f32 + 1.0) * lh, n.at[1] as f32);
            overlays.push(Shape { kind: ShapeKind::Rect { width: 0.45, depth: 0.45 }, center, color: UNSOLVED, additive: false });
        }
        let Some(hit) = self.blocks.hit else { return };
        let ok = match hit.target(self.blocks.remove) {
            Some((x, z, s)) if self.blocks.remove => self.map.block_at(x, z, s).is_some(),
            Some((x, z, s)) => self.map.inside(x, z) && !self.map.solid(x, z, s) && self.map.block_at(x, z, s).is_none() && self.map.diggable(x, z, &self.content).is_ok(),
            None => false,
        };
        let color = if ok { [0.45, 0.85, 1.0, 0.5] } else { [1.0, 0.35, 0.3, 0.45] };
        // the face: the cell and slab's middle, moved out half a size along the face's way
        let (x, z, s) = hit.at;
        let half = Vec3::new(0.5, lh / 2.0, 0.5);
        let f = Vec3::new(hit.face[0] as f32, hit.face[1] as f32, hit.face[2] as f32);
        let center = Vec3::new(x as f32 + 0.5, (s as f32 + 0.5) * lh, z as f32 + 0.5) + f * (half + Vec3::splat(0.02));
        let (u, v) = match hit.face {
            [_, 0, 0] => (Vec3::Z * half.z, Vec3::Y * half.y),
            [0, _, 0] => (Vec3::X * half.x, Vec3::Z * half.z),
            _ => (Vec3::X * half.x, Vec3::Y * half.y),
        };
        let (u, v) = (u * 0.94, v * 0.94);
        overlays.push(Shape { kind: ShapeKind::Quad { corners: [-u - v, u - v, u + v, -u + v] }, center, color, additive: false });
    }

    /// What the checks read: the face under the pointer ("x,z,s;fx,fy,fz"), the blocks
    /// ("x,z,s;…"), the volume pieces laid, the marked nodes.
    pub(super) fn blocks_hooks(&self) {
        let hit = self.blocks.hit.map(|h| format!("{},{},{};{},{},{}", h.at.0, h.at.1, h.at.2, h.face[0], h.face[1], h.face[2]));
        crate::platform::set_hook("blockhit", &hit.unwrap_or_default());
        crate::platform::set_hook("blocks", &self.map.blocks.iter().map(|b| format!("{},{},{}", b.at[0], b.at[1], b.slab)).collect::<Vec<_>>().join(";"));
        crate::platform::set_hook("volume", &self.map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume).count().to_string());
        crate::platform::set_hook("blockunsolved", &self.blocks.unsolved.iter().map(|n| format!("{},{},{}", n.at[0], n.at[1], n.slab)).collect::<Vec<_>>().join(";"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn game_content() -> Content {
        content::disk::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
    }

    /// An editor on the game's content (its starter kit), with a flat field of 12 by 10 open.
    fn editor(c: Content) -> MapEditor {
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
    fn down(x: i32, z: i32) -> (Vec3, Vec3) {
        (Vec3::new(x as f32 + 0.5, 30.0, z as f32 + 0.5), Vec3::NEG_Y)
    }

    /// A press, a drag along the rays given, and the release, as the view gives them.
    fn stroke(ed: &mut MapEditor, rays: &[(Vec3, Vec3)]) {
        for (k, &(o, d)) in rays.iter().enumerate() {
            ed.blocks_input(o, d, true, k == 0, true);
        }
        ed.blocks_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    fn click(ed: &mut MapEditor, ray: (Vec3, Vec3)) {
        stroke(ed, &[ray]);
    }

    fn blocks(ed: &MapEditor) -> Vec<(i32, i32, Level)> {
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

    /// A kit lacking the piece for one block's corner can't lay round a lone block: the block
    /// is put, no piece is, its nodes are marked; Re-roll (one undo step, a new seed) still
    /// can't; with the whole kit back it lays them and the marks go. Undo takes the marks away.
    #[test]
    fn a_window_that_cant_be_laid_keeps_the_old_pieces_and_is_marked() {
        let full = game_content();
        let mut lacking = full.clone();
        let corner: Vec<String> = lacking.modules.iter().filter(|m| m.occupancy.as_ref().is_some_and(|o| format!("{}{}", o.low, o.high).matches('1').count() == 1)).map(|m| m.id.clone()).collect();
        assert!(!corner.is_empty());
        for id in &corner {
            lacking.modules.remove(id);
        }
        let mut ed = editor(lacking);
        click(&mut ed, down(3, 4));
        assert_eq!(blocks(&ed), [(3, 4, 0)], "the block is put");
        assert!(ed.map.modules.is_empty(), "no piece breaking the rules");
        assert!(ed.status.contains("can't be laid"), "{}", ed.status);
        assert!(ed.blocks.unsolved.contains(&DualNode { at: [3, 4], slab: 0 }), "{:?}", ed.blocks.unsolved);
        let steps = ed.undo.len();
        ed.reroll_blocks();
        assert_eq!(ed.undo.len(), steps + 1);
        assert_eq!(ed.map.wfc.get(window::LAYER).map(|w| w.seed), Some(window::FIRST_SEED + 1));
        assert!(ed.map.modules.is_empty() && !ed.blocks.unsolved.is_empty());
        ed.content = Arc::new(full);
        ed.reroll_blocks();
        assert!(fully_laid(&ed), "{}", ed.status);
        assert!(ed.blocks.unsolved.is_empty(), "{:?}", ed.blocks.unsolved);
        ed.undo();
        assert!(ed.blocks.unsolved.is_empty(), "undo clears the marks");
    }
}
