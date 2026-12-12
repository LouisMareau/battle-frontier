//! What paths and rivers do to the ground, and how deleting one gives it back. A stroke's
//! footprint is its chain (`curves::chain`), widened to `width` cells round its line and kept
//! on the map. A path paints its footprint with its style's terrain (the Ground tool's own
//! write); a river lowers its footprint with `WorldMap::dig`, a level a call, to one flat bed,
//! then floods it with its style's water terrain. Walls and fences leave the ground alone.
//!
//! The ground is never changed for good: before a path or river first covers a cell, what was
//! there (its terrain, top and voids) is kept in `WorldMap::under`, and every cell under
//! strokes is worked out again from that and the strokes on it whenever one of them changes.
//! So deleting a stroke gives back exactly the ground it covered (and keeps what other strokes
//! do there), and an edit is a delete and a redraw. A river's bed is flat because a body of
//! water has one surface (`water_surfaces`: its lowest edge cell): a river that stepped down
//! would be dry above its lowest cell. Its bed goes down to the lowest of its cells' tops and
//! of the surfaces of the water it runs into, and rivers that touch are one body, one bed.
//! Water a stroke covers (a pond, the sea, a river) stays as it is: a path fords it, a river
//! runs into it and is one body with it (so a pond above a bed the sea or the Abyss took down
//! shows dry above its surface till the river's gone). A hollow just under a river's bed,
//! opened by the dig, is sealed at the bed.
//!
//! Each change is all or nothing: a cell a path or river can't go on (the Abyss, a building;
//! for a river a ramp, or what `dig` refuses) puts everything back and says where.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use content::{Content, Level, Stroke, StrokeStyle, Under, Void, ABYSS};

use crate::curves::{self, Cell};
use crate::{NoDig, WorldMap};

/// Why a stroke's change to the ground was refused (nothing was changed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    /// the stroke's style
    pub style: String,
    /// the cell it couldn't go on
    pub at: Cell,
    pub why: &'static str,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "the {} can't go on {}, {}: {}", self.style, self.at.0, self.at.1, self.why)
    }
}

/// The cells a stroke covers on a map `w` by `h`, in (z, x) order: its chain, and for a stroke
/// two cells wide or more every cell whose middle is within `width` half cells (half its
/// width, in cells) of its line.
pub fn footprint(s: &Stroke, (w, h): (usize, usize)) -> Vec<Cell> {
    let on = |c: &Cell| c.0 >= 0 && c.1 >= 0 && (c.0 as usize) < w && (c.1 as usize) < h;
    let mut out: BTreeSet<(i32, i32)> = curves::chain(&s.points).into_iter().filter(on).map(|(x, z)| (z, x)).collect();
    if s.width >= 2 && !s.points.is_empty() {
        let r = s.width as i64;
        let (lo, hi) = s.points.iter().fold(([i32::MAX; 2], [i32::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
        let reach = s.width as i32;
        for z in (lo[1] - reach).div_euclid(2)..=(hi[1] + reach).div_euclid(2) {
            for x in (lo[0] - reach).div_euclid(2)..=(hi[0] + reach).div_euclid(2) {
                let c = [2 * x as i64 + 1, 2 * z as i64 + 1];
                let near = match s.points.len() {
                    1 => far2(c, s.points[0]) <= r * r,
                    _ => s.points.windows(2).any(|p| near_segment(c, p[0], p[1], r)),
                };
                if near && on(&(x, z)) {
                    out.insert((z, x));
                }
            }
        }
    }
    out.into_iter().map(|(z, x)| (x, z)).collect()
}

/// The squared distance (half cells) from `c` to the point `a`.
fn far2(c: [i64; 2], a: [i32; 2]) -> i64 {
    let (dx, dz) = (c[0] - a[0] as i64, c[1] - a[1] as i64);
    dx * dx + dz * dz
}

/// Is `c` within `r` of the segment `a`-`b` (half cells, exact)?
fn near_segment(c: [i64; 2], a: [i32; 2], b: [i32; 2], r: i64) -> bool {
    let (ax, az, bx, bz) = (a[0] as i64, a[1] as i64, b[0] as i64, b[1] as i64);
    let (dx, dz) = (bx - ax, bz - az);
    let len2 = dx * dx + dz * dz;
    let dot = (c[0] - ax) * dx + (c[1] - az) * dz;
    if len2 == 0 || dot <= 0 {
        return far2(c, a) <= r * r;
    }
    if dot >= len2 {
        return far2(c, b) <= r * r;
    }
    let cross = (c[0] - ax) * dz - (c[1] - az) * dx;
    cross * cross <= r * r * len2
}

/// A stroke's style, if it changes the ground (a path's or a river's).
fn grounding<'a>(styles: &'a BTreeMap<String, StrokeStyle>, s: &Stroke) -> Option<&'a StrokeStyle> {
    styles.get(&s.style).filter(|st| st.grounds())
}

impl WorldMap {
    /// Draws a stroke: adds it and lays its ground. Its index in `strokes` (the last), or why
    /// not (and nothing changed).
    pub fn add_stroke(&mut self, content: &Content, s: Stroke) -> Result<usize, Refused> {
        let touched = self.ground_print(content, &s);
        self.strokes.push(s);
        let kept = self.strokes.len() - 1;
        self.change_strokes(content, &touched, |m| m.strokes.truncate(kept)).map(|()| kept)
    }

    /// Deletes stroke `i` and gives back the ground it covered (where no other stroke changes
    /// it). The stroke, or why not (and nothing changed).
    pub fn remove_stroke(&mut self, content: &Content, i: usize) -> Result<Stroke, Refused> {
        let s = self.strokes.remove(i);
        let touched = self.ground_print(content, &s);
        let back = s.clone();
        self.change_strokes(content, &touched, move |m| m.strokes.insert(i, back)).map(|()| s)
    }

    /// Changes stroke `i` to `s` (a point moved, its width): its old ground given back, its new
    /// one laid, as a delete and a redraw. Why not (and nothing changed).
    pub fn replace_stroke(&mut self, content: &Content, i: usize, s: Stroke) -> Result<(), Refused> {
        let mut touched = self.ground_print(content, &self.strokes[i]);
        touched.extend(self.ground_print(content, &s));
        let old = std::mem::replace(&mut self.strokes[i], s);
        self.change_strokes(content, &touched, move |m| m.strokes[i] = old)
    }

    /// The cells a stroke changes the ground of: a path's or a river's footprint, else none.
    fn ground_print(&self, content: &Content, s: &Stroke) -> Vec<Cell> {
        match grounding(&content.world().strokes.0, s) {
            Some(_) => footprint(s, (self.width, self.height)),
            None => vec![],
        }
    }

    /// Works the ground under the strokes out again on `touched` and on everything a stroke
    /// there reaches; on a refusal puts the ground, `under` and (with `undo`) the strokes back.
    fn change_strokes(&mut self, content: &Content, touched: &[Cell], undo: impl FnOnce(&mut WorldMap)) -> Result<(), Refused> {
        let styles = content.world().strokes.0;
        let cells = self.stroke_reach(&styles, touched);
        let saved: Vec<(u16, Level, Vec<Void>)> = cells.iter().map(|&(x, z)| self.cell_state(x, z)).collect();
        let (under, terrains) = (self.under.clone(), self.terrains.len());
        match self.reground(content, &styles, &cells) {
            Ok(()) => {
                self.drop_unused_terrains(&styles, terrains);
                Ok(())
            }
            Err(e) => {
                for (&(x, z), (t, l, v)) in cells.iter().zip(saved) {
                    self.set_cell_state(x, z, t, l, &v);
                }
                self.under = under;
                self.terrains.truncate(terrains);
                undo(self);
                Err(e)
            }
        }
    }

    /// The cells to work out again for a change on `touched`: those, and the whole footprint of
    /// every path or river on one of them (a river beside one too: rivers that touch share a
    /// bed), over and over, in (z, x) order.
    fn stroke_reach(&self, styles: &BTreeMap<String, StrokeStyle>, touched: &[Cell]) -> Vec<Cell> {
        let mut set: BTreeSet<(i32, i32)> = touched.iter().map(|&(x, z)| (z, x)).collect();
        let prints: Vec<(bool, Vec<Cell>)> = self
            .strokes
            .iter()
            .filter_map(|s| grounding(styles, s).map(|st| (st.kind == "river", footprint(s, (self.width, self.height)))))
            .collect();
        let mut taken = vec![false; prints.len()];
        loop {
            let mut grew = false;
            for (k, (river, cells)) in prints.iter().enumerate() {
                let reached = |&(x, z): &Cell| set.contains(&(z, x)) || (*river && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|d| set.contains(&(z + d.1, x + d.0))));
                if !taken[k] && cells.iter().any(reached) {
                    taken[k] = true;
                    grew = true;
                    set.extend(cells.iter().map(|&(x, z)| (z, x)));
                }
            }
            if !grew {
                return set.into_iter().map(|(z, x)| (x, z)).collect();
            }
        }
    }

    /// The ground of `cells` (a whole `stroke_reach`) from what's under them and the strokes on
    /// them: each put back as it was before any stroke, what's under a newly covered one kept,
    /// the record of one no stroke covers any more dropped; then the paths, then the rivers.
    fn reground(&mut self, content: &Content, styles: &BTreeMap<String, StrokeStyle>, cells: &[Cell]) -> Result<(), Refused> {
        let mut under: BTreeMap<(i32, i32), Under> = std::mem::take(&mut self.under).into_iter().map(|u| (u.key(), u)).collect();
        for &(x, z) in cells {
            if let Some(u) = under.get(&(z, x)) {
                let t = self.terrain_index(&u.terrain);
                let voids: Vec<Void> = u.voids.iter().map(|v| Void { at: [x, z], from: v[0], to: v[1] }).collect();
                self.set_cell_state(x, z, t, u.level, &voids);
            }
        }
        let set: BTreeSet<Cell> = cells.iter().copied().collect();
        // the paths and rivers on these cells, each with its cells among them
        let mut paths: Vec<(&StrokeStyle, String, Vec<Cell>)> = vec![];
        let mut rivers: Vec<(&StrokeStyle, String, Vec<Cell>)> = vec![];
        for s in &self.strokes {
            let Some(st) = grounding(styles, s) else { continue };
            let mine: Vec<Cell> = footprint(s, (self.width, self.height)).into_iter().filter(|c| set.contains(c)).collect();
            if !mine.is_empty() {
                let list = if st.kind == "river" { &mut rivers } else { &mut paths };
                list.push((st, s.style.clone(), mine));
            }
        }
        let covered: BTreeSet<Cell> = paths.iter().chain(&rivers).flat_map(|p| p.2.iter().copied()).collect();
        for &(x, z) in cells {
            if !covered.contains(&(x, z)) {
                under.remove(&(z, x));
            } else if let std::collections::btree_map::Entry::Vacant(e) = under.entry((z, x)) {
                let i = self.index(x, z).expect("a footprint is on the map");
                let voids = self.voids_at(x, z).iter().map(|v| [v.from, v.to]).collect();
                e.insert(Under { at: [x, z], terrain: self.terrains[self.terrain[i] as usize].clone(), level: self.level[i], voids });
            }
        }
        self.under = under.into_values().collect();
        let wet: BTreeSet<Cell> = rivers.iter().flat_map(|r| r.2.iter().copied()).collect();
        for (st, style, mine) in &paths {
            let t = self.terrain_index(&st.terrain);
            // (a river over the path wins there)
            for &(x, z) in mine.iter().filter(|c| !wet.contains(c)) {
                let refuse = |why| Refused { style: style.clone(), at: (x, z), why };
                match self.diggable(x, z, content) {
                    Err(NoDig::Ramp) | Ok(()) => {}
                    // forded: so a path drawn where a river ran still lies there once the river's gone
                    Err(NoDig::Water) => continue,
                    Err(e) => return Err(refuse(e.why())),
                }
                let i = self.index(x, z).expect("a footprint is on the map");
                self.terrain[i] = t;
            }
        }
        self.flood(content, &rivers, &wet)
    }

    /// Lays the rivers among the cells worked out: each body of them (river cells that touch)
    /// dug down to one flat bed with `dig`, then flooded with its rivers' water.
    fn flood(&mut self, content: &Content, rivers: &[(&StrokeStyle, String, Vec<Cell>)], wet: &BTreeSet<Cell>) -> Result<(), Refused> {
        if wet.is_empty() {
            return Ok(());
        }
        let min_level = content.world().min_level;
        let surfaces = self.water_surfaces(content);
        let style_of = |c: Cell| rivers.iter().find(|r| r.2.contains(&c)).expect("a wet cell is a river's");
        let mut seen: BTreeSet<Cell> = BTreeSet::new();
        for &start in wet {
            if !seen.insert(start) {
                continue;
            }
            // the body: river cells that touch, in the order found
            let mut body = vec![start];
            let mut k = 0;
            while k < body.len() {
                let (x, z) = body[k];
                k += 1;
                for n in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                    if wet.contains(&n) && seen.insert(n) {
                        body.push(n);
                    }
                }
            }
            body.sort_by_key(|&(x, z)| (z, x));
            // water there already (a pond, the sea) is left as it is: the river runs into it
            let water = |m: &WorldMap, (x, z): Cell| m.terrain_at(x, z).and_then(|t| content.terrains.get(t)).is_some_and(|t| t.walk == "water");
            body.retain(|&c| !water(self, c) || self.level_at(c.0, c.1) == Some(ABYSS));
            // its bed: the lowest of its tops and of the surfaces of the water in it or beside it
            let mut bed = Level::MAX;
            for &(x, z) in &body {
                // (a cell that needn't go down still takes no river where it couldn't be dug)
                if let Err(e) = self.diggable(x, z, content) {
                    let r = style_of((x, z));
                    return Err(Refused { style: r.1.clone(), at: (x, z), why: e.why() });
                }
                let top = self.level_at(x, z).expect("a footprint is on the map");
                bed = bed.min(top);
                for n in [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)] {
                    let dry_river = wet.contains(&n) && !water(self, n);
                    if let Some(s) = self.index(n.0, n.1).filter(|_| !dry_river).and_then(|i| surfaces[i]) {
                        bed = bed.min(s);
                    }
                }
            }
            if body.is_empty() {
                continue;
            }
            if bed < min_level {
                let r = style_of(body[0]);
                return Err(Refused { style: r.1.clone(), at: body[0], why: NoDig::BelowMin.why() });
            }
            for &(x, z) in &body {
                while let Some(top) = self.level_at(x, z).filter(|&top| top > bed) {
                    if let Err(e) = self.dig(x, z, top - 1, min_level, content) {
                        let r = style_of((x, z));
                        return Err(Refused { style: r.1.clone(), at: (x, z), why: e.why() });
                    }
                }
                // a hollow just under the bed opens into it as the top comes down onto its
                // ceiling (`dig`): the bed is ground, so it's sealed again at the bed
                if self.level_at(x, z).is_some_and(|top| top < bed) {
                    self.set_level(x, z, bed);
                }
            }
            for &c in &body {
                let t = self.terrain_index(&style_of(c).0.terrain);
                let i = self.index(c.0, c.1).expect("a footprint is on the map");
                self.terrain[i] = t;
            }
        }
        Ok(())
    }

    /// A cell's terrain index, top and voids.
    fn cell_state(&self, x: i32, z: i32) -> (u16, Level, Vec<Void>) {
        let i = self.index(x, z).expect("a footprint is on the map");
        (self.terrain[i], self.level[i], self.voids_at(x, z).to_vec())
    }

    /// Puts a cell back as it was (`cell_state`, or what `under` kept): its top with
    /// `set_level`, then exactly its voids.
    fn set_cell_state(&mut self, x: i32, z: i32, terrain: u16, level: Level, voids: &[Void]) {
        let Some(i) = self.index(x, z) else { return };
        self.terrain[i] = terrain;
        self.set_level(x, z, level);
        let range = self.voids_range(x, z);
        self.voids.splice(range, voids.iter().copied());
    }

    /// Drops the last terrains of the map's list while no cell uses them and they are a path's
    /// or a river's (or were added by a change taken back: past `kept`), so a stroke drawn and
    /// deleted leaves the list as it found it.
    fn drop_unused_terrains(&mut self, styles: &BTreeMap<String, StrokeStyle>, kept: usize) {
        while let Some(last) = self.terrains.last() {
            let n = (self.terrains.len() - 1) as u16;
            let strokes_own = styles.values().any(|st| st.grounds() && &st.terrain == last);
            let used = self.terrain.contains(&n) || self.under.iter().any(|u| &u.terrain == last);
            if used || !(strokes_own || self.terrains.len() > kept) || self.terrains.len() == 1 {
                break;
            }
            self.terrains.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use content::{Building, Floor, Placed, Prop, Ramp, Space, Terrain, Void};

    use super::*;
    use crate::Rng;

    fn content() -> Content {
        let mut c = Content::default();
        for (id, walk) in [("grass", "walk"), ("dirt", "walk"), ("water", "water"), ("pond", "water"), ("ocean", "water")] {
            c.terrains.put(Terrain { id: id.into(), name: id.into(), pattern: id.into(), walk: walk.into(), ..Default::default() }, Space::Content);
        }
        c.props.put(Prop { id: "stone".into(), name: "Stone".into(), footprint: [1, 1], ..Default::default() }, Space::Content);
        c
    }

    fn stroke(style: &str, width: u8, points: &[[i32; 2]]) -> Stroke {
        Stroke { style: style.into(), points: points.to_vec(), width, ..Default::default() }
    }

    /// The half-cell point at a cell's middle.
    fn mid(x: i32, z: i32) -> [i32; 2] {
        [2 * x + 1, 2 * z + 1]
    }

    /// 16 by 12 of grass at level 2: a hill four high over x 9 to 11 (a hollow under its top
    /// at 10, 5 and a low one at 9, 5), a pond a level down at 13 to 14, 9 to 10, the Abyss at
    /// 0, 0, a building on 14, 1, a ramp on 14, 4 and a stone on the hill at 10, 8.
    fn field() -> WorldMap {
        let mut m = WorldMap::new("field", "Field", 16, 12, "grass");
        m.level.iter_mut().for_each(|l| *l = 2);
        for z in 0..12 {
            for x in 9..12 {
                m.set_level(x, z, 4);
            }
        }
        m.voids = vec![Void { at: [9, 5], from: 0, to: 1 }, Void { at: [10, 5], from: 2, to: 3 }];
        let pond = m.terrain_index("pond");
        for (x, z) in [(13, 9), (14, 9), (13, 10), (14, 10)] {
            let i = m.index(x, z).unwrap();
            (m.terrain[i], m.level[i]) = (pond, 1);
        }
        m.level[0] = content::ABYSS;
        m.buildings.push(Building { id: "hut".into(), name: "Hut".into(), at: [14, 1], level: 2, cells: vec!["#".into()], floors: vec![Floor::default()], ..Default::default() });
        m.ramps.push(Ramp { at: [14, 4], size: [1, 1], up: "w".into(), ..Default::default() });
        m.props.push(Placed { prop: "stone".into(), at: [10.5, 8.5], level: 4, ..Default::default() });
        m
    }

    /// The map as saved (its record and chunk files) and as held: every list a stroke can touch,
    /// the cells' terrains by name (an unused terrain left in the map's list isn't saved).
    fn snap(m: &WorldMap) -> String {
        let (header, chunks) = m.records();
        let mut strokes = m.strokes.clone();
        strokes.sort();
        let chunks: Vec<String> = chunks.iter().map(content::to_text).collect();
        let terrain: Vec<&str> = m.terrain.iter().map(|&t| m.terrains[t as usize].as_str()).collect();
        format!("{}\n{chunks:?}\n{terrain:?}\n{:?}\n{:?}\n{:?}\n{strokes:?}", content::to_text(&header), m.level, m.voids, m.under)
    }

    /// `snap`, and the map's list of terrains as it was: a stroke drawn and deleted leaves it so.
    fn exact(m: &WorldMap) -> String {
        format!("{}\n{:?}\n{:?}", snap(m), m.terrains, m.terrain)
    }

    fn chunked(mut m: WorldMap) -> WorldMap {
        m.chunk = content::CHUNK;
        m
    }

    /// A row along the hill's foot.
    fn row_path() -> Stroke {
        stroke("path", 1, &[mid(1, 2), mid(8, 2)])
    }

    /// Three cells wide, slanting down the field's west.
    fn wide_path() -> Stroke {
        stroke("path", 3, &[mid(1, 7), mid(6, 9)])
    }

    /// Across the field and over the hill (through both hollows).
    fn hill_river() -> Stroke {
        stroke("river", 1, &[mid(1, 5), mid(14, 5)])
    }

    /// Down from the hill river into the pond's side.
    fn pond_river() -> Stroke {
        stroke("river", 1, &[mid(12, 5), mid(12, 9)])
    }

    fn drawn(mut m: WorldMap, c: &Content, strokes: &[Stroke]) -> WorldMap {
        for s in strokes {
            m.add_stroke(c, s.clone()).unwrap_or_else(|e| panic!("{e}"));
        }
        m
    }

    fn wet(m: &WorldMap, c: &Content, cells: &[Cell]) -> Vec<Option<Level>> {
        let surfaces = m.water_surfaces(c);
        cells.iter().map(|&(x, z)| surfaces[m.index(x, z).unwrap()]).collect()
    }

    /// Each stroke, and all of them, drawn then deleted (in the order drawn, and back to front)
    /// leave the map as it was, byte for byte, as rows and in chunks.
    #[test]
    fn draw_then_delete_gives_the_map_back() {
        let c = content();
        let all = [row_path(), wide_path(), hill_river(), pond_river()];
        for base in [field(), chunked(field())] {
            let was = exact(&base);
            for s in &all {
                let mut m = drawn(base.clone(), &c, std::slice::from_ref(s));
                assert_ne!(snap(&m), was, "{s:?} changed nothing");
                m.remove_stroke(&c, 0).unwrap();
                assert_eq!(exact(&m), was, "{s:?}");
            }
            let mut m = drawn(base.clone(), &c, &all);
            while !m.strokes.is_empty() {
                m.remove_stroke(&c, 0).unwrap();
            }
            assert_eq!(exact(&m), was, "deleted first to last");
            let mut m = drawn(base.clone(), &c, &all);
            while let Some(last) = m.strokes.len().checked_sub(1) {
                m.remove_stroke(&c, last).unwrap();
            }
            assert_eq!(exact(&m), was, "deleted last to first");
        }
    }

    /// A path paints the cells it covers (a wide one more than its chain) with its terrain and
    /// keeps what they were; their levels stay.
    #[test]
    fn a_path_paints_its_cells_and_keeps_what_was_there() {
        let c = content();
        let m = drawn(field(), &c, &[row_path()]);
        assert!((1..=8).all(|x| m.terrain_at(x, 2) == Some("dirt") && m.level_at(x, 2) == Some(2)));
        assert_eq!(m.terrain_at(1, 1), Some("grass"));
        assert_eq!(m.under.len(), 8);
        assert!(m.under.iter().all(|u| u.terrain == "grass" && u.level == 2 && u.voids.is_empty() && u.at[1] == 2));
        let wide = wide_path();
        let print = footprint(&wide, (16, 12));
        assert!(print.len() > curves::chain(&wide.points).len());
        let m = drawn(field(), &c, &[wide]);
        assert!(print.iter().all(|&(x, z)| m.terrain_at(x, z) == Some("dirt")));
        assert_eq!(m.under.len(), print.len());
        assert_eq!(m.terrains, ["grass", "pond", "dirt"]);
        // across the pond: it fords it, the pond stays
        let m = drawn(field(), &c, &[stroke("path", 1, &[mid(12, 10), mid(15, 10)])]);
        let row: Vec<_> = (12..16).map(|x| (m.terrain_at(x, 10).unwrap(), m.level_at(x, 10).unwrap())).collect();
        assert_eq!(row, [("dirt", 2), ("pond", 1), ("pond", 1), ("dirt", 2)]);
    }

    /// A river over the hill is dug down to one flat bed at the lowest of its cells, all of it
    /// water at that one surface; the hollow the dig met is gone, the one under the bed stays,
    /// and the hill beside it is as it was.
    #[test]
    fn a_river_digs_one_flat_bed_and_all_of_it_is_wet() {
        let c = content();
        let r = hill_river();
        let cells = footprint(&r, (16, 12));
        let m = drawn(field(), &c, &[r]);
        assert!(cells.iter().all(|&(x, z)| m.level_at(x, z) == Some(2) && m.terrain_at(x, z) == Some("water")), "{:?}", m.level);
        assert!(wet(&m, &c, &cells).iter().all(|&s| s == Some(2)));
        assert_eq!(m.voids_at(9, 5), &[Void { at: [9, 5], from: 0, to: 1 }][..]);
        assert!(m.voids_at(10, 5).is_empty());
        assert!((9..12).all(|x| m.level_at(x, 4) == Some(4) && m.level_at(x, 6) == Some(4)));
        let under = m.under.iter().find(|u| u.at == [10, 5]).unwrap();
        assert_eq!((under.terrain.as_str(), under.level, &under.voids[..]), ("grass", 4, &[[2, 3]][..]));
    }

    /// Rivers that touch are one body with one bed, down to the pond they run into, whose
    /// surface stays; deleting one gives the other its own bed back, as if drawn alone.
    #[test]
    fn rivers_that_touch_share_a_bed_and_a_pond_keeps_its_surface() {
        let c = content();
        let pond: Vec<Cell> = vec![(13, 9), (14, 9), (13, 10), (14, 10)];
        let was = wet(&field(), &c, &pond);
        assert_eq!(was, [Some(1); 4]);
        let m = drawn(field(), &c, &[hill_river(), pond_river()]);
        let cells: BTreeSet<Cell> = footprint(&hill_river(), (16, 12)).into_iter().chain(footprint(&pond_river(), (16, 12))).collect();
        assert!(cells.iter().all(|&(x, z)| m.level_at(x, z) == Some(1)), "{:?} {:?}", cells, m.level);
        assert!(wet(&m, &c, &cells.iter().copied().collect::<Vec<_>>()).iter().all(|&s| s == Some(1)));
        assert_eq!(wet(&m, &c, &pond), was);
        assert!(pond.iter().all(|&(x, z)| m.level_at(x, z) == Some(1) && m.terrain_at(x, z) == Some("pond")));
        let mut one = m.clone();
        one.remove_stroke(&c, 1).unwrap();
        assert_eq!(snap(&one), snap(&drawn(field(), &c, &[hill_river()])));
        let mut other = m;
        other.remove_stroke(&c, 0).unwrap();
        assert_eq!(snap(&other), snap(&drawn(field(), &c, &[pond_river()])));
    }

    /// A river into the sea goes down to the sea's surface (0), the sea it covers left as it
    /// is, and comes back up when deleted.
    #[test]
    fn a_river_into_the_sea_goes_down_to_its_surface() {
        let c = content();
        let mut base = WorldMap::new("coast", "Coast", 10, 6, "grass");
        base.level.iter_mut().for_each(|l| *l = 2);
        let ocean = base.terrain_index("ocean");
        for x in 0..10 {
            let i = base.index(x, 5).unwrap();
            (base.terrain[i], base.level[i]) = (ocean, -3);
        }
        let r = stroke("river", 2, &[mid(4, 0), mid(4, 4)]);
        let cells = footprint(&r, (10, 6));
        assert!(cells.iter().any(|c| c.1 == 5), "the wide river's end reaches into the sea");
        let mut m = drawn(base.clone(), &c, &[r]);
        assert!(cells.iter().all(|&(x, z)| m.level_at(x, z) == Some(if z == 5 { -3 } else { 0 })), "{:?}", m.level);
        assert!(cells.iter().all(|&(x, z)| m.terrain_at(x, z) == Some(if z == 5 { "ocean" } else { "water" })));
        assert!(wet(&m, &c, &cells).iter().all(|&s| s == Some(0)));
        m.remove_stroke(&c, 0).unwrap();
        assert_eq!(snap(&m), snap(&base));
    }

    /// A path and a river crossing: water where they cross, the path's dirt elsewhere; deleted
    /// in either order, the ground comes back.
    #[test]
    fn a_path_and_a_river_crossing_come_off_in_either_order() {
        let c = content();
        let path = || stroke("path", 1, &[mid(4, 1), mid(4, 10)]);
        let was = snap(&field());
        let m = drawn(field(), &c, &[path(), hill_river()]);
        assert_eq!((m.terrain_at(4, 5), m.terrain_at(4, 4), m.terrain_at(4, 6)), (Some("water"), Some("dirt"), Some("dirt")));
        for first in [0, 1] {
            let mut n = m.clone();
            n.remove_stroke(&c, first).unwrap();
            n.remove_stroke(&c, 0).unwrap();
            assert_eq!(snap(&n), was, "{first} first");
        }
        let mut n = m;
        n.remove_stroke(&c, 1).unwrap();
        assert_eq!(snap(&n), snap(&drawn(field(), &c, &[path()])));
    }

    /// Changing a stroke (a point moved, its width) gives what deleting it and drawing the new
    /// one gives.
    #[test]
    fn an_edit_is_a_delete_and_a_redraw() {
        let c = content();
        let others = [row_path(), hill_river(), pond_river(), wide_path()];
        let edits = [
            (1, stroke("river", 2, &[mid(1, 6), mid(8, 6), mid(8, 3)])),
            (2, stroke("river", 1, &[mid(12, 5), mid(12, 8)])),
            (0, stroke("path", 2, &[mid(1, 2), mid(7, 4)])),
            (3, stroke("path", 1, &[mid(1, 7), mid(6, 9)])),
            (1, stroke("path", 1, &[mid(1, 5), mid(8, 5)])),
        ];
        for base in [field(), chunked(field())] {
            let m = drawn(base, &c, &others);
            for (i, s) in &edits {
                let mut edited = m.clone();
                edited.replace_stroke(&c, *i, s.clone()).unwrap();
                let mut redrawn = m.clone();
                redrawn.remove_stroke(&c, *i).unwrap();
                redrawn.add_stroke(&c, s.clone()).unwrap();
                assert_eq!(snap(&edited), snap(&redrawn), "{i}: {s:?}");
            }
        }
    }

    /// A path or river over what it can't go on changes nothing and says where and why: the
    /// map, `under`, its terrains and the strokes are as they were.
    #[test]
    fn a_refused_stroke_changes_nothing() {
        let c = content();
        let m = drawn(field(), &c, &[row_path(), hill_river()]);
        let was = snap(&m);
        let cases = [
            (stroke("path", 1, &[mid(13, 1), mid(15, 1)]), (14, 1), NoDig::Building.why()),
            (stroke("path", 1, &[mid(0, 0), mid(0, 3)]), (0, 0), NoDig::Abyss.why()),
            (stroke("river", 1, &[mid(14, 2), mid(14, 4)]), (14, 4), NoDig::Ramp.why()),
            (stroke("river", 1, &[mid(7, 8), mid(10, 8)]), (10, 8), NoDig::StoodOn.why()),
        ];
        for (s, at, why) in cases {
            let mut n = m.clone();
            let e = n.add_stroke(&c, s.clone()).map(|_| format!("DEBUG {s:?} {:?}", footprint(&s, (16, 12)))).unwrap_err();
            assert_eq!((e.at, e.why), (at, why), "{s:?}");
            assert_eq!(snap(&n), was, "{s:?}");
            let mut n = m.clone();
            assert!(n.replace_stroke(&c, 1, s.clone()).is_err(), "{s:?}");
            assert_eq!(snap(&n), was, "replaced by {s:?}");
        }
        // a river whose bed would be under the world's lowest level
        let mut low = c.clone();
        low.settings.put(content::Settings { min_level: 3, ..Default::default() }, Space::Content);
        let mut n = m.clone();
        let e = n.add_stroke(&low, stroke("river", 1, &[mid(2, 3), mid(4, 3)])).unwrap_err();
        assert_eq!(e.why, NoDig::BelowMin.why());
        assert_eq!(snap(&n), was);
    }

    /// Walls and fences lay pieces, not ground: nothing kept under them, nothing changed.
    #[test]
    fn walls_and_fences_leave_the_ground_alone() {
        let c = content();
        let base = field();
        let mut m = drawn(base.clone(), &c, &[stroke("wall", 1, &[mid(1, 3), mid(12, 3)]), stroke("fence", 1, &[mid(1, 8), mid(8, 8)])]);
        assert!(m.under.is_empty());
        assert_eq!((&m.terrain, &m.level, &m.voids, &m.terrains), (&base.terrain, &base.level, &base.voids, &base.terrains));
        m.remove_stroke(&c, 0).unwrap();
        m.remove_stroke(&c, 0).unwrap();
        assert_eq!(snap(&m), snap(&base));
    }

    /// The ground a cell had on `base`: its terrain, top and voids.
    fn ground(m: &WorldMap, x: i32, z: i32) -> (String, Level, Vec<[Level; 2]>) {
        let i = m.index(x, z).unwrap();
        (m.terrains[m.terrain[i] as usize].clone(), m.level[i], m.voids_at(x, z).iter().map(|v| [v.from, v.to]).collect())
    }

    /// Random strokes drawn, edited and deleted: a refusal changes nothing, a cell no stroke
    /// keeps anything of is as it was, what's kept under a cell is what it was, an edit is a
    /// delete and a redraw, and once all are deleted the map is as it was.
    #[test]
    fn random_strokes_always_give_the_ground_back() {
        let c = content();
        let base = field();
        let was = exact(&base);
        let mut rng = Rng::new(17);
        let mut pick = move |n: i32| ((rng.next() * n as f32) as i32).min(n - 1);
        let new = |pick: &mut dyn FnMut(i32) -> i32| {
            let style = ["path", "river", "wall"][pick(3) as usize];
            let points: Vec<[i32; 2]> = (0..1 + pick(3)).map(|_| [pick(32), pick(24)]).collect();
            stroke(style, 1 + pick(2) as u8, &points)
        };
        for round in 0..60 {
            let mut m = base.clone();
            for _ in 0..6 {
                let s = new(&mut pick);
                let before = snap(&m);
                if m.add_stroke(&c, s.clone()).is_err() {
                    assert_eq!(snap(&m), before, "round {round}: {s:?}");
                }
                // every cell a river floods is under its water's surface (none is a dry bank;
                // the pond it runs into is as the water rules make it)
                let surfaces = m.water_surfaces(&c);
                for r in m.strokes.iter().filter(|s| s.style == "river") {
                    for (x, z) in footprint(r, (16, 12)).into_iter().filter(|&(x, z)| base.terrain_at(x, z) != Some("pond")) {
                        let i = m.index(x, z).unwrap();
                        assert!(surfaces[i].is_some_and(|s| m.level[i] <= s), "round {round}: {x}, {z} of {r:?} is dry");
                    }
                }
                let kept: BTreeMap<(i32, i32), &Under> = m.under.iter().map(|u| (u.key(), u)).collect();
                for z in 0..12 {
                    for x in 0..16 {
                        let had = ground(&base, x, z);
                        match kept.get(&(z, x)) {
                            Some(u) => assert_eq!((u.terrain.clone(), u.level, u.voids.clone()), had, "round {round}: under {x}, {z}"),
                            None => assert_eq!(ground(&m, x, z), had, "round {round}: {x}, {z} changed with nothing kept"),
                        }
                    }
                }
            }
            if !m.strokes.is_empty() {
                let i = pick(m.strokes.len() as i32) as usize;
                let s = new(&mut pick);
                let mut edited = m.clone();
                let mut redrawn = m.clone();
                let e = edited.replace_stroke(&c, i, s.clone());
                let r = redrawn.remove_stroke(&c, i).and_then(|_| redrawn.add_stroke(&c, s.clone()));
                match (e, r) {
                    (Ok(()), Ok(_)) => assert_eq!(snap(&edited), snap(&redrawn), "round {round}: {i} to {s:?}"),
                    (Err(_), _) => assert_eq!(snap(&edited), snap(&m), "round {round}"),
                    (Ok(()), Err(e)) => panic!("round {round}: the edit went but the redraw didn't: {e}
{:?}
{i} to {s:?}", m.strokes),
                }
            }
            while !m.strokes.is_empty() {
                let i = pick(m.strokes.len() as i32) as usize;
                m.remove_stroke(&c, i).unwrap_or_else(|e| panic!("round {round}: {e}"));
            }
            assert_eq!(exact(&m), was, "round {round}");
        }
    }
}

