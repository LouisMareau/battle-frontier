//! Walking the map in the editor: a stand-in character on the grid, moved cell by cell with
//! the arrows (up is away from the camera) at a fixed pace, so 60 and 144 Hz screens play
//! the same; or freely, off the grid, when its prop says so (`free_move`: the arrows combined,
//! at the same pace, sliding along what blocks, the steps below taking over for what free
//! movement can't do: stairs, jumps, ledges, the map next door).
//! What blocks on foot stops it: tree areas, water, cliffs, blocking props, the
//! walls of buildings; doors let it in, and the building it's in is cut away above it, the
//! walls facing the camera on its floor cut down to a stub (fading, as the camera turns too).
//! Stairs take it up: from in front of a flight's bottom step, walking the way it rises,
//! it climbs to the floor above (or onto a flat roof), and back down the same way. A script
//! can walk it too (`route`), and holds it still while a dialog is up.
//! A character whose model has a rig plays its clips by what it does (`animate_walker`:
//! standing, walking, running, jumping and landing, swimming), each fading into the next,
//! and one it plays once (`act`: picking something up, a kick, a throw) holds it still.

use std::collections::VecDeque;

use content::Level;
use glam::Vec3;
use render::map::MapVertex;
use render::scene::Animated;
use world::anim::{Animator, Play};
use world::buildings::{Cut, Sides};
use world::mesh::{placement, prop_scene, Scene};

use super::actors::facing_of;
use super::{gpu, models, MapEditor};

/// One cell's walk, in milliseconds.
const STEP_MS: f64 = 210.0;
/// One cell's run (Shift held, or B on a controller), in milliseconds.
pub(super) const RUN_MS: f64 = 120.0;
/// A jump down a ledge (to the cell next to it a level lower), in milliseconds, and how high
/// it hops at least over the line down (cells; half the drop more).
pub(super) const LEDGE_MS: f64 = 340.0;
const LEDGE_HOP: f32 = 0.3;
/// A jump over the cell between its ends, in milliseconds, and how high it goes at least
/// (cells: over the cell between too, when that's higher).
pub(super) const JUMP_MS: f64 = 430.0;
pub(super) const JUMP_HIGH: f32 = 0.55;
/// A dive or a rise, a level down or up, in milliseconds.
const DIVE_MS: f64 = 300.0;
/// The player character (`tools/blender/make_character.py` makes its model), and who walks in
/// its place when its record isn't there or its model can't be read: the stand-in's shapes.
const CHARACTER: &str = "hero";
const STAND_IN: &str = "stand_in_character";
/// The character's clips by name, as its model has them, and how long each lasts when the
/// model doesn't say (none, as the stand-in, or not loaded yet): how long a clip played once
/// holds the walker still then (`act`), and how long a landing lasts.
const CLIPS: [(&str, f32); 14] = [
    ("idle", 2.0),
    ("walk", 0.42),
    ("run", 0.24),
    ("swim", 1.0),
    ("swim_under", 1.2),
    ("crouch", 1.6),
    ("jump", 0.8),
    ("jump_forward", 0.43),
    ("land", 0.25),
    ("drop", 0.34),
    ("land_hard", 0.35),
    ("pickup", 0.9),
    ("kick", 0.7),
    ("throw", 0.9),
];
/// Cells a walk's or a run's clip takes to go round once: two strides, a stride a cell.
const STRIDES: f32 = 2.0;
/// Moving freely: cells a second, walking and running (the steps' pace), and how far from its
/// middle a character keeps from what blocks (so it doesn't stand half in a wall).
const FREE_SPEED: f32 = 1000.0 / STEP_MS as f32;
const FREE_RUN: f32 = 1000.0 / RUN_MS as f32;
const FREE_CLEARANCE: f32 = 0.28;
/// A building's upper floors and roof fading, in milliseconds.
const FADE_MS: f64 = 450.0;
/// What's cut away over a walker under the ground (`render::scene::Ceiling`): the cylinder's
/// radius round the line from the eye to them, and the tube's in front of them (cells).
const CUT_RADIUS: f32 = 3.0;
const CUT_TUBE: f32 = 0.9;
/// How dark the outside goes while inside, and how much closer the view comes.
const INSIDE_DIM: f32 = 0.75;
const INSIDE_ZOOM: f32 = 0.8;

/// Meshes for the renderer, by texture.
pub(super) type Batches = Vec<(String, Vec<MapVertex>, Vec<u32>)>;

/// A flight of stairs, for the walker: the cell in front of its bottom step, the cell past
/// its top (on the floor above), and the way up.
pub(super) type Flight = ((i32, i32), (i32, i32), (i32, i32));

/// A building's upper floors and roof on their way out (walking in) or back (walking out),
/// and the walls facing the camera on the walker's floor (`low`'s sides) above their stubs.
pub(super) struct Fade {
    pub building: usize,
    pub top: usize,
    pub t0: f64,
    pub entering: bool,
    pub low: Sides,
}

/// Walls of the floor the walker's on, as the camera turned: those it faced (`from`'s sides)
/// rising back, those it faces now (`to`'s) going down to their stubs.
pub(super) struct WallFade {
    pub building: usize,
    pub floor: usize,
    pub from: Sides,
    pub to: Sides,
    pub t0: f64,
}

pub(super) struct Walker {
    pub cell: (i32, i32),
    from: Vec3,
    to: Vec3,
    t0: f64,
    /// how long the move from `from` to `to` takes (a step, or a flight of stairs)
    dur: f64,
    /// how high the move arcs over the line from `from` to `to` (a jump; 0: a step)
    hop: f32,
    /// on a building's upper floor (or its roof): the building and the floor
    pub upstairs: Option<(usize, usize)>,
    /// degrees clockwise from south
    pub facing: f32,
    /// the building it's in, and the floor
    pub inside: Option<(usize, usize)>,
    /// cells a script sends it along
    pub route: VecDeque<(i32, i32)>,
    /// moving freely this frame (off the grid: its prop's `free_move`)
    pub free_moving: bool,
    /// how deep it swims: 0 at the surface (and on land), below 0 under water
    pub depth: Level,
    /// the floor it stands on (`WorldMap::footings`): its cell's top, or a floor dug under it
    /// (a tunnel's, a cavern's), changed only by a step `WorldMap::step_on` lets it take
    pub floor: Level,
    /// how much of the ground over it is cut away (`ceiling`): 0 on the surface to 1 under
    /// ground, easing over `FADE_MS`; when it was last eased; its room's floor (where its feet
    /// are) and ceiling, world heights (kept as it comes out, while the cut eases back)
    pub cut: f32,
    cut_t: f64,
    cut_room: (f32, f32),
    /// the move eases in and out (a dive or a rise: it sinks and comes up softly)
    eased: bool,
    /// what its model plays (`world::anim`), picked each frame from what it does
    /// (`MapEditor::animate_walker`); kept for the stand-in too, which has no clips to show
    pub anim: Animator,
    /// held still until then (ms) by a clip it plays once (`MapEditor::act`)
    busy_until: f64,
    /// the move (its start, `t0`) its jump's or drop's clip was started for
    anim_move: f64,
    /// where it was last frame, and when (ms): how far it went since, and in how long
    anim_at: (Vec3, f64),
}

impl Walker {
    pub fn pos(&self, now: f64) -> Vec3 {
        let t = ((now - self.t0) / self.dur).clamp(0.0, 1.0) as f32;
        self.along(now) + Vec3::Y * self.hop * 4.0 * t * (1.0 - t)
    }

    /// Where it is on the line from `from` to `to` (no arc: what the camera follows).
    fn along(&self, now: f64) -> Vec3 {
        let t = ((now - self.t0) / self.dur).clamp(0.0, 1.0) as f32;
        self.from.lerp(self.to, if self.eased { t * t * (3.0 - 2.0 * t) } else { t })
    }

    /// Off on a move: from `from` to `to`, taking `dur`, arcing `hop` high (0: a step).
    fn go(&mut self, from: Vec3, to: Vec3, now: f64, dur: f64, hop: f32) {
        (self.from, self.to, self.t0, self.dur, self.hop, self.eased) = (from, to, now, dur, hop, false);
    }

    /// Down or up a level in the water: as `go`, easing in and out.
    fn sink(&mut self, from: Vec3, to: Vec3, now: f64) {
        self.go(from, to, now, DIVE_MS, 0.0);
        self.eased = true;
    }

    pub fn stepping(&self, now: f64) -> bool {
        now - self.t0 < self.dur
    }

    /// Into the space of a map `by` away (walking on into it): the step it's taking goes on.
    pub fn shift(&mut self, by: glam::Vec3) {
        self.from -= by;
        self.to -= by;
        self.anim_at.0 -= by;
        self.cell = (self.cell.0 - by.x.round() as i32, self.cell.1 - by.z.round() as i32);
        self.inside = None;
        self.upstairs = None;
        self.route.clear();
    }
}

/// The open map's water as the shader reads it for the sea's moving surface (`vs_water`): its
/// cells' texture (the ring round it its own edge's: the waves have no room there anyway),
/// the shore's field over it, the sea's share where inland water meets it and each cell's
/// water surface. What a swimmer at the surface bobs by (`MapEditor::bob`), worked out once
/// while the water stays as it is.
pub(super) struct SeaCache {
    cells: Vec<u8>,
    field: Vec<[f32; 4]>,
    share: Vec<[f32; 4]>,
    surfaces: Vec<Option<Level>>,
}

impl SeaCache {
    pub(super) fn of(map: &world::WorldMap, content: &content::Content) -> SeaCache {
        let cells = world::mesh::cells_texture(map, content, &world::mesh::Alone);
        let kinds: Vec<u8> = content.terrains.iter().map(world::mesh::water_code).chain(std::iter::once(0)).collect();
        let field = render::shore::shore_texels(&cells, map.width + 2, map.height + 2, &kinds);
        let share = render::shore::sea_share_texels(&cells, map.width + 2, map.height + 2, &kinds);
        SeaCache { cells, field, share, surfaces: map.water_surfaces(content) }
    }
}

impl MapEditor {
    /// How far the sea's waves lift (or drop) a swimmer at the surface at `pos`, `now`: as
    /// far as they move the water's surface drawn there (`render::shore::SeaField::surface_wave`,
    /// the shader's `vertex_wave`; its room as the vertices round it carry it). 0 off the sea,
    /// by every shore, before the water's worked out, and while the waves don't move the
    /// surface (`waves` under 4: drawn flat).
    pub(super) fn bob(&self, pos: Vec3, now: f64) -> f32 {
        let Some(sea) = self.sea_field.as_ref().filter(|_| self.waves >= 4) else { return 0.0 };
        let lh = self.level_height;
        let room = |x2: i32, z2: i32| f32::from(world::mesh::room_byte(world::mesh::wave_room(&self.map, &self.content, &sea.surfaces, lh, x2, z2))) / 255.0 * world::mesh::WATER_RISE;
        // between the half-cell points round it, as the water's vertices are
        let (gx, gz) = (pos.x * 2.0, pos.z * 2.0);
        let (x2, z2) = (gx.floor() as i32, gz.floor() as i32);
        let (fx, fz) = (gx - gx.floor(), gz - gz.floor());
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let room = lerp(lerp(room(x2, z2), room(x2 + 1, z2), fx), lerp(room(x2, z2 + 1), room(x2 + 1, z2 + 1), fx), fz);
        let field = render::shore::SeaField { cells: &sea.cells, field: &sea.field, share: &sea.share, width: self.map.width + 2, height: self.map.height + 2 };
        let grid = self.around.origin.unwrap_or([0, 0]).map(|g| g as f32);
        let surface = self.water_surface(pos.x.floor() as i32, pos.z.floor() as i32) as f32 * lh;
        let wind = crate::stage::wind_look(&self.wind_settings()).sea();
        field.surface_wave([pos.x, pos.z], grid, surface, lh, room, wind, (now / 1000.0) as f32, pos.distance(self.cam.eye()))
    }

    /// Where one stands on a cell: its centre, on its ground (a ramp's slope there).
    pub(super) fn cell_pos(&self, c: (i32, i32)) -> Vec3 {
        self.cell_pos_on(c, self.top(c))
    }

    /// Where one stands on floor `floor` of a cell (its top, or a floor dug under it): its
    /// centre, on that floor's ground (its own ramp's slope there).
    pub(super) fn cell_pos_on(&self, c: (i32, i32), floor: Level) -> Vec3 {
        let (x, z) = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
        Vec3::new(x, self.map.ground_y(x, z, floor, self.level_height), z)
    }

    /// A cell's top, the floor one stands on out of doors (0 off the map).
    fn top(&self, c: (i32, i32)) -> Level {
        self.map.level_at(c.0, c.1).unwrap_or(0)
    }

    /// Whether the walker stands on a floor dug under its cell's top (in a tunnel or a
    /// cavern): stairs, jumps, ledges and the map next door are the surface's, not taken there.
    pub(super) fn underground(&self) -> bool {
        self.walker.as_ref().is_some_and(|w| self.map.level_at(w.cell.0, w.cell.1) != Some(w.floor))
    }

    /// Where the walker is on a cell at a depth: in water at that depth under its surface (0:
    /// on the surface, the sea's at level 0, a raised lake's higher), on land on its ground.
    fn walker_pos(&self, c: (i32, i32), depth: Level) -> Vec3 {
        if !self.map.water_at(&self.content, c.0, c.1) {
            return self.cell_pos(c);
        }
        let surface = self.map.surface_at(&self.content, c.0, c.1).unwrap_or(world::water::SEA);
        Vec3::new(c.0 as f32 + 0.5, (surface as f32 + depth as f32) * self.level_height, c.1 as f32 + 0.5)
    }

    /// How deep the walker swims: 0 at the surface or on land (no walker: 0), below 0 under
    /// water.
    pub fn depth(&self) -> Level {
        self.walker.as_ref().map_or(0, |w| w.depth)
    }

    /// How deep the walker is, for the HUD beside the map's name: "Depth 2" two levels under,
    /// "At the surface" swimming on it; None on land.
    pub fn depth_label(&self) -> Option<String> {
        match self.depth() {
            0 if self.swimming() => Some("At the surface".into()),
            0 => None,
            d => Some(format!("Depth {}", -(d as i32))),
        }
    }

    /// Whether the walker is in the water (at the surface or under it).
    fn swimming(&self) -> bool {
        self.walker.as_ref().is_some_and(|w| w.depth < 0 || self.map.water_at(&self.content, w.cell.0, w.cell.1))
    }

    /// A level down (`dive`) or up from where the walker floats, when it's in the water and
    /// still (on land the buttons do nothing): the new depth, or why not, in the status.
    /// Whether the buttons were taken (no step this frame).
    fn change_depth(&mut self, dive: bool, now: f64) -> bool {
        let Some(w) = self.walker.as_ref() else { return false };
        if w.stepping(now) || w.upstairs.is_some() || !w.route.is_empty() || !self.swimming() {
            return false;
        }
        let (cell, depth, from) = (w.cell, w.depth, w.pos(now));
        let to = if dive { self.map.dive(&self.content, cell, depth, self.can_dive, self.min_level) } else { self.map.rise(depth) };
        match to {
            Ok(d) => {
                let to = self.walker_pos(cell, d);
                let w = self.walker.as_mut().unwrap();
                w.sink(from, to, now);
                w.depth = d;
                self.status = if d == 0 { "Back at the surface".into() } else { format!("Depth {}", -(d as i32)) };
                crate::platform::set_hook("dive", "");
            }
            Err(r) => {
                self.status = r.message().into();
                crate::platform::set_hook("dive", &format!("{r:?}").to_lowercase());
            }
        }
        true
    }

    fn stand(&mut self, cell: (i32, i32), facing: f32) {
        let pos = self.walker_pos(cell, 0);
        let inside = self.walker.as_ref().and_then(|w| w.inside);
        let anim = Animator::new("idle", Play::Loop(1.0), self.clip_length("idle"));
        self.walker = Some(Walker { cell, from: pos, to: pos, t0: 0.0, dur: STEP_MS, hop: 0.0, upstairs: None, facing, inside, route: VecDeque::new(), free_moving: false, depth: 0, floor: self.top(cell), cut: 0.0, cut_t: 0.0, cut_room: (0.0, 0.0), eased: false, anim, busy_until: 0.0, anim_move: 0.0, anim_at: (pos, self.now) });
        self.blocked = Some(self.foot_blocked());
        self.swimmable = None;
        self.sea_field = None;
        self.story.started = false;
        // standing on cells counts as entering them
        self.story.last_cell = None;
        self.extra_changed = true;
    }

    /// Where a cell's floor is: floor `f` of building `b` (a floor two levels high).
    fn floor_pos(&self, c: (i32, i32), b: usize, f: usize) -> Vec3 {
        let level = self.map.buildings.get(b).map(|x| x.level).unwrap_or(0) as f32;
        Vec3::new(c.0 as f32 + 0.5, level * self.level_height + f as f32 * world::floor_height(self.level_height), c.1 as f32 + 0.5)
    }

    /// A building's flights of stairs on a floor: for each column of steps, the cell in
    /// front of its bottom step, the cell past its top (on the floor above), and the way up.
    pub(super) fn flights(&self, bi: usize, floor: usize) -> Vec<Flight> {
        let Some(b) = self.map.buildings.get(bi) else { return vec![] };
        let Some(fl) = b.floors.get(floor) else { return vec![] };
        let mut out = vec![];
        for p in &fl.props {
            let Some(prop) = self.content.props.get(&p.prop).filter(|q| q.category == "stairs") else { continue };
            let cells: Vec<(i32, i32)> = content::footprint_cells(p.at, p.turn, prop.footprint, 1.0).into_iter().map(|(x, z)| (x + b.at[0], z + b.at[1])).collect();
            // the steps rise toward the stairs' back (north), turned with them
            let up = match ((p.turn / 90.0).round() as i64).rem_euclid(4) {
                0 => (0, -1),
                1 => (1, 0),
                2 => (0, 1),
                _ => (-1, 0),
            };
            for &c in &cells {
                let front = (c.0 - up.0, c.1 - up.1);
                if cells.contains(&front) {
                    continue;
                }
                let mut top = c;
                while cells.contains(&(top.0 + up.0, top.1 + up.1)) {
                    top = (top.0 + up.0, top.1 + up.1);
                }
                out.push((front, (top.0 + up.0, top.1 + up.1), up));
            }
        }
        out
    }

    /// Whether the walker can stand on a cell of a building's floor above the ground (or
    /// its flat roof): on the building, off the stairwells and the floor's holes, clear of
    /// what blocks there.
    fn floor_free(&self, bi: usize, f: usize, c: (i32, i32)) -> bool {
        let Some(b) = self.map.buildings.get(bi) else { return false };
        let rel = (c.0 - b.at[0], c.1 - b.at[1]);
        if !b.has(rel.0, rel.1) || f > b.floors.len() || (f == b.floors.len() && !b.roof_is_flat()) {
            return false;
        }
        let stairs = |id: &str| self.content.props.get(id).filter(|p| p.category == "stairs").map(|p| p.footprint);
        if b.open_cells(f, &stairs).contains(&rel) {
            return false;
        }
        !self.stairs_or_blocking(bi, f, rel)
    }

    /// A blocking prop, or stairs (taken from their bottom, not walked over), on a cell
    /// (from the building's corner) of a building's floor.
    fn stairs_or_blocking(&self, bi: usize, f: usize, rel: (i32, i32)) -> bool {
        let Some(fl) = self.map.buildings.get(bi).and_then(|b| b.floors.get(f)) else { return false };
        fl.props.iter().any(|p| {
            self.content.props.get(&p.prop).map(|q| (q.blocks || q.category == "stairs") && content::footprint_cells(p.at, p.turn, q.footprint, 1.0).contains(&rel)).unwrap_or(false)
        })
    }

    /// Taking the stairs: from in front of a flight's bottom, the way it rises, up to the
    /// floor above; from past its top, the other way, back down. (where, on which floor,
    /// how many steps)
    #[allow(clippy::type_complexity)]
    fn stairs_step(&self, cell: (i32, i32), up: Option<(usize, usize)>, d: (i32, i32)) -> Option<((i32, i32), Option<(usize, usize)>, usize)> {
        let (bi, f) = match up {
            Some(x) => x,
            None => (self.map.buildings.iter().position(|b| b.covers(cell))?, 0),
        };
        let steps = |a: (i32, i32), b: (i32, i32)| ((a.0 - b.0).abs() + (a.1 - b.1).abs()) as usize;
        for (front, exit, u) in self.flights(bi, f) {
            if cell == front && d == u && self.floor_free(bi, f + 1, exit) {
                return Some((exit, Some((bi, f + 1)), steps(front, exit)));
            }
        }
        if f >= 1 {
            for (front, exit, u) in self.flights(bi, f - 1) {
                if cell == exit && d == (-u.0, -u.1) {
                    let free = if f == 1 {
                        let b = &self.map.buildings[bi];
                        let blocked = self.map.index(front.0, front.1).map(|i| self.blocked.as_ref().map(|bl| bl[i]).unwrap_or(false)).unwrap_or(true);
                        !blocked && !self.stairs_or_blocking(bi, 0, (front.0 - b.at[0], front.1 - b.at[1]))
                    } else {
                        self.floor_free(bi, f - 1, front)
                    };
                    if free {
                        return Some((front, if f == 1 { None } else { Some((bi, f - 1)) }, steps(front, exit)));
                    }
                }
            }
        }
        None
    }

    /// The floor the walker is on, in the building it's in (0: the ground).
    pub(super) fn walker_floor(&self) -> usize {
        self.walker.as_ref().and_then(|w| w.upstairs).map(|(_, f)| f).unwrap_or(0)
    }

    /// Puts the walker on a floor of the building it stands in (a save loaded again).
    pub(super) fn set_walker_floor(&mut self, f: usize) {
        let Some(cell) = self.walker.as_ref().map(|w| w.cell) else { return };
        let Some(bi) = self.map.buildings.iter().position(|b| b.covers(cell)) else { return };
        if f == 0 || !self.floor_free(bi, f, cell) {
            return;
        }
        let pos = self.floor_pos(cell, bi, f);
        if let Some(w) = &mut self.walker {
            w.upstairs = Some((bi, f));
            w.from = pos;
            w.to = pos;
        }
    }

    /// Starts walking from the free cell nearest the middle of the view.
    pub(super) fn start_walk(&mut self) {
        let blocked = self.foot_blocked();
        let c = (self.cam.target.x.floor() as i32, self.cam.target.z.floor() as i32);
        let mut found = None;
        'search: for r in 0..64i32 {
            for dz in -r..=r {
                for dx in -r..=r {
                    if dx.abs().max(dz.abs()) != r {
                        continue;
                    }
                    if let Some(i) = self.map.index(c.0 + dx, c.1 + dz) {
                        if !blocked[i] {
                            found = Some((c.0 + dx, c.1 + dz));
                            break 'search;
                        }
                    }
                }
            }
        }
        let Some(cell) = found else {
            self.status = "Nowhere to stand on this map".into();
            return;
        };
        self.stand(cell, 180.0);
        self.status = "Walking: the arrows move, A speaks to what's in front, Esc stops".into();
    }

    /// Puts the walker on a cell, facing south (a check's `walkto:x,z`).
    pub fn walk_to(&mut self, x: i32, z: i32) {
        if self.map.index(x, z).is_none() {
            return;
        }
        self.stand((x, z), 0.0);
        self.story.started = true;
        self.cam.target = self.walker_pos((x, z), 0);
    }

    /// A map opened for a walker coming from the map next to it: it stands where it
    /// arrived.
    pub(super) fn finish_arrival(&mut self) {
        let Some((cell, facing)) = self.arrive.take() else { return };
        self.stand(cell, facing);
        self.cam.target = self.cell_pos(cell);
        self.status = format!("Walking on {}: the arrows move, Esc stops", self.map.name);
    }

    pub(super) fn stop_walk(&mut self) {
        if self.walker.take().is_some() {
            self.fade = None;
            self.cam.zoom = 1.0;
            self.need_buildings = true;
            self.extra_changed = true;
            self.story.machine = None;
            self.story.dialog = None;
            self.story.running.clear();
            self.story.cam_hold = None;
            self.status.clear();
        }
    }

    /// A frame of walking: reads the arrows, steps, follows with the camera.
    pub(super) fn walk(&mut self, ctx: &egui::Context, now: f64) {
        if self.walker.is_none() {
            return;
        }
        if self.blocked.is_none() {
            self.blocked = Some(self.foot_blocked());
            self.swimmable = None;
            self.sea_field = None;
        }
        // swimming at the surface: the water as its shader reads it, for the bob
        if self.sea_field.is_none() && self.depth() == 0 && self.swimming() {
            self.sea_field = Some(SeaCache::of(&self.map, &self.content));
        }
        // a floor its cell no longer has (into the map next door, the ground changed under
        // it): back on the top
        let (cell, floor) = { let w = self.walker.as_ref().unwrap(); (w.cell, w.floor) };
        if !self.map.footings(cell.0, cell.1).any(|f| f.level == floor) {
            self.walker.as_mut().unwrap().floor = self.top(cell);
        }
        let typing = ctx.egui_wants_keyboard_input();
        // a script has the floor, the HUD has the game's buttons, or the walker plays a clip
        // once (picking something up): the arrows do nothing
        let frozen = self.story.machine.is_some() || self.story.dialog.is_some() || self.hud_busy || self.walker_busy(now);
        // held, or tapped this frame (a tap can start and end between two frames)
        let held = |b: crate::input::Button| !typing && !frozen && crate::input::held(ctx, b);
        let (right, forward) = self.cam.ground_axes();
        let snap = |v: Vec3| if v.x.abs() > v.z.abs() { (v.x.signum() as i32, 0) } else { (0, v.z.signum() as i32) };
        // running held; the way pressed this frame (not only held from before)
        let running = !typing && !frozen && crate::input::running(ctx);
        let pressed = |b: crate::input::Button| !typing && !frozen && crate::input::pressed_now(ctx, b);
        let fresh = [
            (crate::input::Button::Up, forward),
            (crate::input::Button::Down, -forward),
            (crate::input::Button::Left, -right),
            (crate::input::Button::Right, right),
        ]
        .into_iter()
        .find(|&(b, _)| pressed(b))
        .map(|(_, v)| snap(v));
        // a character that moves freely: off the grid, the arrows combined, as far as the
        // cells allow (sliding along what blocks); the steps below do what it can't
        let moved_freely = self.content.props.get(self.character()).is_some_and(|p| p.free_move) && {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.05);
            let mut v = Vec3::ZERO;
            for (b, d) in [(crate::input::Button::Up, forward), (crate::input::Button::Down, -forward), (crate::input::Button::Left, -right), (crate::input::Button::Right, right)] {
                if held(b) {
                    v += d;
                }
            }
            v.y = 0.0;
            self.move_freely(v, if running { FREE_RUN } else { FREE_SPEED }, dt, now)
        };
        // in the water: R dives a level, L rises one
        let (dive, rise) = (pressed(crate::input::Button::R), pressed(crate::input::Button::L));
        let changed_depth = !moved_freely && (dive || rise) && self.change_depth(dive, now);
        let under = self.underground();
        let w = self.walker.as_ref().unwrap();
        let depth = w.depth;
        let t = ((now - w.t0) / w.dur).clamp(0.0, 1.0) as f32;
        let pos = w.along(now);
        let upstairs = w.upstairs;
        let routed = w.route.front().map(|&n| (n.0 - w.cell.0, n.1 - w.cell.1));
        // a step's time: running, the player's own steps (a script's walk at its own pace)
        let pace = if running && routed.is_none() { RUN_MS } else { STEP_MS };
        let dir = if moved_freely || changed_depth {
            None
        } else if let Some(d) = routed {
            if t >= 1.0 { Some(d) } else { None }
        } else if held(crate::input::Button::Up) {
            Some(snap(forward))
        } else if held(crate::input::Button::Down) {
            Some(snap(-forward))
        } else if held(crate::input::Button::Left) {
            Some(snap(-right))
        } else if held(crate::input::Button::Right) {
            Some(snap(right))
        } else {
            None
        };
        let stairs = match (dir, t >= 1.0) {
            (Some(d), true) if !under => self.stairs_step(w.cell, upstairs, d).map(|s| (d, s)),
            _ => None,
        };
        if let Some((d, (to_cell, to_floor, steps))) = stairs {
            // up or down a flight of stairs
            let to = match to_floor {
                Some((b, f)) => self.floor_pos(to_cell, b, f),
                None => self.cell_pos(to_cell),
            };
            let top = self.top(to_cell);
            let w = self.walker.as_mut().unwrap();
            w.facing = facing_of(d);
            w.go(pos, to, now, STEP_MS * steps as f64, 0.0);
            w.cell = to_cell;
            w.floor = top;
            w.upstairs = to_floor;
            w.route.pop_front();
        } else if let (Some(d), true, Some((bi, f))) = (dir, t >= 1.0, upstairs) {
            // on an upper floor: within the building
            let next = (w.cell.0 + d.0, w.cell.1 + d.1);
            let free = self.floor_free(bi, f, next) && self.actor_at(next).is_none();
            let to = self.floor_pos(next, bi, f);
            let w = self.walker.as_mut().unwrap();
            w.facing = facing_of(d);
            w.route.pop_front();
            if free {
                w.go(pos, to, now, pace, 0.0);
                w.cell = next;
            }
        } else if let (Some(d), true, Some(land)) = (dir, t >= 1.0, self.jump_landing(w.cell, dir, routed.is_some())) {
            // a jump from here that way: over the cell between, onto its other end, high
            // enough to clear it
            let (from, to) = (self.cell_pos(w.cell), self.cell_pos(land));
            let between = (w.cell.0 + d.0, w.cell.1 + d.1);
            let over = self.map.level_at(between.0, between.1).map(|l| l as f32 * self.level_height).unwrap_or(0.0) - from.y.max(to.y);
            let top = self.top(land);
            let w = self.walker.as_mut().unwrap();
            w.facing = facing_of(d);
            w.go(pos, to, now, JUMP_MS, JUMP_HIGH.max(over + 0.45));
            w.cell = land;
            w.floor = top;
        } else if let (Some(d), true) = (dir, t >= 1.0) {
            let (cell, floor) = (w.cell, w.floor);
            let next = (cell.0 + d.0, cell.1 + d.1);
            let facing = facing_of(d);
            if self.map.index(next.0, next.1).is_none() {
                // off the map: on into the piece next to it in the world, if there's one (not
                // from under water)
                self.walker.as_mut().unwrap().facing = facing;
                // (nor from under ground: a tunnel ends at the map's edge)
                if let Some((id, there)) = self.across(next).filter(|_| depth == 0 && !under) {
                    let level = self.map.level_at(cell.0, cell.1).unwrap_or(0);
                    match self.can_cross(&id, there, level) {
                        _ if self.dirty => self.status = format!("Save {} first, then walk on into {id}", self.map.id),
                        // it's here already: the open map now, the step going on into it
                        Some(true) => {
                            if let Some(delta) = self.step_into(&id) {
                                let (to, top) = (self.cell_pos(there), self.top(there));
                                let w = self.walker.as_mut().unwrap();
                                w.go(pos - delta, to, now, pace, 0.0);
                                w.cell = there;
                                w.floor = top;
                                self.cam.target = w.from;
                                self.extra_changed = true;
                                return;
                            }
                        }
                        // another level there, or something in the way
                        Some(false) => {}
                        // not here yet: opened (a pause)
                        None => {
                            self.arrive = Some((there, facing));
                            self.open(&id);
                            return;
                        }
                    }
                }
            }
            // the floor the step lands on: the one level with the walker's where the cells meet
            // (from the top onto a top, into a tunnel's mouth, up or down a ramp; never onto a
            // mountain's top from the tunnel under it); a script's route goes along the tops
            let landing = self.map.step_on(self.blocked.as_ref().unwrap(), cell, floor, next).or_else(|| routed.and(self.map.level_at(next.0, next.1)));
            // (actors keep to the tops: one on the mountain is not in the tunnel under it)
            let someone = self.actor_at(next).is_some() && landing.is_none_or(|f| self.map.level_at(next.0, next.1) == Some(f));
            // stairs on a building's ground floor are taken from their bottom, not walked over
            let on_stairs = self.map.buildings.iter().position(|b| b.covers(next)).map(|bi| {
                let b = &self.map.buildings[bi];
                self.stairs_or_blocking(bi, 0, (next.0 - b.at[0], next.1 - b.at[1]))
            });
            // into, through or out of water: swimming's rules (the floor walls the way under
            // water, the Abyss never), else walking's (water is never dug: none under ground)
            let swim = if under { None } else { self.map.swim_step(&self.content, self.blocked.as_ref().unwrap(), cell, next, depth, self.can_dive) };
            let free = match swim {
                Some(ok) => ok && !someone,
                None => landing.is_some() && !someone && !on_stairs.unwrap_or(false),
            };
            // down a ledge a level high: facing it already, its way pressed again, running held
            // (a script's route never jumps; nor does a swimmer)
            let was_facing = self.walker.as_ref().is_some_and(|w| (w.facing - facing).abs() < 0.5);
            let ledge = (!free && swim.is_none() && routed.is_none() && running && was_facing && fresh == Some(d)).then(|| self.ledge_below(cell, d)).flatten();
            // swimming or down a ledge, onto the next cell's top; else on the floor stepped onto
            let (to, to_floor) = match landing {
                Some(f) if swim.is_none() && ledge.is_none() => (self.cell_pos_on(next, f), f),
                _ => (self.walker_pos(next, depth), self.top(next)),
            };
            let w = self.walker.as_mut().unwrap();
            w.facing = facing;
            if routed.is_some() {
                if free {
                    w.route.pop_front();
                } else if someone {
                    // someone in the way: wait for them
                } else {
                    w.route.pop_front();
                }
            }
            if ledge.is_some() {
                // up a little and down a level, onto its middle
                w.go(pos, to, now, LEDGE_MS, LEDGE_HOP + (pos.y - to.y).max(0.0) * 0.5);
                w.cell = next;
                w.floor = to_floor;
            } else if free {
                w.go(pos, to, now, pace, 0.0);
                w.cell = next;
                w.floor = to_floor;
            }
        }
        let (cell, was, upstairs) = { let w = self.walker.as_ref().unwrap(); (w.cell, w.inside, w.upstairs) };
        let level = self.map.level_at(cell.0, cell.1).unwrap_or(0);
        let under = self.underground();
        let inside = match upstairs {
            // on an upper floor; on the roof, outside again
            Some((b, f)) => (f < self.map.buildings.get(b).map(|x| x.floors.len()).unwrap_or(0)).then_some((b, f)),
            // (no building over a dug floor, but never inside one from under ground)
            None if under => None,
            None => self.map.buildings.iter().position(|b| b.covers(cell)).map(|i| (i, (level as i32 - self.map.buildings[i].level as i32).max(0) as usize)),
        };
        // the walls facing the camera: cut down while inside (they'd hide the room)
        let front = world::buildings::facing(self.cam.yaw, self.front);
        if inside != was {
            // the floors above, the roof and the walls facing the camera fade out on the way
            // in, back on the way out; up and down the stairs the cut just moves
            self.fade = match (was, inside) {
                (Some((a, _)), Some((b, _))) if a == b => None,
                (_, Some((i, f))) => Some(Fade { building: i, top: f, t0: now, entering: true, low: front }),
                (Some((i, f)), None) => Some(Fade { building: i, top: f, t0: now, entering: false, low: self.front }),
                _ => None,
            };
            self.front = front;
            self.wall_fade = None;
            self.walker.as_mut().unwrap().inside = inside;
            self.need_buildings = true;
        } else if front != self.front && self.fade.is_none() {
            // the camera turned: the walls it faces now go down, the others rise back (once
            // the building has faded in or out)
            if let Some((i, f)) = inside {
                self.wall_fade = Some(WallFade { building: i, floor: f, from: self.front, to: front, t0: now });
                self.need_buildings = true;
            }
            self.front = front;
        }
        if self.fade.as_ref().map(|f| now - f.t0 >= FADE_MS).unwrap_or(false) {
            self.fade = None;
            self.need_buildings = true;
        }
        if self.wall_fade.as_ref().map(|w| now - w.t0 >= FADE_MS).unwrap_or(false) {
            self.wall_fade = None;
            self.need_buildings = true;
        }
        crate::platform::set_hook("cutaway", &inside.map(|_| self.front.letters()).unwrap_or_default());
        crate::platform::set_hook("wallfade", if self.wall_fade.is_some() || self.fade.is_some() { "1" } else { "" });
        // the view comes a little closer inside
        let k = self.inside_amount(now);
        self.cam.zoom = 1.0 - (1.0 - INSIDE_ZOOM) * k * k * (3.0 - 2.0 * k);
        crate::platform::set_hook("inside", &self.walker.as_ref().and_then(|w| w.inside).map(|(i, _)| self.map.buildings[i].id.clone()).unwrap_or_default());
        crate::platform::set_hook("dim", &format!("{:.2}", self.focus_dim(now)));
        // the camera follows, unless a script holds it somewhere
        match self.story.cam_hold {
            Some(h) => self.cam.target = self.cam.target.lerp(h, 0.08),
            None if self.story.cam_until > now => self.cam.target = self.cam.target.lerp(pos, 0.12),
            None => self.cam.target = pos,
        }
        self.extra_changed = true;
        crate::platform::set_hook("walker", &format!("{},{}", cell.0, cell.1));
        // the floor dug under the top it stands on (none on the top)
        crate::platform::set_hook("underfloor", &self.walker.as_ref().filter(|_| under).map(|w| w.floor.to_string()).unwrap_or_default());
        // the ground over it cut away while it's under it (its room seen), easing in on the
        // way in and back out on the way out, as a building's floors fade
        let lh = self.level_height;
        let ceiling = {
            let w = self.walker.as_ref().unwrap();
            under.then(|| self.map.voids_at(cell.0, cell.1).iter().find(|v| v.from == w.floor).map(|v| v.to as f32 * lh)).flatten()
        };
        let w = self.walker.as_mut().unwrap();
        let k = ((now - w.cut_t) / FADE_MS).clamp(0.0, 1.0) as f32;
        w.cut = if under { (w.cut + k).min(1.0) } else { (w.cut - k).max(0.0) };
        w.cut_t = now;
        if let Some(top) = ceiling {
            w.cut_room = (w.along(now).y, top);
        }
        crate::platform::set_hook("ceilingcut", &format!("{:.2}", w.cut));
        crate::platform::set_hook("depth", &self.depth().to_string());
        crate::platform::set_hook("depthlabel", &self.depth_label().unwrap_or_default());
        crate::platform::set_hook("walkerpos", &format!("{:.2},{:.2}", pos.x, pos.z));
        crate::platform::set_hook("freemove", if moved_freely { "moving" } else if self.content.props.get(self.character()).is_some_and(|p| p.free_move) { "free" } else { "" });
        // (as it's drawn: up in the air through a jump; the camera stays level)
        crate::platform::set_hook("walkery", &format!("{:.2}", self.walker.as_ref().map_or(pos.y, |w| w.pos(now).y)));
        // how far the sea's waves lift it swimming at the surface (drawn, not where it is)
        let bob = self.walker.as_ref().filter(|w| w.depth == 0 && self.swimming()).map_or(0.0, |w| self.bob(w.pos(now), now));
        crate::platform::set_hook("walkerbob", &format!("{bob:.3}"));
        crate::platform::set_hook("floor", &upstairs.and_then(|(b, f)| self.map.buildings.get(b).map(|x| format!("{}:{f}", x.id))).unwrap_or_default());
        self.animate_walker(now, running);
    }

    /// Who walks: the hero, else (no record of it, or its model unreadable) the stand-in.
    pub(super) fn character(&self) -> &'static str {
        if self.content.props.get(CHARACTER).is_some() && !self.model_failed.contains(CHARACTER) {
            CHARACTER
        } else {
            STAND_IN
        }
    }

    /// How long one of the walker's clips lasts: as its model has it, else as `CLIPS` says (0:
    /// a clip neither knows).
    fn clip_length(&self, clip: &str) -> f32 {
        let made = self.models.get(self.character()).and_then(|m| m.animations.iter().find(|a| a.name == clip)).map(|a| a.duration);
        made.or_else(|| CLIPS.iter().find(|(name, _)| *name == clip).map(|&(_, s)| s)).unwrap_or(0.0)
    }

    /// The walker's clip this frame, from what it does: in the water `swim` (at the surface)
    /// or `swim_under`; a jump's `jump_forward` or a ledge's `drop`, spanning the move, then
    /// `land` or `land_hard` once down (the next move cuts them short); `walk` or `run` by the
    /// distance; `idle` standing; a clip played once (`act`) to its end. Each fades into the
    /// next (`world::anim::FADE_S`); the `clip` hook names the one playing.
    fn animate_walker(&mut self, now: f64, running: bool) {
        let swimming = self.swimming();
        let Some(w) = self.walker.as_mut() else { return };
        let pos = w.pos(now);
        // (along the ground: a jump's arc and a dive go no further)
        let moved = Vec3::new(pos.x - w.anim_at.0.x, 0.0, pos.z - w.anim_at.0.z).length().min(1.0);
        let dt = ((now - w.anim_at.1) / 1000.0).clamp(0.0, 0.1) as f32;
        w.anim.advance(dt, moved);
        w.anim_at = (pos, now);
        let w = self.walker.as_ref().unwrap();
        let stepping = w.stepping(now);
        let playing = w.anim.clip();
        // a jump or a drop down a ledge: its clip spans the move, from its start (a jump
        // straight after another starts it again)
        let leap = (stepping && w.hop > 0.0 && !w.eased).then_some(if w.dur == LEDGE_MS { "drop" } else { "jump_forward" });
        // (the clip, how it plays, from its start)
        let next = if now < w.busy_until {
            None
        } else if swimming {
            Some((if w.depth < 0 { "swim_under" } else { "swim" }, Play::Loop(1.0), false))
        } else if let Some(clip) = leap {
            Some((clip, Play::Once(self.clip_length(clip) / (w.dur / 1000.0) as f32), w.anim_move != w.t0))
        } else if stepping || w.free_moving {
            // a run's pace (a step begun running, or moving freely with it held)
            let run = if w.free_moving { running } else { w.dur == RUN_MS };
            Some((if run { "run" } else { "walk" }, Play::Along(STRIDES), false))
        } else if playing == "jump_forward" || playing == "drop" {
            Some((if playing == "drop" { "land_hard" } else { "land" }, Play::Once(1.0), true))
        } else if !w.anim.playing().play.looping() && !w.anim.done() {
            // a landing, or a clip played once, plays on to its end
            None
        } else {
            Some(("idle", Play::Loop(1.0), false))
        };
        let next = next.map(|(clip, play, again)| (clip, play, again, self.clip_length(clip)));
        let w = self.walker.as_mut().unwrap();
        if let Some((clip, play, again, length)) = next {
            if again {
                w.anim.start(clip, play, length);
            } else {
                w.anim.play(clip, play, length);
            }
        }
        if leap.is_some() {
            w.anim_move = w.t0;
        }
        crate::platform::set_hook("clip", w.anim.clip());
    }

    /// The walker plays `clip` once (picking something up, a kick, a throw), held still till
    /// it's over: the arrows and A wait, as they do for a dialog. Not while it moves or swims,
    /// nor a clip it doesn't know. Whether it does.
    pub fn act(&mut self, clip: &str) -> bool {
        let (now, length, swimming) = (self.now, self.clip_length(clip), self.swimming());
        let Some(w) = self.walker.as_mut().filter(|w| length > 0.0 && !swimming && !w.stepping(now) && !w.free_moving) else { return false };
        w.anim.start(clip, Play::Once(1.0), length);
        w.busy_until = now + length as f64 * 1000.0;
        crate::platform::set_hook("clip", clip);
        true
    }

    /// Whether the walker is held still by a clip it plays once (`act`).
    pub(super) fn walker_busy(&self, now: f64) -> bool {
        self.walker.as_ref().is_some_and(|w| now < w.busy_until)
    }

    /// Moving freely `v`'s way (the arrows combined; nothing: still) at `speed` cells a second
    /// for `dt` seconds: along x, then z, each as far as the cells allow, so it slides along
    /// what blocks; its cell and facing follow. Whether it moved (then no step is taken this
    /// frame). Not while a step is under way, routed by a script, or upstairs (the floors
    /// keep the grid).
    fn move_freely(&mut self, v: Vec3, speed: f32, dt: f32, now: f64) -> bool {
        let Some(w) = self.walker.as_ref() else { return false };
        // (in the water: the grid's steps, swimming's rules)
        if w.stepping(now) || !w.route.is_empty() || w.upstairs.is_some() || v.length_squared() < 1e-6 || self.swimming() {
            if let Some(w) = self.walker.as_mut() {
                w.free_moving = false;
            }
            return false;
        }
        let dir = v.normalize();
        let from = w.pos(now);
        let mut p = from;
        // the floor it's on, the next cell's once it's in it
        let mut floor = w.floor;
        for axis in [Vec3::X, Vec3::Z] {
            let d = dir.dot(axis);
            if d.abs() < 1e-6 {
                continue;
            }
            let q = p + axis * d * speed * dt;
            // its edge that way, clear of what blocks
            let edge = q + axis * d.signum() * FREE_CLEARANCE;
            let here = (p.x.floor() as i32, p.z.floor() as i32);
            let there = (edge.x.floor() as i32, edge.z.floor() as i32);
            if there == here {
                p = q;
            } else if let Some(f) = self.free_cell(here, floor, there) {
                p = q;
                if (q.x.floor() as i32, q.z.floor() as i32) == there {
                    floor = f;
                }
            }
        }
        let moved = (p - from).length_squared() > 1e-10;
        let cell = (p.x.floor() as i32, p.z.floor() as i32);
        p.y = self.map.ground_y(p.x, p.z, floor, self.level_height);
        let w = self.walker.as_mut().unwrap();
        // facing its way (degrees clockwise from south, as facing_of has it)
        w.facing = (-dir.x).atan2(dir.z).to_degrees().rem_euclid(360.0);
        if moved {
            (w.from, w.to, w.t0, w.hop) = (p, p, now - w.dur, 0.0);
            w.cell = cell;
            w.floor = floor;
        }
        w.free_moving = moved;
        moved
    }

    /// The floor a character moving freely on floor `floor` of one cell goes onto in the next,
    /// if it may: as a step may (`WorldMap::step_on`: nothing blocking, no wall between, the
    /// ground joining), and on the next cell's top nobody standing there, no stairs or
    /// blocking prop of a building's ground floor there.
    fn free_cell(&self, here: (i32, i32), floor: Level, there: (i32, i32)) -> Option<Level> {
        let blocked = self.blocked.as_ref()?;
        let f = self.map.step_on(blocked, here, floor, there)?;
        if self.map.level_at(there.0, there.1) != Some(f) {
            // a floor dug under the top: nobody and nothing built down there
            return Some(f);
        }
        let in_the_way = self.actor_at(there).is_some()
            || self.map.buildings.iter().position(|b| b.covers(there)).is_some_and(|bi| {
                let b = &self.map.buildings[bi];
                self.stairs_or_blocking(bi, 0, (there.0 - b.at[0], there.1 - b.at[1]))
            });
        (!in_the_way).then_some(f)
    }

    /// The cell a ledge drops to from `cell` the way `d`, when it can be jumped down: the cell
    /// next to it on this map exactly a level lower (never two), out of doors on both (not
    /// upstairs, no building on either, no ramp), nothing blocking it, nobody standing there.
    fn ledge_below(&self, cell: (i32, i32), d: (i32, i32)) -> Option<(i32, i32)> {
        if self.walker.as_ref()?.upstairs.is_some() || self.underground() {
            return None;
        }
        let next = (cell.0 + d.0, cell.1 + d.1);
        // (never down into the Abyss: it has no ground)
        let (here, there) = (self.map.ground_at(cell.0, cell.1)?, self.map.ground_at(next.0, next.1)?);
        if here as i32 != there as i32 + 1 {
            return None;
        }
        let indoors = |c: (i32, i32)| self.map.buildings.iter().any(|b| b.covers(c));
        if indoors(cell) || indoors(next) || self.map.ramp_at(cell.0, cell.1).is_some() || self.map.ramp_at(next.0, next.1).is_some() {
            return None;
        }
        let i = self.map.index(next.0, next.1)?;
        let blocked = self.blocked.as_ref().is_some_and(|b| b.get(i).copied().unwrap_or(true));
        (!blocked && self.actor_at(next).is_none()).then_some(next)
    }

    /// Where a jump from `cell` the way `dir` lands, when one can be jumped now: the player's
    /// own move (a script's route steps a cell at a time), on the ground (not upstairs), its
    /// other end free (nothing blocking there, nobody standing on it).
    fn jump_landing(&self, cell: (i32, i32), dir: Option<(i32, i32)>, routed: bool) -> Option<(i32, i32)> {
        let w = self.walker.as_ref()?;
        if routed || w.upstairs.is_some() || self.swimming() || self.underground() {
            return None;
        }
        let land = self.map.jump_from(cell, dir?)?;
        let i = self.map.index(land.0, land.1)?;
        let blocked = self.blocked.as_ref().is_some_and(|b| b.get(i).copied().unwrap_or(true));
        (!blocked && self.actor_at(land).is_none()).then_some(land)
    }

    /// How a building shows for the walker: cut above the floor they're on, the walls facing
    /// the camera there cut down; also while its upper part fades.
    pub(super) fn building_cut(&self, i: usize) -> Option<Cut> {
        if let Some(f) = self.fade.as_ref().filter(|f| f.building == i) {
            return Some(Cut { top: f.top, low: f.low });
        }
        let (_, floor) = self.walker.as_ref().and_then(|w| w.inside).filter(|(b, _)| *b == i)?;
        // while walls turn with the camera, those going and those coming back are both cut
        // down here: the fade has the rest of them
        let low = match &self.wall_fade {
            Some(w) if w.building == i && w.floor == floor => w.from.or(w.to),
            _ => self.front,
        };
        Some(Cut { top: floor, low })
    }

    /// How far inside a building the view is, 0 to 1: rising on the way in, falling on
    /// the way out.
    pub(super) fn inside_amount(&self, now: f64) -> f32 {
        match &self.fade {
            Some(f) => {
                let k = ((now - f.t0) / FADE_MS).clamp(0.0, 1.0) as f32;
                if f.entering { k } else { 1.0 - k }
            }
            None => self.walker.as_ref().and_then(|w| w.inside).map(|_| 1.0).unwrap_or(0.0),
        }
    }

    /// What's cut away of the ground over the walker under it (in a tunnel, a cavern), so its
    /// room is seen: none on the surface (once the cut has eased back out).
    pub(super) fn ceiling(&self, now: f64) -> Option<render::scene::Ceiling> {
        let w = self.walker.as_ref().filter(|w| w.cut > 0.0)?;
        let (feet, top) = w.cut_room;
        let k = w.cut;
        Some(render::scene::Ceiling { at: w.pos(now) + Vec3::Y, feet, top, radius: CUT_RADIUS, tube: CUT_TUBE, amount: k * k * (3.0 - 2.0 * k) })
    }

    /// How dark the rest of the map goes: fully while a building is designed, somewhat
    /// while the walker is inside one.
    pub(super) fn focus_dim(&self, now: f64) -> f32 {
        if self.draft.as_ref().map(|d| d.step == super::build::Step::Design).unwrap_or(false) {
            return 1.0;
        }
        INSIDE_DIM * self.inside_amount(now)
    }

    /// The moving things as the renderer's batches (the walker and the actors), and apart
    /// from them the building parts fading, as see-through as their fades say.
    pub(super) fn extra_batches(&self, now: f64) -> (Batches, Batches) {
        let moving = models::batches(&self.extra_mesh(now));
        let mut out = vec![];
        let mut faded = |mut part: Scene, alpha: f32| {
            for v in part.plain.vertices.iter_mut().chain(part.textured.values_mut().flat_map(|m| m.vertices.iter_mut())) {
                v.color[3] = alpha;
            }
            if !part.plain.indices.is_empty() {
                out.push((render::scene::WHITE.to_string(), gpu(&part.plain.vertices), part.plain.indices));
            }
            for (key, mesh) in part.textured {
                out.push((key, gpu(&mesh.vertices), mesh.indices));
            }
        };
        if let Some((f, b)) = self.fade.as_ref().and_then(|f| self.map.buildings.get(f.building).map(|b| (f, b))) {
            let k = ((now - f.t0) / FADE_MS).clamp(0.0, 1.0) as f32;
            faded(world::buildings::building_above(b, &self.content, self.level_height, f.top, f.low, &self.models), if f.entering { 1.0 - k } else { k });
        }
        if let Some((w, b)) = self.wall_fade.as_ref().and_then(|w| self.map.buildings.get(w.building).map(|b| (w, b))) {
            let k = ((now - w.t0) / FADE_MS).clamp(0.0, 1.0) as f32;
            let walls = |sides: Sides| world::buildings::walls_above_stub(b, &self.content, self.level_height, w.floor, sides, &self.models);
            // those the camera faces no more rise back; those it faces now go
            faded(walls(w.from.minus(w.to)), k);
            faded(walls(w.to.minus(w.from)), 1.0 - k);
        }
        // the roaming creatures dimmed a level or two from a diver
        for (part, alpha) in self.creature_faded() {
            faded(part, alpha);
        }
        // the build tools' ghost: see-through, casting no shadow
        for (key, m) in self.ghost_batches() {
            out.push((key, gpu(&m.vertices), m.indices));
        }
        (moving, out)
    }

    /// The things that move: the walker, the actors drawn as props, and the roaming creatures
    /// that have a model.
    pub(super) fn extra_mesh(&self, now: f64) -> Scene {
        let mut out = self.actor_scene(now);
        self.creature_scene(&mut out);
        out.append(&self.timeline_scene(now), glam::Mat4::IDENTITY);
        // (a rigged model's still parts: its skinned ones are posed apart, `walker_animated`)
        let Some((pos, facing, prop)) = self.walker_drawn(now) else { return out };
        out.append(&prop_scene(prop, &self.models), placement(pos, facing, 1.0));
        out
    }

    /// Where the walker is drawn, which way it faces, and its prop: up in the air through a
    /// jump; swimming at the surface, up and down with the sea's waves drawn there; a stand-in
    /// (no rigged model: no clips to show) bobbing a little while it walks (by the time, moving
    /// freely), where a rigged one's clips carry it.
    fn walker_drawn(&self, now: f64) -> Option<(Vec3, f32, &content::Prop)> {
        let w = self.walker.as_ref()?;
        let prop = self.content.props.get(self.character())?;
        let t = ((now - w.t0) / w.dur).clamp(0.0, 1.0) as f32;
        let mut pos = w.pos(now);
        if w.depth == 0 && self.swimming() {
            pos.y += self.bob(pos, now);
        }
        let rigged = self.models.get(self.character()).is_some_and(|m| m.rig.is_some());
        if rigged {
            // (its clips bob it)
        } else if w.free_moving {
            pos.y += (((now / STEP_MS) as f32) * std::f32::consts::PI).sin().abs() * 0.05;
        } else if t < 1.0 && w.hop == 0.0 && !w.eased {
            pos.y += (t * std::f32::consts::PI).sin() * 0.06;
        }
        Some((pos, w.facing, prop))
    }

    /// The walker's skinned parts in their pose this frame, when its prop's model has a rig
    /// (its still parts go with the other moving things, `extra_mesh`). Always moving: the top
    /// bar's Animate stills the props, not the walker.
    pub(super) fn walker_animated(&self, now: f64) -> Option<Animated> {
        let (pos, facing, _) = self.walker_drawn(now)?;
        let m = self.models.get(self.character())?;
        let rig = m.rig.as_ref()?;
        let joints = self.walker.as_ref()?.anim.pose(rig, &m.animations);
        Some(Animated { key: self.character().to_string(), model: placement(pos, facing, 1.0), joints })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::jumps::tests::editor;
    use super::*;

    /// A frame of walking at `now` (milliseconds; the frames' times tell the pace) with the
    /// arrows in `keys` held (pressed on the first frame they're in).
    fn frame(ed: &mut MapEditor, ctx: &egui::Context, keys: &[egui::Key], down: &mut Vec<egui::Key>, now: f64) {
        frame_running(ed, ctx, keys, false, down, now);
    }

    /// `frame`, running (Shift) held too when `running`.
    fn frame_running(ed: &mut MapEditor, ctx: &egui::Context, keys: &[egui::Key], running: bool, down: &mut Vec<egui::Key>, now: f64) {
        let modifiers = if running { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
        let event = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        // (held modifiers come as a change of them, as the window sends them)
        let mut events = vec![egui::Event::ModifiersChanged(modifiers)];
        for k in down.iter().filter(|k| !keys.contains(k)) {
            events.push(event(*k, false));
        }
        for k in keys.iter().filter(|k| !down.contains(k)) {
            events.push(event(*k, true));
        }
        *down = keys.to_vec();
        let mut out = ctx.run_ui(egui::RawInput { events, time: Some(now / 1000.0), ..Default::default() }, |ui| ed.walk(ui.ctx(), now));
        out.textures_delta.clear();
    }

    /// Frames at 60 a second for `ms` after `now` with `keys` held (running too when
    /// `running`): the walker's clips in the order they played, each once.
    fn clips_for(ed: &mut MapEditor, ctx: &egui::Context, keys: &[egui::Key], running: bool, down: &mut Vec<egui::Key>, now: &mut f64, ms: f64) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let end = *now + ms;
        while *now < end {
            *now += 1000.0 / 60.0;
            frame_running(ed, ctx, keys, running, down, *now);
            let clip = ed.walker.as_ref().unwrap().anim.clip().to_string();
            if out.last() != Some(&clip) {
                out.push(clip);
            }
        }
        out
    }

    /// The editor's walker as a rigged character: the hero's record, its model the arm of
    /// `world::anim`'s tests (two joints) with every clip of `CLIPS`, each holding the elbow at
    /// an angle of its own (a tenth of a radian more each, down the list) for as long as
    /// `CLIPS` says.
    fn rigged(mut ed: MapEditor) -> MapEditor {
        use world::anim::{Animation, Channel, Node, Path, Rig};
        let mut c = (*ed.content).clone();
        c.props.put(content::Prop { id: CHARACTER.into(), name: "Hero".into(), category: "character".into(), footprint: [1, 1], ..Default::default() }, content::Space::Content);
        ed.content = Arc::new(c);
        let node = |parent, up: f32| Node { parent, translation: Vec3::Y * up, rotation: glam::Quat::IDENTITY, scale: Vec3::ONE };
        let rig = Rig { nodes: vec![node(None, 0.0), node(Some(0), 1.0)], joints: vec![(0, glam::Mat4::IDENTITY), (1, glam::Mat4::from_translation(-Vec3::Y))], order: vec![0, 1] };
        let animations = CLIPS
            .iter()
            .enumerate()
            .map(|(i, &(name, length))| {
                let turn = glam::Quat::from_rotation_z(0.1 * (i + 1) as f32).to_array();
                Animation { name: name.into(), duration: length, channels: vec![Channel { node: 1, path: Path::Rotation, times: vec![0.0], values: vec![turn], step: false }] }
            })
            .collect();
        ed.models.insert(CHARACTER.into(), world::gltf_in::Model { rig: Some(rig), animations, ..Default::default() });
        ed
    }

    /// A shore (grass at 0, x 0 to 2) and a sea east of it: floors at -1 (x 3), -2 (x 4 and 5),
    /// then the Abyss (x 6). The walker on the shore at (2, 1).
    fn seaside() -> MapEditor {
        let mut ed = editor();
        let mut c = (*ed.content).clone();
        c.terrains.put(content::Terrain { id: "sea".into(), name: "Sea".into(), walk: "water".into(), ..Default::default() }, content::Space::Content);
        ed.content = Arc::new(c);
        let mut map = world::WorldMap::new("bay", "Bay", 8, 3, "grass");
        let sea = map.terrain_index("sea");
        for z in 0..3 {
            for (x, floor) in [(3, -1), (4, -2), (5, -2), (6, content::ABYSS)] {
                let i = map.index(x, z).unwrap();
                (map.terrain[i], map.level[i]) = (sea, floor);
            }
        }
        ed.map = map;
        ed.blocked = None;
        ed.walk_to(2, 1);
        ed
    }

    /// Presses a key for a frame at `now`, lets go a little later (a step or a dive done by
    /// then): where the walker is, how deep, how high it's drawn.
    fn press(ed: &mut MapEditor, ctx: &egui::Context, key: egui::Key, now: f64) -> ((i32, i32), Level, f32) {
        let mut down = vec![];
        frame(ed, ctx, &[key], &mut down, now);
        frame(ed, ctx, &[], &mut down, now + 200.0);
        frame(ed, ctx, &[], &mut down, now + 400.0);
        let w = ed.walker.as_ref().unwrap();
        (w.cell, w.depth, w.pos(now + 400.0).y)
    }

    /// With a diver in the party: onto the water from the shore, R (E) down a level at a time
    /// to the floor, the floor walling the way under water, the Abyss never entered, L (Q) up
    /// a level at a time to the surface, and out onto the shore. Without one: no swimming.
    #[test]
    fn a_diver_swims_out_dives_to_the_floor_rises_to_the_surface_and_comes_ashore() {
        let mut ed = seaside();
        let ctx = egui::Context::default();
        let h = ed.level_height;
        let (r, l) = (egui::Key::E, egui::Key::Q);
        let mut now = 1000.0;
        let mut go = |ed: &mut MapEditor, key| {
            now += 1000.0;
            press(ed, &ctx, key, now)
        };
        // on land the buttons do nothing; without a diver the water stops the walker
        assert_eq!(go(&mut ed, r), ((2, 1), 0, 0.0));
        assert_eq!(go(&mut ed, egui::Key::ArrowRight).0, (2, 1), "no ally can dive: no swimming");
        ed.can_dive = true;
        assert_eq!(go(&mut ed, egui::Key::ArrowRight), ((3, 1), 0, 0.0), "out onto the water, at the surface");
        assert!(ed.swimming() && ed.depth() == 0);
        assert_eq!(go(&mut ed, r), ((3, 1), -1, -h), "down a level");
        assert_eq!(crate::platform::hook("depth").as_deref(), Some("-1"));
        assert_eq!(ed.depth_label().as_deref(), Some("Depth 1"), "the HUD says how deep");
        // it sinks softly: slow at first, fast through the middle, slow at the end (the camera
        // follows the same line)
        let w = ed.walker.as_ref().unwrap();
        let y = |k: f64| w.pos(w.t0 + DIVE_MS * k).y;
        assert!(y(0.0) == 0.0 && y(0.25) > -0.25 * h && (y(0.5) + 0.5 * h).abs() < 1e-4 && y(0.75) < -0.75 * h && y(1.0) == -h, "{} {} {}", y(0.25), y(0.5), y(0.75));
        assert_eq!(w.along(w.t0 + DIVE_MS * 0.25), w.pos(w.t0 + DIVE_MS * 0.25), "no arc");
        assert_eq!(go(&mut ed, r).1, -1, "the floor is at -1 here");
        assert_eq!(crate::platform::hook("dive").as_deref(), Some("floor"));
        assert_eq!(go(&mut ed, egui::Key::ArrowLeft).0, (3, 1), "no stepping ashore under water");
        assert_eq!(go(&mut ed, egui::Key::ArrowRight), ((4, 1), -1, -h), "on over deeper water");
        assert_eq!(go(&mut ed, r), ((4, 1), -2, -2.0 * h));
        assert_eq!(go(&mut ed, egui::Key::ArrowLeft).0, (4, 1), "the floor at -1 walls the way at -2");
        assert_eq!(go(&mut ed, egui::Key::ArrowRight).0, (5, 1), "as deep: on");
        assert_eq!(go(&mut ed, egui::Key::ArrowRight).0, (5, 1), "never into the Abyss");
        // up a level at a time, to the surface and no higher
        assert_eq!(go(&mut ed, l), ((5, 1), -1, -h));
        assert_eq!(go(&mut ed, l), ((5, 1), 0, 0.0), "the surface");
        assert_eq!(ed.depth_label().as_deref(), Some("At the surface"));
        assert_eq!(go(&mut ed, l).1, 0);
        assert_eq!(crate::platform::hook("dive").as_deref(), Some("surface"));
        assert_eq!(go(&mut ed, egui::Key::ArrowRight).0, (5, 1), "the Abyss, from the surface too");
        // back ashore along the surface; a diver lost on the way still gets out
        go(&mut ed, egui::Key::ArrowLeft);
        ed.can_dive = false;
        assert_eq!(go(&mut ed, r), ((4, 1), 0, 0.0), "no ally can dive: no dive");
        assert_eq!(crate::platform::hook("dive").as_deref(), Some("nodiver"));
        assert_eq!(go(&mut ed, egui::Key::ArrowLeft), ((3, 1), 0, 0.0));
        assert_eq!(go(&mut ed, egui::Key::ArrowLeft), ((2, 1), 0, 0.0), "ashore");
        assert!(!ed.swimming() && ed.depth_label().is_none(), "on land: nothing beside the map's name");
    }

    /// On a lake raised on a plateau of grass at 3 (x 3 to 5; its sides' floors at 3, its
    /// middle at x 4 dug to 1): the diver floats on its surface, three levels up (not at 0, in
    /// the ground under it), dives to its floor and comes back up to it and ashore.
    #[test]
    fn a_diver_floats_on_a_raised_lake_s_surface() {
        let mut ed = seaside();
        let mut map = world::WorldMap::new("lake", "Lake", 8, 3, "grass");
        map.level.fill(3);
        let sea = map.terrain_index("sea");
        for z in 0..3 {
            for (x, floor) in [(3, 3), (4, 1), (5, 3)] {
                let i = map.index(x, z).unwrap();
                (map.terrain[i], map.level[i]) = (sea, floor);
            }
        }
        ed.map = map;
        ed.blocked = None;
        ed.walk_to(2, 1);
        ed.can_dive = true;
        let ctx = egui::Context::default();
        let h = ed.level_height;
        let (r, l) = (egui::Key::E, egui::Key::Q);
        let mut now = 1000.0;
        let mut go = |ed: &mut MapEditor, key| {
            now += 1000.0;
            press(ed, &ctx, key, now)
        };
        assert_eq!(go(&mut ed, egui::Key::ArrowRight), ((3, 1), 0, 3.0 * h), "onto its surface, three levels up");
        assert_eq!(go(&mut ed, egui::Key::ArrowRight), ((4, 1), 0, 3.0 * h));
        assert_eq!(ed.depth_label().as_deref(), Some("At the surface"));
        assert_eq!(go(&mut ed, r), ((4, 1), -1, 2.0 * h), "a level under it");
        assert_eq!(go(&mut ed, r), ((4, 1), -2, h), "down to its floor");
        assert_eq!(go(&mut ed, r).1, -2, "its floor at 1");
        assert_eq!(go(&mut ed, l), ((4, 1), -1, 2.0 * h));
        assert_eq!(go(&mut ed, l), ((4, 1), 0, 3.0 * h), "back at its surface");
        assert_eq!(go(&mut ed, egui::Key::ArrowLeft), ((3, 1), 0, 3.0 * h));
        assert_eq!(go(&mut ed, egui::Key::ArrowLeft), ((2, 1), 0, 3.0 * h), "ashore on the plateau");
    }

    /// Swimming at the surface of the sea, out where its waves move the water drawn, the
    /// walker bobs with them: up and down WATER_AMP over a wave's period (2.63 s), as the shader
    /// moves the surface there (`render::shore::SeaField::surface_wave`); still by the shore
    /// (no room there), under water, and on land.
    #[test]
    fn a_swimmer_bobs_with_the_sea_s_waves() {
        let mut ed = seaside();
        let mut map = world::WorldMap::new("bay", "Bay", 24, 12, "grass");
        let sea = map.terrain_index("sea");
        for z in 0..12 {
            for x in 4..24 {
                let i = map.index(x, z).unwrap();
                (map.terrain[i], map.level[i]) = (sea, -3);
            }
        }
        ed.map = map;
        ed.blocked = None;
        ed.can_dive = true;
        ed.walk_to(12, 6);
        // (the camera close: the waves drawn fade from WAVE_NEAR cells from the eye)
        ed.cam.distance = 12.0;
        let ctx = egui::Context::default();
        let mut down = vec![];
        frame(&mut ed, &ctx, &[], &mut down, 1000.0);
        assert!(ed.sea_field.is_some(), "the water worked out once swimming at the surface");
        let at = ed.walker.as_ref().unwrap().pos(1000.0);
        assert_eq!(at.y, 0.0, "it swims at the sea's surface");
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for k in 0..160 {
            let y = ed.bob(at, 1000.0 + k as f64 * 1000.0 / 60.0);
            (low, high) = (low.min(y), high.max(y));
        }
        // (WATER_AMP in the calm swell: less with the wind out to sea, more with it to the land)
        let amp = render::shore::WATER_AMP;
        assert!(high > amp * 0.5 && low < -amp * 0.5 && high < amp * 2.0 && low > -amp * 2.0 && (high + low).abs() < 0.01, "up and down with the waves: {low} to {high}");
        // at the water's line the surface doesn't move: nor does a swimmer there
        assert_eq!(ed.bob(Vec3::new(4.0, 0.0, 6.5), 1500.0), 0.0, "still at the shore");
        // the surface drawn flat (`waves:0` to `waves:3`): no bob either
        let crest = (0..160).map(|k| 1000.0 + k as f64 * 1000.0 / 60.0).max_by(|a, b| ed.bob(at, *a).total_cmp(&ed.bob(at, *b))).unwrap();
        assert!(ed.bob(at, crest) > 0.0);
        for waves in 0..4 {
            ed.waves = waves;
            assert_eq!(ed.bob(at, crest), 0.0, "waves:{waves}: flat, still");
        }
        ed.waves = 4;
        // under water (a level down) and back: no bob there, as drawn
        let mut now = 2000.0;
        let mut go = |ed: &mut MapEditor, key| {
            now += 1000.0;
            press(ed, &ctx, key, now)
        };
        assert_eq!(go(&mut ed, egui::Key::E).1, -1);
        let w = ed.walker.as_ref().unwrap();
        assert!(!(w.depth == 0 && ed.swimming()), "a diver isn't at the surface");
        // on land: nothing to bob on
        let mut dry = ed.map.clone();
        dry.level.fill(0);
        dry.terrain.fill(0);
        ed.map = dry;
        ed.sea_field = Some(SeaCache::of(&ed.map, &ed.content));
        assert_eq!(ed.bob(at, 1500.0), 0.0, "no sea, no bob");
    }

    /// A stand-in character that moves freely: with the arrow held it goes on, off the grid,
    /// facing its way; a cliff (the ditch a level down) stops it short of the edge, and held
    /// toward it and along it, it slides along; the grid's steps are no longer taken.
    #[test]
    fn a_character_moving_freely_walks_off_the_grid_and_slides_along_what_blocks() {
        let mut ed = editor();
        let mut c = (*ed.content).clone();
        c.props.put(content::Prop { id: CHARACTER.into(), name: "Stand-in".into(), category: "character".into(), free_move: true, ..Default::default() }, content::Space::Content);
        ed.content = Arc::new(c);
        let ctx = egui::Context::default();
        let mut down = vec![];
        ed.walk_to(2, 3);
        let at = |ed: &MapEditor, now: f64| ed.walker.as_ref().unwrap().pos(now);
        frame(&mut ed, &ctx, &[], &mut down, 1000.0);
        // the arrow held a few frames: on its way, between the cells' middles
        let mut now = 1000.0;
        for _ in 0..6 {
            now += 1000.0 / 60.0;
            frame(&mut ed, &ctx, &[egui::Key::ArrowRight], &mut down, now);
        }
        let p = at(&ed, now);
        let w = ed.walker.as_ref().unwrap();
        assert!(p.x > 2.6 && p.x < 3.4 && (p.z - 3.5).abs() < 1e-3, "{p}: on its way east, {} a second", FREE_SPEED);
        assert!((p.x - p.x.floor() - 0.5).abs() > 0.02, "{p}: off the grid");
        assert_eq!((w.cell, w.facing, w.free_moving), ((p.x.floor() as i32, 3), 270.0, true));
        assert_eq!(crate::platform::hook("freemove").as_deref(), Some("moving"));
        // on to the ditch (x 5, a level down): stopped short of its edge, never over it
        for _ in 0..90 {
            now += 1000.0 / 60.0;
            frame(&mut ed, &ctx, &[egui::Key::ArrowRight], &mut down, now);
        }
        let p = at(&ed, now);
        assert!(p.x > 4.6 && p.x < 4.75 && ed.walker.as_ref().unwrap().cell == (4, 3), "{p}: short of the ditch by its clearance");
        // held toward it and along it: sliding along the edge
        for _ in 0..30 {
            now += 1000.0 / 60.0;
            frame(&mut ed, &ctx, &[egui::Key::ArrowRight, egui::Key::ArrowDown], &mut down, now);
        }
        let q = at(&ed, now);
        assert!(q.x >= p.x - 1e-3 && q.x < 4.75 && q.z > p.z + 1.0, "{p} -> {q}: along the ditch, no nearer its edge than its clearance");
        // let go: still, standing where it was
        frame(&mut ed, &ctx, &[], &mut down, now + 100.0);
        assert!(!ed.walker.as_ref().unwrap().free_moving && (at(&ed, now + 200.0) - q).length() < 1e-4);
        assert_eq!(crate::platform::hook("freemove").as_deref(), Some("free"));
    }

    /// A mountain (level 6, x 2 to 11, z 2 to 7) on ground at 0, dug along z 4: a tunnel on 2
    /// from x 3 to 7, a ramp dug at its east end (x 7) down to a tunnel on 1 from x 8 to 11,
    /// and a ramp dug in the mouth (x 11) down to the ground outside on 0. Off the lower tunnel
    /// a side tunnel a level higher (9, 5) and a crawl hole a level high (10, 5); the Abyss at
    /// (12, 5).
    fn dug() -> MapEditor {
        let mut ed = editor();
        let mut map = world::WorldMap::new("dug", "Dug", 14, 10, "grass");
        for z in 2..8 {
            for x in 2..12 {
                map.level[z * 14 + x] = 6;
            }
        }
        map.level[5 * 14 + 12] = content::ABYSS;
        let v = |x: i32, z: i32, from: Level, to: Level| content::Void { at: [x, z], from, to };
        map.voids = (3..8).map(|x| v(x, 4, 2, 4)).chain([v(8, 4, 1, 4)]).chain((9..12).map(|x| v(x, 4, 1, 3))).collect();
        map.voids.extend([v(9, 5, 2, 4), v(10, 5, 1, 2)]);
        map.normalize_voids();
        map.ramps = vec![
            content::Ramp { at: [7, 4], up: "w".into(), rough: 0.0, floor: Some(2), ..Default::default() },
            content::Ramp { at: [11, 4], up: "w".into(), rough: 0.0, floor: Some(1), ..Default::default() },
        ];
        ed.map = map;
        ed.blocked = None;
        ed
    }

    /// From the ground outside a mountain: up the ramp in its mouth into a tunnel, along it,
    /// up the ramp dug in it to the tunnel a level higher, to its end; then all the way back
    /// out. Never onto the mountain's top over the tunnel, never off a ramp's side, never up
    /// or down a level where there's no ramp, never into a crawl hole; drawn on the floor it
    /// walks, not on the top over it.
    #[test]
    fn a_walker_goes_through_tunnels_and_up_and_down_their_ramps_under_the_mountain() {
        use egui::Key::{ArrowDown as S, ArrowLeft as W, ArrowRight as E, ArrowUp as N};
        let mut ed = dug();
        let ctx = egui::Context::default();
        let h = ed.level_height;
        let mut now = 1000.0;
        let mut go = |ed: &mut MapEditor, key| {
            now += 1000.0;
            let (cell, _, y) = press(ed, &ctx, key, now);
            (cell, ed.walker.as_ref().unwrap().floor, y)
        };
        ed.walk_to(12, 4);
        assert!(!ed.underground());
        let (cell, floor, y) = go(&mut ed, W);
        assert_eq!((cell, floor), ((11, 4), 1), "up the ramp in the mouth, onto the tunnel's floor");
        assert!(y > 0.2 * h && y < 0.8 * h, "{y}: halfway up the ramp");
        assert!(ed.underground());
        assert_eq!(crate::platform::hook("underfloor").as_deref(), Some("1"));
        assert_eq!(go(&mut ed, W), ((10, 4), 1, h), "in the tunnel, on its floor, not on the mountain's top");
        assert_eq!(go(&mut ed, N).0, (10, 4), "the mountain over the tunnel: rock, no step onto its top");
        assert_eq!(go(&mut ed, S).0, (10, 4), "a crawl hole: no room to walk");
        assert_eq!(go(&mut ed, W), ((9, 4), 1, h));
        assert_eq!(go(&mut ed, S).0, (9, 4), "a side tunnel a level higher: a wall, no step");
        assert_eq!(go(&mut ed, W), ((8, 4), 1, h));
        let (cell, floor, y) = go(&mut ed, W);
        assert_eq!((cell, floor), ((7, 4), 2), "up the ramp dug in the tunnel");
        assert!(y > 1.2 * h && y < 1.8 * h, "{y}: halfway up");
        assert_eq!(go(&mut ed, N).0, (7, 4), "never off a ramp's side");
        assert_eq!(go(&mut ed, W), ((6, 4), 2, 2.0 * h), "the upper tunnel");
        for x in (3..6).rev() {
            assert_eq!(go(&mut ed, W), ((x, 4), 2, 2.0 * h));
        }
        assert_eq!(go(&mut ed, W).0, (3, 4), "the tunnel's end: rock");
        // all the way back out, down both ramps
        let floors: Vec<Level> = (4..13).map(|_| go(&mut ed, E).1).collect();
        assert_eq!(floors, [2, 2, 2, 2, 1, 1, 1, 1, 0]);
        assert_eq!(ed.walker.as_ref().unwrap().cell, (12, 4));
        assert!(!ed.underground() && crate::platform::hook("underfloor").as_deref() == Some(""), "out under the sky");
        assert_eq!(go(&mut ed, S).0, (12, 4), "never into the Abyss");
    }

    /// On the mountain's top: over the tunnel dug under it, on its top all the way, never down
    /// into the tunnel. Someone standing on that top stops a walker there, not one in the
    /// tunnel under it.
    #[test]
    fn a_walker_on_a_mountain_walks_over_the_tunnel_under_it_and_someone_up_there_blocks_only_the_top() {
        use egui::Key::{ArrowDown as S, ArrowLeft as W};
        let mut ed = dug();
        let ctx = egui::Context::default();
        let h = ed.level_height;
        let mut now = 1000.0;
        let mut go = |ed: &mut MapEditor, key| {
            now += 1000.0;
            let (cell, _, y) = press(ed, &ctx, key, now);
            (cell, ed.walker.as_ref().unwrap().floor, y)
        };
        ed.walk_to(5, 3);
        assert_eq!(go(&mut ed, S), ((5, 4), 6, 6.0 * h), "over the tunnel, on the top");
        assert!(!ed.underground());
        assert_eq!(go(&mut ed, S), ((5, 5), 6, 6.0 * h));
        // someone on the top over the lower tunnel at (9, 4)
        ed.map.actors.push(content::Actor { id: "hiker".into(), at: [9, 4], level: 6, ..Default::default() });
        ed.rebuild_actors();
        ed.walk_to(9, 3);
        assert_eq!(go(&mut ed, S).0, (9, 3), "on the top: they're in the way");
        ed.walk_to(12, 4);
        go(&mut ed, W);
        go(&mut ed, W);
        assert_eq!(go(&mut ed, W), ((9, 4), 1, h), "in the tunnel under them: nobody in the way");
    }

    /// Nothing is cut on the surface; into the tunnel, the ground over the walker is cut away
    /// (its room's ceiling and floor where they are), easing in over a fade; back out, easing
    /// out to nothing.
    #[test]
    fn the_ground_over_a_walker_under_it_is_cut_away_and_comes_back_out_of_doors() {
        let mut ed = dug();
        let ctx = egui::Context::default();
        let h = ed.level_height;
        let mut down = vec![];
        let mut now = 1000.0;
        // a key tapped (none: nothing), then frames at 60 a second for `ms`: the time it's then
        let mut run = |ed: &mut MapEditor, keys: &[egui::Key], ms: f64| {
            let end = now + ms;
            frame(ed, &ctx, keys, &mut down, now);
            while now < end {
                now += 1000.0 / 60.0;
                frame(ed, &ctx, &[], &mut down, now);
            }
            now
        };
        ed.walk_to(12, 4);
        let t = run(&mut ed, &[], 100.0);
        assert!(ed.ceiling(t).is_none(), "on the surface: nothing cut");
        // up the mouth's ramp, under the mountain: cut, easing in
        let t = run(&mut ed, &[egui::Key::ArrowLeft], FADE_MS * 0.5);
        let c = ed.ceiling(t).expect("under the mountain: cut");
        assert!(c.amount > 0.1 && c.amount < 0.9, "{}: halfway in", c.amount);
        assert_eq!(c.top, 3.0 * h, "the lower tunnel's ceiling");
        run(&mut ed, &[], FADE_MS);
        let t = run(&mut ed, &[egui::Key::ArrowLeft], 400.0);
        let c = ed.ceiling(t).unwrap();
        assert_eq!((c.amount, c.feet, c.top), (1.0, h, 3.0 * h), "all cut, its feet on the tunnel's floor");
        assert!((c.at - ed.walker.as_ref().unwrap().pos(t) - Vec3::Y).length() < 1e-4, "seen at its chest");
        assert_eq!(crate::platform::hook("ceilingcut").as_deref(), Some("1.00"));
        // back out under the sky: the cut eases out, the room as it was, then nothing
        run(&mut ed, &[egui::Key::ArrowRight], 400.0);
        let t = run(&mut ed, &[egui::Key::ArrowRight], FADE_MS * 0.5);
        assert_eq!(ed.walker.as_ref().unwrap().cell, (12, 4));
        assert!(ed.ceiling(t).is_some_and(|c| c.amount > 0.1 && c.amount < 0.9 && c.top == 3.0 * h), "easing out");
        let t = run(&mut ed, &[], FADE_MS);
        assert!(ed.ceiling(t).is_none() && crate::platform::hook("ceilingcut").as_deref() == Some("0.00"), "out of doors: nothing cut");
    }

    /// A stand-in character that moves freely goes up the ramp in the mouth into the tunnel,
    /// slides along its wall (the mountain over it is no ground to step onto), and up the ramp
    /// dug in it to the upper tunnel's end, drawn on the floor it's on all the way.
    #[test]
    fn a_character_moving_freely_goes_through_tunnels_and_ramps_and_stays_inside_them() {
        let mut ed = dug();
        let mut c = (*ed.content).clone();
        c.props.put(content::Prop { id: CHARACTER.into(), name: "Stand-in".into(), category: "character".into(), free_move: true, ..Default::default() }, content::Space::Content);
        ed.content = Arc::new(c);
        let h = ed.level_height;
        let ctx = egui::Context::default();
        let mut down = vec![];
        ed.walk_to(12, 4);
        let mut now = 1000.0;
        frame(&mut ed, &ctx, &[], &mut down, now);
        let at = |ed: &MapEditor, now: f64| ed.walker.as_ref().unwrap().pos(now);
        let mut hold = |ed: &mut MapEditor, keys: &[egui::Key], frames: usize, until: &dyn Fn(Vec3) -> bool| {
            for _ in 0..frames {
                now += 1000.0 / 60.0;
                frame(ed, &ctx, keys, &mut down, now);
                if until(at(ed, now)) {
                    break;
                }
            }
            (at(ed, now), ed.walker.as_ref().unwrap().floor)
        };
        let (p, floor) = hold(&mut ed, &[egui::Key::ArrowLeft], 300, &|p| p.x < 9.5);
        assert!(p.x < 9.5 && floor == 1 && (p.y - h).abs() < 1e-4, "{p} on {floor}: in the lower tunnel, on its floor");
        let (q, floor) = hold(&mut ed, &[egui::Key::ArrowUp], 30, &|_| false);
        assert!(q.z > 4.25 && (q.x - p.x).abs() < 1e-3 && floor == 1, "{q} on {floor}: the tunnel's wall stops it");
        let (r, floor) = hold(&mut ed, &[egui::Key::ArrowLeft], 300, &|_| false);
        assert!(r.x > 3.2 && r.x < 3.35 && floor == 2 && (r.y - 2.0 * h).abs() < 1e-4, "{r} on {floor}: at the upper tunnel's end, on its floor");
    }

    /// Standing in a building whose ground lies below the building's level (the ocean floor,
    /// say): inside, on its ground floor, not on a floor far up the levels.
    #[test]
    fn ground_below_a_building_is_its_ground_floor() {
        let mut ed = editor();
        let ctx = egui::Context::default();
        let mut down = vec![];
        for (ground, floor) in [(1, 0), (-3, 0), (0, 0)] {
            ed.map.level[8 * 12 + 2] = ground;
            ed.walk_to(2, 8);
            frame(&mut ed, &ctx, &[], &mut down, 1000.0);
            assert_eq!(ed.walker.as_ref().unwrap().inside, Some((0, floor)), "the hut's cell at level {ground}");
            ed.stop_walk();
        }
    }

    /// A rigged walker on the jump tests' field plays a clip for what it does: standing;
    /// walking, the clip going round with the distance (half a round a cell, whatever the
    /// pace); running; a jump over the ditch and its landing (none when it walks straight on);
    /// a ledge dropped down and its heavier landing. Each change fades from the clip before.
    #[test]
    fn a_walker_plays_a_clip_for_what_it_does() {
        use egui::Key::{ArrowDown as S, ArrowRight as E};
        let mut ed = rigged(editor());
        ed.make_jump((4, 3), (6, 3)).unwrap();
        let ctx = egui::Context::default();
        let mut down = vec![];
        let mut now = 1000.0;
        let playing = |ed: &MapEditor| ed.walker.as_ref().unwrap().anim.playing().clone();
        ed.walk_to(7, 3);
        assert_eq!(clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 100.0), ["idle"]);
        assert_eq!(crate::platform::hook("clip").as_deref(), Some("idle"));
        // a step south, held: walking, a quarter round half a cell on, half a round a cell on
        frame(&mut ed, &ctx, &[S], &mut down, now);
        assert_eq!((playing(&ed).clip.as_str(), playing(&ed).t), ("walk", 0.0));
        assert!(ed.walker.as_ref().unwrap().anim.fading(), "fading from the idle");
        frame(&mut ed, &ctx, &[S], &mut down, now + STEP_MS / 2.0);
        assert!((playing(&ed).t - 0.105).abs() < 1e-4, "{}", playing(&ed).t);
        frame(&mut ed, &ctx, &[S], &mut down, now + STEP_MS);
        assert!((playing(&ed).t - 0.21).abs() < 1e-4 && ed.walker.as_ref().unwrap().cell == (7, 5), "{} at {:?}", playing(&ed).t, ed.walker.as_ref().unwrap().cell);
        now += STEP_MS;
        assert_eq!(clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 400.0), ["walk", "idle"], "let go: on to the cell, then standing");
        // running held: running, then standing
        assert_eq!(clips_for(&mut ed, &ctx, &[S], true, &mut down, &mut now, 250.0), ["run"]);
        assert_eq!(clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 300.0), ["run", "idle"]);
        assert_eq!(crate::platform::hook("clip").as_deref(), Some("idle"));
        // over the ditch: the jump's clip spanning it, the landing, standing
        ed.walk_to(4, 3);
        clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 50.0);
        let mut seen = clips_for(&mut ed, &ctx, &[E], false, &mut down, &mut now, 1.0);
        assert_eq!(ed.walker.as_ref().unwrap().cell, (6, 3));
        assert_eq!(playing(&ed).play, world::anim::Play::Once(1.0), "a jump's clip as long as the jump");
        seen.extend(clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 800.0));
        seen.dedup();
        assert_eq!(seen, ["jump_forward", "land", "idle"]);
        // over and walking straight on: no landing
        ed.walk_to(4, 3);
        clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 50.0);
        assert_eq!(clips_for(&mut ed, &ctx, &[E], false, &mut down, &mut now, 700.0), ["jump_forward", "walk"]);
        // down a ledge into the ditch (facing it, its way pressed again, running): the drop,
        // the heavier landing, standing
        ed.walk_to(4, 5);
        clips_for(&mut ed, &ctx, &[E], false, &mut down, &mut now, 1.0);
        clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 50.0);
        let mut seen = clips_for(&mut ed, &ctx, &[E], true, &mut down, &mut now, 1.0);
        assert_eq!(ed.walker.as_ref().unwrap().cell, (5, 5));
        seen.extend(clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 900.0));
        seen.dedup();
        assert_eq!(seen, ["drop", "land_hard", "idle"]);
    }

    /// In the water: swimming at the surface, under it a level down (and back up), standing
    /// once ashore.
    #[test]
    fn a_walker_swims_at_the_surface_and_under_it() {
        let mut ed = rigged(seaside());
        ed.can_dive = true;
        let ctx = egui::Context::default();
        let clip = |ed: &MapEditor| ed.walker.as_ref().unwrap().anim.clip().to_string();
        let mut now = 1000.0;
        let mut go = |ed: &mut MapEditor, key| {
            now += 1000.0;
            press(ed, &ctx, key, now);
            clip(ed)
        };
        assert_eq!(go(&mut ed, egui::Key::ArrowRight), "swim", "out on the water, at the surface");
        assert_eq!(go(&mut ed, egui::Key::E), "swim_under");
        assert_eq!(go(&mut ed, egui::Key::Q), "swim", "back at the surface");
        assert_eq!(go(&mut ed, egui::Key::ArrowLeft), "idle", "ashore");
    }

    /// A clip played once (picking something up) holds the walker still till it's over: as
    /// long as its model's clip lasts, else as `CLIPS` says (the stand-in, no model, too). Not
    /// while it moves, nor a clip nobody knows.
    #[test]
    fn a_clip_played_once_holds_the_walker_still_till_it_s_over() {
        use egui::Key::ArrowDown as S;
        let mut ed = rigged(editor());
        let ctx = egui::Context::default();
        let mut down = vec![];
        let mut now = 1000.0;
        ed.walk_to(7, 3);
        clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 50.0);
        ed.now = now;
        assert!(ed.act("pickup"));
        assert!(ed.walker_busy(now) && crate::platform::hook("clip").as_deref() == Some("pickup"));
        // the arrows wait, the clip plays on
        assert_eq!(clips_for(&mut ed, &ctx, &[S], false, &mut down, &mut now, 850.0), ["pickup"]);
        assert_eq!(ed.walker.as_ref().unwrap().cell, (7, 3), "held still");
        // over: on its way (the arrow pressed again)
        clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 100.0);
        assert!(!ed.walker_busy(now));
        assert_eq!(clips_for(&mut ed, &ctx, &[S], false, &mut down, &mut now, 300.0), ["walk"]);
        assert_ne!(ed.walker.as_ref().unwrap().cell, (7, 3));
        ed.now = now;
        assert!(!ed.act("kick"), "not on its way");
        clips_for(&mut ed, &ctx, &[], false, &mut down, &mut now, 300.0);
        ed.now = now;
        assert!(!ed.act("wave"), "a clip nobody knows");
        // the stand-in, no model: held as long as `CLIPS` says
        ed.models.clear();
        assert!(ed.act("throw"));
        assert!(ed.walker_busy(now + 899.0) && !ed.walker_busy(now + 900.0));
    }

    /// The walker drawn: a rigged character's skinned parts posed by its clip where it stands
    /// (unbobbed: its clips carry it), and still moving with the top bar's Animate off; the
    /// stand-in (no model) as its shapes, bobbing a little as it steps, nothing posed. The
    /// walker is posed apart from the map's props (none rigged here): never twice.
    #[test]
    fn a_rigged_walker_is_drawn_posed_where_it_is() {
        let mut ed = rigged(editor());
        let ctx = egui::Context::default();
        let mut down = vec![];
        ed.animate = false;
        ed.walk_to(7, 3);
        frame(&mut ed, &ctx, &[], &mut down, 1000.0);
        let a = ed.walker_animated(1000.0).expect("posed");
        assert_eq!((a.key.as_str(), a.joints.len()), (CHARACTER, 2));
        assert!((a.model.transform_point3(Vec3::ZERO) - ed.cell_pos((7, 3))).length() < 1e-5, "where it stands");
        let m = &ed.models[CHARACTER];
        let idle = world::anim::pose(m.rig.as_ref().unwrap(), m.animations.iter().find(|c| c.name == "idle"), 0.0);
        assert!(a.joints.iter().zip(&idle).all(|(x, y)| x.abs_diff_eq(*y, 1e-5)), "posed by its idle, Animate off or not");
        assert!(ed.animated_draws(1000.0).is_empty(), "not among the map's props");
        // on its way: where the step has it, no bob
        frame(&mut ed, &ctx, &[egui::Key::ArrowDown], &mut down, 2000.0);
        let mid = 2000.0 + STEP_MS / 2.0;
        let y = ed.walker.as_ref().unwrap().pos(mid).y;
        assert!((ed.walker_animated(mid).unwrap().model.transform_point3(Vec3::ZERO).y - y).abs() < 1e-6);
        // the stand-in: nothing posed, a bob
        ed.models.clear();
        assert!(ed.walker_animated(mid).is_none());
        let (at, ..) = ed.walker_drawn(mid).unwrap();
        assert!((at.y - y - 0.06).abs() < 1e-4, "{} over {y}", at.y);
    }

    /// Who walks: the hero once its record is there, the stand-in without it or when the
    /// hero's model can't be read (it still has its shapes to show).
    #[test]
    fn the_hero_walks_and_the_stand_in_stands_in() {
        let mut ed = editor();
        assert_eq!(ed.character(), STAND_IN, "no hero yet");
        ed = rigged(ed);
        assert_eq!(ed.character(), CHARACTER);
        ed.model_failed.insert(CHARACTER.into());
        assert_eq!(ed.character(), STAND_IN, "its model unreadable");
    }

    /// The committed hero walking: its record and model from `content/` (as
    /// `tools/blender/make_character.py` writes them), every clip of `CLIPS` in the model by
    /// name, 1.5 cells tall (the world's character height, `settings/world.json`), and posed by
    /// its whole skeleton where it stands, a walk once it steps.
    #[test]
    fn the_committed_hero_walks_posed_by_its_own_clips() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let game = content::disk::load(&root);
        let prop = game.props.get(CHARACTER).expect("the hero's record").clone();
        assert_eq!((prop.category.as_str(), prop.footprint), ("character", [1, 1]));
        let model = prop.model.as_deref().expect("its model");
        let bytes = std::fs::read(root.join("content/assets").join(model)).unwrap();
        let m = world::gltf_in::load_model(&bytes, model).unwrap();
        for (clip, _) in CLIPS {
            assert!(m.animations.iter().any(|a| a.name == clip), "the hero has no {clip}");
        }
        let tall = m.max.y - m.min.y;
        assert!((tall - 1.5).abs() < 0.05 && m.min.y.abs() < 0.02, "{tall} tall from {}", m.min.y);
        let joints = m.rig.as_ref().expect("rigged").joints.len();
        let mut ed = editor();
        let mut c = (*ed.content).clone();
        c.props.put(prop, content::Space::Content);
        ed.content = Arc::new(c);
        ed.models.insert(CHARACTER.into(), m);
        let ctx = egui::Context::default();
        let mut down = vec![];
        ed.walk_to(7, 3);
        frame(&mut ed, &ctx, &[], &mut down, 1000.0);
        let a = ed.walker_animated(1000.0).expect("posed");
        assert_eq!((a.key.as_str(), a.joints.len()), (CHARACTER, joints));
        assert!((a.model.transform_point3(Vec3::ZERO) - ed.cell_pos((7, 3))).length() < 1e-5, "where it stands");
        assert_eq!(ed.walker.as_ref().unwrap().anim.clip(), "idle");
        let mut now = 1000.0;
        let got = clips_for(&mut ed, &ctx, &[egui::Key::ArrowDown], false, &mut down, &mut now, 400.0);
        assert!(got.contains(&"walk".to_string()), "{got:?}");
        assert!((ed.clip_length("jump_forward") - ed.models[CHARACTER].animations.iter().find(|a| a.name == "jump_forward").unwrap().duration).abs() < 1e-6, "its own lengths");
    }
}
