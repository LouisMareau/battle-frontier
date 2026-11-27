//! Ramps on maps: a row of cells along the top of a step in the ground (one cell deep, as long
//! as the step lets it be) whose ground goes down from their level to the level below, flush
//! with the ground at their foot. One level only: 2 down to 1, never 2 down to 0. The cells keep
//! their level (the upper one) and their terrain; the engine shapes their ground
//! (`world::ramps`), a little uneven, each ramp its own way.

use serde::{Deserialize, Serialize};

use crate::building::side_step;
use crate::model::{Level, Void, ABYSS, FLOOR_LEVELS};

/// How uneven a new ramp's ground is (`Ramp::rough`).
pub const ROUGH: f64 = 0.5;

/// The ways a prop lies along the length of a ramp (`RampFit::along`).
pub const ALONG: [&str; 2] = ["stretch", "repeat"];

/// How high a prop made to lie along ramps rises when its record doesn't say (a level, as
/// the world's settings have it by default: one cell).
pub const RISE: f64 = 1.0;

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ramp {
    /// its north-west cell
    pub at: [i32; 2],
    /// the cells it covers, along x and z: one deep up its way, as long as it is along the step
    pub size: [u16; 2],
    /// the way it rises, from its foot to its top: "n", "e", "s" or "w"
    pub up: String,
    /// how uneven its ground is: 0 (smooth) to 1
    pub rough: f64,
    /// its unevenness's own: the same seed, the same bumps
    pub seed: u32,
    /// the dug floor it lies on (a tunnel's or a cavern's: its cells' voids' `from`), going
    /// down to the floor a level lower past its foot (another void's, or the ground's); none:
    /// on its cells' top, as every ramp was before ground was dug
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floor: Option<Level>,
}

impl Default for Ramp {
    fn default() -> Ramp {
        Ramp { at: [0, 0], size: [1, 1], up: "n".into(), rough: ROUGH, seed: 0, floor: None }
    }
}

/// The floors of a cell as an underground ramp sees them, lowest first: each void's (its
/// floor and the room above it, in levels), then the cell's top (`None`: open to the sky; the
/// Abyss's too). None off the map.
pub type Floors = Option<Vec<(Level, Option<Level>)>>;

/// A cell's floors (`Floors`) from its top and its voids (lowest first).
pub fn floors_of(top: Level, voids: &[Void]) -> Vec<(Level, Option<Level>)> {
    let dug = if top == ABYSS { &[][..] } else { voids };
    dug.iter().map(|v| (v.from, Some(v.to.saturating_sub(v.from)))).chain([(top, None)]).collect()
}

/// The room a dug floor needs above it to be walked on (`world::HEADROOM`).
const HEADROOM: i32 = FLOOR_LEVELS as i32;

/// The top among a cell's floors.
fn top_of(floors: &[(Level, Option<Level>)]) -> Option<Level> {
    floors.iter().find(|f| f.1.is_none()).map(|f| f.0)
}

/// Why a cell can't be the foot of an underground ramp coming down to level `l` (None: it
/// can: a dug floor there with room to walk, or ground on that level).
fn no_foot(floors: &Floors, l: Level, x: i32, z: i32) -> Option<String> {
    let Some(fl) = floors else { return Some("its foot is past the map's edge".into()) };
    if top_of(fl) == Some(ABYSS) {
        return Some(format!("past its foot is the Abyss (at {x}, {z})"));
    }
    match fl.iter().find(|f| f.0 == l) {
        None => Some(format!("past its foot is rock at {x}, {z}: a ramp goes down one level, {} to {l}, onto a floor dug there or the ground", l as i32 + 1)),
        Some(&(_, Some(room))) if (room as i32) < HEADROOM => Some(format!("past its foot at {x}, {z} there's no room to walk ({room} levels, {HEADROOM} needed)")),
        _ => None,
    }
}

/// Why a cell can't hold an underground ramp on floor `f` (None: it can: a dug floor there
/// with room to walk above it).
fn no_cell(floors: &Floors, f: Level, x: i32, z: i32) -> Option<String> {
    let Some(fl) = floors else { return Some("it goes off the map".into()) };
    match fl.iter().find(|v| v.0 == f && v.1.is_some()) {
        None => Some(format!("there's no dug floor on level {f} at {x}, {z} (an underground ramp lies in a tunnel or a cavern)")),
        Some(&(_, Some(room))) if (room as i32) < HEADROOM => Some(format!("no room to walk above it at {x}, {z} ({room} levels, {HEADROOM} needed)")),
        _ => None,
    }
}

impl Ramp {
    /// Whether a map cell is one of its cells.
    pub fn has(&self, x: i32, z: i32) -> bool {
        x >= self.at[0] && z >= self.at[1] && x < self.at[0] + self.size[0] as i32 && z < self.at[1] + self.size[1] as i32
    }

    /// Its cells, row by row (north first).
    pub fn cells(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::with_capacity(self.size[0] as usize * self.size[1] as usize);
        for z in 0..self.size[1] as i32 {
            for x in 0..self.size[0] as i32 {
                out.push((self.at[0] + x, self.at[1] + z));
            }
        }
        out
    }

    /// The way up, as a step from one cell to the next (north: 0, -1).
    pub fn way(&self) -> (i32, i32) {
        side_step(&self.up).unwrap_or((0, -1))
    }

    /// How many cells deep it is, up its way (one, as a ramp must be).
    pub fn depth(&self) -> u16 {
        if self.way().0 != 0 { self.size[0] } else { self.size[1] }
    }

    /// How many cells long it is, along the step.
    pub fn length(&self) -> u16 {
        if self.way().0 != 0 { self.size[1] } else { self.size[0] }
    }

    /// The cells just past its foot: a level down.
    pub fn past_foot(&self) -> Vec<(i32, i32)> {
        let (dx, dz) = self.way();
        self.cells().into_iter().map(|(x, z)| (x - dx, z - dz)).filter(|&(x, z)| !self.has(x, z)).collect()
    }

    /// Where a point of the map (in cells) is on it: how far up (0 at its foot, 1 at its
    /// top) and along it (0 to 1); past 0 to 1 outside it.
    pub fn along(&self, px: f64, pz: f64) -> (f64, f64) {
        let u = (px - self.at[0] as f64) / self.size[0].max(1) as f64;
        let v = (pz - self.at[1] as f64) / self.size[1].max(1) as f64;
        match self.up.as_str() {
            "s" => (v, u),
            "e" => (u, v),
            "w" => (1.0 - u, v),
            _ => (1.0 - v, u),
        }
    }

    /// The way a ramp on these cells (a row along the top of a step, `level` giving the cells'
    /// levels, None off the map) would rise: from the side whose ground past it is all a level
    /// down. Where two sides are (a ridge, a corner), the one whose foot looks most `towards`
    /// (x, z: the camera's side, say), the lowest level ground can be at `min_level`. Why not,
    /// when it can't be.
    pub fn rising(at: [i32; 2], size: [u16; 2], towards: (f32, f32), level: &dyn Fn(i32, i32) -> Option<Level>, min_level: Level) -> Result<String, String> {
        let probe = Ramp { at, size, ..Default::default() };
        let cells = probe.cells();
        let Some(&first) = cells.first() else { return Err("A ramp needs a cell at least".into()) };
        let Some(top) = level(first.0, first.1) else { return Err("The ramp goes off the map".into()) };
        if top == ABYSS {
            return Err("No ramp there: the Abyss has no ground to go down from".into());
        }
        if let Some(other) = cells.iter().filter_map(|&(x, z)| level(x, z)).find(|&l| l != top) {
            return Err(format!("A ramp's cells are on one level: these are on {top} and {other}"));
        }
        if size[0] > 1 && size[1] > 1 {
            return Err("A ramp is one cell deep: a row of cells along the top of a step".into());
        }
        let mut ways = vec![];
        let mut lows = vec![];
        for up in ["n", "e", "s", "w"] {
            let r = Ramp { up: up.into(), ..probe.clone() };
            if r.depth() != 1 {
                continue;
            }
            let past: Vec<Option<Level>> = r.past_foot().into_iter().map(|(x, z)| level(x, z)).collect();
            if !past.is_empty() && top > min_level && past.iter().all(|&l| l == Some(top - 1)) {
                ways.push(r);
            } else {
                lows.extend(past.into_iter().flatten().filter(|&l| l != ABYSS && (l as i32) + 1 < top as i32));
            }
        }
        let pick = match ways.len() {
            0 => {
                let why = match lows.iter().min() {
                    Some(&low) => format!("the ground below is on {low}: a ramp goes down one level only ({top} to {})", top - 1),
                    None if top <= min_level => format!("there's nothing below level {top} to go down to"),
                    None => format!("these cells don't step down to ground a level below ({})", top - 1),
                };
                return Err(format!("No ramp there: {why}"));
            }
            1 => ways.remove(0),
            _ => {
                // the foot that looks most the way asked
                let facing = |r: &Ramp| {
                    let (dx, dz) = r.way();
                    -(dx as f32 * towards.0 + dz as f32 * towards.1)
                };
                ways.into_iter().max_by(|a, b| facing(a).total_cmp(&facing(b))).unwrap()
            }
        };
        Ok(pick.up)
    }

    /// What's wrong with it on a map whose cells' levels `level` gives (None off the map),
    /// the lowest level ground can be at `min_level` (the world's).
    pub fn problems(&self, level: &dyn Fn(i32, i32) -> Option<Level>, min_level: Level) -> Vec<String> {
        let at = format!("the ramp at {}, {}", self.at[0], self.at[1]);
        let mut out = vec![];
        if side_step(&self.up).is_none() {
            out.push(format!("{at} rises \"{}\": n, e, s or w", self.up));
            return out;
        }
        if self.size[0] == 0 || self.size[1] == 0 {
            out.push(format!("{at} has no cells (size {:?})", self.size));
            return out;
        }
        if self.depth() != 1 {
            out.push(format!("{at} is {} cells deep up its way: a ramp is one (a row along the top of a step)", self.depth()));
        }
        if !(0.0..=1.0).contains(&self.rough) {
            out.push(format!("{at}: rough {}, 0 to 1", self.rough));
        }
        let levels: Vec<Option<Level>> = self.cells().into_iter().map(|(x, z)| level(x, z)).collect();
        let Some(top) = levels.iter().copied().collect::<Option<Vec<Level>>>().and_then(|l| l.first().copied()) else {
            out.push(format!("{at} goes off the map"));
            return out;
        };
        if let Some(other) = levels.iter().flatten().find(|&&l| l != top) {
            out.push(format!("{at}: its cells must be on one level (they're on {top} and {other})"));
            return out;
        }
        if top == ABYSS {
            out.push(format!("{at} is on the Abyss: there's no ground to go down from"));
            return out;
        }
        if top <= min_level {
            out.push(format!("{at} is on level {top}: there's nothing below it to go down to"));
            return out;
        }
        for (x, z) in self.past_foot() {
            match level(x, z) {
                None => {
                    out.push(format!("{at}: its foot is past the map's edge"));
                    break;
                }
                Some(ABYSS) => {
                    out.push(format!("{at}: past its foot is the Abyss (at {x}, {z})"));
                    break;
                }
                Some(l) if l as i32 + 1 != top as i32 => {
                    out.push(format!("{at}: a ramp goes down one level, {top} to {}, but past its foot the ground is on {l} (at {x}, {z})", top - 1));
                    break;
                }
                _ => {}
            }
        }
        out
    }

    /// `rising` on a map whose cells' floors `floors` gives (`Floors`), for a ramp on `floor`:
    /// none, on the cells' top (`rising`, and never over a hollow a slab under it, which its
    /// ground would cut into); a dug floor, from the side whose cells past it all have a floor
    /// a level down (dug, or the ground's) with room to walk.
    pub fn rising_on(at: [i32; 2], size: [u16; 2], towards: (f32, f32), floor: Option<Level>, floors: &dyn Fn(i32, i32) -> Floors, min_level: Level) -> Result<String, String> {
        let probe = Ramp { at, size, floor, ..Default::default() };
        let Some(f) = floor else {
            let up = Ramp::rising(at, size, towards, &|x, z| floors(x, z).as_deref().and_then(top_of), min_level)?;
            return match probe.thin_roof(floors) {
                Some(why) => Err(format!("No ramp there: {why}")),
                None => Ok(up),
            };
        };
        if size[0] > 1 && size[1] > 1 {
            return Err("A ramp is one cell deep: a row of cells along the top of a step".into());
        }
        if f == ABYSS || f <= min_level {
            return Err(format!("No ramp there: there's nothing below level {f} to go down to"));
        }
        if let Some(why) = probe.cells().into_iter().find_map(|(x, z)| no_cell(&floors(x, z), f, x, z)) {
            return Err(format!("No ramp there: {why}"));
        }
        let mut ways = vec![];
        let mut why = None;
        for up in ["n", "e", "s", "w"] {
            let r = Ramp { up: up.into(), ..probe.clone() };
            if r.depth() != 1 {
                continue;
            }
            match r.past_foot().into_iter().find_map(|(x, z)| no_foot(&floors(x, z), f - 1, x, z)) {
                None if !r.past_foot().is_empty() => ways.push(r),
                None => {}
                // (why, on the map before past its edge)
                Some(w) if why.as_ref().is_none_or(|o: &String| o.contains("map's edge")) => why = Some(w),
                Some(_) => {}
            }
        }
        let facing = |r: &Ramp| {
            let (dx, dz) = r.way();
            -(dx as f32 * towards.0 + dz as f32 * towards.1)
        };
        match ways.into_iter().max_by(|a, b| facing(a).total_cmp(&facing(b))) {
            Some(r) => Ok(r.up),
            None => Err(format!("No ramp there: {}", why.unwrap_or_else(|| format!("these cells don't step down to a floor a level below ({})", f - 1)))),
        }
    }

    /// What's wrong with it on a map whose cells' floors `floors` gives (`Floors`): on the
    /// cells' top, `problems` (and no hollow a slab under it, which its ground would cut
    /// into); on a dug floor, a floor there under every cell with room to walk above it, and
    /// past its foot a floor a level down, dug or the ground's, never rock, the Abyss nor past
    /// the map's edge.
    pub fn problems_on(&self, floors: &dyn Fn(i32, i32) -> Floors, min_level: Level) -> Vec<String> {
        let Some(f) = self.floor else {
            let mut out = self.problems(&|x, z| floors(x, z).as_deref().and_then(top_of), min_level);
            if out.is_empty() {
                out.extend(self.thin_roof(floors).map(|why| format!("the ramp at {}, {}: {why}", self.at[0], self.at[1])));
            }
            return out;
        };
        let at = format!("the ramp at {}, {} (dug, on level {f})", self.at[0], self.at[1]);
        let mut out = vec![];
        if side_step(&self.up).is_none() {
            out.push(format!("{at} rises \"{}\": n, e, s or w", self.up));
            return out;
        }
        if self.size[0] == 0 || self.size[1] == 0 {
            out.push(format!("{at} has no cells (size {:?})", self.size));
            return out;
        }
        if self.depth() != 1 {
            out.push(format!("{at} is {} cells deep up its way: a ramp is one (a row along the top of a step)", self.depth()));
        }
        if !(0.0..=1.0).contains(&self.rough) {
            out.push(format!("{at}: rough {}, 0 to 1", self.rough));
        }
        if f == ABYSS {
            out.push(format!("{at} is on the Abyss: there's no ground to go down from"));
            return out;
        }
        if f <= min_level {
            out.push(format!("{at} is on level {f}: there's nothing below it to go down to"));
            return out;
        }
        if let Some(why) = self.cells().into_iter().find_map(|(x, z)| no_cell(&floors(x, z), f, x, z)) {
            out.push(format!("{at}: {why}"));
            return out;
        }
        out.extend(self.past_foot().into_iter().find_map(|(x, z)| no_foot(&floors(x, z), f - 1, x, z)).map(|why| format!("{at}: {why}")));
        out
    }

    /// Why a ramp on its cells' top can't be there for the hollows dug under it: one whose
    /// ceiling is a slab under the top, which the ramp's ground (down a level at its foot)
    /// would cut through.
    fn thin_roof(&self, floors: &dyn Fn(i32, i32) -> Floors) -> Option<String> {
        self.cells().into_iter().find_map(|(x, z)| {
            let fl = floors(x, z)?;
            let top = top_of(&fl)?;
            fl.iter()
                .any(|&(from, room)| room.is_some_and(|r| from as i32 + r as i32 + 1 >= top as i32))
                .then(|| format!("a hollow is dug a slab under the top at {x}, {z}: the ramp's ground would cut through its roof"))
        })
    }
}

/// How a prop lies along ramps (`Prop::ramp`): stairs, a mud slide. Its model is made one
/// cell deep and `rise` high, going up along -z: its foot along z 0.5 on the ground (y 0),
/// its top along z -0.5, `rise` up, as wide along x as its footprint's first number. Put on
/// a ramp, it's turned up the ramp's way and made a level high (the world's), its foot on
/// the ground at the ramp's foot and its top on the ground at the ramp's top, and it covers
/// the ramp from end to end: "stretch", one stretched along it, or "repeat", copies side by
/// side, one per its width (each stretched a little where the ramp's length isn't a whole
/// number of them); either way, `ends` of it at either end keep their size (a parapet, a
/// post). One goes on a ramp; the ground under it goes straight from its foot to its top,
/// and it's walked on, never in the way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RampFit {
    /// along the ramp's length: "stretch" or "repeat" (`ALONG`)
    pub along: String,
    /// how high its model rises from its foot to its top, in cells: a level when it was made
    pub rise: f64,
    /// how much of each of its ends (along x, in cells) keeps its size when it's stretched
    #[serde(skip_serializing_if = "is_zero")]
    pub ends: f64,
}

impl Default for RampFit {
    fn default() -> RampFit {
        RampFit { along: "stretch".into(), rise: RISE, ends: 0.0 }
    }
}

impl RampFit {
    /// Copies side by side along a ramp, rather than one stretched along it.
    pub fn repeats(&self) -> bool {
        self.along == "repeat"
    }

    /// What's wrong with it, on a prop of that footprint.
    pub fn problems(&self, footprint: [u8; 2]) -> Vec<String> {
        let mut out = vec![];
        if !ALONG.contains(&self.along.as_str()) {
            out.push(format!("it lies along a ramp \"{}\": {}", self.along, ALONG.join(" or ")));
        }
        if self.rise.is_nan() || self.rise <= 0.0 {
            out.push(format!("along a ramp, it rises {}: more than 0 cells (a level when it was made)", self.rise));
        }
        let width = footprint[0].max(1) as f64;
        if self.ends.is_nan() || self.ends < 0.0 || self.ends * 2.0 >= width {
            out.push(format!("along a ramp, it keeps {} of each end: 0, up to under half its width ({width})", self.ends));
        }
        if footprint[1] != 1 {
            out.push(format!("it's {} cells deep: a prop along a ramp is made one cell deep, as a ramp is", footprint[1]));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map 8 wide, 8 deep: a plateau on 2 north of z 4 (a tower on 3 at its east end, x 6
    /// and 7), the lowland on 1 south of it.
    fn level(x: i32, z: i32) -> Option<u8> {
        if !(0..8).contains(&x) || !(0..8).contains(&z) {
            return None;
        }
        Some(if z >= 4 { 1 } else if x >= 6 { 3 } else { 2 })
    }

    /// `level` as a map's cells have it.
    fn signed(x: i32, z: i32) -> Option<Level> {
        level(x, z).map(|l| l as Level)
    }

    #[test]
    fn ramps_go_down_below_0_but_not_off_the_floor() {
        // the same map lowered by 2: the plateau on 0, the tower on 1, the lowland on -1
        let low = |x: i32, z: i32| signed(x, z).map(|l| l - 2);
        let r = Ramp { at: [2, 3], size: [2, 1], up: "n".into(), ..Default::default() };
        assert!(r.problems(&low, -20).is_empty(), "0 down to -1: {:?}", r.problems(&low, -20));
        assert!(r.problems(&low, 0)[0].contains("on level 0: there's nothing below it"), "a world whose ground stops at 0");
        // on the lowest level there's nothing to go down to
        let floor = |x: i32, z: i32| ((0..8).contains(&x) && (0..8).contains(&z)).then_some(-20);
        assert!(Ramp { at: [2, 3], size: [2, 1], up: "n".into(), ..Default::default() }.problems(&floor, -20)[0].contains("nothing below it"));
        // the Abyss: no ramp on it, none down into it
        let abyss_below = |x: i32, z: i32| low(x, z).map(|l| if z >= 4 { ABYSS } else { l });
        assert!(r.problems(&abyss_below, -20)[0].contains("past its foot is the Abyss"), "{:?}", r.problems(&abyss_below, -20));
        let abyss_top = |x: i32, z: i32| low(x, z).map(|l| if z < 4 { ABYSS } else { l });
        assert!(r.problems(&abyss_top, -20)[0].contains("on the Abyss"), "{:?}", r.problems(&abyss_top, -20));
    }

    #[test]
    fn a_ramp_goes_down_from_the_top_of_a_step() {
        // two long, on the plateau's edge, its foot on the lowland south of it
        assert_eq!(Ramp::rising([2, 3], [2, 1], (0.0, 1.0), &signed, 0).as_deref(), Ok("n"));
        let r = Ramp { at: [2, 3], size: [2, 1], up: "n".into(), ..Default::default() };
        assert_eq!((r.depth(), r.length()), (1, 2));
        assert_eq!(r.past_foot(), [(2, 4), (3, 4)]);
        assert!(r.problems(&signed, 0).is_empty(), "{:?}", r.problems(&signed, 0));
        // its foot at the south edge, its top at the north one, along it from west to east
        assert_eq!(r.along(3.0, 4.0), (0.0, 0.5));
        assert_eq!(r.along(3.0, 3.0), (1.0, 0.5));
        assert!(r.has(3, 3) && !r.has(4, 3) && !r.has(3, 4));
    }

    #[test]
    fn one_cell_deep_one_level_down() {
        // the tower's edge: 3 down to 1
        let why = Ramp::rising([6, 3], [2, 1], (0.0, 1.0), &signed, 0).unwrap_err();
        assert!(why.contains("on 1") && why.contains("one level only (3 to 2)"), "{why}");
        let r = Ramp { at: [6, 3], size: [2, 1], up: "n".into(), ..Default::default() };
        assert!(r.problems(&signed, 0)[0].contains("past its foot the ground is on 1"), "{:?}", r.problems(&signed, 0));
        // the middle of the plateau: nothing steps down
        assert!(Ramp::rising([2, 1], [2, 1], (0.0, 1.0), &signed, 0).unwrap_err().contains("don't step down"));
        // two rows deep
        assert!(Ramp::rising([2, 2], [2, 2], (0.0, 1.0), &signed, 0).unwrap_err().contains("one cell deep"));
        assert!(Ramp { at: [2, 2], size: [2, 2], ..Default::default() }.problems(&signed, 0)[0].contains("2 cells deep"));
        // cells on two levels
        assert!(Ramp::rising([2, 3], [1, 2], (0.0, 1.0), &signed, 0).unwrap_err().contains("on one level"));
        // nothing below level 0; off the map; a way that isn't one
        let flat = |x: i32, z: i32| ((0..8).contains(&x) && (0..8).contains(&z)).then_some(0);
        assert!(Ramp::rising([2, 2], [1, 1], (0.0, 1.0), &flat, 0).unwrap_err().contains("nothing below level 0"));
        assert!(Ramp { at: [7, 3], size: [2, 1], ..Default::default() }.problems(&signed, 0)[0].contains("off the map"));
        assert!(Ramp { up: "up".into(), ..Default::default() }.problems(&signed, 0)[0].contains("n, e, s or w"));
    }

    #[test]
    fn a_ramp_on_the_top_saves_as_it_did_and_a_dug_one_says_its_floor() {
        let top = Ramp { at: [2, 3], size: [2, 1], up: "n".into(), rough: 0.5, seed: 7, floor: None };
        let text = serde_json::to_string(&top).unwrap();
        assert_eq!(text, r#"{"at":[2,3],"size":[2,1],"up":"n","rough":0.5,"seed":7}"#);
        assert_eq!(serde_json::from_str::<Ramp>(&text).unwrap(), top);
        let dug = Ramp { floor: Some(-1), ..top };
        let text = serde_json::to_string(&dug).unwrap();
        assert!(text.ends_with(r#""seed":7,"floor":-1}"#), "{text}");
        assert_eq!(serde_json::from_str::<Ramp>(&text).unwrap(), dug);
    }

    #[test]
    fn a_dug_ramp_goes_down_a_level_to_a_floor_dug_or_the_ground() {
        // a row of cells (x 0 to 5, z 0): a tunnel on -1 (room 2) at x 1 and 2, one on -2 at
        // x 3 (room 3), ground on -3 at x 4 (outside), the top on 4 elsewhere
        let floors = |x: i32, z: i32| -> Floors {
            if !(0..6).contains(&x) || z != 0 {
                return None;
            }
            Some(match x {
                1 | 2 => vec![(-1, Some(2)), (4, None)],
                3 => vec![(-2, Some(3)), (4, None)],
                4 => vec![(-3, None)],
                _ => vec![(4, None)],
            })
        };
        let r = Ramp { at: [2, 0], up: "w".into(), floor: Some(-1), ..Default::default() };
        assert!(r.problems_on(&floors, -20).is_empty(), "{:?}", r.problems_on(&floors, -20));
        assert_eq!(Ramp::rising_on([2, 0], [1, 1], (1.0, 0.0), Some(-1), &floors, -20).as_deref(), Ok("w"));
        // out of a mouth onto the ground a level down
        let out = Ramp { at: [3, 0], up: "w".into(), floor: Some(-2), ..Default::default() };
        assert!(out.problems_on(&floors, -20).is_empty(), "{:?}", out.problems_on(&floors, -20));
        // the wrong way: rock past its foot; on a floor not dug; below the world's floor
        assert!(Ramp { up: "e".into(), ..r.clone() }.problems_on(&floors, -20)[0].contains("past its foot is rock at 1, 0"));
        assert!(Ramp { floor: Some(0), ..r.clone() }.problems_on(&floors, -20)[0].contains("no dug floor on level 0"));
        assert!(r.problems_on(&floors, -1)[0].contains("nothing below it"));
        assert!(Ramp::rising_on([1, 0], [1, 1], (1.0, 0.0), Some(-1), &floors, -20).unwrap_err().contains("rock"));
    }

    #[test]
    fn at_a_corner_the_side_looked_at() {
        // a plateau's south-east corner cell (3, 3) steps down south and east
        let corner = |x: i32, z: i32| ((0..8).contains(&x) && (0..8).contains(&z)).then_some(if x < 4 && z < 4 { 2 } else { 1 });
        // seen from the south, its foot south: it rises north
        assert_eq!(Ramp::rising([3, 3], [1, 1], (0.0, 1.0), &corner, 0).as_deref(), Ok("n"));
        // seen from the east, its foot east: it rises west
        assert_eq!(Ramp::rising([3, 3], [1, 1], (1.0, 0.0), &corner, 0).as_deref(), Ok("w"));
    }
}
