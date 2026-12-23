//! The Build tool's old-style building: drawn as a footprint of cells (any shape, one piece), then
//! designed floor by floor, then confirmed into the map, where it blocks and its doors let
//! the player through. Designing has three modes: Structure (flooring, doors and windows
//! along the outside walls, pillars, the walls' and the roof's styles, and cell by cell: a
//! flooring for each cell of the floor, a hole down to the floor below on the floors above
//! the ground, a style for each segment of wall), Inside (what stands on the floor being
//! designed and hangs on its inner walls) and Outside (a wall first, then what hangs on it
//! and stands in front of it): see `rooms.rs`. While it's designed the rest of the map is
//! darkened and nothing lands outside it. Buildings already on the map are moved, turned,
//! edited and deleted from the Select tool; a new one is started from the Build panel's folded
//! Old-style building section (a click on the map is the blocks').

use content::{segment_ends, Building, Floor, Opening, Pillar, INSIDE, OUTSIDE};
use egui::RichText;
use glam::Vec3;
use render::scene::{Shape, ShapeKind};

use super::floors::{brush_set, centre_at, flip_button, flooring_of, floorings, laid_hook, set_tiles, tile_of, turn_button, unlaid_status, unsolved_hook, Mirroring, SET, UNSOLVED};
use super::{hint, pick, section, warn, MapEditor};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Step {
    Footprint,
    Design,
}

/// What a click does while designing: the first four are the Structure mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Clicks {
    Openings,
    Pillars,
    /// a cell of the floor takes the flooring picked (or opens: a hole)
    Tiles,
    /// a segment of the floor's walls takes the style picked
    Walls,
    Inside,
    Outside,
}

impl Clicks {
    fn structure(self) -> bool {
        matches!(self, Clicks::Openings | Clicks::Pillars | Clicks::Tiles | Clicks::Walls)
    }
}

/// The flooring brush that opens a cell: a hole down to the floor below.
const HOLE: &str = "#hole";

/// A floor's cells that have flooring: not the stairs' way up, nor its holes.
fn floored(b: &Building, f: usize, content: &content::Content) -> Vec<(i32, i32)> {
    let stairs = |id: &str| content.props.get(id).filter(|p| p.category == "stairs").map(|p| p.footprint);
    let up = b.stairwells(f, &stairs);
    b.cells().into_iter().filter(|c| !up.contains(c) && !b.floors[f].is_hole(c.0, c.1)).collect()
}

/// A seed of the building's, its floor's and `salt`'s: the same tiles every time.
/// A building's middle, in half cells from its `at` (the centre a symmetry puts tiles round
/// when none is picked): the middle of the box round its cells.
fn floor_middle(b: &Building) -> Option<(i32, i32)> {
    let cells = b.cells();
    let (x0, x1) = (cells.iter().map(|c| c.0).min()?, cells.iter().map(|c| c.0).max()?);
    let (z0, z1) = (cells.iter().map(|c| c.1).min()?, cells.iter().map(|c| c.1).max()?);
    Some((x0 + x1 + 1, z0 + z1 + 1))
}

/// A floor given another flooring of its own: what was laid for the old one goes (laid
/// again with the new one's set, or its tile everywhere), what was put by hand stays.
fn set_flooring(floor: &mut Floor, tile: String) {
    if floor.tile != tile {
        floor.tile = tile;
        floor.tiles.retain(|t| t.by_hand);
    }
}

/// `cells` of floor `f` marked unsolved too (each once).
fn mark_floor(marks: &mut Vec<(usize, (i32, i32))>, f: usize, cells: &[(i32, i32)]) {
    for &c in cells {
        if !marks.contains(&(f, c)) {
            marks.push((f, c));
        }
    }
}

fn seed_of(b: &Building, f: usize, salt: u64) -> u64 {
    b.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, c| (h ^ c as u64).wrapping_mul(0x100_0000_01b3)) ^ (f as u64).wrapping_mul(0x9e37_79b9) ^ salt.wrapping_mul(0x2545_f491_4f6c_dd1d)
}

/// Something placed in the building being designed: on the floor being designed, hung on
/// one of its walls (inside or out: `Building::anchors`), or standing outside it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Sel {
    Floor(usize),
    Wall(usize),
    Outside(usize),
}

pub(super) struct Draft {
    pub b: Building,
    /// the building on the map it replaces, when one is edited
    pub editing: Option<usize>,
    pub step: Step,
    /// the footprint while it's drawn (map cells)
    pub cells: Vec<(i32, i32)>,
    /// the floor being designed (the ones above are cut away)
    pub floor: usize,
    pub clicks: Clicks,
    /// doors, or windows
    pub doors: bool,
    /// a span of wall chosen for a door or window (its prop still to pick)
    pub span: Option<Opening>,
    pub drag_from: Option<(i32, i32, &'static str)>,
    pub hover_edge: Option<(i32, i32, &'static str)>,
    pub hover_point: Option<[i32; 2]>,
    pub inside_prop: Option<String>,
    pub outside_prop: Option<String>,
    pub pillar_prop: Option<String>,
    /// Outside: the wall picked (one of its edges; the straight run it's on counts)
    pub wall: Option<(i32, i32, &'static str)>,
    /// Inside / Outside: where the pointer is on a wall, or on the ground (from `b.at`)
    pub hover_face: Option<super::rooms::WallHit>,
    pub hover_at: Option<[f64; 2]>,
    /// what's selected (Q/E turn it, Delete removes it)
    pub sel: Option<Sel>,
    pub problems: Vec<String>,
    /// Flooring: what a click lays on a cell (a floor prop; "": the floor's own; `HOLE`)
    pub tile_brush: String,
    /// Walls: the style a click gives a segment (a wall prop; "": the building's)
    pub wall_brush: String,
    /// Walls: given on every floor at once, not just the one being designed
    pub every_floor: bool,
    /// Walls: the brush paints the segments' inside faces (else their outside)
    pub inner_face: bool,
    /// Flooring: the railing a hole painted gets (a style; "": none)
    pub railing_brush: String,
    /// Flooring: the cell under the pointer (from `at`)
    pub hover_cell: Option<(i32, i32)>,
    /// a stroke of flooring or walls going on (the button held down)
    pub painting: bool,
    /// Flooring: the cells a set's tiles were laid on in this stroke (laid again together as
    /// it ends), and how many times "Lay it again" was asked (its seed)
    pub stroke_cells: Vec<(i32, i32)>,
    pub relaid: u64,
    /// Flooring: the turn a tile put by hand gets, and whether it's mirrored first
    pub tile_turn: u8,
    pub tile_flip: bool,
    /// Flooring: what's put by hand put again round a centre (none picked: the floor's middle)
    pub tile_mirror: Mirroring,
    /// the building as it was when last laid (`bake_draft`): laid again once it differs
    pub baked: Option<Building>,
    /// Flooring: the cells a set's tiles couldn't be laid on, by floor (marked till a laying
    /// lays them; the editor's own, never saved)
    pub unsolved: Vec<(usize, (i32, i32))>,
}

/// The tiles laid on a floor's `cells` (those with a tile of their own: a set's laid to fit,
/// or put by hand), what a set's laying fits round. Never lays: the draft is laid already
/// (`MapEditor::bake_draft`).
fn laid_tiles(floor: &Floor, cells: &[(i32, i32)]) -> std::collections::HashMap<(i32, i32), world::floors::Laid> {
    cells.iter().filter_map(|&(x, z)| floor.laid(x, z).map(|t| ((x, z), world::floors::Laid { tile: t.tile.clone(), turn: t.turn, flip: t.flip }))).collect()
}

fn first_of(ed: &MapEditor, category: &str) -> Option<String> {
    ed.content.props.iter().find(|p| p.category == category).map(|p| p.id.clone())
}

/// A new building's style: these if the content has them, else the first of each kind.
fn default_of(ed: &MapEditor, category: &str, wanted: &str) -> String {
    if ed.content.props.get(wanted).map(|p| p.category == category).unwrap_or(false) {
        return wanted.into();
    }
    first_of(ed, category).unwrap_or_default()
}

/// The props of some categories: (id, name, footprint, colour).
fn ids_of(ed: &MapEditor, categories: &[&str]) -> Vec<(String, String, [u8; 2], String)> {
    ed.content
        .props
        .iter()
        .filter(|p| categories.contains(&p.category.as_str()))
        .map(|p| (p.id.clone(), p.name.clone(), p.footprint, p.color(0).to_string()))
        .collect()
}

/// The props of a category as a picker's choices: (id, name, colour).
fn choices(ed: &MapEditor, category: &str) -> Vec<(String, String, String)> {
    ids_of(ed, &[category]).into_iter().map(|(id, name, _, color)| (id, name, color)).collect()
}

/// The railing styles (those with a span among the railing props) as choices: (style, its
/// name, its span's colour).
fn railing_styles(ed: &MapEditor) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = vec![];
    for p in ed.content.props.iter() {
        let Some(r) = p.railing.as_ref().filter(|r| r.is_span()) else { continue };
        if out.iter().any(|s| s.0 == r.style) {
            continue;
        }
        let words = r.style.replace('_', " ");
        let name = words.get(..1).map(|c| c.to_uppercase() + &words[1..]).unwrap_or_default();
        out.push((r.style.clone(), name, p.color(0).to_string()));
    }
    out.sort();
    out
}

/// Shifts everything a building holds when its corner moves from `old` to its `at`, and
/// drops what no longer fits the footprint.
fn rebase(b: &mut Building, old: [i32; 2]) -> usize {
    let (dx, dz) = (old[0] - b.at[0], old[1] - b.at[1]);
    let mut dropped = 0;
    for f in b.floors.iter_mut() {
        for o in f.openings.iter_mut() {
            o.cell = [o.cell[0] + dx, o.cell[1] + dz];
        }
        for p in f.props.iter_mut() {
            p.at = [p.at[0] + dx as f64, p.at[1] + dz as f64];
        }
        for t in f.tiles.iter_mut() {
            t.cell = [t.cell[0] + dx, t.cell[1] + dz];
        }
        for h in f.holes.iter_mut() {
            h.cell = [h.cell[0] + dx, h.cell[1] + dz];
        }
        for w in f.walls.iter_mut().chain(f.inner.iter_mut()) {
            w.cell = [w.cell[0] + dx, w.cell[1] + dz];
        }
    }
    for p in b.pillars.iter_mut() {
        p.corner = [p.corner[0] + dx, p.corner[1] + dz];
    }
    for a in b.anchors.iter_mut() {
        a.cell = [a.cell[0] + dx, a.cell[1] + dz];
    }
    for p in b.outside.iter_mut() {
        p.at = [p.at[0] + dx as f64, p.at[1] + dz as f64];
    }
    let copy = b.clone();
    for f in b.floors.iter_mut() {
        let before = f.openings.len() + f.props.len();
        f.openings.retain(|o| copy.fits(o));
        f.props.retain(|p| copy.has(p.at[0].floor() as i32, p.at[1].floor() as i32));
        dropped += before - f.openings.len() - f.props.len();
        // a cell's flooring, a hole, a wall's style: gone with their cell or wall
        f.tiles.retain(|t| copy.has(t.cell[0], t.cell[1]));
        f.holes.retain(|h| copy.has(h.cell[0], h.cell[1]));
        f.walls.retain(|w| copy.is_edge(w.cell[0], w.cell[1], &w.side));
        f.inner.retain(|w| copy.is_edge(w.cell[0], w.cell[1], &w.side));
    }
    let corners = copy.corners();
    let before = b.pillars.len() + b.anchors.len() + b.outside.len();
    b.pillars.retain(|p| corners.contains(&p.corner));
    b.anchors.retain(|a| copy.is_edge(a.cell[0], a.cell[1], &a.side));
    b.outside.retain(|p| !copy.has(p.at[0].floor() as i32, p.at[1].floor() as i32));
    dropped + before - b.pillars.len() - b.anchors.len() - b.outside.len()
}

impl MapEditor {
    /// The map cells every building but `except` covers.
    fn taken(&self, except: Option<usize>) -> Vec<(i32, i32)> {
        self.map.buildings.iter().enumerate().filter(|(i, _)| Some(*i) != except).flat_map(|(_, b)| b.map_cells()).collect()
    }

    /// The map cells holding a block, at any slab: a building isn't drawn over them, as the
    /// blocks aren't put on a building's cells.
    fn blocked(&self) -> Vec<(i32, i32)> {
        self.map.blocks.iter().map(|b| (b.at[0], b.at[1])).collect()
    }

    /// The first prop of a folder that stands on the ground (or, `walls`, hangs).
    fn first_in(&self, folder: &str, walls: bool) -> Option<String> {
        self.folder_props(folder).into_iter().find(|p| p.4 == walls).or_else(|| self.folder_props(folder).into_iter().next()).map(|p| p.0)
    }

    pub(super) fn start_building(&mut self, editing: Option<usize>) {
        let b = match editing.and_then(|i| self.map.buildings.get(i)) {
            Some(b) => b.clone(),
            None => {
                let n = (1..).find(|n| !self.map.buildings.iter().any(|b| b.id == format!("building_{n}"))).unwrap_or(1);
                Building {
                    id: format!("building_{n}"),
                    name: format!("Building {n}"),
                    level: self.level,
                    wall: default_of(self, "wall", "plaster_wall"),
                    roof: default_of(self, "roof", "red_tile_roof"),
                    floors: vec![Floor { tile: default_of(self, "floor", "wood_floor"), ..Default::default() }],
                    ..Default::default()
                }
            }
        };
        let cells = b.map_cells();
        // the brushes: another flooring and another style than the building's to start with
        let own = b.floors.first().map(|f| flooring_of(&self.content, &f.tile)).unwrap_or_default();
        let tile_brush = floorings(self).into_iter().map(|c| c.0).find(|id| *id != own).unwrap_or_default();
        let wall_brush = choices(self, "wall").into_iter().map(|c| c.0).find(|id| *id != b.wall).unwrap_or_default();
        let styles = railing_styles(self);
        let railing_brush = styles.iter().find(|s| s.0 == content::DEFAULT_RAILING).or(styles.first()).map(|s| s.0.clone()).unwrap_or_default();
        self.draft = Some(Draft {
            tile_brush,
            wall_brush,
            every_floor: false,
            inner_face: false,
            railing_brush,
            hover_cell: None,
            painting: false,
            stroke_cells: vec![],
            relaid: 0,
            tile_turn: 0,
            tile_flip: false,
            tile_mirror: Mirroring::default(),
            baked: None,
            unsolved: vec![],
            step: if editing.is_some() { Step::Design } else { Step::Footprint },
            editing,
            cells,
            floor: 0,
            clicks: Clicks::Openings,
            doors: true,
            span: None,
            drag_from: None,
            hover_edge: None,
            hover_point: None,
            inside_prop: self.first_in(INSIDE, false),
            outside_prop: self.first_in(OUTSIDE, true),
            pillar_prop: first_of(self, "pillar"),
            wall: None,
            hover_face: None,
            hover_at: None,
            sel: None,
            problems: vec![],
            b,
        });
        if let Some(i) = editing {
            self.level = self.map.buildings[i].level;
        }
        self.tool = super::Tool::Build;
        self.selected = None;
        self.selected_building = None;
        self.need_buildings = true;
    }

    pub(super) fn open_design(&mut self) {
        let taken = self.taken(self.draft.as_ref().and_then(|d| d.editing));
        let blocked = self.blocked();
        let Some(d) = &mut self.draft else { return };
        if d.cells.is_empty() {
            self.status = "Draw the building's cells first".into();
            return;
        }
        let (at, rows) = Building::rows_for(&d.cells);
        let old = d.b.at;
        d.b.at = at;
        d.b.cells = rows;
        if !d.b.connected() {
            self.status = "The cells must be one piece: every cell next to another".into();
            return;
        }
        if d.cells.iter().any(|c| taken.contains(c)) {
            self.status = "Another building is already there".into();
            return;
        }
        if d.cells.iter().any(|c| blocked.contains(c)) {
            self.status = "Blocks are already there: take them out with Erase first".into();
            return;
        }
        let dropped = rebase(&mut d.b, old);
        if dropped > 0 {
            self.status = format!("{dropped} doors, windows or items didn't fit the new outline and were dropped");
        }
        d.step = Step::Design;
        d.span = None;
        d.wall = None;
        d.sel = None;
        self.need_buildings = true;
    }

    /// The building being designed laid as the editor lays it (`world::bake`: its set floors'
    /// tiles, its holes' railings put together), whenever it changed since it was last laid:
    /// what's drawn and what's saved is what was laid, and drawing lays nothing. True when
    /// laying changed it.
    pub(super) fn bake_draft(&mut self) -> bool {
        let content = self.content.clone();
        let salt = world::bake::detail_salt(self.map.detail_seed());
        let Some(d) = &mut self.draft else { return false };
        if d.baked.as_ref() == Some(&d.b) {
            return false;
        }
        let bare = |b: &Building, &(f, (x, z)): &(usize, (i32, i32))| b.floors.get(f).is_some_and(|fl| fl.laid(x, z).is_none());
        let was_bare: Vec<(usize, (i32, i32))> = d.unsolved.iter().filter(|m| bare(&d.b, m)).copied().collect();
        let baked = world::bake::bake_building_with(&mut d.b, &content, salt);
        d.baked = Some(d.b.clone());
        // marks the laying laid go; what it couldn't lay is marked, and said
        d.unsolved.retain(|m| !(was_bare.contains(m) && !bare(&d.b, m)));
        for e in &baked.failed {
            mark_floor(&mut d.unsolved, e.floor, &e.cells);
        }
        if let Some(e) = baked.failed.first() {
            self.status = format!("Floor {}: {}: nothing changed, the cells are marked", e.floor + 1, e.why);
        }
        if baked.changed {
            self.need_buildings = true;
        }
        baked.changed
    }

    pub(super) fn confirm_building(&mut self) {
        self.bake_draft();
        let taken = self.taken(self.draft.as_ref().and_then(|d| d.editing));
        let blocked = self.blocked();
        let Some(d) = &mut self.draft else { return };
        let content = self.content.clone();
        let prop = |id: &str| content.props.get(id).map(|p| (p.category.clone(), p.footprint));
        let mut problems = d.b.problems(&prop);
        let cells = d.b.map_cells();
        if cells.iter().any(|&(x, z)| !self.map.inside(x, z)) {
            problems.push("it goes off the map".into());
        }
        if cells.iter().any(|c| taken.contains(c)) {
            problems.push("another building is already there".into());
        }
        if cells.iter().any(|c| blocked.contains(c)) {
            problems.push("blocks are already there".into());
        }
        let top = content::building::floor_slab(&d.b, d.b.floors.len().max(1) - 1);
        if top > self.max_level {
            problems.push(format!("its top floor would stand on level {top}, over the world's top ({})", self.max_level));
        }
        if !problems.is_empty() {
            self.status = format!("Not confirmed: {}", problems.join("; "));
            d.problems = problems;
            return;
        }
        let b = d.b.clone();
        let editing = d.editing;
        self.draft = None;
        self.checkpoint();
        let i = match editing {
            Some(i) => {
                self.map.buildings[i] = b;
                i
            }
            None => {
                self.map.buildings.push(b);
                self.map.buildings.len() - 1
            }
        };
        self.settle(i);
        // on the map and selected: move it, turn it or edit it again from Select
        self.selected_building = Some(i);
        self.tool = super::Tool::Select;
        self.status = format!("{} is on the map: walls block, doors let you in", self.map.buildings[i].name);
        // the detail round its cells laid again, in the same undo step
        if let Some(said) = self.relay_detail() {
            self.status.push_str(&said);
        }
    }

    /// Drops the draft: an edit leaves the building as it was, selected.
    fn cancel_building(&mut self) {
        if let Some(i) = self.draft.take().and_then(|d| d.editing) {
            self.selected_building = Some(i);
            self.tool = super::Tool::Select;
        }
        self.need_buildings = true;
    }

    /// Moves a building to other cells (its corner to `at`): only onto the map, and not onto
    /// another building.
    pub(super) fn move_building(&mut self, i: usize, at: [i32; 2]) -> bool {
        let mut b = self.map.buildings[i].clone();
        b.at = at;
        let taken = self.taken(Some(i));
        if b.map_cells().iter().any(|&(x, z)| !self.map.inside(x, z) || taken.contains(&(x, z))) {
            return false;
        }
        self.map.buildings[i] = b;
        self.need_buildings = true;
        true
    }

    /// A building's drag from Select ends (its one undo step taken at the drag's first move):
    /// the ground under it levelled and the detail round where it was and is laid again.
    pub(super) fn building_moved(&mut self, i: usize) {
        self.status = format!("{} moved", self.map.buildings[i].name);
        self.settle(i);
        if let Some(said) = self.relay_detail() {
            self.status.push_str(&said);
        }
    }

    /// Levels the ground under a building to its floor and clears tree areas from it (and
    /// the jumps with an end there).
    pub(super) fn settle(&mut self, i: usize) {
        let b = &self.map.buildings[i];
        let level = b.level;
        let cells = b.map_cells();
        if self.jumps_under(&cells) > 0 {
            self.status = format!("{}: the jump with an end under it is gone", self.map.buildings[i].name);
        }
        for (x, z) in cells {
            if let Some(c) = self.map.index(x, z) {
                if self.map.level[c] != level || self.map.area[c] != 0 {
                    self.map.set_level(x, z, level);
                    self.map.area[c] = 0;
                    self.need_ground = true;
                    self.need_trees = true;
                }
            }
        }
        // ground raised in front of a wall takes its doors and windows
        self.map.prune_openings(&self.content);
        self.need_buildings = true;
    }

    // ------------------------------------------------------------ picking walls

    /// The outline edge nearest a point on the floor's plane (within 0.6 cells).
    pub(super) fn nearest_edge(b: &Building, p: Vec3) -> Option<(i32, i32, &'static str)> {
        let (px, pz) = (p.x - b.at[0] as f32, p.z - b.at[1] as f32);
        let mut best: Option<(f32, (i32, i32, &'static str))> = None;
        for (x, z, side) in b.edges() {
            let (a, q) = segment_ends(x, z, side);
            let (ax, az, qx, qz) = (a[0] as f32, a[1] as f32, q[0] as f32, q[1] as f32);
            let t = (((px - ax) * (qx - ax) + (pz - az) * (qz - az)) / 1.0).clamp(0.0, 1.0);
            let (cx, cz) = (ax + (qx - ax) * t, az + (qz - az) * t);
            let d = ((px - cx).powi(2) + (pz - cz).powi(2)).sqrt();
            if d < 0.6 && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, (x, z, side)));
            }
        }
        best.map(|(_, e)| e)
    }

    /// The opening from one edge to another along the same wall, as far as the wall goes.
    fn span(b: &Building, from: (i32, i32, &'static str), to: (i32, i32, &'static str)) -> Opening {
        let side = from.2;
        let along_x = matches!(side, "n" | "s");
        let (a, c) = if along_x { (from.0, to.0) } else { (from.1, to.1) };
        let same_line = to.2 == side && if along_x { to.1 == from.1 } else { to.0 == from.0 };
        let (lo, hi) = if same_line { (a.min(c), a.max(c)) } else { (a, a) };
        let cell = |k: i32| if along_x { (k, from.1) } else { (from.0, k) };
        // only as far as the wall goes without a break, from where the drag started
        let mut s = a;
        while s > lo && b.is_edge(cell(s - 1).0, cell(s - 1).1, side) {
            s -= 1;
        }
        let mut e = a;
        while e < hi && b.is_edge(cell(e + 1).0, cell(e + 1).1, side) {
            e += 1;
        }
        let start = cell(s);
        Opening { prop: String::new(), cell: [start.0, start.1], side: side.into(), width: (e - s + 1) as u8 }
    }

    /// The nearest building along a ray (by its cells' columns).
    pub(super) fn pick_building(&self, origin: Vec3, dir: Vec3) -> Option<(f32, usize)> {
        let lh = self.level_height;
        let mut best: Option<(f32, usize)> = None;
        for (i, b) in self.map.buildings.iter().enumerate() {
            let y0 = b.level as f32 * lh;
            let y1 = y0 + b.floors.len() as f32 * world::floor_height(lh) + 1.0;
            for (x, z) in b.map_cells() {
                let (lo, hi) = (Vec3::new(x as f32, y0, z as f32), Vec3::new(x as f32 + 1.0, y1, z as f32 + 1.0));
                let inv = dir.recip();
                let (t1, t2) = ((lo - origin) * inv, (hi - origin) * inv);
                let (tmin, tmax) = (t1.min(t2).max_element(), t1.max(t2).min_element());
                if tmax >= tmin.max(0.0) && best.map(|(t, _)| tmin < t).unwrap_or(true) {
                    best = Some((tmin, i));
                }
            }
        }
        best
    }

    // ------------------------------------------------------------ the view

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_view(&mut self, origin: Vec3, dir: Vec3, alt: bool, pressed: bool, down: bool, released: bool, over_view: bool) {
        let lh = self.level_height;
        // a building is started from the panel's Old-style building (or Select's Edit), never
        // by a click on the map: that's the blocks'
        let Some(step) = self.draft.as_ref().map(|d| d.step) else { return };
        match step {
            Step::Footprint => {
                if let Some(d) = &mut self.draft {
                    d.b.level = self.level;
                }
                if pressed && over_view {
                    self.stroke = true;
                }
                if self.stroke && down {
                    let taken = self.taken(self.draft.as_ref().and_then(|d| d.editing));
                    let blocked = self.blocked();
                    if let Some(p) = Self::plane(origin, dir, self.level as f32 * lh) {
                        let centre = (p.x.floor() as i32, p.z.floor() as i32);
                        let mut refused = false;
                        for c in self.line_to(centre) {
                            for cell in self.brush_cells(c) {
                                let remove = self.remove_cells != alt;
                                let d = self.draft.as_mut().unwrap();
                                if remove {
                                    d.cells.retain(|&x| x != cell);
                                } else if blocked.contains(&cell) {
                                    refused = true;
                                } else if !d.cells.contains(&cell) && !taken.contains(&cell) {
                                    d.cells.push(cell);
                                }
                            }
                        }
                        if refused {
                            self.status = "Footprint: not on cells holding blocks (Erase takes them out)".into();
                        }
                    }
                }
            }
            Step::Design => {
                let Some(d) = &self.draft else { return };
                let clicks = d.clicks;
                if !clicks.structure() {
                    self.rooms_view(origin, dir, pressed && over_view);
                    return;
                }
                let y = d.b.level as f32 * lh + d.floor as f32 * world::floor_height(lh);
                let Some(p) = Self::plane(origin, dir, y) else { return };
                match clicks {
                    Clicks::Openings => {
                        let d = self.draft.as_mut().unwrap();
                        d.hover_edge = Self::nearest_edge(&d.b, p);
                        if pressed && over_view {
                            d.drag_from = d.hover_edge;
                            d.span = None;
                        }
                        if let (Some(from), true) = (d.drag_from, down) {
                            let to = d.hover_edge.unwrap_or(from);
                            let mut s = Self::span(&d.b, from, to);
                            // the asset picked before stays if it's as wide
                            if let Some(old) = &d.span {
                                if old.width == s.width {
                                    s.prop = old.prop.clone();
                                }
                            }
                            d.span = Some(s);
                        }
                        if released {
                            d.drag_from = None;
                        }
                    }
                    Clicks::Pillars => {
                        let d = self.draft.as_mut().unwrap();
                        let rel = (p.x - d.b.at[0] as f32, p.z - d.b.at[1] as f32);
                        d.hover_point = d.b.corners().into_iter().find(|c| (c[0] as f32 - rel.0).powi(2) + (c[1] as f32 - rel.1).powi(2) < 0.2);
                        if pressed && over_view {
                            if let (Some(c), Some(prop)) = (d.hover_point, d.pillar_prop.clone()) {
                                match d.b.pillars.iter().position(|q| q.corner == c) {
                                    Some(i) => {
                                        d.b.pillars.remove(i);
                                    }
                                    None => d.b.pillars.push(Pillar { prop, corner: c }),
                                }
                                self.need_buildings = true;
                            }
                        }
                    }
                    Clicks::Tiles => {
                        let d = self.draft.as_mut().unwrap();
                        let rel = ((p.x - d.b.at[0] as f32).floor() as i32, (p.z - d.b.at[1] as f32).floor() as i32);
                        d.hover_cell = d.b.has(rel.0, rel.1).then_some(rel);
                        // picking the symmetry's centre: this click sets it, and lays nothing
                        if d.tile_mirror.picking {
                            if pressed && over_view {
                                d.tile_mirror.centre = Some(centre_at(p.x - d.b.at[0] as f32, p.z - d.b.at[1] as f32));
                                d.tile_mirror.picking = false;
                            }
                            return;
                        }
                        if pressed && over_view {
                            d.painting = true;
                        }
                        if let (true, true, Some((x, z))) = (d.painting, down, d.hover_cell) {
                            match self.lay(x, z) {
                                Ok(true) => self.need_buildings = true,
                                Ok(false) => {}
                                Err(why) => self.status = why,
                            }
                        }
                        if released {
                            // a set's tiles laid in the stroke: laid again all together, to fit
                            // each other as well as what's round them
                            let stroke = self.draft.as_mut().map(|d| std::mem::take(&mut d.stroke_cells)).unwrap_or_default();
                            if stroke.len() > 1 && self.relay(&stroke, stroke[0].0 as u64 ^ ((stroke[0].1 as u64) << 20)) {
                                self.need_buildings = true;
                            }
                            if let Some(d) = &mut self.draft {
                                d.painting = false;
                            }
                        }
                    }
                    Clicks::Walls => {
                        let d = self.draft.as_mut().unwrap();
                        d.hover_edge = Self::nearest_edge(&d.b, p);
                        if pressed && over_view {
                            d.painting = true;
                        }
                        if let (true, true, Some((x, z, side))) = (d.painting, down, d.hover_edge) {
                            let wall = d.b.wall.clone();
                            let floors: Vec<usize> = if d.every_floor { (0..d.b.floors.len()).collect() } else { vec![d.floor] };
                            let mut changed = false;
                            for f in floors {
                                // the inside face keeps its own style whatever the outside becomes
                                if d.inner_face {
                                    let before = d.b.wall_inside(f, x, z, side).to_string();
                                    d.b.floors[f].set_inner(x, z, side, &d.wall_brush);
                                    changed |= d.b.wall_inside(f, x, z, side) != before;
                                } else {
                                    let before = d.b.floors[f].wall_at(x, z, side, &wall).to_string();
                                    d.b.floors[f].set_wall(x, z, side, &d.wall_brush, &wall);
                                    changed |= d.b.floors[f].wall_at(x, z, side, &wall) != before;
                                }
                            }
                            if changed {
                                self.need_buildings = true;
                            }
                        }
                        if released {
                            if let Some(d) = &mut self.draft {
                                d.painting = false;
                            }
                        }
                    }
                    Clicks::Inside | Clicks::Outside => {}
                }
            }
        }
    }

    /// The flooring brush laid on a cell (from `at`) of the floor being designed, and put by
    /// hand (anything but a set laid to fit) again where the symmetry takes it: Ok(true) when
    /// any changed; what the cell itself couldn't take, Err (the copies' are passed over).
    fn lay(&mut self, x: i32, z: i32) -> Result<bool, String> {
        let Some(d) = &self.draft else { return Ok(false) };
        if d.tile_brush.starts_with(SET) {
            return self.lay_cell(x, z, 0, false);
        }
        let places = d.tile_mirror.places(floor_middle(&d.b), (x, z), d.tile_turn, d.tile_flip);
        let mut changed = false;
        for (k, ((cx, cz), turn, flip)) in places.into_iter().enumerate() {
            if !self.draft.as_ref().is_some_and(|d| d.b.has(cx, cz)) {
                continue;
            }
            match self.lay_cell(cx, cz, turn, flip) {
                Ok(c) => changed |= c,
                Err(why) if k == 0 => return Err(why),
                Err(_) => {}
            }
        }
        Ok(changed)
    }

    /// The flooring brush laid on one cell, a tile put by hand lying `turn` quarter turns,
    /// mirrored first or not: Ok(true) when it changed. A hole only above the ground floor and
    /// where nothing stands; the stairs' way up stays open.
    fn lay_cell(&mut self, x: i32, z: i32, turn: u8, flip: bool) -> Result<bool, String> {
        // (laid as it is, so what a set's tile fits round is all there)
        self.bake_draft();
        let content = self.content.clone();
        let stairs = |id: &str| content.props.get(id).filter(|p| p.category == "stairs").map(|p| p.footprint);
        let standing: Vec<String> = {
            let Some(d) = &self.draft else { return Ok(false) };
            d.b.floors[d.floor].props.iter().filter(|p| super::rooms::cells_of(self, p).contains(&(x, z))).map(|p| content.props.get(&p.prop).map(|q| q.name.clone()).unwrap_or_else(|| p.prop.clone())).collect()
        };
        let Some(d) = &mut self.draft else { return Ok(false) };
        let f = d.floor;
        if d.b.stairwells(f, &stairs).contains(&(x, z)) {
            return Ok(false);
        }
        // a set's tile: the one that fits what's round it (once a stroke: kept as it goes on)
        let set_tile = match d.tile_brush.strip_prefix(SET) {
            Some(_) if d.stroke_cells.contains(&(x, z)) => return Ok(false),
            Some(set) => {
                let around: Vec<(i32, i32)> = floored(&d.b, f, &content).into_iter().filter(|&c| c != (x, z)).collect();
                let fixed = laid_tiles(&d.b.floors[f], &around);
                // (kept in the stroke even when it can't fit: laid again with the others as it
                // ends)
                d.stroke_cells.push((x, z));
                match world::floors::lay(&content, set, &[(x, z)], &fixed, seed_of(&d.b, f, (x as u64) << 20 ^ z as u64)) {
                    Ok(mut laid) => {
                        d.unsolved.retain(|&m| m != (f, (x, z)));
                        laid.remove(&(x, z))
                    }
                    Err(e) => {
                        mark_floor(&mut d.unsolved, f, &e.cells);
                        return Err(unlaid_status(&e));
                    }
                }
            }
            None => None,
        };
        let by_hand = world::floors::set_of(&content, &d.tile_brush).is_some();
        let floor = &mut d.b.floors[f];
        let state = |floor: &content::Floor| (floor.tile_at(x, z).to_string(), floor.laid(x, z).map(|t| (t.turn, t.flip, t.by_hand)), floor.hole(x, z).map(|h| h.railing.clone()));
        let before = state(floor);
        if let Some(l) = set_tile {
            // (kept even as the floor's own tile unturned: a cell of a set's floor with no
            // tile of its own isn't laid yet)
            floor.set_laid(x, z, &l.tile, l.turn);
            if floor.laid(x, z).is_none() {
                floor.set_baked(x, z, &l.tile, l.turn, false);
            }
        } else if d.tile_brush.starts_with(SET) {
            return Ok(false);
        } else if by_hand {
            // a set's tile put by hand: as it's turned, kept whatever the set's laying does
            floor.place(x, z, &d.tile_brush, turn, flip);
        } else if d.tile_brush == HOLE {
            if f == 0 {
                return Err("The ground floor has nothing under it: holes go in the floors above".into());
            }
            if let Some(name) = standing.first() {
                return Err(format!("{name} stands there: move it first (Inside)"));
            }
            // a hole painted again takes the railing picked
            floor.set_hole(x, z, Some(&d.railing_brush));
        } else {
            floor.set_laid_as(x, z, &d.tile_brush, turn, flip);
        }
        Ok(before != state(floor))
    }

    /// Cells of the floor being designed laid again with the brush's set, all together, to fit
    /// each other and what's round them: true when any changed. When they can't be: none
    /// changes, the status line says why and the cells are marked.
    fn relay(&mut self, cells: &[(i32, i32)], salt: u64) -> bool {
        self.bake_draft();
        let content = self.content.clone();
        let Some(d) = &mut self.draft else { return false };
        let Some(set) = d.tile_brush.strip_prefix(SET).map(str::to_string) else { return false };
        let f = d.floor;
        let around: Vec<(i32, i32)> = floored(&d.b, f, &content).into_iter().filter(|c| !cells.contains(c)).collect();
        let fixed = laid_tiles(&d.b.floors[f], &around);
        let laid = match world::floors::lay(&content, &set, cells, &fixed, seed_of(&d.b, f, salt)) {
            Ok(laid) => laid,
            Err(e) => {
                mark_floor(&mut d.unsolved, f, &e.cells);
                self.status = unlaid_status(&e);
                return false;
            }
        };
        d.unsolved.retain(|m| !(m.0 == f && laid.contains_key(&m.1)));
        let floor = &mut d.b.floors[f];
        let mut changed = false;
        for ((x, z), l) in laid {
            if floor.laid(x, z).map(|t| (t.tile.as_str(), t.turn)) != Some((l.tile.as_str(), l.turn)) {
                floor.set_baked(x, z, &l.tile, l.turn, false);
                changed = true;
            }
        }
        changed
    }

    /// The Build tool's marks: on the ground while the footprint is drawn; over everything
    /// while designing (`overlays`), so floors and walls never hide where things go.
    pub(super) fn build_shapes(&self, shapes: &mut Vec<Shape>, overlays: &mut Vec<Shape>) {
        let lh = self.level_height;
        let rect = |x: f32, y: f32, z: f32, w: f32, d: f32, color: [f32; 4]| Shape { kind: ShapeKind::Rect { width: w, depth: d }, center: Vec3::new(x, y, z), color, additive: false };
        let Some(d) = &self.draft else { return };
        match d.step {
            Step::Footprint => {
                let y = d.b.level as f32 * lh + 0.05;
                let (at, rows) = Building::rows_for(&d.cells);
                let probe = Building { at, cells: rows, ..Default::default() };
                let whole = probe.connected();
                for &(x, z) in &d.cells {
                    let c = if whole { [0.3, 0.55, 1.0, 0.5] } else { [1.0, 0.35, 0.3, 0.5] };
                    shapes.push(rect(x as f32 + 0.5, y, z as f32 + 0.5, 0.96, 0.96, c));
                }
                if let Some(p) = self.plane_hit {
                    let size = (self.brush * 2 + 1) as f32;
                    shapes.push(rect(p.x.floor() + 0.5, y + 0.01, p.z.floor() + 0.5, size, size, [1.0, 1.0, 1.0, 0.3]));
                }
            }
            Step::Design => {
                let y = d.b.level as f32 * lh + d.floor as f32 * world::floor_height(lh) + 0.1;
                let (ox, oz) = (d.b.at[0] as f32, d.b.at[1] as f32);
                let edge = |x: i32, z: i32, side: &str, color: [f32; 4], out: &mut Vec<Shape>| {
                    let (p, q) = segment_ends(x, z, side);
                    let (mx, mz) = (ox + (p[0] + q[0]) as f32 / 2.0, oz + (p[1] + q[1]) as f32 / 2.0);
                    let (dx, dz) = content::side_step(side).unwrap_or((0, 0));
                    let (w, dd) = if matches!(side, "n" | "s") { (1.0, 0.3) } else { (0.3, 1.0) };
                    out.push(rect(mx + dx as f32 * 0.2, y, mz + dz as f32 * 0.2, w, dd, color));
                };
                match d.clicks {
                    Clicks::Openings => {
                        for o in &d.b.floors[d.floor].openings {
                            for (x, z) in Building::segments(o) {
                                edge(x, z, &o.side, [0.3, 0.85, 0.4, 0.55], overlays);
                            }
                        }
                        if let Some((x, z, side)) = d.hover_edge {
                            edge(x, z, side, [1.0, 1.0, 1.0, 0.5], overlays);
                        }
                        if let Some(s) = &d.span {
                            for (x, z) in Building::segments(s) {
                                edge(x, z, &s.side, [1.0, 0.6, 0.15, 0.75], overlays);
                            }
                        }
                    }
                    Clicks::Pillars => {
                        for c in d.b.corners() {
                            let on = d.b.pillars.iter().any(|p| p.corner == c);
                            let hover = d.hover_point == Some(c);
                            let color = if hover { [1.0, 1.0, 1.0, 0.8] } else if on { [0.3, 0.85, 0.4, 0.6] } else { [1.0, 1.0, 1.0, 0.25] };
                            overlays.push(rect(ox + c[0] as f32, y + 0.01, oz + c[1] as f32, 0.3, 0.3, color));
                        }
                    }
                    Clicks::Tiles => {
                        // the floor's holes, and the cell under the pointer
                        for h in d.b.floors[d.floor].holes.iter().filter(|_| d.floor > 0) {
                            overlays.push(rect(ox + h.cell[0] as f32 + 0.5, y - 0.02, oz + h.cell[1] as f32 + 0.5, 0.9, 0.9, [0.1, 0.12, 0.3, 0.35]));
                        }
                        // the cells a set's tiles couldn't be laid on, in red
                        for &(_, (x, z)) in d.unsolved.iter().filter(|m| m.0 == d.floor) {
                            overlays.push(rect(ox + x as f32 + 0.5, y - 0.01, oz + z as f32 + 0.5, 0.9, 0.9, UNSOLVED));
                        }
                        if let Some((x, z)) = d.hover_cell.filter(|_| !d.tile_mirror.picking) {
                            let c = if d.tile_brush == HOLE { [1.0, 0.55, 0.3, 0.5] } else { [1.0, 1.0, 1.0, 0.45] };
                            overlays.push(rect(ox + x as f32 + 0.5, y, oz + z as f32 + 0.5, 0.96, 0.96, c));
                        }
                        // with a symmetry: where the tile under the pointer is put again (on this
                        // floor), its centre and its lines; picking the centre: where it would go
                        if !d.tile_brush.starts_with(SET) {
                            let middle = floor_middle(&d.b);
                            let under: Vec<(i32, i32)> = d.hover_cell.filter(|_| !d.tile_mirror.picking).into_iter().collect();
                            let reach = d.b.cells.len().max(d.b.cells.first().map_or(0, |r| r.len())).max(1) as f32;
                            d.tile_mirror.shapes(middle, &under, reach, Vec3::new(ox, y - 0.07, oz), &|x, z| d.b.has(x, z).then_some(y - 0.07), overlays);
                            if d.tile_mirror.picking {
                                if let Some(p) = self.plane_hit {
                                    let c = centre_at(p.x - ox, p.z - oz);
                                    overlays.push(Shape { kind: ShapeKind::Ring { inner: 0.1, outer: 0.22 }, center: Vec3::new(ox + c.0 as f32 / 2.0, y + 0.01, oz + c.1 as f32 / 2.0), color: [1.0, 0.82, 0.3, 0.6], additive: false });
                                }
                            }
                        }
                    }
                    Clicks::Walls => {
                        if let Some((x, z, side)) = d.hover_edge {
                            edge(x, z, side, [1.0, 1.0, 1.0, 0.6], overlays);
                        }
                    }
                    Clicks::Inside | Clicks::Outside => self.rooms_overlays(overlays),
                }
            }
        }
    }

    // ------------------------------------------------------------ the panel

    pub(super) fn build_panel(&mut self, ui: &mut egui::Ui) {
        let Some(step) = self.draft.as_ref().map(|d| d.step) else {
            self.blocks_panel(ui);
            return;
        };
        match step {
            Step::Footprint => self.footprint_panel(ui),
            Step::Design => self.design_panel(ui),
        }
    }

    /// The old footprint-and-floors building, folded at the foot of the Build panel: its New
    /// building on the folded row (one click, folded or not), what it is under it. One already
    /// on the map is edited from Select (its Edit).
    pub(super) fn old_style_section(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        let mut new = false;
        let (open, _) = super::fold_row(ui, egui::Id::new("old-style building"), false, |ui| {
            ui.add(egui::Label::new(super::section_title("Old-style building")).selectable(false));
            let r = ui.small_button("New building").on_hover_text("Draw a footprint, then its floors, doors, windows, inside, walls and roof, and confirm it");
            super::mark("uiOldBuilding", &r);
            new = r.clicked();
        });
        if open {
            hint(ui, "A building drawn as a footprint and floors, as before the blocks. Ones already on the map: pick them with Select, then Edit.");
        }
        if new {
            self.start_building(None);
        }
    }

    fn footprint_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Footprint");
        hint(ui, &format!("Paint the cells it stands on, at level {}: any shape, in one piece.", self.level));
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.remove_cells, false, "Add cells");
            ui.radio_value(&mut self.remove_cells, true, "Remove");
        });
        ui.add(egui::Slider::new(&mut self.brush, 0..=2).custom_formatter(|v, _| format!("{0}×{0}", v as i32 * 2 + 1)));
        let d = self.draft.as_ref().unwrap();
        let (at, rows) = Building::rows_for(&d.cells);
        let whole = Building { at, cells: rows, ..Default::default() }.connected();
        ui.label(format!("{} cells", d.cells.len()));
        if !d.cells.is_empty() && !whole {
            warn(ui, "Not one piece yet: every cell must touch another.");
        }
        let ok = !d.cells.is_empty() && whole;
        ui.horizontal(|ui| {
            let next = ui.add_enabled(ok, egui::Button::new(RichText::new("Next: the building").strong()));
            super::mark("uiNext", &next);
            if next.clicked() {
                self.open_design();
            }
            if ui.button("Cancel").clicked() {
                self.cancel_building();
            }
        });
    }

    fn design_panel(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let (mut confirm, mut cancel, mut reshape) = (false, false, false);
        {
            let d = self.draft.as_mut().unwrap();
            section(ui, if d.editing.is_some() { "Building" } else { "New building" });
            ui.horizontal(|ui| {
                let c = ui.button(RichText::new("Confirm").strong()).on_hover_text("Put it on the map");
                super::mark("uiConfirm", &c);
                confirm = c.clicked();
                reshape = ui.button("Footprint").on_hover_text("Change the cells it stands on").clicked();
                let c = ui.button("Cancel").on_hover_text("Drop the changes");
                super::mark("uiCancelBuilding", &c);
                cancel = c.clicked();
            });
            for p in &d.problems {
                warn(ui, p);
            }
            ui.horizontal(|ui| {
                ui.label("Name");
                changed |= ui.add(egui::TextEdit::singleline(&mut d.b.name).desired_width(f32::INFINITY)).changed();
            });
            section(ui, "Floor");
            ui.horizontal_wrapped(|ui| {
                for f in 0..d.b.floors.len() {
                    let about = if f == 0 { "The ground floor".to_string() } else { format!("Floor {}: the floors above are cut away while you work on it", f + 1) };
                    let r = ui.selectable_label(d.floor == f, (f + 1).to_string()).on_hover_text(about);
                    super::mark(&format!("uiFloor{}", f + 1), &r);
                    if r.clicked() && d.floor != f {
                        d.floor = f;
                        d.span = None;
                        if matches!(d.sel, Some(Sel::Floor(_))) {
                            d.sel = None;
                        }
                        changed = true;
                    }
                }
                let add = ui.small_button("+ floor").on_hover_text("A floor on top, with the same flooring");
                super::mark("uiAddFloor", &add);
                if add.clicked() {
                    let tile = d.b.floors.last().map(|f| f.tile.clone()).unwrap_or_default();
                    d.b.floors.push(Floor { tile, ..Default::default() });
                    d.floor = d.b.floors.len() - 1;
                    d.sel = None;
                    changed = true;
                }
                if ui.add_enabled(d.b.floors.len() > 1, egui::Button::new("− top").small()).on_hover_text("Remove the top floor").clicked() {
                    d.b.floors.pop();
                    d.floor = d.floor.min(d.b.floors.len() - 1);
                    let floors = d.b.floors.len();
                    d.b.anchors.retain(|a| (a.floor as usize) < floors);
                    d.sel = None;
                    changed = true;
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let s = ui.selectable_label(d.clicks.structure(), "Structure").on_hover_text("Flooring, doors and windows, pillars, walls and roof");
                super::mark("uiStructure", &s);
                if s.clicked() && !d.clicks.structure() {
                    d.clicks = Clicks::Openings;
                }
                let i = ui.selectable_label(d.clicks == Clicks::Inside, "Inside").on_hover_text("What stands on this floor and hangs on its walls");
                super::mark("uiInside", &i);
                if i.clicked() {
                    d.clicks = Clicks::Inside;
                }
                let o = ui.selectable_label(d.clicks == Clicks::Outside, "Outside").on_hover_text("What hangs on a wall outside, or stands in front of it");
                super::mark("uiOutside", &o);
                if o.clicked() && d.clicks != Clicks::Outside {
                    d.clicks = Clicks::Outside;
                    d.wall = None;
                }
            });
            if d.sel.is_some() && d.clicks.structure() {
                d.sel = None;
            }
        }
        let clicks = self.draft.as_ref().unwrap().clicks;
        match clicks {
            Clicks::Inside => self.inside_panel(ui),
            Clicks::Outside => self.outside_panel(ui),
            Clicks::Openings | Clicks::Pillars | Clicks::Tiles | Clicks::Walls => changed |= self.structure_panel(ui),
        }
        if changed {
            self.need_buildings = true;
            if let Some(d) = &mut self.draft {
                d.problems.clear();
            }
        }
        if reshape {
            if let Some(d) = &mut self.draft {
                d.cells = d.b.map_cells();
                d.step = Step::Footprint;
                self.level = d.b.level;
            }
        }
        if confirm {
            self.confirm_building();
        }
        if cancel {
            self.cancel_building();
        }
    }

    /// Flooring, walls and roof; then doors and windows, or pillars.
    fn structure_panel(&mut self, ui: &mut egui::Ui) -> bool {
        let (tiles, walls, roofs, pillars) = (floorings(self), choices(self, "wall"), choices(self, "roof"), choices(self, "pillar"));
        let rails = railing_styles(self);
        let doors = ids_of(self, &["door"]);
        let windows = ids_of(self, &["window"]);
        let content = self.content.clone();
        let mut changed = false;
        // a set's cells to lay again ("Lay it again")
        let mut relay: Option<Vec<(i32, i32)>> = None;
        let d = self.draft.as_mut().unwrap();
        section(ui, "Style");
        egui::Grid::new("building-style").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label("Floor");
            // (a set shows as itself; picked, the floor's own is its first tile: a floor of a
            // set's tile is laid with the set, to fit)
            let mut own = flooring_of(&content, &d.b.floors[d.floor].tile);
            if pick(ui, "tile", &mut own, &tiles) {
                set_flooring(&mut d.b.floors[d.floor], tile_of(&content, &own));
                changed = true;
            }
            ui.end_row();
            ui.label("Walls");
            changed |= pick(ui, "wall", &mut d.b.wall, &walls);
            ui.end_row();
            // the inside faces: as each one's outside, or all of one style (a face painted
            // on its own keeps its own)
            ui.label("Inside");
            let outside_color = walls.iter().find(|w| w.0 == d.b.wall).map(|w| w.2.clone()).unwrap_or_else(|| "#888888".into());
            let mut inner = vec![(String::new(), "As the outside".to_string(), outside_color)];
            inner.extend(walls.iter().cloned());
            changed |= pick(ui, "inner_wall", &mut d.b.inner_wall, &inner);
            ui.end_row();
            ui.label("Roof");
            changed |= pick(ui, "roof", &mut d.b.roof, &roofs);
            ui.end_row();
        });
        if d.b.is_rectangle() {
            let flat = ui.checkbox(&mut d.b.flat_roof, "Flat roof").on_hover_text("A terrace with a parapet instead of a gabled roof: stairs on the top floor come up to it");
            super::mark("uiFlatRoof", &flat);
            changed |= flat.changed();
        } else {
            hint(ui, "A flat roof (the outline isn't a rectangle): stairs can come up to it.");
        }
        section(ui, "Clicking places");
        ui.horizontal_wrapped(|ui| {
            super::mark("uiOpenings", &ui.radio_value(&mut d.clicks, Clicks::Openings, "Doors & windows"));
            super::mark("uiPillars", &ui.radio_value(&mut d.clicks, Clicks::Pillars, "Pillars"));
            super::mark("uiTiles", &ui.radio_value(&mut d.clicks, Clicks::Tiles, "Flooring").on_hover_text("Each cell of this floor its flooring; above the ground floor, holes"));
            super::mark("uiWallStyles", &ui.radio_value(&mut d.clicks, Clicks::Walls, "Walls").on_hover_text("Each segment of this floor's walls its style"));
        });
        // a brush: its swatch and name, picked by a click
        let brush = |ui: &mut egui::Ui, current: &mut String, id: &str, name: &str, color: Option<&str>, mark: &str| {
            let r = ui
                .horizontal(|ui| {
                    if let Some(c) = color {
                        super::swatch(ui, c);
                    }
                    ui.selectable_label(current == id, name)
                })
                .inner;
            super::mark(mark, &r);
            if r.clicked() {
                *current = id.to_string();
            }
            r
        };
        match d.clicks {
            Clicks::Openings => {
                ui.horizontal(|ui| {
                    if ui.radio(d.doors, "Doors").clicked() {
                        d.doors = true;
                        if let Some(s) = &mut d.span {
                            s.prop.clear();
                        }
                    }
                    let windows = ui.radio(!d.doors, "Windows");
                    super::mark("uiWindows", &windows);
                    if windows.clicked() {
                        d.doors = false;
                        if let Some(s) = &mut d.span {
                            s.prop.clear();
                        }
                    }
                });
                hint(ui, "Drag along an outside wall: the span is the width.");
                if let Some(span) = d.span.clone() {
                    let wall = match span.side.as_str() { "n" => "north", "s" => "south", "e" => "east", _ => "west" };
                    ui.label(format!("{} cell{} of the {wall} wall", span.width, if span.width == 1 { "" } else { "s" }));
                    let list = if d.doors { &doors } else { &windows };
                    let fitting: Vec<&(String, String, [u8; 2], String)> = list.iter().filter(|(_, _, fp, _)| fp[0] == span.width).collect();
                    if fitting.is_empty() {
                        warn(ui, &format!("No {} {} cells wide: drag a different span.", if d.doors { "door" } else { "window" }, span.width));
                    }
                    for (k, (id, name, _, _)) in fitting.into_iter().enumerate() {
                        let put = ui.button(format!("Put a {name} here"));
                        if k == 0 {
                            super::mark("uiPut", &put);
                        }
                        if put.clicked() {
                            let floor = &mut d.b.floors[d.floor];
                            let segs = Building::segments(&span);
                            // what was in the way goes
                            floor.openings.retain(|o| o.side != span.side || !Building::segments(o).iter().any(|s| segs.contains(s)));
                            floor.openings.push(Opening { prop: id.clone(), ..span.clone() });
                            d.span = None;
                            changed = true;
                        }
                    }
                }
                let mut remove = None;
                for (i, o) in d.b.floors[d.floor].openings.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let name = content.props.get(&o.prop).map(|p| p.name.clone()).unwrap_or_else(|| o.prop.clone());
                        let wall = match o.side.as_str() { "n" => "north", "s" => "south", "e" => "east", _ => "west" };
                        ui.label(format!("{name} · {wall} wall"));
                        if ui.small_button("remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    d.b.floors[d.floor].openings.remove(i);
                    changed = true;
                }
            }
            Clicks::Pillars => {
                hint(ui, "Click a point of the outline to put or take away a pillar.");
                let mut current = d.pillar_prop.clone().unwrap_or_default();
                if pick(ui, "pillar", &mut current, &pillars) {
                    d.pillar_prop = Some(current);
                }
            }
            Clicks::Tiles => {
                hint(ui, "Click or drag over this floor's cells: each takes the flooring picked.");
                if d.floor == 0 && d.tile_brush == HOLE {
                    d.tile_brush.clear();
                }
                // one a line (the panel is narrow): every flooring, the floor's own, a hole
                let open = brush_set(&content, &d.tile_brush).map(str::to_string);
                for (id, name, color) in &tiles {
                    let mark = id.strip_prefix(SET).map(|set| format!("uiTileSet_{set}")).unwrap_or_else(|| format!("uiTileBrush_{id}"));
                    let r = brush(ui, &mut d.tile_brush, id, name, Some(color.as_str()), &mark);
                    if id.starts_with(SET) {
                        r.on_hover_text("Each cell painted takes one of the set's tiles, the one that fits the cells round it (wave function collapse): a pattern running on across them");
                    }
                    // a set picked: its tiles too, each to put by hand (a mosaic, a symmetric
                    // design of one's own)
                    if let Some(set) = id.strip_prefix(SET).filter(|s| open.as_deref() == Some(*s)) {
                        ui.indent(("tile-set", set), |ui| {
                            for (tile, tname, tcolor) in set_tiles(&content, set) {
                                brush(ui, &mut d.tile_brush, &tile, &format!("{tname} · by hand"), Some(tcolor.as_str()), &format!("uiTileBrush_{tile}"))
                                    .on_hover_text("Put just where you click, as it's turned, whatever the set's laying does round it (which fits it)");
                            }
                        });
                    }
                }
                // a tile put by hand (a set's, or any): its turn, mirrored or not
                if !d.tile_brush.is_empty() && d.tile_brush != HOLE && !d.tile_brush.starts_with(SET) {
                    ui.horizontal(|ui| {
                        turn_button(ui, &mut d.tile_turn, "uiTileTurn");
                        flip_button(ui, &mut d.tile_flip, "uiTileFlip");
                    });
                }
                // put by hand (anything but a set laid to fit): again round a centre
                if !d.tile_brush.starts_with(SET) {
                    ui.label(RichText::new("Symmetry").size(12.0).strong()).on_hover_text(
                        "Each tile put by hand (a hole, the floor's own) is put again where the symmetry takes it round its centre, mirrored and turned to match: a mosaic, a church floor's design. The centre is the floor's middle unless one is picked",
                    );
                    d.tile_mirror.panel(ui, floor_middle(&d.b), "uiTile");
                }
                let own = flooring_of(&content, &d.b.floors[d.floor].tile);
                let (own_name, own_color) = tiles.iter().find(|t| t.0 == own).map(|t| (t.1.clone(), t.2.clone())).unwrap_or((own, "#888888".into()));
                brush(ui, &mut d.tile_brush, "", &format!("As the floor ({own_name})"), Some(own_color.as_str()), "uiTileOwn").on_hover_text("Back to this floor's own flooring (Style: Floor)");
                if d.floor > 0 {
                    brush(ui, &mut d.tile_brush, HOLE, "Empty: a hole", Some("#1c2130"), "uiTileHole").on_hover_text("No floor there: open down to the floor below (an inner balcony), with the railing picked below or none");
                } else {
                    hint(ui, "Holes go in the floors above: there's nothing under the ground floor.");
                }
                // a hole's railing: a style (its pieces put together along the edge) or none
                if d.tile_brush == HOLE {
                    ui.indent("hole-railing", |ui| {
                        ui.label(RichText::new("Its railing").size(12.0));
                        for (id, name, color) in &rails {
                            brush(ui, &mut d.railing_brush, id, name, Some(color.as_str()), &format!("uiRailing_{id}"));
                        }
                        brush(ui, &mut d.railing_brush, "", "No railing", Some("#1c2130"), "uiRailingNone");
                        hint(ui, "A hole painted again takes the railing picked.");
                    });
                }
                // a set: its cells on this floor laid again, all together, another way
                if let Some(set) = d.tile_brush.strip_prefix(SET).map(str::to_string) {
                    // (those put by hand stay)
                    let cells: Vec<(i32, i32)> = d.b.floors[d.floor].tiles.iter().filter(|t| !t.by_hand && world::floors::set_of(&content, &t.tile) == Some(set.as_str())).map(|t| (t.cell[0], t.cell[1])).collect();
                    let again = ui.add_enabled(!cells.is_empty(), egui::Button::new("Lay it again").small()).on_hover_text("This floor's cells of the set laid again another way, still fitting each other and what's round them (and those put by hand, which stay)");
                    super::mark("uiTileRelay", &again);
                    if again.clicked() {
                        relay = Some(cells);
                    }
                }
                let fl = &d.b.floors[d.floor];
                // (the cells laid with the floor's own set are of its flooring)
                let own_set = world::floors::set_of(&content, &fl.tile);
                let n = fl.tiles.iter().filter(|t| t.by_hand || own_set.is_none() || world::floors::set_of(&content, &t.tile) != own_set).count();
                let h = fl.holes.len();
                ui.label(format!("{n} cell{} of another flooring, {h} hole{}", if n == 1 { "" } else { "s" }, if h == 1 { "" } else { "s" }));
                let all = ui.add_enabled(n + h > 0, egui::Button::new("All as the floor").small()).on_hover_text("Every cell of this floor back to its own flooring, its holes closed");
                if all.clicked() {
                    let fl = &mut d.b.floors[d.floor];
                    fl.tiles.clear();
                    fl.holes.clear();
                    changed = true;
                }
            }
            Clicks::Walls => {
                // which face: the outside, or the inside (kept whatever the outside becomes)
                ui.horizontal(|ui| {
                    super::mark("uiWallFaceOutside", &ui.radio_value(&mut d.inner_face, false, "Outside"));
                    super::mark("uiWallFaceInside", &ui.radio_value(&mut d.inner_face, true, "Inside"));
                });
                hint(ui, if d.inner_face { "Click or drag along this floor's walls: each segment's inside takes the style picked, and keeps it whatever its outside becomes." } else { "Click or drag along this floor's walls: each segment's outside takes the style picked." });
                for (id, name, color) in &walls {
                    brush(ui, &mut d.wall_brush, id, name, Some(color.as_str()), &format!("uiWallBrush_{id}"));
                }
                let find = |id: &str| walls.iter().find(|w| w.0 == id).map(|w| (w.1.clone(), w.2.clone())).unwrap_or((id.to_string(), "#888888".into()));
                let (own, about) = match (d.inner_face, d.b.inner_wall.is_empty()) {
                    (false, _) => (format!("As the building ({})", find(&d.b.wall).0), "Back to the building's own walls (Style: Walls)"),
                    (true, true) => ("As the outside".to_string(), "Back to as its outside is (Style: Inside)"),
                    (true, false) => (format!("As the building's inside ({})", find(&d.b.inner_wall).0), "Back to the building's inside walls (Style: Inside)"),
                };
                let own_color = find(if d.inner_face && !d.b.inner_wall.is_empty() { &d.b.inner_wall } else { &d.b.wall }).1;
                brush(ui, &mut d.wall_brush, "", &own, Some(own_color.as_str()), "uiWallOwn").on_hover_text(about);
                let every = ui.checkbox(&mut d.every_floor, "On every floor").on_hover_text("A segment takes the style all the way up, not just on this floor");
                super::mark("uiWallEveryFloor", &every);
                let fl = &d.b.floors[d.floor];
                let n = if d.inner_face { fl.inner.len() } else { fl.walls.len() };
                let face = if d.inner_face { "inside" } else { "outside" };
                ui.label(format!("{n} segment{} with an {face} of its own on this floor", if n == 1 { "" } else { "s" }));
                if ui.add_enabled(n > 0, egui::Button::new(if d.inner_face { "All insides as the building" } else { "All as the building" }).small()).clicked() {
                    let fl = &mut d.b.floors[d.floor];
                    if d.inner_face {
                        fl.inner.clear();
                    } else {
                        fl.walls.clear();
                    }
                    changed = true;
                }
            }
            Clicks::Inside | Clicks::Outside => {}
        }
        // for the checks: this floor's own cells and walls, the brushes, the cell pointed at
        let fl = &d.b.floors[d.floor];
        crate::platform::set_hook("buildtiles", &fl.tiles.len().to_string());
        crate::platform::set_hook("buildholes", &fl.holes.len().to_string());
        crate::platform::set_hook("buildwalls", &fl.walls.len().to_string());
        crate::platform::set_hook("buildinner", &fl.inner.len().to_string());
        crate::platform::set_hook("buildrailed", &fl.holes.iter().filter(|h| !h.railing.is_empty()).map(|h| h.railing.as_str()).collect::<Vec<_>>().join(","));
        crate::platform::set_hook("railingbrush", &d.railing_brush);
        crate::platform::set_hook("wallface", if d.inner_face { "inside" } else { "outside" });
        crate::platform::set_hook("tilebrush", &d.tile_brush);
        crate::platform::set_hook("buildlaid", &laid_hook(&fl.tiles));
        crate::platform::set_hook("buildunsolved", &unsolved_hook(&d.unsolved.iter().filter(|m| m.0 == d.floor).map(|m| m.1).collect::<Vec<_>>()));
        crate::platform::set_hook("tileturn", &d.tile_turn.to_string());
        crate::platform::set_hook("tileflip", if d.tile_flip { "1" } else { "" });
        crate::platform::set_hook("tilesym", d.tile_mirror.symmetry.key());
        crate::platform::set_hook("tilecentre", &d.tile_mirror.centre.or(floor_middle(&d.b)).map(|c| format!("{},{}", c.0, c.1)).unwrap_or_default());
        crate::platform::set_hook("wallbrush", &d.wall_brush);
        crate::platform::set_hook("hovercell", &d.hover_cell.map(|(x, z)| format!("{x},{z}")).unwrap_or_default());
        if let Some(cells) = relay {
            d.relaid += 1;
            let salt = d.relaid.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            changed |= self.relay(&cells, salt);
        }
        changed
    }

    // ------------------------------------------------------------ buildings on the map

    /// The selected building's inspector.
    pub(super) fn building_inspector(&mut self, ui: &mut egui::Ui, i: usize) {
        let b = self.map.buildings[i].clone();
        ui.label(RichText::new(&b.name).size(16.0).strong());
        hint(ui, &format!("{} · {} cells · {} floor{}", b.id, b.cells().len(), b.floors.len(), if b.floors.len() == 1 { "" } else { "s" }));
        let inside: usize = b.floors.iter().map(|f| f.props.len()).sum::<usize>() + b.anchors.iter().filter(|a| a.inside).count();
        let outside = b.outside.len() + b.anchors.iter().filter(|a| !a.inside).count();
        hint(ui, &format!("{inside} thing{} inside, {outside} outside", if inside == 1 { "" } else { "s" }));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let edit = ui.button("Edit").on_hover_text("Its structure, what's inside, what's outside");
            super::mark("uiEditBuilding", &edit);
            if edit.clicked() {
                self.start_building(Some(i));
            }
            if ui.button("Turn").on_hover_text("A quarter turn (Q / E)").clicked() {
                self.turn_building(i, 1);
            }
            let export = ui.button("To Blender").on_hover_text("This building as a .glb");
            super::mark("uiExportBuilding", &export);
            if export.clicked() {
                self.export_building(i);
            }
            if ui.button("Delete").on_hover_text("Delete").clicked() {
                self.delete_building(i);
            }
            let t = ui.button("Make a template").on_hover_text("This building with what's inside and outside it, to put down again anywhere (Select's Templates)");
            super::mark("uiTemplateBuilding", &t);
            if t.clicked() {
                self.template_of_building(i);
            }
        });
        hint(ui, "It fills its cells: it stays where it was built. Edit changes it, Turn turns it on its cells.");
    }

    /// A building turned `quarters` quarter turns on its cells, one undo step with the detail
    /// round it laid again.
    pub(super) fn turn_building(&mut self, i: usize, quarters: usize) {
        let mut turned = self.map.buildings[i].clone();
        for _ in 0..quarters {
            turned = turned.turned();
        }
        let taken = self.taken(Some(i));
        if turned.map_cells().iter().any(|&(x, z)| !self.map.inside(x, z) || taken.contains(&(x, z))) {
            self.status = "No room to turn it there".into();
            return;
        }
        self.checkpoint();
        self.status = format!("{} turned", turned.name);
        self.map.buildings[i] = turned;
        self.settle(i);
        if let Some(said) = self.relay_detail() {
            self.status.push_str(&said);
        }
    }

    /// A building off the map, its railings with it; its cells are open ground again and the
    /// detail round them is laid again, one undo step.
    pub(super) fn delete_building(&mut self, i: usize) {
        self.checkpoint();
        let b = self.map.buildings.remove(i);
        self.selected_building = None;
        self.need_buildings = true;
        self.status = format!("{} deleted", b.name);
        if let Some(said) = self.relay_detail() {
            self.status.push_str(&said);
        }
    }

    /// Q/E and Delete while designing: on what's selected inside or outside; with nothing
    /// selected, Q/E turn what's about to be placed.
    pub(super) fn build_keys(&mut self, turn: f32, delete: bool) -> bool {
        let Some(d) = &self.draft else { return false };
        if d.step != Step::Design || d.clicks.structure() {
            return false;
        }
        if d.sel.is_some() {
            return self.rooms_keys(turn, delete);
        }
        if turn != 0.0 {
            self.turn = (self.turn + turn).rem_euclid(360.0);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The game's own content (its floor sets and railing styles), and the world crate's
    /// fixture map whose house is laid in nothing yet (`railed_house`).
    fn content_with_the_railed_house() -> content::Content {
        let mut c = content::disk::load(&root());
        let text = std::fs::read_to_string(root().join("crates/world/tests/fixtures/maps/railed_house.json")).unwrap();
        c.maps.put(serde_json::from_str::<content::Map>(&text).unwrap(), content::Space::Content);
        c
    }

    fn editor(c: content::Content, play: bool) -> MapEditor {
        let dir = std::env::temp_dir().join(if play { "battle-frontier-build-play" } else { "battle-frontier-build" });
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(dir.to_str().unwrap()));
        ed.play = play;
        ed
    }

    /// A building designed with a flagstones floor and a railed hole is laid as it's designed
    /// and confirmed laid: every cell its tile, the railing's pieces kept, the map saved as
    /// format 3 and nothing left for the content check to say. Drawing it would lay nothing.
    #[test]
    fn a_building_designed_is_laid_and_saved_so() {
        let mut ed = editor(content_with_the_railed_house(), false);
        ed.map = world::WorldMap::new("yard", "Yard", 12, 10, "grass");
        ed.start_building(None);
        let d = ed.draft.as_mut().unwrap();
        d.cells = (0..4).flat_map(|x| (0..3).map(move |z| (2 + x, 2 + z))).collect();
        ed.open_design();
        let d = ed.draft.as_mut().unwrap();
        assert_eq!(d.step, Step::Design);
        d.b.floors[0].tile = "flagstones_slab".into();
        d.b.floors.push(Floor { tile: "wood_floor".into(), holes: vec![content::Hole { cell: [1, 1], railing: "wood".into() }], ..Default::default() });
        // laid before it's drawn (as `sync` does each frame); laid again only once it changes
        assert!(ed.bake_draft());
        assert!(!ed.bake_draft(), "laid already");
        let b = &ed.draft.as_ref().unwrap().b;
        assert_eq!(b.floors[0].tiles.len(), 12, "every cell of the flagstones floor its tile");
        assert!(!b.floors[1].railings.is_empty(), "the hole's railing put together");
        assert!(b.unbaked(&ed.content).is_empty());
        // a cell laid with the set by hand: the rest holds, every cell still has its tile
        let d = ed.draft.as_mut().unwrap();
        d.tile_brush = format!("{SET}flagstones");
        d.clicks = Clicks::Tiles;
        assert!(ed.lay_cell(0, 0, 0, false).is_ok());
        ed.bake_draft();
        assert_eq!(ed.draft.as_ref().unwrap().b.floors[0].tiles.len(), 12);
        // confirmed: on the map as laid, saved as format 4 with its railings as detail records
        ed.confirm_building();
        assert!(ed.draft.is_none(), "{}", ed.status);
        let b = &ed.map.buildings[0];
        assert_eq!(b.floors[0].tiles.len(), 12);
        assert!(!b.floors[1].railings.is_empty());
        assert!(b.unbaked(&ed.content).is_empty());
        let (record, _) = ed.map.records();
        assert_eq!(record.format, content::WFC_FORMAT);
        let text = content::to_text(&record);
        assert!(text.contains("\"format\": 4,") && text.contains("\"layer\": \"detail\"") && !text.contains("\"railings\": ["), "{text}");
        assert_eq!(record.wfc.get("detail"), Some(&content::Wfc { seed: 0, v: content::WFC_VERSION }));
        // read back: the railings on their floor as they were
        assert_eq!(world::WorldMap::from_record(&record).buildings[0].floors[1].railings, b.floors[1].railings);
        // (that drawing it lays nothing is the world crate's to show: `building_meshes`)
    }

    /// A tower of 7 floors (a floor two levels): its top floor over the world's top (60) isn't
    /// confirmed, and says so; a level lower, on 60, it's on the map.
    #[test]
    fn a_tower_is_confirmed_only_with_its_top_floor_within_the_worlds_top() {
        let mut ed = editor(content_with_the_railed_house(), false);
        assert_eq!(ed.max_level, 60);
        ed.map = world::WorldMap::new("hill", "Hill", 12, 10, "grass");
        ed.start_building(None);
        let d = ed.draft.as_mut().unwrap();
        d.cells = (0..4).flat_map(|x| (0..3).map(move |z| (2 + x, 2 + z))).collect();
        ed.open_design();
        let d = ed.draft.as_mut().unwrap();
        d.b.floors[0].tile = "flagstones_slab".into();
        d.b.floors = vec![d.b.floors[0].clone(); 7];
        d.b.level = 49;
        ed.confirm_building();
        assert!(ed.draft.is_some() && ed.map.buildings.is_empty(), "not confirmed");
        assert!(ed.status.contains("its top floor would stand on level 61, over the world's top (60)"), "{}", ed.status);
        ed.draft.as_mut().unwrap().b.level = 48;
        ed.confirm_building();
        assert!(ed.draft.is_none(), "{}", ed.status);
        assert_eq!(content::building::floor_slab(&ed.map.buildings[0], 6), 60);
    }

    /// A floor of a set whose tiles can't fit (one rim, and a cell needs one on every side
    /// facing out): laying it lays nothing, overwrites nothing,
    /// says why in the status line and marks the cells (on that floor, for the checks too);
    /// a laying that fits clears the marks of the cells it lays.
    #[test]
    fn a_set_that_cant_fit_lays_nothing_and_marks_its_cells() {
        let mut c = content_with_the_railed_house();
        let floor = Some(content::FloorTile { set: "odd".into(), edges: ["rim", "b", "c", "d"].map(String::from), weight: 1.0, turns: false });
        c.props.put(content::Prop { id: "odd_tile".into(), name: "Odd".into(), category: "floor".into(), footprint: [1, 1], height: 0.05, floor, ..Default::default() }, content::Space::Content);
        let mut ed = editor(c, false);
        ed.map = world::WorldMap::new("yard", "Yard", 12, 10, "grass");
        ed.start_building(None);
        ed.draft.as_mut().unwrap().cells = (0..3).flat_map(|x| (0..2).map(move |z| (2 + x, 2 + z))).collect();
        ed.open_design();
        // the floor's own tile the odd set's: nothing laid, the floor's cells marked
        ed.draft.as_mut().unwrap().b.floors[0].tile = "odd_tile".into();
        ed.bake_draft();
        let d = ed.draft.as_ref().unwrap();
        assert!(d.b.floors[0].tiles.is_empty(), "nothing laid");
        assert_eq!(unsolved_hook(&d.unsolved.iter().map(|m| m.1).collect::<Vec<_>>()), "0,0;0,1;1,0;1,1;2,0;2,1");
        assert!(ed.status.starts_with("Floor 1: The odd can't fit"), "{}", ed.status);
        // the flagstones instead: laid, the marks gone
        ed.draft.as_mut().unwrap().b.floors[0].tile = "flagstones_slab".into();
        assert!(ed.bake_draft());
        let d = ed.draft.as_ref().unwrap();
        assert_eq!(d.b.floors[0].tiles.len(), 6);
        assert!(d.unsolved.is_empty(), "{:?}", d.unsolved);
        // the odd set painted on a laid cell: it keeps its tile, the cell marked, Err says why
        let kept = d.b.floors[0].clone();
        let d = ed.draft.as_mut().unwrap();
        d.tile_brush = format!("{SET}odd");
        d.clicks = Clicks::Tiles;
        let why = ed.lay_cell(1, 1, 0, false).unwrap_err();
        assert!(why.starts_with("The odd can't fit at 1,1"), "{why}");
        let d = ed.draft.as_ref().unwrap();
        assert_eq!(d.b.floors[0], kept, "nothing overwritten");
        assert_eq!(d.unsolved, vec![(0, (1, 1))]);
        // laid again with it: nothing changes, all its cells marked
        assert!(!ed.relay(&[(0, 0), (1, 0)], 7));
        let d = ed.draft.as_ref().unwrap();
        assert_eq!(d.b.floors[0], kept);
        assert_eq!(d.unsolved.len(), 3, "{:?}", d.unsolved);
        assert!(ed.status.starts_with("The odd can't fit"), "{}", ed.status);
        // laid again with the flagstones: the cells it lays unmarked
        ed.draft.as_mut().unwrap().tile_brush = format!("{SET}flagstones");
        ed.relay(&[(0, 0), (1, 0)], 7);
        assert_eq!(ed.draft.as_ref().unwrap().unsolved, vec![(0, (1, 1))]);
    }

    /// A laid floor given another flooring (Style: Floor) is laid with that one: what was
    /// laid for the old one goes, a tile put by hand stays.
    #[test]
    fn a_floor_given_another_flooring_is_laid_with_it() {
        let mut ed = editor(content_with_the_railed_house(), false);
        ed.map = world::WorldMap::new("yard", "Yard", 12, 10, "grass");
        ed.start_building(None);
        let d = ed.draft.as_mut().unwrap();
        d.cells = (0..4).flat_map(|x| (0..3).map(move |z| (2 + x, 2 + z))).collect();
        ed.open_design();
        let d = ed.draft.as_mut().unwrap();
        d.b.floors[0].tile = "flagstones_slab".into();
        d.b.floors[0].set_tile(1, 1, "wood_floor");
        d.b.floors[0].tiles.iter_mut().for_each(|t| t.by_hand = true);
        assert!(ed.bake_draft());
        assert_eq!(ed.draft.as_ref().unwrap().b.floors[0].tiles.len(), 12);
        // a plain flooring: only the hand-put tile is kept, the others show the floor's own
        let fl = &mut ed.draft.as_mut().unwrap().b.floors[0];
        set_flooring(fl, "wood_floor".into());
        assert_eq!(fl.tile, "wood_floor");
        assert!(fl.tiles.len() == 1 && fl.tiles[0].by_hand && fl.tiles[0].cell == [1, 1], "{:?}", fl.tiles);
        ed.bake_draft();
        let fl = &ed.draft.as_ref().unwrap().b.floors[0];
        assert!(fl.tiles.iter().all(|t| t.by_hand), "a plain floor lays nothing");
        // a set's tile again: every floored cell laid with the set, the hand-put one kept
        let fl = &mut ed.draft.as_mut().unwrap().b.floors[0];
        set_flooring(fl, "flagstones_slab".into());
        assert!(ed.bake_draft());
        let content = ed.content.clone();
        let b = &ed.draft.as_ref().unwrap().b;
        let fl = &b.floors[0];
        assert_eq!(fl.tiles.len(), 12);
        for t in fl.tiles.iter().filter(|t| !t.by_hand) {
            assert_eq!(world::floors::set_of(&content, &t.tile), Some("flagstones"), "{t:?}");
        }
        assert_eq!(fl.laid(1, 1).map(|t| (t.tile.as_str(), t.by_hand)), Some(("wood_floor", true)));
        assert!(b.unbaked(&content).is_empty());
    }

    /// A map opened whose building was saved before the game kept what's laid: the editor
    /// lays it on opening and the map is to save, with a word in the status; playing, the
    /// game never lays (it draws what's kept), and the map stays as it was.
    #[test]
    fn a_map_opened_with_buildings_not_laid_is_laid_in_the_editor_never_in_the_game() {
        let mut ed = editor(content_with_the_railed_house(), false);
        ed.dirty = true;
        ed.open("railed_house");
        assert_eq!(ed.map.id, "railed_house");
        assert!(ed.dirty, "to save");
        assert!(ed.status.contains(super::super::LAID_ON_OPEN), "{}", ed.status);
        let b = &ed.map.buildings[0];
        assert!(b.unbaked(&ed.content).is_empty(), "{:?}", b.unbaked(&ed.content));
        assert_eq!(b.floors[0].tiles.len(), 12);
        assert_eq!(b.floors[1].holes.len(), 3);
        assert!(!b.floors[1].railings.is_empty());
        // playing: nothing laid, nothing to save (the solve counts can't be read here: other
        // tests of this binary lay floors meanwhile)
        let mut game = editor(content_with_the_railed_house(), true);
        game.dirty = true;
        game.open("railed_house");
        assert_eq!(game.map.id, "railed_house");
        assert!(!game.dirty);
        assert!(game.map.buildings[0].floors[1].railings.is_empty() && game.map.buildings[0].floors[0].tiles.len() == 1, "as saved");
    }

    /// Laying is the editor's: nothing of the game outside the map editor names `bake`.
    #[test]
    fn only_the_map_editor_lays() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut lays = vec![];
        for e in std::fs::read_dir(&src).unwrap().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "rs") && p.file_name().is_some_and(|n| n != "mapedit.rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                if text.contains("bake::") || text.contains("bake_building") {
                    lays.push(p.display().to_string());
                }
            }
        }
        assert!(lays.is_empty(), "lay outside the map editor: {lays:?}");
    }

    #[test]
    fn a_floors_middle_is_the_middle_of_the_box_round_its_cells() {
        let b = Building { cells: vec!["####".into(), "####".into(), "##..".into()], ..Default::default() };
        assert_eq!(floor_middle(&b), Some((4, 3)), "between x 1 and 2, through row 1's middle");
        assert_eq!(floor_middle(&Building::default()), None);
    }
}
