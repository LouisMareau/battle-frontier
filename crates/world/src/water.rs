//! Where the water's surface is. A body of water is a 4-connected group of water cells (their
//! terrain's `walk` is "water"); its edge cells are those with a cell next to them on the map
//! that isn't water (the map's edge doesn't count), and its surface is the lowest level among
//! them (a body with none, its highest level). A water cell's own level is its floor, the
//! surface less its level its depth; a cell above the surface is dry bank. The sea: any other
//! cell under level 0 (the Abyss too) lies under a surface at 0, and so does a body whose
//! surface would be under it (it opens onto the sea). Map files don't change: it's all worked
//! out from the cells' levels and terrains.

use content::{Content, Level, ABYSS};

use crate::WorldMap;

/// The sea's surface: level 0.
pub const SEA: Level = 0;

impl WorldMap {
    /// Each cell's water surface (index = z * width + x, as the cells): its body's for a water
    /// cell (`water` module), the sea's (0) for any other cell under 0 or on the Abyss, none on
    /// dry ground at or above 0. Worked out for the whole map at once: a body's surface can
    /// move with an edit far from a cell (keep it while the cells' levels and terrains stay).
    pub fn water_surfaces(&self, content: &Content) -> Vec<Option<Level>> {
        let water = self.water_cells(content);
        let mut out: Vec<Option<Level>> = (0..self.level.len()).map(|i| (!water[i] && self.level[i] < SEA).then_some(SEA)).collect();
        let mut seen = vec![false; water.len()];
        let mut body = vec![];
        for start in 0..water.len() {
            if !water[start] || seen[start] {
                continue;
            }
            let surface = self.body_surface(&water, start, &mut seen, &mut body);
            for &i in &body {
                out[i] = Some(surface);
            }
        }
        out
    }

    /// One cell's water surface, as `water_surfaces` has it (its body alone worked out): what a
    /// swimmer there floats on (0 off the map, or on dry ground: none). Levels under the
    /// surface (a diver's depth, a swimming creature's) count from it.
    pub fn surface_at(&self, content: &Content, x: i32, z: i32) -> Option<Level> {
        let i = self.index(x, z)?;
        let water = self.water_cells(content);
        if !water[i] {
            return (self.level[i] < SEA).then_some(SEA);
        }
        Some(self.body_surface(&water, i, &mut vec![false; water.len()], &mut vec![]))
    }

    /// Which cells are water (their terrain's `walk` is "water"; never the Abyss).
    fn water_cells(&self, content: &Content) -> Vec<bool> {
        let kinds: Vec<bool> = self.terrains.iter().map(|id| content.terrains.get(id).is_some_and(|t| t.walk == "water")).collect();
        (0..self.level.len()).map(|i| self.level[i] != ABYSS && kinds.get(self.terrain[i] as usize).copied().unwrap_or(false)).collect()
    }

    /// The body of water cell `start` (its cells into `body`, marked `seen`) and its surface:
    /// its lowest edge cell's level, else its highest level, never under the sea's.
    fn body_surface(&self, water: &[bool], start: usize, seen: &mut [bool], body: &mut Vec<usize>) -> Level {
        let (w, h) = (self.width as i32, self.height as i32);
        body.clear();
        body.push(start);
        seen[start] = true;
        let (mut edge, mut high): (Option<Level>, Level) = (None, Level::MIN);
        let mut k = 0;
        while k < body.len() {
            let i = body[k];
            k += 1;
            let (x, z) = ((i % self.width) as i32, (i / self.width) as i32);
            high = high.max(self.level[i]);
            for (dx, dz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                let (nx, nz) = (x + dx, z + dz);
                if nx < 0 || nz < 0 || nx >= w || nz >= h {
                    continue;
                }
                let n = (nz * w + nx) as usize;
                if !water[n] {
                    edge = Some(edge.map_or(self.level[i], |e| e.min(self.level[i])));
                } else if !seen[n] {
                    seen[n] = true;
                    body.push(n);
                }
            }
        }
        // (under the sea's surface: at it)
        edge.unwrap_or(high).max(SEA)
    }
}

#[cfg(test)]
mod tests {
    use content::{Content, Space, Terrain};

    use super::*;

    fn content() -> Content {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        c.terrains.put(Terrain { id: "pond".into(), pattern: "water".into(), walk: "water".into(), ..Default::default() }, Space::Content);
        c
    }

    /// Paints `cells` as pond water.
    fn paint(map: &mut WorldMap, cells: &[(i32, i32)]) {
        let t = map.terrain_index("pond");
        for &(x, z) in cells {
            let i = map.index(x, z).unwrap();
            map.terrain[i] = t;
        }
    }

    fn at(map: &WorldMap, s: &[Option<Level>], x: i32, z: i32) -> Option<Level> {
        s[map.index(x, z).unwrap()]
    }

    #[test]
    fn dry_land_has_no_surface_and_the_sea_lies_at_0() {
        let c = content();
        let mut map = WorldMap::new("m", "M", 6, 4, "grass");
        map.level[0] = -3;
        map.level[1] = ABYSS;
        map.level[2] = 2;
        let s = map.water_surfaces(&c);
        assert_eq!(at(&map, &s, 0, 0), Some(0), "under 0: the sea");
        assert_eq!(at(&map, &s, 1, 0), Some(0), "the Abyss too");
        assert_eq!(at(&map, &s, 2, 0), None);
        assert_eq!(at(&map, &s, 3, 0), None, "dry at 0");
    }

    #[test]
    fn a_body_s_surface_is_its_lowest_edge_cell() {
        let c = content();
        // a lake on a plateau at 3, its middle dug down to 1, its rim at 3 and 4
        let mut map = WorldMap::new("m", "M", 7, 7, "grass");
        map.level.iter_mut().for_each(|l| *l = 3);
        let lake: Vec<(i32, i32)> = (1..6).flat_map(|z| (1..6).map(move |x| (x, z))).collect();
        paint(&mut map, &lake);
        for z in 2..5 {
            for x in 2..5 {
                map.set_level(x, z, 1);
            }
        }
        map.set_level(1, 1, 4);
        let s = map.water_surfaces(&c);
        assert!(lake.iter().all(|&(x, z)| at(&map, &s, x, z) == Some(3)), "{s:?}");
        assert_eq!(at(&map, &s, 0, 0), None, "the land round it");
        // a rim cell lowered to 2: the whole body's surface with it
        map.set_level(5, 3, 2);
        let s = map.water_surfaces(&c);
        assert!(lake.iter().all(|&(x, z)| at(&map, &s, x, z) == Some(2)));
    }

    #[test]
    fn bodies_apart_keep_their_own_surface_and_the_map_s_edge_is_no_edge() {
        let c = content();
        let mut map = WorldMap::new("m", "M", 8, 3, "grass");
        map.level.iter_mut().for_each(|l| *l = 2);
        // one pond at 1 inside, one along the map's west edge at 0 whose only land is east
        paint(&mut map, &[(5, 1), (6, 1)]);
        map.set_level(5, 1, 1);
        map.set_level(6, 1, 1);
        paint(&mut map, &[(0, 0), (0, 1), (0, 2)]);
        map.set_level(0, 0, 0);
        map.set_level(0, 1, 0);
        map.set_level(0, 2, 0);
        let s = map.water_surfaces(&c);
        assert_eq!(at(&map, &s, 5, 1), Some(1));
        assert_eq!(at(&map, &s, 0, 1), Some(0));
        // all water: no edge, its highest level
        let mut all = WorldMap::new("m", "M", 3, 3, "pond");
        all.level.iter_mut().for_each(|l| *l = 2);
        all.level[4] = -2;
        assert!(all.water_surfaces(&c).iter().all(|&l| l == Some(2)));
    }

    /// One cell's surface is the whole map's for it: every cell of a map with a raised lake, a
    /// pond, the sea and dry land.
    #[test]
    fn one_cell_s_surface_is_the_whole_map_s() {
        let c = content();
        let mut map = WorldMap::new("m", "M", 9, 6, "grass");
        map.level.iter_mut().for_each(|l| *l = 3);
        paint(&mut map, &[(1, 1), (2, 1), (3, 1), (1, 2), (2, 2), (3, 2), (1, 3), (2, 3), (3, 3), (6, 4)]);
        map.set_level(2, 2, 1);
        map.set_level(6, 4, -2);
        map.level[8] = -4;
        map.level[17] = ABYSS;
        let s = map.water_surfaces(&c);
        for z in 0..6 {
            for x in 0..9 {
                assert_eq!(map.surface_at(&c, x, z), at(&map, &s, x, z), "({x}, {z})");
            }
        }
        assert_eq!(map.surface_at(&c, 2, 2), Some(3), "the raised lake's, over its dug middle");
        assert_eq!(map.surface_at(&c, 6, 4), Some(0), "a pond under the sea's surface");
        assert_eq!(map.surface_at(&c, 9, 0), None, "off the map");
    }

    #[test]
    fn a_body_under_the_sea_s_surface_lies_at_0() {
        let c = content();
        let mut map = WorldMap::new("m", "M", 5, 1, "grass");
        map.level.iter_mut().for_each(|l| *l = -2);
        paint(&mut map, &[(1, 0), (2, 0)]);
        map.set_level(2, 0, -5);
        let s = map.water_surfaces(&c);
        assert!(s.iter().all(|&l| l == Some(0)), "{s:?}");
    }
}
