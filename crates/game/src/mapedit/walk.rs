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

use std::collections::VecDeque;

use content::Level;
use glam::Vec3;
use render::map::MapVertex;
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
const CHARACTER: &str = "stand_in_character";
/// Moving freely: cells a second, walking and running (the steps' pace), and how far from its
/// middle a character keeps from what blocks (so it doesn't stand half in a wall).
const FREE_SPEED: f32 = 1000.0 / STEP_MS as f32;
const FREE_RUN: f32 = 1000.0 / RUN_MS as f32;
const FREE_CLEARANCE: f32 = 0.28;
/// A building's upper floors and roof fading, in milliseconds.
const FADE_MS: f64 = 450.0;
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
    /// the move eases in and out (a dive or a rise: it sinks and comes up softly)
    eased: bool,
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
        self.cell = (self.cell.0 - by.x.round() as i32, self.cell.1 - by.z.round() as i32);
        self.inside = None;
        self.upstairs = None;
        self.route.clear();
    }
}

impl MapEditor {
    /// Where one stands on a cell: its centre, on its ground (a ramp's slope there).
    pub(super) fn cell_pos(&self, c: (i32, i32)) -> Vec3 {
        let level = self.map.level_at(c.0, c.1).unwrap_or(0);
        let (x, z) = (c.0 as f32 + 0.5, c.1 as f32 + 0.5);
        Vec3::new(x, self.map.ground_y(x, z, level, self.level_height), z)
    }

    /// Where the walker is on a cell at a depth: in water at that depth (0: the surface, above
    /// the floor), on land on its ground.
    fn walker_pos(&self, c: (i32, i32), depth: Level) -> Vec3 {
        if !self.map.water_at(&self.content, c.0, c.1) {
            return self.cell_pos(c);
        }
        Vec3::new(c.0 as f32 + 0.5, depth as f32 * self.level_height, c.1 as f32 + 0.5)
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
        self.walker = Some(Walker { cell, from: pos, to: pos, t0: 0.0, dur: STEP_MS, hop: 0.0, upstairs: None, facing, inside, route: VecDeque::new(), free_moving: false, depth: 0, eased: false });
        self.blocked = Some(self.map.blocked(&self.content));
        self.swimmable = None;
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
        let blocked = self.map.blocked(&self.content);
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
            self.blocked = Some(self.map.blocked(&self.content));
            self.swimmable = None;
        }
        let typing = ctx.egui_wants_keyboard_input();
        // a script has the floor, or the HUD has the game's buttons: the arrows do nothing
        let frozen = self.story.machine.is_some() || self.story.dialog.is_some() || self.hud_busy;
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
        let moved_freely = self.content.props.get(CHARACTER).is_some_and(|p| p.free_move) && {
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
            (Some(d), true) => self.stairs_step(w.cell, upstairs, d).map(|s| (d, s)),
            _ => None,
        };
        if let Some((d, (to_cell, to_floor, steps))) = stairs {
            // up or down a flight of stairs
            let to = match to_floor {
                Some((b, f)) => self.floor_pos(to_cell, b, f),
                None => self.cell_pos(to_cell),
            };
            let w = self.walker.as_mut().unwrap();
            w.facing = facing_of(d);
            w.go(pos, to, now, STEP_MS * steps as f64, 0.0);
            w.cell = to_cell;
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
            let w = self.walker.as_mut().unwrap();
            w.facing = facing_of(d);
            w.go(pos, to, now, JUMP_MS, JUMP_HIGH.max(over + 0.45));
            w.cell = land;
        } else if let (Some(d), true) = (dir, t >= 1.0) {
            let cell = w.cell;
            let next = (cell.0 + d.0, cell.1 + d.1);
            let facing = facing_of(d);
            if self.map.index(next.0, next.1).is_none() {
                // off the map: on into the piece next to it in the world, if there's one (not
                // from under water)
                self.walker.as_mut().unwrap().facing = facing;
                if let Some((id, there)) = self.across(next).filter(|_| depth == 0) {
                    let level = self.map.level_at(cell.0, cell.1).unwrap_or(0);
                    match self.can_cross(&id, there, level) {
                        _ if self.dirty => self.status = format!("Save {} first, then walk on into {id}", self.map.id),
                        // it's here already: the open map now, the step going on into it
                        Some(true) => {
                            if let Some(delta) = self.step_into(&id) {
                                let to = self.cell_pos(there);
                                let w = self.walker.as_mut().unwrap();
                                w.go(pos - delta, to, now, pace, 0.0);
                                w.cell = there;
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
            let someone = self.actor_at(next).is_some();
            // stairs on a building's ground floor are taken from their bottom, not walked over
            let on_stairs = self.map.buildings.iter().position(|b| b.covers(next)).map(|bi| {
                let b = &self.map.buildings[bi];
                self.stairs_or_blocking(bi, 0, (next.0 - b.at[0], next.1 - b.at[1]))
            });
            // into, through or out of water: swimming's rules (the floor walls the way under
            // water, the Abyss never), else walking's
            let swim = self.map.swim_step(&self.content, self.blocked.as_ref().unwrap(), cell, next, depth, self.can_dive);
            let free = match swim {
                Some(ok) => ok && !someone,
                None => (self.map.can_step(self.blocked.as_ref().unwrap(), cell, next) || routed.is_some() && self.map.index(next.0, next.1).is_some()) && !someone && !on_stairs.unwrap_or(false),
            };
            let to = self.walker_pos(next, depth);
            // down a ledge a level high: facing it already, its way pressed again, running held
            // (a script's route never jumps; nor does a swimmer)
            let was_facing = self.walker.as_ref().is_some_and(|w| (w.facing - facing).abs() < 0.5);
            let ledge = (!free && swim.is_none() && routed.is_none() && running && was_facing && fresh == Some(d)).then(|| self.ledge_below(cell, d)).flatten();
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
            } else if free {
                w.go(pos, to, now, pace, 0.0);
                w.cell = next;
            }
        }
        let (cell, was, upstairs) = { let w = self.walker.as_ref().unwrap(); (w.cell, w.inside, w.upstairs) };
        let level = self.map.level_at(cell.0, cell.1).unwrap_or(0);
        let inside = match upstairs {
            // on an upper floor; on the roof, outside again
            Some((b, f)) => (f < self.map.buildings.get(b).map(|x| x.floors.len()).unwrap_or(0)).then_some((b, f)),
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
        crate::platform::set_hook("depth", &self.depth().to_string());
        crate::platform::set_hook("depthlabel", &self.depth_label().unwrap_or_default());
        crate::platform::set_hook("walkerpos", &format!("{:.2},{:.2}", pos.x, pos.z));
        crate::platform::set_hook("freemove", if moved_freely { "moving" } else if self.content.props.get(CHARACTER).is_some_and(|p| p.free_move) { "free" } else { "" });
        // (as it's drawn: up in the air through a jump; the camera stays level)
        crate::platform::set_hook("walkery", &format!("{:.2}", self.walker.as_ref().map_or(pos.y, |w| w.pos(now).y)));
        crate::platform::set_hook("floor", &upstairs.and_then(|(b, f)| self.map.buildings.get(b).map(|x| format!("{}:{f}", x.id))).unwrap_or_default());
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
            if there == here || self.free_cell(here, there) {
                p = q;
            }
        }
        let moved = (p - from).length_squared() > 1e-10;
        let cell = (p.x.floor() as i32, p.z.floor() as i32);
        let level = self.map.level_at(cell.0, cell.1).unwrap_or(0);
        p.y = self.map.ground_y(p.x, p.z, level, self.level_height);
        let w = self.walker.as_mut().unwrap();
        // facing its way (degrees clockwise from south, as facing_of has it)
        w.facing = (-dir.x).atan2(dir.z).to_degrees().rem_euclid(360.0);
        if moved {
            (w.from, w.to, w.t0, w.hop) = (p, p, now - w.dur, 0.0);
            w.cell = cell;
        }
        w.free_moving = moved;
        moved
    }

    /// Whether a character moving freely may go from one cell into the next: as a step may
    /// (nothing blocking, no wall between, the ground joining), nobody standing there, no
    /// stairs or blocking prop of a building's ground floor there.
    fn free_cell(&self, here: (i32, i32), there: (i32, i32)) -> bool {
        let Some(blocked) = self.blocked.as_ref() else { return false };
        if !self.map.can_step(blocked, here, there) || self.actor_at(there).is_some() {
            return false;
        }
        !self.map.buildings.iter().position(|b| b.covers(there)).is_some_and(|bi| {
            let b = &self.map.buildings[bi];
            self.stairs_or_blocking(bi, 0, (there.0 - b.at[0], there.1 - b.at[1]))
        })
    }

    /// The cell a ledge drops to from `cell` the way `d`, when it can be jumped down: the cell
    /// next to it on this map exactly a level lower (never two), out of doors on both (not
    /// upstairs, no building on either, no ramp), nothing blocking it, nobody standing there.
    fn ledge_below(&self, cell: (i32, i32), d: (i32, i32)) -> Option<(i32, i32)> {
        if self.walker.as_ref()?.upstairs.is_some() {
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
        if routed || w.upstairs.is_some() || self.swimming() {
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
        (moving, out)
    }

    /// The things that move: the walker, the actors drawn as props, and the roaming creatures
    /// that have a model.
    pub(super) fn extra_mesh(&self, now: f64) -> Scene {
        let mut out = self.actor_scene(now);
        self.creature_scene(&mut out);
        out.append(&self.timeline_scene(now), glam::Mat4::IDENTITY);
        let Some(w) = &self.walker else { return out };
        let Some(prop) = self.content.props.get(CHARACTER) else { return out };
        let t = ((now - w.t0) / w.dur).clamp(0.0, 1.0) as f32;
        // up in the air through a jump; a little bob while walking (by the time, moving freely)
        let mut pos = w.pos(now);
        if w.free_moving {
            pos.y += (((now / STEP_MS) as f32) * std::f32::consts::PI).sin().abs() * 0.05;
        } else if t < 1.0 && w.hop == 0.0 && !w.eased {
            pos.y += (t * std::f32::consts::PI).sin() * 0.06;
        }
        out.append(&prop_scene(prop, &self.models), placement(pos, w.facing, 1.0));
        out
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
        let event = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        let mut events = vec![];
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
}
