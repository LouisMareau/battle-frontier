//! Diving: the player in the water at a depth, 0 at the surface and below 0 under it, one
//! level at a time. A water cell (its terrain's `walk` is "water") has its level as its floor,
//! the sea bed; the surface is level 0 above it. With an ally that can dive, the player swims
//! onto water from the shore (at the surface), dives down to the floor and rises back; under
//! water a step needs the next cell's floor at or below the depth, and the Abyss is never
//! entered. The rules are here, pure; the walker keeps the depth (`crates/game`).

use content::{Content, Level, ABYSS};

use crate::WorldMap;

/// Why a dive, a rise or a swim can't be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// nobody in the party can dive
    NoDiver,
    /// not over water
    NotWater,
    /// the floor is there: no deeper
    Floor,
    /// over the Abyss (never entered)
    Abyss,
    /// rising at the surface already
    Surface,
    /// below the deepest level the world has
    Limit,
}

impl Refusal {
    /// What the player is told.
    pub fn message(self) -> &'static str {
        match self {
            Refusal::NoDiver => "No ally can dive",
            Refusal::NotWater => "There's no water to dive into here",
            Refusal::Floor => "Too shallow: the floor is here",
            Refusal::Abyss => "Nothing below: the Abyss",
            Refusal::Surface => "Already at the surface",
            Refusal::Limit => "No deeper than this",
        }
    }
}

impl WorldMap {
    /// Whether a cell is water (its terrain's `walk` is "water"); off the map, no.
    pub fn water_at(&self, content: &Content, x: i32, z: i32) -> bool {
        self.terrain_at(x, z).and_then(|t| content.terrains.get(t)).is_some_and(|t| t.walk == "water")
    }

    /// Whether a swimmer may be in a water cell at all: on the map, water, not the Abyss, no
    /// tree area, no blocking prop standing on its floor (it reaches up to the surface).
    fn swim_free(&self, content: &Content, x: i32, z: i32) -> bool {
        let Some(i) = self.index(x, z) else { return false };
        if !self.water_at(content, x, z) || self.level[i] == ABYSS || self.area[i] > 0 {
            return false;
        }
        !self.props.iter().any(|p| content.props.get(&p.prop).is_some_and(|q| q.blocks && self.along_ramp(p, q).is_none()) && self.footprint(p, content).contains(&(x, z)))
    }

    /// Which cells a swimmer may be in (`swim_free` for every cell, the props looked at once).
    pub fn swimmable(&self, content: &Content) -> Vec<bool> {
        let water: Vec<bool> = self.terrains.iter().map(|id| content.terrains.get(id).is_some_and(|t| t.walk == "water")).collect();
        let mut out: Vec<bool> = (0..self.level.len()).map(|i| water.get(self.terrain[i] as usize).copied().unwrap_or(false) && self.level[i] != ABYSS && self.area[i] == 0).collect();
        for p in &self.props {
            if content.props.get(&p.prop).is_some_and(|q| q.blocks && self.along_ramp(p, q).is_none()) {
                for (x, z) in self.footprint(p, content) {
                    if let Some(i) = self.index(x, z) {
                        out[i] = false;
                    }
                }
            }
        }
        out
    }

    /// One level down from `depth` over `cell`: needs a diver in the party, water there, a floor
    /// below the new depth (never the Abyss) and the world's deepest level not passed.
    pub fn dive(&self, content: &Content, cell: (i32, i32), depth: Level, can_dive: bool, min_level: Level) -> Result<Level, Refusal> {
        if !can_dive {
            return Err(Refusal::NoDiver);
        }
        let floor = self.level_at(cell.0, cell.1).ok_or(Refusal::NotWater)?;
        if floor == ABYSS {
            return Err(Refusal::Abyss);
        }
        if !self.water_at(content, cell.0, cell.1) {
            return Err(Refusal::NotWater);
        }
        let target = depth.checked_sub(1).filter(|&t| t >= min_level).ok_or(Refusal::Limit)?;
        if target < floor {
            return Err(Refusal::Floor);
        }
        Ok(target)
    }

    /// One level up from `depth`: from -1 that's the surface, 0; at the surface, refused. (No
    /// diver needed to come back up.)
    pub fn rise(&self, depth: Level) -> Result<Level, Refusal> {
        if depth >= 0 {
            return Err(Refusal::Surface);
        }
        Ok(depth + 1)
    }

    /// A step at `depth` from one cell to the next where water is concerned: None when neither
    /// is water (walking's own rules then), else whether it may be taken. Into water: on the
    /// map, swimmable, its floor at or below the depth, no building's wall between; from the
    /// shore only at the surface, standing level with it, and only with a diver
    /// (`can_dive`). Out of the water onto land: only at the surface, onto ground level with
    /// it (0) that isn't `blocked`.
    pub fn swim_step(&self, content: &Content, blocked: &[bool], from: (i32, i32), to: (i32, i32), depth: Level, can_dive: bool) -> Option<bool> {
        let (wet_from, wet_to) = (self.water_at(content, from.0, from.1), self.water_at(content, to.0, to.1));
        if !wet_from && !wet_to {
            return None;
        }
        let d = (to.0 - from.0, to.1 - from.1);
        let level_with_surface = |c: (i32, i32), side: (i32, i32)| self.edge_level(c.0, c.1, side).is_some_and(|l| l.abs() < 0.5);
        let ok = if wet_to {
            let floor_ok = self.ground_at(to.0, to.1).is_some_and(|f| f <= depth);
            let onto = wet_from || (can_dive && depth == 0 && level_with_surface(from, d));
            onto && floor_ok && self.swim_free(content, to.0, to.1) && !self.wall_between(from, to, depth)
        } else {
            let i = self.index(to.0, to.1);
            depth == 0 && i.is_some_and(|i| !blocked.get(i).copied().unwrap_or(true)) && level_with_surface(to, (-d.0, -d.1)) && !self.wall_between(from, to, 0)
        };
        Some(ok)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shore (grass at 0, x 0 and 1) and a sea (x 2 to 6): floors at 0, -1, -2, -3, then the
    /// Abyss; a cliff of grass at level 1 at (0, 2); a rock standing on the floor at (4, 1).
    fn sea() -> (WorldMap, Content) {
        let mut c = Content::default();
        for (id, walk) in [("grass", "walk"), ("sea", "water"), ("lava", "block")] {
            c.terrains.put(content::Terrain { id: id.into(), name: id.into(), walk: walk.into(), ..Default::default() }, content::Space::Content);
        }
        c.props.put(content::Prop { id: "rock".into(), name: "Rock".into(), blocks: true, footprint: [1, 1], ..Default::default() }, content::Space::Content);
        let mut m = WorldMap::new("t", "Test", 7, 3, "grass");
        let sea = m.terrain_index("sea");
        for z in 0..3 {
            for (x, floor) in [(2, 0), (3, -1), (4, -2), (5, -3), (6, ABYSS)] {
                let i = m.index(x, z).unwrap();
                m.terrain[i] = sea;
                m.level[i] = floor;
            }
        }
        let cliff = m.index(0, 2).unwrap();
        m.level[cliff] = 1;
        m.props.push(content::Placed { prop: "rock".into(), at: [4.5, 1.5], level: -2, ..Default::default() });
        (m, c)
    }

    #[test]
    fn the_swimmable_grid_is_swim_free_for_every_cell() {
        let (m, c) = sea();
        let grid = m.swimmable(&c);
        for z in 0..3 {
            for x in 0..7 {
                assert_eq!(grid[m.index(x, z).unwrap()], m.swim_free(&c, x, z), "({x}, {z})");
            }
        }
        assert!(grid[m.index(3, 0).unwrap()] && !grid[m.index(4, 1).unwrap()] && !grid[m.index(6, 0).unwrap()] && !grid[m.index(1, 0).unwrap()]);
    }

    #[test]
    fn diving_goes_down_a_level_at_a_time_to_the_floor_and_rises_back_to_the_surface() {
        let (m, c) = sea();
        // over the floor at -3: 0, -1, -2, -3, then the floor stops it
        let mut depth = 0;
        for want in [-1, -2, -3] {
            depth = m.dive(&c, (5, 0), depth, true, -20).unwrap();
            assert_eq!(depth, want, "one level each time");
        }
        assert_eq!(m.dive(&c, (5, 0), depth, true, -20), Err(Refusal::Floor));
        // and back up, one at a time, to the surface, where rising stops
        for want in [-2, -1, 0] {
            depth = m.rise(depth).unwrap();
            assert_eq!(depth, want);
        }
        assert_eq!(m.rise(depth), Err(Refusal::Surface));
    }

    #[test]
    fn a_dive_is_refused_without_a_diver_on_land_on_the_abyss_and_past_the_deepest_level() {
        let (m, c) = sea();
        assert_eq!(m.dive(&c, (5, 0), 0, false, -20), Err(Refusal::NoDiver), "nobody can dive");
        assert_eq!(m.dive(&c, (1, 0), 0, true, -20), Err(Refusal::NotWater), "on land");
        assert_eq!(m.dive(&c, (2, 0), 0, true, -20), Err(Refusal::Floor), "water with its floor at the surface");
        assert_eq!(m.dive(&c, (6, 0), 0, true, -20), Err(Refusal::Abyss));
        assert_eq!(m.dive(&c, (5, 0), -1, true, -2), Ok(-2));
        assert_eq!(m.dive(&c, (5, 0), -2, true, -2), Err(Refusal::Limit), "the world goes no deeper");
        assert_eq!(m.dive(&c, (9, 0), 0, true, -20), Err(Refusal::NotWater), "off the map");
        for r in [Refusal::NoDiver, Refusal::NotWater, Refusal::Floor, Refusal::Abyss, Refusal::Surface, Refusal::Limit] {
            assert!(!r.message().is_empty());
        }
    }

    #[test]
    fn swimming_onto_water_needs_a_diver_and_the_surface_and_leaves_at_the_surface() {
        let (m, c) = sea();
        let blocked = m.blocked(&c);
        assert_eq!(m.swim_step(&c, &blocked, (0, 0), (1, 0), 0, true), None, "land to land: walking's business");
        assert_eq!(m.swim_step(&c, &blocked, (1, 0), (2, 0), 0, true), Some(true), "from the shore onto the water");
        assert_eq!(m.swim_step(&c, &blocked, (1, 0), (2, 0), 0, false), Some(false), "not without a diver");
        assert_eq!(m.swim_step(&c, &blocked, (2, 0), (1, 0), 0, false), Some(true), "back onto the shore at the surface");
        assert_eq!(m.swim_step(&c, &blocked, (3, 0), (2, 0), -1, true), Some(false), "the floor at 0 is above a swimmer at -1");
        assert_eq!(m.swim_step(&c, &blocked, (2, 0), (3, 0), 0, true), Some(true), "on along the surface");
    }

    #[test]
    fn under_water_the_floor_walls_the_way_the_abyss_is_never_entered_and_land_waits_for_the_surface() {
        let (mut m, c) = sea();
        let blocked = m.blocked(&c);
        // at -2: deeper water and water as deep go, shallower doesn't (its floor is a wall)
        assert_eq!(m.swim_step(&c, &blocked, (4, 0), (5, 0), -2, true), Some(true));
        assert_eq!(m.swim_step(&c, &blocked, (5, 0), (4, 0), -2, true), Some(true));
        assert_eq!(m.swim_step(&c, &blocked, (4, 0), (3, 0), -2, true), Some(false), "the floor at -1 is in the way");
        assert_eq!(m.swim_step(&c, &blocked, (5, 0), (4, 0), -3, true), Some(false), "the floor at -2, from -3");
        // the Abyss: at the surface and at every depth
        for depth in [0, -1, -3] {
            assert_eq!(m.swim_step(&c, &blocked, (5, 0), (6, 0), depth, true), Some(false), "{depth}");
        }
        // a rock on the floor reaches up: not swum through, at any depth
        assert_eq!(m.swim_step(&c, &blocked, (4, 0), (4, 1), -2, true), Some(false));
        assert_eq!(m.swim_step(&c, &blocked, (3, 1), (4, 1), 0, true), Some(false));
        // a step onto land under water: never, only at the surface
        assert_eq!(m.swim_step(&c, &blocked, (2, 0), (1, 0), -1, true), Some(false));
        // onto a cliff above the surface, or into ground that blocks: never
        let i = m.index(1, 2).unwrap();
        m.terrain[i] = m.terrain_index("sea");
        assert_eq!(m.swim_step(&c, &m.blocked(&c), (1, 2), (0, 2), 0, true), Some(false), "a cliff a level up");
        let lava = m.terrain_index("lava");
        let j = m.index(1, 1).unwrap();
        m.terrain[j] = lava;
        assert_eq!(m.swim_step(&c, &m.blocked(&c), (2, 1), (1, 1), 0, true), Some(false), "ground that blocks");
    }
}
