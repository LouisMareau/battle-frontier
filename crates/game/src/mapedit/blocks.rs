//! The Build tool's blocks: the volume layer's blocks (`WorldMap::blocks`), put and taken away by
//! gestures (`Gesture`). With Walls, a press on the ground, or on a block's top lying on the
//! working level's plane, drags a rectangle footprint on that plane, one slab thick; a press on a
//! block's top elsewhere puts a block on it, or dragged up raises that top and the tops reached
//! from it side to side by whole slabs (the working level going up to the new top); a press on a
//! side puts a block against it, or drags a run along the pointer's path. Erase takes out the
//! block under the pointer, or each one a drag crosses. A gesture changes nothing till it's let
//! go: then it's done at once, the pieces round all it changed laid again in one window
//! (`world::volume::window::relay`, the rest of the map's pieces as they were) and drawn. When a
//! window can't be laid (decision D2), its old pieces stay, its nodes are marked in red, the
//! status and the Solve section say why (the culprit ringed) and Re-roll lays them again from
//! the next seed. Alt (with Walls) marks the pieces round a block, or each one a drag crosses, as
//! put by hand: the solves round them leave them be. A gesture is one undo step; one that
//! changes nothing makes none, and Esc drops one under way.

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
use super::{mark, warn, MapEditor};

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

/// What the Build tool's clicks on the map do: its places, one per toolbar button (W F D R X).
/// Walls and Erase are the blocks' Add and Remove.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum BuildPlace {
    #[default]
    Walls,
    Floor,
    Openings,
    Roof,
    Erase,
}

impl BuildPlace {
    pub const ALL: [BuildPlace; 5] = [BuildPlace::Walls, BuildPlace::Floor, BuildPlace::Openings, BuildPlace::Roof, BuildPlace::Erase];

    pub fn name(self) -> &'static str {
        match self {
            BuildPlace::Walls => "Walls",
            BuildPlace::Floor => "Floor",
            BuildPlace::Openings => "Doors and windows",
            BuildPlace::Roof => "Roof",
            BuildPlace::Erase => "Erase",
        }
    }

    /// Its name in the checks' hook.
    pub fn key(self) -> &'static str {
        match self {
            BuildPlace::Walls => "walls",
            BuildPlace::Floor => "floor",
            BuildPlace::Openings => "openings",
            BuildPlace::Roof => "roof",
            BuildPlace::Erase => "erase",
        }
    }

    /// Its button's mark, for the checks.
    pub fn mark(self) -> &'static str {
        match self {
            BuildPlace::Walls => "uiBuildWalls",
            BuildPlace::Floor => "uiBuildFloor",
            BuildPlace::Openings => "uiBuildOpenings",
            BuildPlace::Roof => "uiBuildRoof",
            BuildPlace::Erase => "uiBuildErase",
        }
    }

    /// It works on the blocks (Walls, Erase): the pointer picks their faces.
    pub fn on_blocks(self) -> bool {
        matches!(self, BuildPlace::Walls | BuildPlace::Erase)
    }

    /// Why it can't be picked yet, if it can't.
    pub(super) fn arriving(self) -> Option<&'static str> {
        None
    }
}

/// The blocks' state, under the Build tool.
#[derive(Default)]
pub(super) struct BlockTool {
    /// what a click does; kept for the editor's life, whatever tool or map is picked meanwhile
    pub place: BuildPlace,
    /// pins the pieces round blocks, or unpins them (with Walls, instead of adding)
    pub pin: bool,
    /// Alt was held as this stroke began: with Walls, it pins (or unpins) too
    pub alt: bool,
    /// the face under the pointer
    pub hit: Option<Hit>,
    /// the gesture under way: pressed, not let go yet (nothing it plans is done till then)
    pub gesture: Option<Gesture>,
    /// the nodes whose pieces couldn't be laid (their old ones stay): the editor's, not saved
    pub unsolved: Vec<DualNode>,
    /// the nodes of the window last laid: what Re-roll lays again when none is marked
    pub last: Vec<DualNode>,
    /// the face and mode (Erase, pinning) the status line last spoke for while hovering
    /// (`ghost_says`)
    pub hover: Option<(Hit, bool, bool)>,
    /// what it said then, taken back when the pointer moves to a place that's fine
    pub said: Option<String>,
    /// the ghost as drawn, fading out once gone (`ghost_tick`)
    pub drawn: super::ghost::Drawn,
    /// Doors and windows: the kind picked, what a click puts, the one dragged or erased
    pub opening: super::openings::OpeningTool,
    /// the volume kit of the content it was made from
    kit: Option<(Weak<Content>, Arc<Kit>)>,
}

/// A gesture of Walls or Erase under way: pressed, not let go yet. It changes nothing till it's
/// let go (`blocks_stroke_ends`): then all it plans (`planned_by`) is done at once, one undo step,
/// the pieces round all of it laid in one window; one that changes nothing leaves no step.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Gesture {
    /// Walls, pressed on the ground's top, on a block's top lying on the working level's plane,
    /// or on that plane where nothing is in front of it: the rectangle from the pressed cell to
    /// the pointer's on the plane of what was pressed, one slab thick (`slab`, the one over
    /// it), going up or down with the working level stepped meanwhile (`level`: as it was)
    Footprint { from: (i32, i32), to: (i32, i32), slab: Level, level: Level },
    /// Walls, pressed on the top of block `top` off that plane: a block on it (a click), or
    /// the tops reached from it side to side in its slab (`tops`, it first) raised by `up` whole
    /// slabs, a slab for every level height the pointer rises up the upright plane through the
    /// pressed point `at`, facing the view (`facing`, horizontal); `rose` once it has, so that
    /// back down to none it does nothing
    Raise { top: (i32, i32, Level), tops: Vec<(i32, i32)>, at: Vec3, facing: Vec3, up: u32, rose: bool },
    /// Walls, pressed on a side or an underside (a block's, or the ground's): a block against
    /// the face, or a run along the pointer's path in the slab beside the face under it
    Run { cells: Vec<(i32, i32, Level)> },
    /// Erase: every block the pointer crosses, at the height it's on
    Erase { cells: Vec<(i32, i32, Level)> },
    /// Walls with Alt (or Pin): the pieces round every block the pointer crosses pinned, or
    /// unpinned (`to`: as the first block's pieces weren't, or were, all pinned)
    Pin { to: Option<bool>, cells: Vec<(i32, i32, Level)> },
}

impl Gesture {
    /// Its name in the checks' hook.
    pub fn key(&self) -> &'static str {
        match self {
            Gesture::Footprint { .. } => "footprint",
            Gesture::Raise { .. } => "raise",
            Gesture::Run { .. } => "run",
            Gesture::Erase { .. } => "erase",
            Gesture::Pin { .. } => "pin",
        }
    }
}

/// The cells of the rectangle with corners `a` and `b`, a row at a time.
fn rectangle(a: (i32, i32), b: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    let (x0, x1, z0, z1) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
    (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| (x, z)))
}

/// The tops in slab `s` reached side to side from the block at `(x, z, s)`, it first: the blocks
/// of that slab with none on them, each once.
fn connected_top(map: &WorldMap, (x, z, s): (i32, i32, Level)) -> Vec<(i32, i32)> {
    let top = |x: i32, z: i32| map.block_at(x, z, s).is_some() && s.checked_add(1).is_some_and(|up| map.block_at(x, z, up).is_none());
    if !top(x, z) {
        return vec![];
    }
    let (mut out, mut seen) = (vec![(x, z)], HashSet::from([(x, z)]));
    let mut k = 0;
    while let Some(&(cx, cz)) = out.get(k) {
        k += 1;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let next = (cx + dx, cz + dz);
            if top(next.0, next.1) && seen.insert(next) {
                out.push(next);
            }
        }
    }
    out
}

impl BlockTool {
    /// Takes blocks out (else puts them, or pins).
    pub(super) fn erase(&self) -> bool {
        self.place == BuildPlace::Erase
    }

    /// Pins the pieces round blocks (or unpins them): Pin, or Walls with Alt held.
    pub(super) fn pinning(&self) -> bool {
        self.pin || (self.alt && self.place == BuildPlace::Walls)
    }
}

/// The node of the volume layer nearest the point where a ray meets the face it hit: the
/// corner of the face's cell nearest it, and the node whose two slabs meet nearest its height.
pub(super) fn node_at(hit: &Hit, lh: f32, origin: Vec3, dir: Vec3) -> Option<DualNode> {
    let (x, z, s) = hit.at;
    let a = hit.face.iter().position(|&f| f != 0)?;
    let (o, d) = (origin.to_array(), dir.to_array());
    // the face's plane, along its axis
    let plane = match a {
        0 => (x + hit.face[0].max(0)) as f32,
        1 => (s as i32 + hit.face[1].max(0)) as f32 * lh,
        _ => (z + hit.face[2].max(0)) as f32,
    };
    if d[a].abs() < 1e-6 {
        return None;
    }
    let p = origin + dir * ((plane - o[a]) / d[a]);
    let slab = Level::try_from((p.y / lh).round() as i32 - 1).ok()?;
    Some(DualNode { at: [p.x.round() as i32, p.z.round() as i32], slab })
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
    /// The pointer works on the blocks: the Build tool, no old-style building open, on Walls
    /// (or Pin) or Erase.
    pub(super) fn on_blocks(&self) -> bool {
        self.tool == super::Tool::Build && self.draft.is_none() && self.blocks.place.on_blocks()
    }

    /// The Build panel with no old-style building open: only what is rarely needed, the places
    /// being the toolbar's (their tooltips and the status line say what they do): the flooring
    /// picked while Floor is on, the folded old-style building, the marked pieces' warning and
    /// Re-roll, Re-roll detail and the Solve section.
    pub(super) fn blocks_panel(&mut self, ui: &mut egui::Ui) {
        if self.blocks.place == BuildPlace::Floor {
            self.floor_panel(ui);
        }
        if self.blocks.place == BuildPlace::Openings {
            self.openings_panel(ui);
        }
        self.old_style_section(ui);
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

    /// Roof: a click on a laid piece puts the next one of the kit that fills its node's blocks
    /// there, by hand (kept by the solves round it), the pieces round it laid again to follow;
    /// one that the pieces round it can't follow is passed over. Shift+click: the solver picks
    /// again. One undo step; none when nothing changed.
    pub(super) fn roof_click(&mut self, origin: Vec3, dir: Vec3, shift: bool) {
        let node = pick(&self.map, self.level_height, origin, dir).filter(|h| h.block).and_then(|h| node_at(&h, self.level_height, origin, dir));
        match node {
            Some(n) => self.roof_at(n, shift),
            None => self.status = "Roof: click a block's piece to change it".into(),
        }
    }

    /// Roof on node `n` (`roof_click`): the next piece kept, or (`shift`) the solver's again.
    pub(super) fn roof_at(&mut self, n: DualNode, shift: bool) {
        let Some(i) = self.map.modules.iter().position(|p| p.layer == ModuleLayer::Volume && p.at == n.at && p.slab == n.slab) else {
            self.status = format!("Roof: no piece at {}, {} level {}", n.at[0], n.at[1], n.slab);
            return;
        };
        if !self.solve.is_on(Layer::Volumes) {
            self.status = "Roof: volumes are off: switch them on to lay pieces".into();
            return;
        }
        let kit = match self.block_kit() {
            Ok(kit) => kit,
            Err(e) => {
                self.status = format!("Roof: the content has no volume kit ({e})");
                return;
            }
        };
        let was = self.map.modules[i].clone();
        // the pieces Roof offers there (the ghost's own list); the next first
        let fill = roof_choices(&kit, &self.content, &self.map, n);
        let now = kit.index_of(&was.module, was.turn, was.flip);
        let from = now.and_then(|v| fill.iter().position(|&f| f == v)).map_or(0, |k| k + 1);
        let tries: Vec<Option<u32>> = if shift { vec![None] } else { (0..fill.len()).map(|k| fill[(from + k) % fill.len()]).filter(|&v| Some(v) != now).map(Some).collect() };
        let was_dirty = self.dirty;
        self.checkpoint();
        let rules = Rules::new(&kit, &self.content);
        let mut why = None;
        for v in tries {
            let put = &mut self.map.modules[i];
            match v.and_then(|v| kit.key(v)) {
                Some((module, turn, flip)) => (put.module, put.turn, put.flip, put.by_hand) = (module.to_string(), turn, flip, true),
                None => put.by_hand = false,
            }
            match window::relay_round(&mut self.map, &rules, &[n]) {
                Ok(Ok(laid)) => {
                    self.blocks.unsolved.retain(|&m| !laid.area.contains(m));
                    self.blocks.last = laid.area.nodes;
                    self.need_buildings = true;
                    let now = self.map.modules.iter().find(|p| p.layer == ModuleLayer::Volume && p.at == n.at && p.slab == n.slab).cloned();
                    if now.as_ref() == Some(&was) && self.undo.last().is_some_and(|m| m.modules == self.map.modules) {
                        break;
                    }
                    let piece = now.map_or_else(String::new, |p| format!("{} turned {}", p.module, p.turn));
                    self.status = match shift {
                        true => format!("Roof: the solver picks at {}, {} level {} again: {piece}", n.at[0], n.at[1], n.slab),
                        false => format!("Roof: {piece} at {}, {} level {}, kept", n.at[0], n.at[1], n.slab),
                    };
                    if let Some(said) = self.relay_detail() {
                        self.status.push_str(&said);
                    }
                    return;
                }
                Ok(Err(u)) => why = Some(u.report.headline().to_string()),
                Err(e) => why = Some(e.to_string()),
            }
            self.map.modules[i] = was.clone();
        }
        // nothing changed: no undo step
        self.undo.pop();
        self.dirty = was_dirty;
        let at = format!("{}, {} level {}", n.at[0], n.at[1], n.slab);
        self.status = match why {
            Some(why) => format!("Roof: no other piece at {at} fits what's round it: {why}"),
            None if shift => format!("Roof: the solver picks {} at {at} again", was.module),
            None => format!("Roof: {} is the only piece that fits {at}", was.module),
        };
    }

    /// The pointer on the map with the Build tool's Walls, Erase or Pin (`on_blocks`): a press
    /// begins a gesture, a drag takes it on; nothing changes till it's let go
    /// (`blocks_stroke_ends`), so the map under the pointer is as the gesture found it.
    pub(super) fn blocks_input(&mut self, origin: Vec3, dir: Vec3, hovered: bool, pressed: bool, down: bool) {
        self.blocks.hit = pick(&self.map, self.level_height, origin, dir).filter(|h| self.map.inside(h.at.0, h.at.1));
        self.ghost_says();
        if pressed && hovered {
            // Erase over a door or window takes it, not the block behind it
            if self.blocks.erase() && self.erase_opening_at(origin, dir) {
                (self.blocks.gesture, self.stroke) = (None, true);
                return;
            }
            self.blocks.gesture = self.gesture_at(origin, dir);
            self.stroke = self.blocks.gesture.is_some();
        }
        // (the press's own frame too, in case it's let go in that frame)
        if self.stroke && (down || pressed) {
            self.gesture_follows(origin, dir);
        }
    }

    /// The gesture a press begins, by what's under the pointer (`Gesture`); none where nothing
    /// of the map is.
    fn gesture_at(&mut self, origin: Vec3, dir: Vec3) -> Option<Gesture> {
        let (lh, level) = (self.level_height, self.level);
        let hit = self.blocks.hit;
        if self.blocks.pinning() || self.blocks.erase() {
            if !hit?.block {
                self.status = "Blocks: that's the ground, not a block".into();
            }
            // (a drag from the ground may still cross blocks)
            return Some(match self.blocks.erase() {
                true => Gesture::Erase { cells: vec![] },
                false => Gesture::Pin { to: None, cells: vec![] },
            });
        }
        let top = |h: &Hit| h.face == [0, 1, 0];
        match hit {
            // the ground, or a block's top lying on the working level's plane: a footprint on it
            Some(h) if top(&h) && (!h.block || h.beside().is_some_and(|b| b.2 == level)) => {
                let slab = h.beside()?.2;
                Some(Gesture::Footprint { from: (h.at.0, h.at.1), to: (h.at.0, h.at.1), slab, level })
            }
            Some(h) if top(&h) => {
                // the pressed point on the top, and the upright plane through it facing the view
                let at = Self::plane(origin, dir, (h.at.2 as f32 + 1.0) * lh).unwrap_or(Vec3::new(h.at.0 as f32 + 0.5, (h.at.2 as f32 + 1.0) * lh, h.at.1 as f32 + 0.5));
                let facing = Vec3::new(-dir.x, 0.0, -dir.z).normalize_or_zero();
                Some(Gesture::Raise { top: h.at, tops: connected_top(&self.map, h.at), at, facing, up: 0, rose: false })
            }
            Some(_) => Some(Gesture::Run { cells: vec![] }),
            // nothing in front of the plane: the plane, on the map
            None => {
                let p = Self::plane(origin, dir, level as f32 * lh)?;
                let c = (p.x.floor() as i32, p.z.floor() as i32);
                self.map.inside(c.0, c.1).then_some(Gesture::Footprint { from: c, to: c, slab: level, level })
            }
        }
    }

    /// The gesture under way follows the pointer: the footprint's far corner, the height a top
    /// is raised to, the cells a run or Erase or Pin crosses. Nothing is changed.
    fn gesture_follows(&mut self, origin: Vec3, dir: Vec3) {
        let Some(mut g) = self.blocks.gesture.take() else { return };
        let (lh, hit) = (self.level_height, self.blocks.hit);
        match &mut g {
            Gesture::Footprint { to, slab, level, .. } => {
                if let Some(p) = self.footprint_slab(*slab, *level).and_then(|s| Self::plane(origin, dir, s as f32 * lh)) {
                    *to = ((p.x.floor() as i32).clamp(0, self.map.width as i32 - 1), (p.z.floor() as i32).clamp(0, self.map.height as i32 - 1));
                }
            }
            Gesture::Raise { top, at, facing, up, rose, .. } => {
                // where the pointer is on the upright plane: none when the view looks along it
                // (straight down: nothing raises)
                let d = dir.dot(*facing);
                let t = if d.abs() > 1e-4 { (*at - origin).dot(*facing) / d } else { -1.0 };
                if t > 0.0 {
                    let rise = (origin + dir * t).y - at.y;
                    // no higher than the world's top slab
                    let most = (self.max_level as i32 - 1 - top.2 as i32).max(0);
                    *up = ((rise / lh).round() as i32).clamp(0, most) as u32;
                    *rose |= *up > 0;
                }
            }
            Gesture::Run { cells } => {
                // the slab beside the face under the pointer, and the cells since the last one
                if let Some((x, z, s)) = hit.and_then(|h| h.beside()) {
                    for (cx, cz) in self.line_to((x, z)) {
                        if !cells.contains(&(cx, cz, s)) {
                            cells.push((cx, cz, s));
                        }
                    }
                }
            }
            Gesture::Erase { cells } | Gesture::Pin { cells, .. } => {
                if let Some((x, z, s)) = hit.and_then(|h| h.target(true)) {
                    for (cx, cz) in self.line_to((x, z)) {
                        if self.map.block_at(cx, cz, s).is_some() && !cells.contains(&(cx, cz, s)) {
                            cells.push((cx, cz, s));
                        }
                    }
                }
            }
        }
        if let Gesture::Pin { to: to @ None, cells } = &mut g {
            if let Some(&first) = cells.first() {
                // it pins, unless the first block's pieces all were
                let nodes = window::touched(&[first]);
                *to = Some(!self.map.modules.iter().filter(|p| p.layer == ModuleLayer::Volume && nodes.contains(&DualNode { at: p.at, slab: p.slab })).all(|p| p.by_hand));
            }
        }
        self.blocks.gesture = Some(g);
    }

    /// The slab a footprint is in now: its own, moved as the working level has been since.
    fn footprint_slab(&self, slab: Level, level: Level) -> Option<Level> {
        Level::try_from(slab as i32 + self.level as i32 - level as i32).ok()
    }

    /// What a gesture would do were it let go now: the cells and slabs it puts blocks in (takes
    /// them out of with Erase, pins the pieces round with Pin), those that will be refused too,
    /// in the order it met them.
    pub(super) fn planned_by(&self, g: &Gesture) -> Vec<(i32, i32, Level)> {
        match g {
            Gesture::Footprint { from, to, slab, level } => match self.footprint_slab(*slab, *level) {
                Some(s) => rectangle(*from, *to).map(|(x, z)| (x, z, s)).collect(),
                None => vec![],
            },
            // a click: a block on the top
            Gesture::Raise { top: (x, z, s), rose: false, .. } => s.checked_add(1).map(|s| (*x, *z, s)).into_iter().collect(),
            Gesture::Raise { top, tops, up, .. } => tops.iter().flat_map(|&(x, z)| (1..=*up as i32).filter_map(move |k| Level::try_from(top.2 as i32 + k).ok().map(|s| (x, z, s)))).collect(),
            Gesture::Run { cells } | Gesture::Erase { cells } | Gesture::Pin { cells, .. } => cells.clone(),
        }
    }

    /// The gesture under way's plan (`planned_by`), none without one: what a ghost of it shows.
    pub(super) fn planned(&self) -> Vec<(i32, i32, Level)> {
        self.blocks.gesture.as_ref().map_or_else(Vec::new, |g| self.planned_by(g))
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

    /// The gesture let go: all it plans done at once as one undo step, the pieces round all it
    /// changed laid in one window (and their detail), the places refused passed by and said; one
    /// that changes nothing makes no undo step and says why. A raised top takes the working
    /// level up to it.
    pub(super) fn blocks_stroke_ends(&mut self) {
        self.blocks.alt = false;
        if let Some(i) = self.blocks.opening.erase.take() {
            self.erase_opening(i);
            return;
        }
        let Some(g) = self.blocks.gesture.take() else { return };
        let plan = self.planned_by(&g);
        let what = |cells: &[(i32, i32, Level)]| match cells {
            [(x, z, s)] => format!("{x}, {z} level {s}"),
            _ => format!("{} blocks", cells.len()),
        };
        if let Gesture::Pin { to, .. } = g {
            if !plan.is_empty() {
                let to = to.unwrap_or(true);
                let n = self.pin_blocks(&plan, to);
                self.status = format!("Blocks: the pieces round {} {}, {n} changed", what(&plan), if to { "pinned" } else { "unpinned" });
            }
            return;
        }
        let erase = matches!(g, Gesture::Erase { .. });
        let verb = if erase { "taken out" } else { "added" };
        // asked first, of the map as it is: a block put or taken out changes no other place's
        // answer, so what's asked is what's done
        let (min, max) = (self.min_level, self.max_level);
        let ask = |&(x, z, s): &(i32, i32, Level)| if erase { self.map.can_remove(x, z, s, &self.content) } else { self.map.can_add(x, z, s, min, max, &self.content) };
        let (mut done, mut refused) = (vec![], vec![]);
        for c in plan {
            match ask(&c) {
                Ok(()) => done.push(c),
                Err(why) => refused.push((c, why)),
            }
        }
        if done.is_empty() {
            if let Some(&((x, z, s), why)) = refused.first() {
                let none = if refused.len() == 1 { format!("{x}, {z} level {s} not {verb}") } else { format!("none of {} blocks {verb}", refused.len()) };
                self.status = format!("Blocks: {none}, {}", why.why());
            }
            return;
        }
        let t = crate::platform::now_ms();
        self.checkpoint();
        for &(x, z, s) in &done {
            let _ = match erase {
                true => self.map.remove_block(x, z, s, &self.content),
                false => self.map.add_block(content::Block { at: [x, z], slab: s, style: String::new() }, min, max, &self.content),
            };
        }
        let skipped = match refused.first() {
            Some((_, why)) => format!(" ({} skipped: {})", refused.len(), why.why()),
            None => String::new(),
        };
        self.relay_blocks(&done, &format!("{} {verb}{skipped}", what(&done)));
        super::stream::cost("blocks gesture", t);
        if let Gesture::Raise { top, up: up @ 1.., .. } = g {
            self.level = (top.2 as i32 + up as i32 + 1).min(self.max_level as i32) as Level;
        }
    }

    /// The marked nodes (what's under the pointer, and the gesture under way, is the ghost,
    /// `ghost_batches`).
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
    /// ("x,z,s;…"), the volume pieces laid, the marked nodes, the Build tool's place ("walls",
    /// "erase", …, or "pin"), the gesture under way with what it plans ("footprint|x,z,s;…",
    /// empty without one), and the ghost (`Ghost::hook`) with its drawn alpha.
    pub(super) fn blocks_hooks(&self) {
        crate::platform::set_hook("buildplace", if self.blocks.pinning() { "pin" } else { self.blocks.place.key() });
        let plan = self.planned().iter().map(|(x, z, s)| format!("{x},{z},{s}")).collect::<Vec<_>>().join(";");
        crate::platform::set_hook("blockgesture", &self.blocks.gesture.as_ref().map(|g| format!("{}|{plan}", g.key())).unwrap_or_default());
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

/// The pieces Roof offers at a node, the click (`roof_at`) and the ghost (`roof_fits`,
/// `roof_next`) alike, in the kit's order: those that fill its blocks (their occupancy is its
/// code) as the solver's own domain has them, and the recipe-only ones (`Kit::recipe_only`)
/// carrying a tag a recipe forces at this node (a set-back's ledge and skirt, a jetty's pieces,
/// beside the plain block); every one that fills them when only recipe-only ones do. So a
/// jetty's rim is never offered at a wall's foot, nor a kerb on a stair. Beside a node a recipe
/// forces (and where no piece was put by hand), only the pieces one of its forced pieces can
/// stand by: a stair's sides never meet a set-back's kerbs, so the click would pass it over
/// there (unless that leaves none).
pub(super) fn roof_choices(kit: &Kit, content: &Content, map: &WorldMap, node: DualNode) -> Vec<u32> {
    let rules = Rules::new(kit, content);
    let variant = |v: u32| &kit.variants()[v as usize];
    let filling = |c: u8| (0..kit.variants().len() as u32).filter(move |&v| variant(v).layer == ModuleLayer::Volume && variant(v).occupancy == c);
    let carries = |v: u32, tags: &[&str]| variant(v).faces.iter().flatten().any(|t| tags.contains(&t.name.as_str()));
    let forced = window::forced(map, &rules.recipes, node);
    let fill: Vec<u32> = filling(world::volume::code(map, node)).collect();
    let free: Vec<u32> = fill.iter().copied().filter(|&v| !kit.recipe_only(v) || carries(v, &forced)).collect();
    let offered = if free.is_empty() { fill } else { free };
    // the forced neighbours' own pieces, by the face toward them (north, east, south, west, up, down)
    let beside: Vec<(usize, Vec<u32>)> = [[0, -1, 0], [1, 0, 0], [0, 1, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]]
        .iter()
        .enumerate()
        .filter_map(|(face, d)| {
            let m = DualNode { at: [node.at[0] + d[0], node.at[1] + d[1]], slab: node.slab + d[2] as Level };
            if map.modules.iter().any(|p| p.layer == ModuleLayer::Volume && p.at == m.at && p.slab == m.slab && p.by_hand) {
                return None;
            }
            let tags = window::forced(map, &rules.recipes, m);
            let theirs: Vec<u32> = filling(world::volume::code(map, m)).filter(|&w| carries(w, &tags)).collect();
            (!theirs.is_empty()).then_some((face, theirs))
        })
        .collect();
    let meet: Vec<u32> = offered.iter().copied().filter(|&v| beside.iter().all(|(face, theirs)| theirs.iter().any(|&w| variant(v).mates(*face, variant(w))))).collect();
    if meet.is_empty() {
        offered
    } else {
        meet
    }
}

/// The pieces Roof offers at a node (`roof_choices`), as module, turn and flip.
pub(super) fn roof_fits(kit: &Kit, content: &Content, map: &WorldMap, node: DualNode) -> Vec<(String, u8, bool)> {
    roof_choices(kit, content, map, node)
        .into_iter()
        .map(|v| &kit.variants()[v as usize])
        .map(|v| (v.module.clone(), v.turn, v.flip))
        .collect()
}

/// The next piece for a node: of those Roof offers there, the one after the piece laid
/// there, wrapping round (the first when none of them is laid); none when none fits.
pub(super) fn roof_next(kit: &Kit, content: &Content, map: &WorldMap, node: DualNode) -> Option<(String, u8, bool)> {
    let fits = roof_fits(kit, content, map, node);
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
        ed.tool = super::super::Tool::Build;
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

    /// A second course on the blocks of row `z` from `x0` to `x1`: a footprint dragged over
    /// their tops with the working level a level up (on its plane), then back down.
    fn course(ed: &mut MapEditor, z: i32, x0: i32, x1: i32) {
        ed.level += 1;
        stroke(ed, &[down(x0, z), down(x1, z)]);
        ed.level -= 1;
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
        // a drag over its tops on the level above: a second course (not a stack)
        course(&mut ed, 7, 2, 6);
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
        course(&mut ed, 3, 2, 5);
        let house = saved(&ed);
        let steps = ed.undo.len();
        ed.blocks.place = BuildPlace::Erase;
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
        // a drag along the top takes out each block crossed at that height, in one undo step
        let steps = ed.undo.len();
        stroke(&mut ed, &[down(2, 3), down(5, 3)]);
        assert_eq!(blocks(&ed), [(2, 3, 0), (3, 3, 0), (4, 3, 0), (5, 3, 0)]);
        assert!(fully_laid(&ed));
        assert_eq!(ed.undo.len(), steps + 1);
        assert!(ed.status.starts_with("Blocks: 4 blocks taken out, "), "{}", ed.status);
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
        course(&mut ed, 4, 2, 6);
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
            ed.blocks.place = if k % 2 == 1 { BuildPlace::Erase } else { BuildPlace::Walls };
            click(&mut ed, down(4, 7));
            assert!(kept(&ed) && fully_laid(&ed), "edit {k}: {}", ed.status);
        }
        assert!(seeds.windows(2).all(|w| w[1] == w[0] + 1), "{seeds:?}");
        // in Pin mode, a click on a block (the top course's) pins the pieces round it, a second
        // unpins them all
        (ed.blocks.place, ed.blocks.pin) = (BuildPlace::Walls, true);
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

    /// A frame of the editor's keys with `key` pressed, then one with it let go.
    fn key(ed: &mut MapEditor, ctx: &egui::Context, key: egui::Key) {
        let event = |pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut out = ctx.run_ui(egui::RawInput { events: vec![event(true)], ..Default::default() }, |ui| ed.keys(ui.ctx()));
        out.textures_delta.clear();
        let mut out = ctx.run_ui(egui::RawInput { events: vec![event(false)], ..Default::default() }, |_| {});
        out.textures_delta.clear();
    }

    /// 5 and 9 both open the Build tool (9 was the Blocks tool's); the place picked is kept
    /// through other tools and maps; Esc goes back to Select, but not mid-gesture nor with an
    /// old-style building open.
    #[test]
    fn digits_5_and_9_open_build_and_esc_goes_back_to_select() {
        use super::super::Tool;
        use egui::Key;
        let mut ed = editor(game_content());
        ed.welcome = false;
        let ctx = egui::Context::default();
        for k in [Key::Num9, Key::Num5] {
            key(&mut ed, &ctx, Key::Num1);
            assert_eq!(ed.tool, Tool::Select);
            key(&mut ed, &ctx, k);
            assert_eq!(ed.tool, Tool::Build, "{k:?}");
            assert!(ed.on_blocks(), "Walls, on the blocks");
        }
        ed.blocks.place = BuildPlace::Erase;
        key(&mut ed, &ctx, Key::Num2);
        key(&mut ed, &ctx, Key::Num9);
        ed.after_load();
        assert_eq!((ed.tool, ed.blocks.place), (Tool::Build, BuildPlace::Erase), "kept");
        ed.stroke = true;
        key(&mut ed, &ctx, Key::Escape);
        assert_eq!(ed.tool, Tool::Build, "a gesture under way");
        ed.stroke = false;
        ed.start_building(None);
        assert!(!ed.on_blocks(), "the old-style building has the pointer");
        key(&mut ed, &ctx, Key::Escape);
        assert_eq!((ed.tool, ed.draft.is_some()), (Tool::Build, true), "an old-style building open");
        ed.draft = None;
        key(&mut ed, &ctx, Key::Escape);
        assert_eq!(ed.tool, Tool::Select);
        assert_eq!(ed.blocks.place, BuildPlace::Erase, "still kept for the next time");
    }

    /// Roof: a click on a piece puts the next one that fills its blocks there, by hand, the
    /// pieces round it following (all still fit), one undo step, kept by a re-roll round it;
    /// Shift+click lets the solver pick again. Where no piece is: nothing, no undo step.
    #[test]
    fn roof_puts_the_next_piece_that_fits_and_keeps_it() {
        let mut ed = editor(game_content());
        stroke(&mut ed, &[down(2, 4), down(6, 4)]);
        course(&mut ed, 4, 2, 6);
        assert!(fully_laid(&ed));
        // the pointer on the top course, near a corner: the node there, between slabs 1 and 2
        let (o, d) = (Vec3::new(4.8, 30.0, 4.2), Vec3::NEG_Y);
        let hit = pick(&ed.map, ed.level_height, o, d).unwrap();
        assert_eq!(node_at(&hit, ed.level_height, o, d), Some(DualNode { at: [5, 4], slab: 1 }));
        // a node with more than one piece to fill it
        let kit = world::volume::kit(&ed.content).unwrap();
        let fits = |ed: &MapEditor, n: DualNode| {
            let code = world::volume::code(&ed.map, n);
            kit.variants().iter().enumerate().filter(|(v, k)| k.occupancy == code && !kit.recipe_only(*v as u32)).count()
        };
        let n = ed.map.modules.iter().map(|p| DualNode { at: p.at, slab: p.slab }).find(|&n| fits(&ed, n) > 1).expect("a node with a choice");
        let at = |ed: &MapEditor| ed.map.modules.iter().find(|p| p.layer == ModuleLayer::Volume && p.at == n.at && p.slab == n.slab).cloned().unwrap();
        let was = at(&ed);
        let steps = ed.undo.len();
        ed.roof_at(n, false);
        let now = at(&ed);
        assert!(now.by_hand && (&now.module, now.turn, now.flip) != (&was.module, was.turn, was.flip), "{}", ed.status);
        assert!(ed.status.starts_with("Roof: ") && ed.status.contains("kept"), "{}", ed.status);
        assert!(fully_laid(&ed), "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 1, "one undo step");
        ed.reroll_blocks();
        assert_eq!(at(&ed), now, "kept through a re-roll round it");
        ed.roof_at(n, true);
        assert!(!at(&ed).by_hand, "{}", ed.status);
        assert!(fully_laid(&ed), "{}", ed.status);
        let steps = ed.undo.len();
        ed.roof_at(DualNode { at: [10, 9], slab: 0 }, false);
        assert_eq!(ed.undo.len(), steps, "no piece there: no undo step");
        assert!(ed.status.starts_with("Roof: no piece at"), "{}", ed.status);
    }

    /// Roof on a set-back's or a jetty's piece (laid only where their recipes force them)
    /// offers their own pieces beside the free ones that fill the node's blocks, in the kit's
    /// order: each click puts the next by hand, the map still fully laid, one undo step each, and
    /// undo gives the pieces back; a re-roll lays them again, the set-back one kind all along and
    /// the jetty whole.
    #[test]
    fn roof_cycles_the_set_back_and_jetty_pieces() {
        let mut ed = editor(game_content());
        // a storey of 8 by 4 cells, two slabs high, and over it one of 8 by 4 a cell further
        // north: a jetty along the north front, a set-back along the south one
        for (z0, z1, s0, s1) in [(3, 6, 0, 1), (2, 5, 2, 3)] {
            for z in z0..=z1 {
                for x in 2..=9 {
                    for slab in s0..=s1 {
                        ed.map.blocks.push(content::Block { at: [x, z], slab, style: String::new() });
                    }
                }
            }
        }
        ed.map.blocks.sort_by_key(content::Block::key);
        ed.map.wfc.insert(window::LAYER.into(), content::Wfc { seed: 0, v: content::WFC_VERSION });
        let kit = world::volume::kit(&ed.content).unwrap();
        let every = blocks(&ed);
        window::relay(&mut ed.map, &Rules::new(&kit, &ed.content), &every).unwrap().unwrap_or_else(|u| panic!("{}", u.report));
        assert!(fully_laid(&ed));
        let at = |ed: &MapEditor, n: DualNode| ed.map.modules.iter().find(|p| p.layer == ModuleLayer::Volume && p.at == n.at && p.slab == n.slab).cloned().unwrap();
        let (set_back, jetty) = (DualNode { at: [5, 6], slab: 1 }, DualNode { at: [5, 3], slab: 1 });
        assert!(["ledge_run", "skirt_run"].contains(&at(&ed, set_back).module.as_str()), "{:?}", at(&ed, set_back));
        assert_eq!(at(&ed, jetty).module, "jetty_back_run");
        // round the cycle at each, back to the piece laid there; then undone step by step
        let mut offered = vec![];
        for n in [set_back, jetty] {
            let (was, before, steps) = (at(&ed, n), ed.map.modules.clone(), ed.undo.len());
            let mut seen: Vec<String> = vec![];
            for _ in 0..16 {
                ed.roof_at(n, false);
                let now = at(&ed, n);
                assert!(now.by_hand && fully_laid(&ed), "{}", ed.status);
                seen.push(now.module.clone());
                if (&now.module, now.turn, now.flip) == (&was.module, was.turn, was.flip) {
                    break;
                }
            }
            assert_eq!(ed.undo.len(), steps + seen.len(), "a step each: {seen:?}");
            for _ in 0..seen.len() {
                ed.undo();
            }
            assert_eq!(ed.map.modules, before, "undone, the pieces as they were");
            offered.push(seen);
        }
        // (the stairs fill the set-back's blocks too, but a run's neighbours keep their side tags)
        assert_eq!(offered, [vec!["skirt_run", "ground_run", "ledge_run"], vec!["block_1100_1111", "jetty_back_run"]], "the cycles");
        // a re-roll lays them again: the set-back one kind all along, the jetty whole
        ed.reroll_blocks();
        assert!(fully_laid(&ed), "{}", ed.status);
        let run: Vec<String> = (3..=9).map(|x| at(&ed, DualNode { at: [x, 6], slab: 1 }).module).collect();
        assert!(run.iter().all(|m| m == "ledge_run") || run.iter().all(|m| m == "skirt_run"), "{run:?}");
        for x in 3..=9 {
            assert_eq!((at(&ed, DualNode { at: [x, 3], slab: 1 }).module, at(&ed, DualNode { at: [x, 2], slab: 1 }).module), ("jetty_back_run".into(), "jetty_under_run".into()));
        }
    }

    /// Floor: the flooring picked laid on a block house's cells, its ground floor (the map's
    /// floors have no level yet), as the Floors tab lays it: one undo step.
    #[test]
    fn floor_lays_the_flooring_on_a_block_houses_ground_floor() {
        let mut ed = editor(game_content());
        stroke(&mut ed, &[down(2, 4), down(6, 4)]);
        ed.blocks.place = BuildPlace::Floor;
        assert!(!ed.on_blocks());
        ed.floorer.brush = super::super::floors::floorings(&ed).into_iter().map(|c| c.0).next().expect("a flooring");
        let steps = ed.undo.len();
        ed.ground_hit = Some((4, 4));
        ed.floor_input(true, true, true);
        ed.floor_stroke_ends();
        assert!(ed.map.floors.iter().any(|t| t.cell == [4, 4]), "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 1);
    }

    /// An old-style building isn't drawn over blocks: its footprint passes their cells by, and
    /// one holding a block goes no further than the footprint.
    #[test]
    fn an_old_style_footprint_refuses_cells_holding_blocks() {
        let mut ed = editor(game_content());
        click(&mut ed, down(4, 4));
        ed.start_building(None);
        ed.build_view(Vec3::new(4.5, 30.0, 4.5), Vec3::NEG_Y, false, true, true, false, true);
        assert!(!ed.draft.as_ref().unwrap().cells.contains(&(4, 4)));
        assert!(ed.status.starts_with("Footprint: not on cells holding blocks"), "{}", ed.status);
        ed.draft.as_mut().unwrap().cells = vec![(4, 4), (5, 4)];
        ed.open_design();
        assert_eq!(ed.draft.as_ref().map(|d| d.step), Some(super::super::build::Step::Footprint));
        assert!(ed.status.starts_with("Blocks are already there"), "{}", ed.status);
    }

    /// The Build panel holds only what is rarely needed: no place buttons nor Pin (the
    /// toolbar's, and Alt), the flooring while Floor is on; the folded Old-style building's
    /// New building starts a footprint in one click.
    #[test]
    fn the_build_panel_is_slim_and_starts_an_old_style_building() {
        let mut ed = editor(game_content());
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(360.0, 3000.0));
        let mut frame = |ed: &mut MapEditor, events: Vec<egui::Event>| {
            crate::platform::clear_hooks();
            let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), ..Default::default() }, |ui| ed.tools_panel(ui));
            out.textures_delta.clear();
        };
        let at = |name: &str| {
            let v: Vec<f32> = crate::platform::hook(name).unwrap_or_default().split(',').filter_map(|s| s.parse().ok()).collect();
            assert_eq!(v.len(), 2, "{name} drawn");
            egui::pos2(v[0], v[1])
        };
        let press = |ed: &mut MapEditor, frame: &mut dyn FnMut(&mut MapEditor, Vec<egui::Event>), pos: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            frame(ed, vec![egui::Event::PointerMoved(pos)]);
            frame(ed, vec![button(true)]);
            frame(ed, vec![button(false)]);
        };
        frame(&mut ed, vec![]);
        for place in BuildPlace::ALL {
            assert_eq!(crate::platform::hook(place.mark()), None, "the places are the toolbar's");
        }
        assert_eq!(crate::platform::hook("uiBuildPin"), None, "Alt pins");
        assert_eq!(crate::platform::hook("uiFloorNone"), None, "no flooring with Walls");
        ed.blocks.place = BuildPlace::Floor;
        frame(&mut ed, vec![]);
        assert!(crate::platform::hook("uiFloorNone").is_some(), "the flooring, with Floor");
        ed.blocks.place = BuildPlace::Erase;
        frame(&mut ed, vec![]);
        assert!(ed.draft.is_none());
        press(&mut ed, &mut frame, at("uiOldBuilding"));
        assert_eq!(ed.draft.as_ref().map(|d| d.step), Some(super::super::build::Step::Footprint));
        assert_eq!(ed.tool, super::super::Tool::Build);
    }

    /// A ray from `from` through `to`.
    fn ray(from: Vec3, to: Vec3) -> (Vec3, Vec3) {
        (from, (to - from).normalize())
    }

    /// The pointer pressed on the first of these rays and dragged along the others, not let go.
    fn hold(ed: &mut MapEditor, rays: &[(Vec3, Vec3)]) {
        for (k, &(o, d)) in rays.iter().enumerate() {
            ed.blocks_input(o, d, true, k == 0, true);
        }
    }

    /// The pointer held down dragged on along these rays.
    fn drag(ed: &mut MapEditor, rays: &[(Vec3, Vec3)]) {
        for &(o, d) in rays {
            ed.blocks_input(o, d, true, false, true);
        }
    }

    /// Let go.
    fn let_go(ed: &mut MapEditor) {
        ed.blocks_stroke_ends();
        ed.stroke = false;
        ed.last_cell = None;
    }

    fn gesture(ed: &MapEditor) -> Option<&'static str> {
        ed.blocks.gesture.as_ref().map(Gesture::key)
    }

    /// Pressed on the ground at the working level, a drag makes the rectangle from the pressed
    /// cell to the pointer's on that level's plane, one slab thick: nothing changes till it's
    /// let go, then it's put in one undo step and one window laid round it, the cells refused
    /// skipped and said. The level stepped during the drag takes the footprint with it. On the
    /// ground off the working level, the footprint is on that ground's top.
    #[test]
    fn a_footprint_is_dragged_on_the_working_level_and_put_when_let_go() {
        let mut ed = editor(game_content());
        // a cell of it a level up: its slab 0 is ground
        ed.map.set_level(4, 3, 1);
        let before = saved(&ed);
        hold(&mut ed, &[down(2, 2), down(4, 3), down(5, 4)]);
        assert_eq!(gesture(&ed), Some("footprint"));
        let plan = ed.planned();
        assert_eq!(plan.len(), 12, "4 by 3: {plan:?}");
        assert!(plan.iter().all(|c| c.2 == 0 && (2..=5).contains(&c.0) && (2..=4).contains(&c.1)), "{plan:?}");
        assert_eq!((saved(&ed), ed.undo.len()), (before.clone(), 0), "nothing changed till it's let go");
        let_go(&mut ed);
        assert_eq!(blocks(&ed).len(), 11, "{:?}", blocks(&ed));
        assert!(ed.map.block_at(4, 3, 0).is_none(), "the ground's cell skipped");
        assert!(fully_laid(&ed), "{}", ed.status);
        assert_eq!(ed.undo.len(), 1, "one undo step");
        assert!(ed.status.starts_with("Blocks: 11 blocks added (1 skipped: that's the ground), "), "{}", ed.status);
        assert!(ed.blocks.gesture.is_none());
        // the level stepped mid-drag (Ctrl+wheel): the footprint goes up with it, floating
        hold(&mut ed, &[down(8, 6)]);
        ed.wheel_level(egui::MouseWheelUnit::Line, 1.0);
        drag(&mut ed, &[down(9, 6)]);
        assert_eq!(ed.planned(), [(8, 6, 1), (9, 6, 1)]);
        let_go(&mut ed);
        assert!(ed.map.block_at(8, 6, 1).is_some() && ed.map.block_at(9, 6, 1).is_some() && ed.map.block_at(8, 6, 0).is_none());
        ed.undo();
        ed.undo();
        assert_eq!(saved(&ed), before, "undone a gesture at a time, byte for byte");
        // the working level elsewhere: on the ground, on its top, and the working level stays
        ed.level = 3;
        stroke(&mut ed, &[down(7, 2), down(8, 2)]);
        click(&mut ed, down(4, 3));
        assert_eq!(blocks(&ed), [(7, 2, 0), (8, 2, 0), (4, 3, 1)], "{}", ed.status);
        assert_eq!(ed.level, 3);
    }

    /// Pressed on a block's top off the working level, a drag up raises that top and the tops
    /// reached from it side to side by whole slabs, a slab a level height the pointer rises up
    /// the upright plane through the pressed point: one undo step, the working level up to the
    /// new top (where a drag then draws a footprint). Up and back down: nothing, no undo step.
    /// No higher than the world's top.
    #[test]
    fn a_top_dragged_up_is_raised_by_whole_slabs() {
        let mut ed = editor(game_content());
        let lh = ed.level_height;
        stroke(&mut ed, &[down(2, 3), down(4, 4)]);
        assert_eq!(blocks(&ed).len(), 6, "a 3 by 2 footprint");
        // seen from the north, high up: pressed on 3, 3's top, dragged up the plane z = 3.5
        let eye = Vec3::new(3.5, 12.0, -6.0);
        let on = |y: f32| ray(eye, Vec3::new(3.5, y, 3.5));
        let steps = ed.undo.len();
        hold(&mut ed, &[on(lh), on(1.4 * lh)]);
        assert_eq!((gesture(&ed), ed.planned()), (Some("raise"), vec![(3, 3, 1)]), "not a level yet: a click's block");
        drag(&mut ed, &[on(2.6 * lh), on(3.1 * lh)]);
        assert_eq!(ed.planned().len(), 12, "the six tops, two slabs each: {:?}", ed.planned());
        let_go(&mut ed);
        assert_eq!(blocks(&ed).len(), 18);
        assert!((0..3).all(|s| blocks(&ed).iter().filter(|b| b.2 == s).count() == 6), "{:?}", blocks(&ed));
        assert!(fully_laid(&ed), "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 1, "one undo step");
        assert_eq!(ed.level, 3, "the working level on the new top");
        // on the new top, now on the working level: a footprint
        hold(&mut ed, &[on(3.0 * lh)]);
        assert_eq!(gesture(&ed), Some("footprint"));
        (ed.blocks.gesture, ed.stroke) = (None, false);
        // from below it: up and back down to none, nothing
        ed.level = 0;
        let raised = saved(&ed);
        hold(&mut ed, &[on(3.0 * lh), on(5.0 * lh), on(3.1 * lh)]);
        assert_eq!((gesture(&ed), ed.planned()), (Some("raise"), vec![]));
        let_go(&mut ed);
        assert_eq!((saved(&ed), ed.undo.len()), (raised, steps + 1), "nothing, no undo step");
        // the world's top: no higher than its last slab
        ed.max_level = 4;
        hold(&mut ed, &[on(3.0 * lh), on(9.0 * lh)]);
        assert_eq!(ed.planned().iter().map(|c| c.2).max(), Some(3), "{:?}", ed.planned());
        let_go(&mut ed);
        assert_eq!(blocks(&ed).len(), 24);
    }

    /// Esc drops a gesture under way: nothing changes and no undo step is made, the tool stays
    /// (Esc again leaves it). A gesture that would change nothing makes no undo step and keeps
    /// what Redo brings back, saying why. Alt with Walls pins the pieces round the blocks a drag
    /// crosses, in one undo step.
    #[test]
    fn esc_drops_a_gesture_and_one_that_changes_nothing_leaves_no_step() {
        use super::super::Tool;
        let mut ed = editor(game_content());
        ed.welcome = false;
        let ctx = egui::Context::default();
        stroke(&mut ed, &[down(2, 2), down(4, 2)]);
        stroke(&mut ed, &[down(2, 5), down(4, 5)]);
        ed.undo();
        let (was, steps) = (saved(&ed), ed.undo.len());
        // a footprint past the world's top: every cell refused
        ed.max_level = 0;
        stroke(&mut ed, &[down(6, 7), down(8, 7)]);
        ed.max_level = 60;
        assert_eq!((saved(&ed), ed.undo.len(), ed.redo.len()), (was.clone(), steps, 1), "no undo step, Redo kept");
        assert_eq!(ed.status, "Blocks: none of 3 blocks added, outside the world's levels");
        // pressed and dragged, then Esc: dropped
        hold(&mut ed, &[down(6, 7), down(9, 8)]);
        key(&mut ed, &ctx, egui::Key::Escape);
        assert!(ed.blocks.gesture.is_none() && ed.tool == Tool::Build, "dropped, the tool kept");
        let_go(&mut ed);
        assert_eq!((saved(&ed), ed.undo.len(), ed.redo.len()), (was.clone(), steps, 1), "nothing changed");
        key(&mut ed, &ctx, egui::Key::Escape);
        assert_eq!(ed.tool, Tool::Select, "no gesture: out of the mode");
        // an undo mid-gesture drops it too (it was made on the map as it was)
        ed.tool = Tool::Build;
        hold(&mut ed, &[down(6, 7), down(9, 8)]);
        ed.undo();
        let_go(&mut ed);
        ed.redo();
        assert_eq!((saved(&ed), ed.undo.len(), ed.redo.len()), (was, steps, 1), "only the undo and redo");
        // Alt: the pieces round the row pinned, in one undo step
        ed.tool = Tool::Build;
        ed.blocks.alt = true;
        stroke(&mut ed, &[down(2, 2), down(4, 2)]);
        assert!(ed.status.starts_with("Blocks: the pieces round 3 blocks pinned"), "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 1);
        assert!(!ed.blocks.alt, "Alt is the gesture's");
        let round = window::touched(&[(2, 2, 0), (3, 2, 0), (4, 2, 0)]);
        assert!(ed.map.modules.iter().filter(|p| round.contains(&DualNode { at: p.at, slab: p.slab })).all(|p| p.by_hand));
    }

    /// Ctrl+wheel over the view steps the working level, a level a notch, a touchpad's small
    /// steps adding up to one; it doesn't zoom. The wheel alone zooms and leaves the level.
    #[test]
    fn ctrl_wheel_steps_the_level_and_the_wheel_alone_zooms() {
        let mut ed = editor(game_content());
        ed.welcome = false;
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut time = 0.0;
        let mut frame = |ed: &mut MapEditor, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), time: Some(time), ..Default::default() }, |ui| {
                let (rect, response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                ed.viewport = rect;
                ed.view_input(ui, &response);
            });
            out.textures_delta.clear();
        };
        let wheel = |unit, dy: f32, modifiers| egui::Event::MouseWheel { unit, delta: egui::vec2(0.0, dy), phase: egui::TouchPhase::Move, modifiers };
        let ctrl = egui::Modifiers { ctrl: true, command: true, ..Default::default() };
        frame(&mut ed, vec![egui::Event::PointerMoved(egui::pos2(400.0, 300.0))]);
        let distance = ed.cam.distance;
        frame(&mut ed, vec![wheel(egui::MouseWheelUnit::Line, 1.0, ctrl)]);
        assert_eq!(ed.level, 1, "a notch away: up");
        // a browser's notch toward you: down
        frame(&mut ed, vec![wheel(egui::MouseWheelUnit::Point, -100.0, ctrl)]);
        assert_eq!(ed.level, 0);
        // a touchpad's glide, 5 points at a time: a level every 40
        for k in 1..=9 {
            frame(&mut ed, vec![wheel(egui::MouseWheelUnit::Point, 5.0, ctrl)]);
            assert_eq!(ed.level, if k < 8 { 0 } else { 1 }, "after {} points", 5 * k);
        }
        for _ in 0..30 {
            frame(&mut ed, vec![]);
        }
        assert_eq!(ed.cam.distance, distance, "Ctrl+wheel doesn't zoom");
        frame(&mut ed, vec![wheel(egui::MouseWheelUnit::Line, 1.0, egui::Modifiers::NONE)]);
        for _ in 0..30 {
            frame(&mut ed, vec![]);
        }
        assert_eq!(ed.level, 1, "the wheel alone leaves the level");
        assert!(ed.cam.distance < distance, "and zooms in: {} from {distance}", ed.cam.distance);
    }

    /// The study's first risk, measured: a footprint 20 by 20 dragged at once is 400 blocks put
    /// and laid round in one window and one undo step. The time it takes is printed (run with
    /// --nocapture to read it, --release for the game's own speed).
    #[test]
    fn a_footprint_20_by_20_is_laid_in_one_window() {
        let mut ed = editor(game_content());
        ed.map = WorldMap::new("blocks_field", "Blocks field", 24, 24, "grass");
        hold(&mut ed, &[down(2, 2), down(21, 21)]);
        let t = std::time::Instant::now();
        let_go(&mut ed);
        let took = t.elapsed();
        println!("a 20 by 20 footprint: 400 blocks put and laid round in {took:?} ({})", ed.status);
        assert_eq!(blocks(&ed).len(), 400);
        assert!(fully_laid(&ed), "{}", ed.status);
        assert_eq!(ed.undo.len(), 1);
        assert!(ed.status.starts_with("Blocks: 400 blocks added, "), "{}", ed.status);
    }
}
