//! Creatures roaming the map. Each zone keeps up to its `count` creatures: ones that
//! appear inside it, and ones that come out of a linked treeline, walk to the zone, roam
//! there for a while, then walk back into the trees. They move freely (not cell by cell),
//! from point to point, along paths that go around what blocks (trees, water, cliffs,
//! props, walls), and stay inside their zone while roaming. While the player dives, the open
//! water around them fills too: creatures swimming at a level of their own, a few cells
//! away, gone again once the player surfaces. The same seed gives the same creatures doing
//! the same things.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use glam::Vec2;

use content::Level;

use crate::{Rng, WorldMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// showing up inside its zone
    Appearing,
    /// walking from its treeline to its zone
    Coming,
    Roaming,
    Resting,
    /// walking back to its treeline
    Leaving,
    Vanishing,
}

#[derive(Clone, Debug)]
pub struct Roamer {
    pub id: u32,
    pub creature: String,
    pub level: u8,
    /// on the ground, in cells (x, z)
    pub pos: Vec2,
    pub zone: usize,
    pub link: Option<usize>,
    pub phase: Phase,
    /// 0-1: how much of it is there (it grows in and shrinks away)
    pub presence: f32,
    /// the way it last moved
    pub heading: Vec2,
    pub moving: bool,
    /// where it's going next (the debug view draws it)
    pub path: Vec<Vec2>,
    /// the level it swims at (an open-water creature); None: on its cell's ground
    pub elevation: Option<Level>,
    /// 0-1: how visible it's drawn, easing toward `dim` of its offset from a diver's level
    /// (`ease_shown`); 1 on the surface and on land
    pub shown: f32,
    until: f64,
    leave_at: f64,
    home: Option<(i32, i32)>,
    speed: f32,
}

/// Whether a player at `depth` is underwater: below the surface (0 is swimming on it).
pub fn underwater(depth: Level) -> bool {
    depth < 0
}

/// How long a creature takes to fade to its new look when the diver's level changes (as
/// long as a dive's own ease).
pub const SHOWN_EASE: f32 = 0.3;

/// How a creature `offset` levels from a diver is drawn, 0 to 2 (3 or more: hidden):
/// (alpha, colour multiply, shadow and light multiply).
const DIM: [(f32, f32, f32); 3] = [(1.0, 1.0, 1.0), (0.55, 0.75, 0.4), (0.25, 0.55, 0.15)];

/// A creature's alpha and colour multiply `offset` levels from a diver: 1 and 1 on its
/// level, dimmed and darkened 1 or 2 away, hidden (alpha 0) further.
pub fn dim(offset: u8) -> (f32, f32) {
    DIM.get(offset as usize).map_or((0.0, DIM[2].1), |d| (d.0, d.1))
}

/// The colour and shadow/light multiplies for a creature drawn `shown` visible (0-1), in
/// between `dim`'s steps while it fades from one to another.
pub fn shade(shown: f32) -> (f32, f32) {
    let a = shown.clamp(0.0, 1.0);
    let mut hi = DIM[0];
    for lo in DIM.iter().skip(1).copied().chain([(0.0, DIM[2].1, 0.0)]) {
        if a >= lo.0 {
            let k = (a - lo.0) / (hi.0 - lo.0);
            return (lo.1 + (hi.1 - lo.1) * k, lo.2 + (hi.2 - lo.2) * k);
        }
        hi = lo;
    }
    (DIM[2].1, 0.0)
}

impl Roamer {
    /// The level it's at: the one it swims at, or its cell's.
    pub fn level_in(&self, map: &WorldMap) -> Level {
        self.elevation.unwrap_or_else(|| map.level_at(self.pos.x.floor() as i32, self.pos.y.floor() as i32).unwrap_or(0))
    }

    /// How many levels it is from a diver at `depth`; None when the player isn't underwater
    /// (everyone is drawn as always then).
    pub fn offset(&self, map: &WorldMap, depth: Level) -> Option<u8> {
        underwater(depth).then(|| (self.level_in(map) as i32 - depth as i32).unsigned_abs().min(u8::MAX as u32) as u8)
    }

    /// Whether the player, at `level` (their depth while diving, their cell's level else),
    /// can battle it: all there and not on its way out, on the player's own level, and drawn
    /// at full strength. A dimmed or hidden neighbour can't, whatever it touches.
    pub fn can_battle(&self, map: &WorldMap, level: Level) -> bool {
        self.presence >= 1.0 && !matches!(self.phase, Phase::Leaving | Phase::Vanishing) && self.shown >= 0.95 && self.level_in(map) == level
    }

    /// Eases `shown` toward how visible it should be for a player at `depth`, over
    /// `SHOWN_EASE` seconds; one still growing in takes it at once (its growing is its fade).
    pub fn ease_shown(&mut self, map: &WorldMap, depth: Level, dt: f32) {
        let target = self.offset(map, depth).map_or(1.0, |o| dim(o).0);
        if self.presence < 1.0 && matches!(self.phase, Phase::Appearing | Phase::Coming) {
            self.shown = target;
        } else if self.shown < target {
            self.shown = (self.shown + dt / SHOWN_EASE).min(target);
        } else {
            self.shown = (self.shown - dt / SHOWN_EASE).max(target);
        }
    }
}

/// Who can appear in each zone right now (by zone index): (creature, level). One more entry
/// after the zones (index `map.zones.len()`) is the open water's, around a diver.
pub type Pools = Vec<Vec<(String, u8)>>;

/// The open water fills from this many cells away from a diver (Chebyshev), so nothing
/// appears on top of them...
pub const OPEN_WATER_INNER: i32 = 4;
/// ...up to this many.
pub const OPEN_WATER_RADIUS: i32 = 12;
/// At most this many open-water creatures at once.
pub const OPEN_WATER_COUNT: usize = 6;
/// An open-water creature swims at most this many levels from the diver's (it shows up
/// there, and goes once the diver is further).
pub const OPEN_WATER_LEVELS: i32 = 4;
/// How far one roams from where it rests, in cells.
const SWIM_REACH: i32 = 5;

/// A player for the open water to fill around: their cell, their depth (`underwater` below
/// 0) and which cells can be swum in (`WorldMap::swimmable`).
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub cell: (i32, i32),
    pub depth: Level,
    pub swimmable: &'a [bool],
}

impl Around<'_> {
    fn swim(&self, map: &WorldMap, c: (i32, i32)) -> bool {
        map.index(c.0, c.1).is_some_and(|i| self.swimmable.get(i).copied().unwrap_or(false))
    }

    /// The levels a creature can swim at over cell `c` near this diver: from its floor (or
    /// `OPEN_WATER_LEVELS` under the diver) up to the surface (or as far above): None where
    /// that's nothing, or the cell can't be swum in.
    fn levels(&self, map: &WorldMap, c: (i32, i32)) -> Option<(Level, Level)> {
        let floor = map.level_at(c.0, c.1).filter(|_| self.swim(map, c))? as i32;
        let (lo, hi) = (floor.max(self.depth as i32 - OPEN_WATER_LEVELS), (self.depth as i32 + OPEN_WATER_LEVELS).min(0));
        (lo <= hi).then_some((lo as Level, hi as Level))
    }

    /// Whether one swimming at `level` goes straight from `a` to `b` through open water only,
    /// never under a floor.
    fn clear(&self, map: &WorldMap, a: Vec2, b: Vec2, level: Level) -> bool {
        let steps = ((b - a).length() / 0.25).ceil().max(1.0) as usize;
        (0..=steps).all(|k| {
            let p = a.lerp(b, k as f32 / steps as f32);
            let c = (p.x.floor() as i32, p.y.floor() as i32);
            self.swim(map, c) && map.level_at(c.0, c.1).is_some_and(|f| f <= level)
        })
    }
}

fn chebyshev(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

fn cell_of(p: Vec2) -> (i32, i32) {
    (p.x.floor() as i32, p.y.floor() as i32)
}

pub struct Spawner {
    pub roamers: Vec<Roamer>,
    pub time: f64,
    seed: u32,
    rng: Rng,
    next_zone: Vec<f64>,
    next_link: Vec<f64>,
    next_water: f64,
    next_id: u32,
}

#[derive(PartialEq)]
struct Node(f32, usize);

impl Eq for Node {}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0)
    }
}

/// A path of cells from `from` to `to` (both included), through cells `ok` lets it step
/// into (`ok(from_cell, to_cell)`), diagonals only where both sides are open.
pub fn find_path(map: &WorldMap, from: (i32, i32), to: (i32, i32), ok: &dyn Fn((i32, i32), (i32, i32)) -> bool) -> Option<Vec<(i32, i32)>> {
    let w = map.width as i32;
    let idx = |c: (i32, i32)| (c.1 * w + c.0) as usize;
    if !map.inside(from.0, from.1) || !map.inside(to.0, to.1) {
        return None;
    }
    let h = |c: (i32, i32)| {
        let (dx, dz) = ((c.0 - to.0).abs() as f32, (c.1 - to.1).abs() as f32);
        dx.max(dz) + 0.414 * dx.min(dz)
    };
    let mut open = BinaryHeap::new();
    let mut came: HashMap<usize, (i32, i32)> = HashMap::new();
    let mut cost: HashMap<usize, f32> = HashMap::new();
    cost.insert(idx(from), 0.0);
    open.push(Node(h(from), idx(from)));
    let cell_of = |i: usize| ((i as i32) % w, (i as i32) / w);
    let mut steps = 0;
    while let Some(Node(_, i)) = open.pop() {
        let c = cell_of(i);
        if c == to {
            let mut path = vec![c];
            let mut cur = c;
            while let Some(&p) = came.get(&idx(cur)) {
                path.push(p);
                cur = p;
            }
            path.reverse();
            return Some(path);
        }
        steps += 1;
        if steps > 20_000 {
            return None;
        }
        let g = cost[&i];
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let n = (c.0 + dx, c.1 + dz);
            if !map.inside(n.0, n.1) || !ok(c, n) {
                continue;
            }
            if dx != 0 && dz != 0 && !(ok(c, (c.0 + dx, c.1)) && ok(c, (c.0, c.1 + dz))) {
                continue;
            }
            let step = if dx != 0 && dz != 0 { 1.414 } else { 1.0 };
            let ng = g + step;
            if cost.get(&idx(n)).map(|&old| ng < old).unwrap_or(true) {
                cost.insert(idx(n), ng);
                came.insert(idx(n), c);
                open.push(Node(ng + h(n), idx(n)));
            }
        }
    }
    None
}

fn centre(c: (i32, i32)) -> Vec2 {
    Vec2::new(c.0 as f32 + 0.5, c.1 as f32 + 0.5)
}

impl Spawner {
    pub fn new(seed: u32) -> Spawner {
        Spawner { roamers: vec![], time: 0.0, seed, rng: Rng::new(seed), next_zone: vec![], next_link: vec![], next_water: 0.0, next_id: 1 }
    }

    /// Starts over (the map's zones or links changed).
    pub fn reset(&mut self) {
        *self = Spawner::new(self.seed);
    }

    fn in_zone(&self, zone: usize) -> usize {
        self.roamers.iter().filter(|r| r.zone == zone && !matches!(r.phase, Phase::Leaving | Phase::Vanishing)).count()
    }

    fn pick<'a>(&mut self, pool: &'a [(String, u8)]) -> &'a (String, u8) {
        &pool[((self.rng.next() * pool.len() as f32) as usize).min(pool.len() - 1)]
    }

    /// Path points from a cell path: cell centres a little off, the last one exact.
    fn waypoints(&mut self, cells: &[(i32, i32)], last: Vec2) -> Vec<Vec2> {
        let mut out: Vec<Vec2> = cells.iter().skip(1).map(|&c| centre(c) + Vec2::new(self.rng.range(-0.22, 0.22), self.rng.range(-0.22, 0.22))).collect();
        if let Some(l) = out.last_mut() {
            *l = last;
        }
        out
    }

    fn zone_cells(map: &WorldMap, blocked: &[bool], zone: usize) -> Vec<(i32, i32)> {
        let mut out = vec![];
        for z in 0..map.height as i32 {
            for x in 0..map.width as i32 {
                let i = map.index(x, z).unwrap();
                if map.zone[i] as usize == zone + 1 && !blocked[i] {
                    out.push((x, z));
                }
            }
        }
        out
    }

    /// A step of `dt` seconds. `around`: the player, for the open water to fill around while
    /// they're underwater (None, or not underwater: only the zones, as always).
    pub fn step(&mut self, map: &WorldMap, blocked: &[bool], pools: &Pools, around: Option<Around>, dt: f64) {
        self.time += dt;
        let now = self.time;
        self.next_zone.resize(map.zones.len(), 1.0);
        self.next_link.resize(map.links.len(), 0.5);
        let walk = |a: (i32, i32), b: (i32, i32), goal: (i32, i32)| -> bool {
            let (Some(ia), Some(ib)) = (map.index(a.0, a.1), map.index(b.0, b.1)) else { return false };
            (b == goal || !blocked[ib]) && map.ground_steps(a, b) && !map.wall_between(a, b, map.level[ia])
        };
        // creatures showing up inside their zones
        for (zi, zone) in map.zones.iter().enumerate() {
            let pool = pools.get(zi).map(|p| p.as_slice()).unwrap_or(&[]);
            if !zone.appear_inside || pool.is_empty() || now < self.next_zone[zi] || self.in_zone(zi) >= zone.count as usize {
                continue;
            }
            self.next_zone[zi] = now + self.rng.range(2.0, 5.0) as f64;
            let cells = Self::zone_cells(map, blocked, zi);
            if cells.is_empty() {
                continue;
            }
            let c = cells[((self.rng.next() * cells.len() as f32) as usize).min(cells.len() - 1)];
            let (creature, level) = self.pick(pool).clone();
            let stay = self.rng.range(zone.stay[0] as f32, zone.stay[1].max(zone.stay[0]) as f32) as f64;
            let pos = centre(c) + Vec2::new(self.rng.range(-0.3, 0.3), self.rng.range(-0.3, 0.3));
            self.roamers.push(Roamer {
                id: self.next_id, creature, level, pos, zone: zi, link: None, phase: Phase::Appearing, presence: 0.0,
                heading: Vec2::Y, moving: false, path: vec![], elevation: None, shown: 1.0, until: 0.0, leave_at: now + stay, home: None, speed: self.rng.range(1.1, 2.0),
            });
            self.next_id += 1;
        }
        // creatures coming out of treelines
        for (li, link) in map.links.iter().enumerate() {
            let Some(zi) = map.zones.iter().position(|z| z.mark == link.zone) else { continue };
            let pool = pools.get(zi).map(|p| p.as_slice()).unwrap_or(&[]);
            if pool.is_empty() || link.treeline.is_empty() || now < self.next_link[li] || self.in_zone(zi) >= map.zones[zi].count as usize {
                continue;
            }
            self.next_link[li] = now + link.every.max(0.5) * self.rng.range(0.7, 1.3) as f64;
            let t = link.treeline[((self.rng.next() * link.treeline.len() as f32) as usize).min(link.treeline.len() - 1)];
            let home = (t[0], t[1]);
            let cells = Self::zone_cells(map, blocked, zi);
            if cells.is_empty() {
                continue;
            }
            let goal = cells[((self.rng.next() * cells.len() as f32) as usize).min(cells.len() - 1)];
            let Some(path) = find_path(map, home, goal, &|a, b| walk(a, b, goal)) else { continue };
            let (creature, level) = self.pick(pool).clone();
            let stay = self.rng.range(link.stay[0] as f32, link.stay[1].max(link.stay[0]) as f32) as f64;
            let last = centre(goal) + Vec2::new(self.rng.range(-0.3, 0.3), self.rng.range(-0.3, 0.3));
            let path = self.waypoints(&path, last);
            self.roamers.push(Roamer {
                id: self.next_id, creature, level, pos: centre(home), zone: zi, link: Some(li), phase: Phase::Coming, presence: 0.0,
                heading: Vec2::Y, moving: true, path, elevation: None, shown: 1.0, until: 0.0, leave_at: stay, home: Some(home), speed: self.rng.range(1.6, 2.4),
            });
            self.next_id += 1;
        }
        let diver = around.filter(|a| underwater(a.depth));
        // open-water creatures go once the diver surfaces, is too many levels off or too far
        for r in self.roamers.iter_mut().filter(|r| r.phase != Phase::Vanishing) {
            let Some(level) = r.elevation else { continue };
            let gone = diver.is_none_or(|a| (level as i32 - a.depth as i32).abs() > OPEN_WATER_LEVELS || chebyshev(cell_of(r.pos), a.cell) > OPEN_WATER_RADIUS + OPEN_WATER_LEVELS);
            if gone {
                r.phase = Phase::Vanishing;
            }
        }
        // the open water around a diver
        if let Some(a) = diver {
            let wi = map.zones.len();
            let pool = pools.get(wi).map(|p| p.as_slice()).unwrap_or(&[]);
            let swimming = self.roamers.iter().filter(|r| r.elevation.is_some() && r.phase != Phase::Vanishing).count();
            if !pool.is_empty() && now >= self.next_water && swimming < OPEN_WATER_COUNT {
                self.next_water = now + self.rng.range(1.5, 3.5) as f64;
                let mut cells = vec![];
                for z in a.cell.1 - OPEN_WATER_RADIUS..=a.cell.1 + OPEN_WATER_RADIUS {
                    for x in a.cell.0 - OPEN_WATER_RADIUS..=a.cell.0 + OPEN_WATER_RADIUS {
                        if chebyshev((x, z), a.cell) < OPEN_WATER_INNER {
                            continue;
                        }
                        if let Some(levels) = a.levels(map, (x, z)) {
                            cells.push(((x, z), levels));
                        }
                    }
                }
                if !cells.is_empty() {
                    let (c, (lo, hi)) = cells[((self.rng.next() * cells.len() as f32) as usize).min(cells.len() - 1)];
                    let span = (hi as i32 - lo as i32 + 1) as f32;
                    let elevation = (lo as i32 + ((self.rng.next() * span) as i32).min(span as i32 - 1)) as Level;
                    let (creature, level) = self.pick(pool).clone();
                    let stay = self.rng.range(12.0, 25.0) as f64;
                    let pos = centre(c) + Vec2::new(self.rng.range(-0.3, 0.3), self.rng.range(-0.3, 0.3));
                    self.roamers.push(Roamer {
                        id: self.next_id, creature, level, pos, zone: wi, link: None, phase: Phase::Appearing, presence: 0.0, heading: Vec2::Y, moving: false,
                        path: vec![], elevation: Some(elevation), shown: 1.0, until: 0.0, leave_at: now + stay, home: None, speed: self.rng.range(0.8, 1.5),
                    });
                    self.next_id += 1;
                }
            }
        }
        // everyone moves
        for k in 0..self.roamers.len() {
            let mut r = self.roamers[k].clone();
            match r.phase {
                Phase::Appearing => {
                    r.presence = (r.presence + dt as f32 / 0.6).min(1.0);
                    if r.presence >= 1.0 {
                        r.phase = Phase::Resting;
                        r.until = now + self.rng.range(0.4, 1.5) as f64;
                    }
                }
                Phase::Vanishing => r.presence -= dt as f32 / 0.6,
                Phase::Resting => {
                    r.moving = false;
                    if let (Some(level), true) = (r.elevation, now >= r.until) {
                        // an open-water creature swims straight to somewhere near, at its level
                        let cell = cell_of(r.pos);
                        match diver {
                            Some(a) if now < r.leave_at => {
                                let cells: Vec<(i32, i32)> = (cell.1 - SWIM_REACH..=cell.1 + SWIM_REACH)
                                    .flat_map(|z| (cell.0 - SWIM_REACH..=cell.0 + SWIM_REACH).map(move |x| (x, z)))
                                    .filter(|&c| c != cell && a.swim(map, c) && map.level_at(c.0, c.1).is_some_and(|f| f <= level))
                                    .collect();
                                if let Some(&goal) = cells.get(((self.rng.next() * cells.len() as f32) as usize).min(cells.len().saturating_sub(1))) {
                                    let last = centre(goal) + Vec2::new(self.rng.range(-0.35, 0.35), self.rng.range(-0.35, 0.35));
                                    if a.clear(map, r.pos, last, level) {
                                        r.path = vec![last];
                                        r.phase = Phase::Roaming;
                                    }
                                }
                                if r.phase == Phase::Resting {
                                    r.until = now + self.rng.range(0.5, 1.5) as f64;
                                }
                            }
                            _ => r.phase = Phase::Vanishing,
                        }
                    } else if now >= r.until {
                        let cell = (r.pos.x.floor() as i32, r.pos.y.floor() as i32);
                        if now >= r.leave_at {
                            match r.home {
                                Some(home) => match find_path(map, cell, home, &|a, b| walk(a, b, home)) {
                                    Some(path) => {
                                        r.path = self.waypoints(&path, centre(home));
                                        r.phase = Phase::Leaving;
                                    }
                                    None => r.phase = Phase::Vanishing,
                                },
                                None => r.phase = Phase::Vanishing,
                            }
                        } else {
                            // somewhere else in the zone, not too far
                            let cells: Vec<(i32, i32)> = Self::zone_cells(map, blocked, r.zone).into_iter().filter(|c| (c.0 - cell.0).abs().max((c.1 - cell.1).abs()) <= 5).collect();
                            if let Some(&goal) = cells.get(((self.rng.next() * cells.len() as f32) as usize).min(cells.len().saturating_sub(1))) {
                                let zone = r.zone as u8 + 1;
                                let inside = |a: (i32, i32), b: (i32, i32)| walk(a, b, (-1, -1)) && map.index(b.0, b.1).map(|i| map.zone[i] == zone).unwrap_or(false);
                                if let Some(path) = find_path(map, cell, goal, &inside) {
                                    let last = centre(goal) + Vec2::new(self.rng.range(-0.35, 0.35), self.rng.range(-0.35, 0.35));
                                    r.path = self.waypoints(&path, last);
                                    r.phase = Phase::Roaming;
                                }
                            }
                            if r.phase == Phase::Resting {
                                r.until = now + self.rng.range(0.5, 1.5) as f64;
                            }
                        }
                    }
                }
                Phase::Coming | Phase::Roaming | Phase::Leaving => {
                    if r.phase == Phase::Coming {
                        r.presence = (r.presence + dt as f32 / 0.4).min(1.0);
                    }
                    let mut budget = r.speed * dt as f32;
                    while budget > 0.0 {
                        let Some(&target) = r.path.first() else { break };
                        let d = target - r.pos;
                        let len = d.length();
                        if len <= budget {
                            r.pos = target;
                            budget -= len;
                            r.path.remove(0);
                        } else {
                            r.heading = d / len;
                            r.pos += r.heading * budget;
                            budget = 0.0;
                        }
                    }
                    r.moving = !r.path.is_empty();
                    if r.path.is_empty() {
                        match r.phase {
                            Phase::Coming => {
                                r.phase = Phase::Resting;
                                // a linked creature's stay starts when it arrives
                                r.leave_at += now;
                                r.until = now + self.rng.range(0.5, 2.0) as f64;
                            }
                            Phase::Roaming => {
                                r.phase = Phase::Resting;
                                r.until = now + self.rng.range(0.8, 3.5) as f64;
                            }
                            _ => r.phase = Phase::Vanishing,
                        }
                    }
                }
            }
            self.roamers[k] = r;
        }
        self.roamers.retain(|r| r.presence > 0.0 || r.phase != Phase::Vanishing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{SpawnLink, TreeArea, Zone};

    /// A zone half over the Abyss, on ground below 0: creatures show up and roam on its
    /// ground only, never on the Abyss.
    #[test]
    fn no_creature_shows_up_or_roams_on_the_abyss() {
        let mut m = WorldMap::new("t", "Test", 12, 8, "grass");
        m.level.fill(-5);
        m.zones.push(Zone { mark: "a".into(), count: 6, appear_inside: true, stay: [3.0, 4.0], ..Default::default() });
        for z in 1..7 {
            for x in 1..11 {
                m.zone[z * 12 + x] = 1;
                if x >= 6 {
                    m.level[z * 12 + x] = content::ABYSS;
                }
            }
        }
        let blocked = m.blocked(&content::Content::default());
        let pools: Pools = vec![vec![("critter".into(), 5)]];
        let mut s = Spawner::new(7);
        let mut seen = 0;
        for _ in 0..(60 * 60) {
            s.step(&m, &blocked, &pools, None, 1.0 / 60.0);
            for r in &s.roamers {
                let cell = (r.pos.x.floor() as i32, r.pos.y.floor() as i32);
                assert_ne!(m.level_at(cell.0, cell.1), Some(content::ABYSS), "a creature on the Abyss at {:?}", r.pos);
                seen += 1;
            }
        }
        assert!(seen > 0, "nobody showed up");
    }

    #[test]
    fn creatures_come_out_of_the_treeline_and_roam_their_zone() {
        let mut m = WorldMap::new("t", "Test", 20, 12, "grass");
        m.tree_areas.push(TreeArea { mark: "a".into(), trees: vec!["pine".into()], ..Default::default() });
        for z in 0..12 {
            for x in 0..3 {
                m.area[z * 20 + x] = 1;
            }
        }
        m.zones.push(Zone { mark: "a".into(), count: 3, appear_inside: false, stay: [5.0, 6.0], ..Default::default() });
        for z in 3..9 {
            for x in 12..18 {
                m.zone[z * 20 + x] = 1;
            }
        }
        let treeline = m.treeline(2, 5, 3);
        assert!(treeline.len() >= 5 && treeline.iter().all(|c| c.0 == 2), "{treeline:?}");
        m.links.push(SpawnLink { area: "a".into(), treeline: treeline.iter().map(|c| [c.0, c.1]).collect(), zone: "a".into(), every: 1.0, stay: [5.0, 6.0] });
        let blocked: Vec<bool> = m.area.iter().map(|&a| a > 0).collect();
        let pools: Pools = vec![vec![("critter".into(), 5)]];
        let mut s = Spawner::new(3);
        let mut seen_in_zone = false;
        let mut went_home = false;
        for _ in 0..(60 * 40) {
            s.step(&m, &blocked, &pools, None, 1.0 / 60.0);
            assert!(s.roamers.iter().filter(|r| !matches!(r.phase, Phase::Leaving | Phase::Vanishing)).count() <= 3);
            for r in &s.roamers {
                let cell = (r.pos.x.floor() as i32, r.pos.y.floor() as i32);
                if r.phase == Phase::Roaming || r.phase == Phase::Resting {
                    let i = m.index(cell.0, cell.1).unwrap();
                    assert_eq!(m.zone[i], 1, "roaming outside its zone at {:?}", r.pos);
                    seen_in_zone = true;
                }
                went_home |= r.phase == Phase::Leaving;
            }
        }
        assert!(seen_in_zone, "nobody reached the zone");
        assert!(went_home, "nobody went back to the trees");
        // they move freely: not on cell centres
        assert!(s.roamers.iter().any(|r| (r.pos.x.fract() - 0.5).abs() > 0.01));
    }

    fn resting(pos: Vec2, elevation: Option<Level>) -> Roamer {
        Roamer {
            id: 1, creature: "critter".into(), level: 5, pos, zone: 0, link: None, phase: Phase::Resting, presence: 1.0, heading: Vec2::Y, moving: false,
            path: vec![], elevation, shown: 1.0, until: 0.0, leave_at: 0.0, home: None, speed: 1.0,
        }
    }

    #[test]
    fn dimming_by_level_offset() {
        assert_eq!(dim(0), (1.0, 1.0));
        assert_eq!(dim(1), (0.55, 0.75));
        assert_eq!(dim(2), (0.25, 0.55));
        assert_eq!(dim(3).0, 0.0);
        assert_eq!(dim(9).0, 0.0);
        // shade meets dim at its steps and goes between them
        for o in 0..3 {
            let (alpha, colour) = dim(o);
            assert!((shade(alpha).0 - colour).abs() < 1e-5, "offset {o}");
        }
        assert_eq!(shade(1.0), (1.0, 1.0));
        assert_eq!(shade(0.0).1, 0.0);
        let (c, s) = shade(0.4);
        assert!(c > 0.55 && c < 0.75 && s > 0.15 && s < 0.4, "{c} {s}");
    }

    #[test]
    fn offset_is_from_a_diver_only() {
        let mut m = WorldMap::new("t", "Test", 6, 6, "grass");
        m.level.fill(-5);
        let floor = resting(Vec2::new(2.5, 2.5), None);
        let swimmer = resting(Vec2::new(2.5, 2.5), Some(-2));
        assert!(!underwater(0) && underwater(-1));
        assert_eq!(floor.offset(&m, 0), None, "on the surface everyone is drawn as always");
        assert_eq!(floor.level_in(&m), -5);
        assert_eq!(floor.offset(&m, -3), Some(2));
        assert_eq!(swimmer.level_in(&m), -2);
        assert_eq!(swimmer.offset(&m, -2), Some(0));
        assert_eq!(swimmer.offset(&m, -5), Some(3));
    }

    #[test]
    fn shown_eases_to_the_new_offset_in_a_dive_s_time() {
        let mut m = WorldMap::new("t", "Test", 6, 6, "grass");
        m.level.fill(-5);
        let mut r = resting(Vec2::new(2.5, 2.5), Some(-3));
        let step = |r: &mut Roamer, depth: Level, secs: f32| {
            for _ in 0..(secs * 60.0).round() as usize {
                r.ease_shown(&m, depth, 1.0 / 60.0);
            }
        };
        step(&mut r, 0, 1.0);
        assert_eq!(r.shown, 1.0, "at the surface: as always");
        step(&mut r, -3, 0.5);
        assert_eq!(r.shown, 1.0, "on the diver's level");
        // one level off: on its way after a frame, there by the end of the ease
        step(&mut r, -2, 1.0 / 60.0);
        assert!(r.shown < 1.0 && r.shown > 0.55);
        step(&mut r, -2, SHOWN_EASE);
        assert_eq!(r.shown, 0.55);
        step(&mut r, -1, SHOWN_EASE);
        assert_eq!(r.shown, 0.25);
        step(&mut r, -6, SHOWN_EASE);
        assert_eq!(r.shown, 0.0, "three levels off: hidden");
        // the diver comes back to it: it fades back in
        step(&mut r, -3, SHOWN_EASE);
        assert_eq!(r.shown, 1.0);
        // one still growing in takes its look at once
        let mut new = resting(Vec2::new(2.5, 2.5), Some(-3));
        new.phase = Phase::Appearing;
        new.presence = 0.1;
        new.ease_shown(&m, -1, 1.0 / 60.0);
        assert_eq!(new.shown, 0.25);
    }

    #[test]
    fn only_a_creature_on_the_player_s_level_and_all_there_can_be_battled() {
        let mut m = WorldMap::new("t", "Test", 6, 6, "grass");
        m.level.fill(-5);
        let mut r = resting(Vec2::new(2.5, 2.5), Some(-2));
        assert!(r.can_battle(&m, -2), "on the diver's level");
        for level in [-1, -3, -4, -5, 0] {
            assert!(!r.can_battle(&m, level), "a diver at {level}");
        }
        // still fading back in after the diver came to its level
        r.shown = 0.55;
        assert!(!r.can_battle(&m, -2));
        r.shown = 1.0;
        for (phase, presence) in [(Phase::Appearing, 0.5), (Phase::Vanishing, 0.8), (Phase::Leaving, 1.0)] {
            r.phase = phase;
            r.presence = presence;
            assert!(!r.can_battle(&m, -2), "{phase:?}");
        }
        // on the ground: its cell's level
        let floor = resting(Vec2::new(2.5, 2.5), None);
        assert!(floor.can_battle(&m, -5) && !floor.can_battle(&m, -4));
    }

    /// A 30 x 30 sea, its floor at -8, with a shoal (floor -1) at x 20 to 24, the Abyss at
    /// x 0 and 1, and dry ground at x 28 and 29.
    fn open_sea() -> (WorldMap, Vec<bool>, Vec<bool>) {
        let mut c = content::Content::default();
        for (id, walk) in [("grass", "walk"), ("sea", "water")] {
            c.terrains.put(content::Terrain { id: id.into(), name: id.into(), walk: walk.into(), ..Default::default() }, content::Space::Content);
        }
        let mut m = WorldMap::new("t", "Test", 30, 30, "grass");
        let sea = m.terrain_index("sea");
        for z in 0..30 {
            for x in 0..28 {
                let i = z * 30 + x;
                m.terrain[i] = sea;
                m.level[i] = match x {
                    0 | 1 => content::ABYSS,
                    20..=24 => -1,
                    _ => -8,
                };
            }
        }
        let blocked = m.blocked(&c);
        let swimmable = m.swimmable(&c);
        (m, blocked, swimmable)
    }

    fn diver(cell: (i32, i32), depth: Level, swimmable: &[bool]) -> Option<Around<'_>> {
        Some(Around { cell, depth, swimmable })
    }

    #[test]
    fn the_open_water_fills_around_a_diver_at_levels_near_theirs() {
        let (m, blocked, swim) = open_sea();
        let pools: Pools = vec![vec![("finling".into(), 7), ("eelet".into(), 9)]];
        let (cell, depth) = ((14, 15), -3);
        let mut s = Spawner::new(11);
        let mut seen = std::collections::HashSet::new();
        let mut levels = std::collections::HashSet::new();
        for _ in 0..(60 * 60) {
            s.step(&m, &blocked, &pools, diver(cell, depth, &swim), 1.0 / 60.0);
            assert!(s.roamers.iter().filter(|r| r.phase != Phase::Vanishing).count() <= OPEN_WATER_COUNT, "more than {OPEN_WATER_COUNT} at once");
            for r in &s.roamers {
                let level = r.elevation.expect("only open-water creatures here");
                let c = cell_of(r.pos);
                let i = m.index(c.0, c.1).expect("on the map");
                assert!(swim[i], "{} out of the open water at {:?}", r.id, r.pos);
                assert!(level >= m.level[i] && level <= 0, "{} at level {level} over a floor at {}", r.id, m.level[i]);
                assert!((level - depth).abs() as i32 <= OPEN_WATER_LEVELS, "{} at level {level}, the diver at {depth}", r.id);
                assert_eq!(r.zone, m.zones.len(), "the open water's pool");
                if seen.insert(r.id) {
                    let d = chebyshev(c, cell);
                    assert!((OPEN_WATER_INNER..=OPEN_WATER_RADIUS).contains(&d), "{} showed up {d} cells away", r.id);
                    assert_eq!(r.phase, Phase::Appearing);
                    levels.insert(level);
                }
            }
        }
        assert!(seen.len() >= OPEN_WATER_COUNT, "only {} showed up", seen.len());
        // levels all around the diver's, not only theirs (-7 to -1: the shoal's floor stops none)
        assert!(levels.len() >= 4 && levels.contains(&depth), "{levels:?}");
        assert!(s.roamers.iter().any(|r| r.phase == Phase::Roaming || r.path.is_empty() && r.phase == Phase::Resting));
    }

    #[test]
    fn over_a_shoal_none_swims_under_its_floor() {
        let (m, blocked, swim) = open_sea();
        let pools: Pools = vec![vec![("finling".into(), 7)]];
        // in the middle of the shoal at depth -1: only the shoal's cells, at -1, and the deep
        // sea a few cells off, at -5 to -1
        let mut s = Spawner::new(5);
        for _ in 0..(60 * 60) {
            s.step(&m, &blocked, &pools, diver((22, 15), -1, &swim), 1.0 / 60.0);
            for r in &s.roamers {
                let c = cell_of(r.pos);
                assert!(r.elevation.unwrap() >= m.level_at(c.0, c.1).unwrap(), "{} under the shoal at {:?}", r.id, r.pos);
                assert!(r.elevation.unwrap() >= -5);
            }
        }
        assert!(!s.roamers.is_empty());
    }

    #[test]
    fn nobody_shows_up_from_an_empty_pool_on_the_surface_or_on_land() {
        let (m, blocked, swim) = open_sea();
        let full: Pools = vec![vec![("finling".into(), 7)]];
        let empty: Pools = vec![vec![]];
        for (pools, around, why) in [(&empty, diver((14, 15), -3, &swim), "an empty pool"), (&full, diver((14, 15), 0, &swim), "at the surface"), (&full, None, "on land")] {
            let mut s = Spawner::new(2);
            for _ in 0..(60 * 30) {
                s.step(&m, &blocked, pools, around, 1.0 / 60.0);
            }
            assert!(s.roamers.is_empty(), "{why}: {} showed up", s.roamers.len());
        }
    }

    #[test]
    fn only_pools_matching_the_depth_feed_the_open_water() {
        use content::{Condition, Spawns, UnderwaterPool};
        let pool = |lo, hi, who: &str| UnderwaterPool {
            condition: Condition { underwater: Some(true), elevation: Some([lo, hi]) },
            pools: [("day".to_string(), vec![(who.to_string(), 5)])].into_iter().collect(),
        };
        let spawns = Spawns { underwater: vec![pool(-3, -1, "shallow"), pool(-20, -4, "deep")], ..Default::default() };
        let (m, blocked, swim) = open_sea();
        for (depth, want) in [(-2, "shallow"), (-5, "deep")] {
            let pools: Pools = vec![spawns.underwater_at("day", depth)];
            let mut s = Spawner::new(4);
            for _ in 0..(60 * 30) {
                s.step(&m, &blocked, &pools, diver((14, 15), depth, &swim), 1.0 / 60.0);
            }
            assert!(!s.roamers.is_empty() && s.roamers.iter().all(|r| r.creature == want), "at {depth}: {:?}", s.roamers.iter().map(|r| &r.creature).collect::<Vec<_>>());
        }
    }

    #[test]
    fn open_water_creatures_go_when_the_diver_surfaces_or_leaves_them_behind() {
        let (mut m, _, swim) = open_sea();
        // a zone on the dry ground: its creatures stay whatever the diver does
        m.zones.push(Zone { mark: "a".into(), count: 2, appear_inside: true, stay: [500.0, 600.0], ..Default::default() });
        for z in 0..30 {
            m.zone[z * 30 + 28] = 1;
            m.zone[z * 30 + 29] = 1;
        }
        let blocked = vec![false; 900];
        let pools: Pools = vec![vec![("hopper".into(), 3)], vec![("finling".into(), 7)]];
        let mut s = Spawner::new(9);
        let run = |s: &mut Spawner, around: Option<Around>, secs: f64| {
            for _ in 0..(secs * 60.0) as usize {
                s.step(&m, &blocked, &pools, around, 1.0 / 60.0);
            }
        };
        let swimmers = |s: &Spawner| s.roamers.iter().filter(|r| r.elevation.is_some()).count();
        run(&mut s, diver((14, 15), -7, &swim), 30.0);
        let zone_ids: Vec<u32> = s.roamers.iter().filter(|r| r.elevation.is_none()).map(|r| r.id).collect();
        assert_eq!(zone_ids.len(), 2);
        assert!(swimmers(&s) > 0);
        // the diver rises 5 levels: those at -7 to -6 go (more than 4 off), who's left is near
        run(&mut s, diver((14, 15), -2, &swim), 1.0);
        assert!(s.roamers.iter().filter_map(|r| r.elevation).all(|l| (l as i32 + 2).abs() <= OPEN_WATER_LEVELS));
        // surfaces: every open-water creature goes within its 0.6 s shrink, the zone's stay
        run(&mut s, diver((14, 15), 0, &swim), 1.0);
        assert_eq!(swimmers(&s), 0, "open-water creatures left at the surface");
        assert_eq!(s.roamers.iter().map(|r| r.id).collect::<Vec<_>>(), zone_ids, "the zone's creatures stay");
    }

    #[test]
    fn a_diver_far_from_a_creature_leaves_it_behind() {
        let (m, blocked, swim) = open_sea();
        let pools: Pools = vec![vec![("finling".into(), 7)]];
        let mut s = Spawner::new(6);
        for _ in 0..(60 * 20) {
            s.step(&m, &blocked, &pools, diver((6, 4), -3, &swim), 1.0 / 60.0);
        }
        // straight to the far corner: those more than RADIUS + LEVELS cells from it go
        let far = (27, 29);
        let behind: Vec<u32> = s.roamers.iter().filter(|r| chebyshev(cell_of(r.pos), far) > OPEN_WATER_RADIUS + OPEN_WATER_LEVELS).map(|r| r.id).collect();
        assert!(!behind.is_empty());
        for _ in 0..60 {
            s.step(&m, &blocked, &pools, diver(far, -3, &swim), 1.0 / 60.0);
        }
        assert!(s.roamers.iter().all(|r| !behind.contains(&r.id)), "creatures left behind stayed");
    }

    /// The surface as before: a zone's creatures do the same with no diver, a player at the
    /// surface, or a diver whose open water has no pool.
    #[test]
    fn the_zones_do_the_same_whatever_the_diver_does_without_open_water() {
        let (mut m, _, swim) = open_sea();
        m.zones.push(Zone { mark: "a".into(), count: 3, appear_inside: true, stay: [3.0, 5.0], ..Default::default() });
        for z in 5..25 {
            m.zone[z * 30 + 28] = 1;
            m.zone[z * 30 + 29] = 1;
        }
        let blocked = vec![false; 900];
        let zone_only: Pools = vec![vec![("hopper".into(), 3)]];
        let no_water: Pools = vec![vec![("hopper".into(), 3)], vec![]];
        let trace = |pools: &Pools, around: Option<Around>| {
            let mut s = Spawner::new(13);
            let mut out = vec![];
            for _ in 0..(60 * 20) {
                s.step(&m, &blocked, pools, around, 1.0 / 60.0);
                out.extend(s.roamers.iter().map(|r| (r.id, r.pos.x.to_bits(), r.pos.y.to_bits(), r.phase)));
            }
            out
        };
        let base = trace(&zone_only, None);
        assert!(!base.is_empty());
        assert_eq!(trace(&zone_only, diver((14, 15), 0, &swim)), base, "at the surface");
        assert_eq!(trace(&no_water, diver((14, 15), -3, &swim)), base, "diving with no open-water pool");
    }
}
