//! Diving: the player in the water at a depth, 0 at the surface and below 0 under it, one
//! level at a time. A water cell (its terrain's `walk` is "water") has its level as its floor,
//! the sea bed; the surface is its body's (`WorldMap::surface_at`: the sea's at level 0, a
//! raised lake's higher), and the depth counts levels down from it, so a diver is at level
//! surface + depth. With an ally that can dive, the player swims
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
    /// below the new depth (never the Abyss) and the world's deepest level not passed (both
    /// levels: the depth counts from the water's surface there).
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
        let surface = self.surface_at(content, cell.0, cell.1).unwrap_or(crate::water::SEA) as i32;
        let target = depth.checked_sub(1).filter(|&t| surface + t as i32 >= min_level as i32).ok_or(Refusal::Limit)?;
        if surface + (target as i32) < floor as i32 {
            return Err(Refusal::Floor);
        }
        Ok(target)
    }

    /// One level up from `depth`: from -1 that's the surface, 0; at the surface, refused. (No
    /// diver needed to come back up. The depth counts from the water's surface, whatever its
    /// level: the same on the sea and a raised lake.)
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
    /// it that isn't `blocked`. (The surface is the water's body's, `surface_at`; the depth
    /// counts from it.)
    pub fn swim_step(&self, content: &Content, blocked: &[bool], from: (i32, i32), to: (i32, i32), depth: Level, can_dive: bool) -> Option<bool> {
        let (wet_from, wet_to) = (self.water_at(content, from.0, from.1), self.water_at(content, to.0, to.1));
        if !wet_from && !wet_to {
            return None;
        }
        let d = (to.0 - from.0, to.1 - from.1);
        let wet = if wet_to { to } else { from };
        let surface = self.surface_at(content, wet.0, wet.1).unwrap_or(crate::water::SEA);
        // the swimmer's level (in i32: never wrapping)
        let at = (surface as i32 + depth as i32).clamp(Level::MIN as i32, Level::MAX as i32) as Level;
        let level_with_surface = |c: (i32, i32), side: (i32, i32)| self.edge_level(c.0, c.1, side).is_some_and(|l| (l - surface as f32).abs() < 0.5);
        let ok = if wet_to {
            let floor_ok = self.ground_at(to.0, to.1).is_some_and(|f| f <= at);
            let onto = wet_from || (can_dive && depth == 0 && level_with_surface(from, d));
            onto && floor_ok && self.swim_free(content, to.0, to.1) && !self.wall_between(from, to, at)
        } else {
            let i = self.index(to.0, to.1);
            depth == 0 && i.is_some_and(|i| !blocked.get(i).copied().unwrap_or(true)) && level_with_surface(to, (-d.0, -d.1)) && !self.wall_between(from, to, surface)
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

    /// A lake raised on a plateau of grass at 3 (x 2 to 4): its sides' floors at 3, its middle
    /// (x 3) dug to 1, so its surface is at 3; a ditch of grass at 0 beside it at (1, 2).
    fn raised_lake() -> (WorldMap, Content) {
        let (_, c) = sea();
        let mut m = WorldMap::new("t", "Test", 7, 3, "grass");
        m.level.iter_mut().for_each(|l| *l = 3);
        let sea = m.terrain_index("sea");
        for z in 0..3 {
            for (x, floor) in [(2, 3), (3, 1), (4, 3)] {
                let i = m.index(x, z).unwrap();
                (m.terrain[i], m.level[i]) = (sea, floor);
            }
        }
        let ditch = m.index(1, 2).unwrap();
        m.level[ditch] = 0;
        (m, c)
    }

    /// On a raised lake the depth counts from its surface (3), not from 0: onto it from the
    /// plateau level with it (not from the ditch at 0), down to its dug floor at 1 and no
    /// deeper, its shallow sides walling the way under it, back up and ashore at its surface.
    #[test]
    fn on_a_raised_lake_the_depth_counts_from_its_surface() {
        let (m, c) = raised_lake();
        assert_eq!(m.surface_at(&c, 3, 1), Some(3));
        let blocked = m.blocked(&c);
        assert_eq!(m.swim_step(&c, &blocked, (1, 1), (2, 1), 0, true), Some(true), "from the plateau onto the water, level with it");
        assert_eq!(m.swim_step(&c, &blocked, (1, 2), (2, 2), 0, true), Some(false), "not from the ditch three levels under its surface");
        assert_eq!(m.swim_step(&c, &blocked, (2, 1), (3, 1), 0, true), Some(true), "on along the surface");
        assert_eq!(m.dive(&c, (2, 1), 0, true, -20), Err(Refusal::Floor), "its side's floor at its surface");
        let mut depth = 0;
        for want in [-1, -2] {
            depth = m.dive(&c, (3, 1), depth, true, -20).unwrap();
            assert_eq!(depth, want, "a level down at a time from its surface");
        }
        assert_eq!(m.dive(&c, (3, 1), depth, true, -20), Err(Refusal::Floor), "its floor at 1, two levels down");
        assert_eq!(m.swim_step(&c, &blocked, (3, 1), (4, 1), -1, true), Some(false), "its side's floor at 3 walls the way a level down");
        assert_eq!(m.swim_step(&c, &blocked, (3, 1), (3, 2), -2, true), Some(true), "as deep: on");
        assert_eq!(m.dive(&c, (3, 1), -1, true, 2), Err(Refusal::Limit), "the world's deepest level, 2, is a level under its surface");
        assert_eq!(m.dive(&c, (3, 1), 0, true, 2), Ok(-1));
        assert_eq!(m.rise(-1), Ok(0), "back up to its surface");
        assert_eq!(m.swim_step(&c, &blocked, (2, 1), (1, 1), -1, true), Some(false), "not ashore from under it");
        assert_eq!(m.swim_step(&c, &blocked, (2, 1), (1, 1), 0, true), Some(true), "ashore at its surface");
        assert_eq!(m.swim_step(&c, &blocked, (2, 2), (1, 2), 0, true), Some(false), "not down into the ditch");
    }
}
