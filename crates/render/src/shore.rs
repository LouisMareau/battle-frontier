//! Where the water meets the land: a field over a world map's cells (its cells' texture's
//! own, the ring of cells around the map included) of how far each cell's centre is from the
//! shore, in cells, negative on the water, and which way the land is from there (the field's
//! slope, smoothed, so it turns gently from cell to cell), and for the land near water, which
//! water that is (on the land's own level). The ground's shader takes the water's waves and
//! foam from it, and the beaches' swash.

/// How far the field reaches either way, in cells: past it (or with no shore at all) all is
/// this far.
pub const SHORE_FAR: f32 = 64.0;

/// The field for `water` (a flag a cell, row by row, `width` a row): from each cell's centre
/// the straight distance to the nearest cell of the other kind's centre, less half a cell
/// (the shore runs halfway between them), negative on the water.
pub fn shore_field(water: &[bool], width: usize, height: usize) -> Vec<f32> {
    let n = width * height;
    if water.len() != n || n == 0 {
        return vec![SHORE_FAR; n];
    }
    if water.iter().all(|&w| !w) {
        return vec![SHORE_FAR; n];
    }
    if water.iter().all(|&w| w) {
        return vec![-SHORE_FAR; n];
    }
    let to_land = squared_distances(&water.iter().map(|&w| !w).collect::<Vec<_>>(), width, height);
    let to_water = squared_distances(water, width, height);
    (0..n)
        .map(|i| {
            if water[i] {
                -(to_land[i].sqrt() as f32 - 0.5).clamp(0.0, SHORE_FAR)
            } else {
                (to_water[i].sqrt() as f32 - 0.5).clamp(0.0, SHORE_FAR)
            }
        })
        .collect()
}

/// How far from the water a land cell may be and still know which water it's near (past the
/// furthest a swash goes, from a cell's corner).
const NEAR: i64 = 3;

/// How deep (levels under the water's surface) the floor shows through it whole, and from
/// how deep it's gone: the shader's `FLOOR_FULL` and `FLOOR_GONE`.
pub const FLOOR_FULL: f32 = 3.0;
pub const FLOOR_GONE: f32 = 7.0;

/// How much of the floor shows through the water `depth` levels over it: all of it to
/// `FLOOR_FULL`, fading smoothly to none at `FLOOR_GONE` and deeper (the shader's
/// `floor_seen`, its smoothstep).
pub fn floor_visibility(depth: f32) -> f32 {
    let t = ((depth - FLOOR_FULL) / (FLOOR_GONE - FLOOR_FULL)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// How much of the floor's light the water drinks, each channel (linear red, green, blue), a
/// level of it crossed: red first, so a floor goes teal, then dark (the shader's `ABSORB`).
/// Green is drunk enough that a floor's brightness (mostly its green) falls with depth: the
/// water's own colour, which takes its place, is a bright cyan in the shallows. Red is drunk
/// fastest and blue barely, so a floor turns blue soon as it deepens.
pub const ABSORB: [f32; 3] = [0.42, 0.2, 0.05];

/// How much of the floor's light, each channel, comes up through the water to the eye: the
/// floor `depth` levels under the surface, the view going `down` (its ray's -y). Beer-Lambert
/// over the length of water crossed (at most twice the depth: a grazing view doesn't drown the
/// floor at once), and none of it from `FLOOR_GONE` down (the shader's `absorb`).
pub fn absorb(depth: f32, down: f32) -> [f32; 3] {
    let path = depth / down.max(0.5);
    let seen = floor_visibility(depth);
    ABSORB.map(|a| (-a * path).exp() * seen)
}

/// How deep (levels) the water's floor is for the water over it to be as dark as it gets:
/// the shader's `DEEP_FULL`.
pub const DEEP_FULL: f32 = 8.0;

/// How much of the water's own colour, each channel, is left over the deepest floor: darker
/// and bluer (red kept least, blue most), the shader's `DEEP_TINT`.
pub const DEEP_TINT: [f32; 3] = [0.35, 0.45, 0.7];

/// How deep (levels) the floor of a water cell right at its surface is taken to be where no
/// deeper cell is near: a level, as a cell a level under the surface has it, so a lake of
/// them reads as water over sand, its ripples seen (the shader's `SURFACE_DEPTH`).
pub const SURFACE_DEPTH: f32 = 1.0;

/// The floor's depth under a water cell right at its surface (whose floor is drawn a hair under
/// it), `under` the depth there smoothed over the four nearest cells' centres: `SURFACE_DEPTH`
/// at least, and twice `under`, so at its edge with a cell `D` levels deeper (`under` is `D / 2`
/// there) it's `D`, that cell's own (the shader's `surface_depth`).
pub fn surface_depth(under: f32) -> f32 {
    SURFACE_DEPTH.max(2.0 * under)
}

/// How deep what the view meets of a water cell right at its surface is taken to be, seen
/// through the see-through water (its floor's bevel, its faces down to deeper water): as deep
/// as it is, `depth`, but never less than `surface_depth`, as its solid part shows its floor
/// (the shader's `floor_through`), so the two meet with no line and the faces meet the deeper
/// floor at their foot with none.
pub fn shallow_depth(depth: f32, under: f32) -> f32 {
    depth.max(surface_depth(under))
}

/// How far in from a side a cell's floor bevels down to lower ground beside it
/// (`world::mesh::CHAMFER`; the shader's `BEVEL`).
pub const BEVEL: f32 = 0.22;

/// Whether a point (`u`, `v` across the cell from its north-west corner, 0 to 1) of a cell on
/// `own` lies over its floor's bevel down to lower ground, as `world::mesh::Edges` bevels a
/// top: by a side that steps down (`sides`: north, south, west, east), or a corner where only
/// the cell across it does (`across`: north-west, north-east, south-west, south-east). Where a
/// water cell right at its surface is, its surface is see-through, the bevel seen as it's drawn;
/// elsewhere it's solid (the shader's `over_bevel`).
pub fn over_bevel(own: i8, sides: [i8; 4], across: [i8; 4], u: f32, v: f32) -> bool {
    let low = sides.map(|l| l < own);
    let near = [v, 1.0 - v, u, 1.0 - u].map(|d| d < BEVEL);
    if (0..4).any(|k| low[k] && near[k]) {
        return true;
    }
    let pairs = [(0, 2), (0, 3), (1, 2), (1, 3)];
    let corner = [u + v, 1.0 - u + v, u + 1.0 - v, 2.0 - u - v];
    (0..4).any(|k| across[k] < own && !low[pairs[k].0] && !low[pairs[k].1] && corner[k] < BEVEL)
}

/// How much more of its own light a floor under the water gets at the brightest of its
/// caustics (the sun's light gathered by the waves), a level down: the shader's `CAUSTIC_LIGHT`.
pub const CAUSTIC_LIGHT: f32 = 0.35;

/// The caustics' web, its cells' width (cells): the shader's `CAUSTIC_CELL`.
pub const CAUSTIC_CELL: f32 = 0.9;

/// How much of the caustics reach a floor `depth` levels under the water: all of them to a
/// level, about half at three, none from `FLOOR_GONE` (where the floor's gone from sight), the
/// shader's `caustic_fade`.
pub fn caustic_fade(depth: f32) -> f32 {
    let t = ((depth - 1.0) / (FLOOR_GONE - 1.0)).clamp(0.0, 1.0);
    let k = 1.0 - t * t * (3.0 - 2.0 * t);
    k * k
}

/// How much the light from the sky (linear rgb) is the sun's, not the moon's: the sun's is
/// warm (its red at least half its blue), the moon's and the twilight's blue. 1 by day, 0 by
/// night, smoothly between (the shader's `daylight`: no caustics by the moon).
pub fn daylight(sun: [f32; 3]) -> f32 {
    let t = ((sun[0] / sun[2].max(0.0001) - 0.6) / 0.4).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much darker the water is `depth` levels over its floor: none at its surface's level,
/// all of it at `DEEP_FULL` and deeper (the shader's `depth_shade`, its smoothstep).
pub fn depth_shade(depth: f32) -> f32 {
    let t = (depth / DEEP_FULL).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The depths (levels) at which the water's own colour steps darker, painted in bands, each
/// step `BAND_SOFT` levels wide, and how much of the depth the bands make (the rest is the
/// depth itself): the shader's `DEPTH_BANDS`, `BAND_SOFT` and `BANDED`.
pub const DEPTH_BANDS: [f32; 4] = [0.8, 2.2, 4.5, 7.0];
pub const BAND_SOFT: f32 = 0.35;
pub const BANDED: f32 = 0.7;

/// How many of the inland water's ripple strokes lie in a cell, across the way they go: the
/// shader's `STROKES`.
pub const STROKES: f32 = 1.25;

/// How long (seconds) the swash takes to come up a beach and go back, inland water's (and with
/// it the inland shore's foam lines) and the sea's, and how far (cells) the water draws back
/// below its line between waves: the shader's `SWASH_INLAND`, `SWASH_SEA` and `BACKWASH`.
pub const SWASH_INLAND: f32 = 5.0;
pub const SWASH_SEA: f32 = 5.0;
pub const BACKWASH: f32 = 0.4;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The depth the water's colour is darkened by (`depth_shade` of it), `depth` levels over its
/// floor: its band's top, `BANDED` of it, the bands moved by `wobble` (the shader's
/// `shore_wobble`, within 0.24 either way) times 1.5 (the shader's `painted_depth`).
pub fn painted_depth(depth: f32, wobble: f32) -> f32 {
    let x = depth + wobble * 1.5;
    let h = BAND_SOFT * 0.5;
    let mut banded = 0.0;
    let mut below = 0.0;
    for e in DEPTH_BANDS {
        banded += smoothstep(e - h, e + h, x) * (e - below);
        below = e;
    }
    depth + (banded - depth) * BANDED
}

/// A level byte as the cells' texture has it (two's complement: -1 is 255, the Abyss 128),
/// signed.
fn signed(level: u8) -> i8 {
    level as i8
}

/// The Abyss's level byte (`content::ABYSS`, -128).
const ABYSS: u8 = 128;

/// The level of the water's surface over a cell of level `level` (its byte): the sea's, 0,
/// over every cell under it (the Abyss too), else the cell's own.
fn surface(level: u8) -> i8 {
    signed(level).max(0)
}

/// The sea over the cells under level 0 (they hold their floor's terrain, not a water's): the
/// terrain of the most common oceanic water in `cells` (as `shore_texels` has them), else of
/// the most common water, else none (the shader's own blue).
pub fn sea_terrain(cells: &[u8], kinds: &[u8]) -> Option<usize> {
    let mut count = vec![0usize; 256];
    for c in cells.as_chunks::<4>().0 {
        if kinds.get(c[0] as usize).is_some_and(|&k| k > 0) {
            count[c[0] as usize] += 1;
        }
    }
    let most = |kind: Option<u8>| (0..256).filter(|&t| count[t] > 0 && kind.is_none_or(|k| kinds[t] == k)).max_by_key(|&t| (count[t], std::cmp::Reverse(t)));
    most(Some(2)).or_else(|| most(None))
}

/// The field for a world map's cells (`cells` as their texture has them: terrain, level, 0,
/// 255 a texel, `width` a row; `kinds` each terrain's water: 0 none, 1 inland, 2 oceanic):
/// each cell's [distance, way x, way z, water]. The way to the land is a unit long, or none
/// where there's no telling (far from any shore, or where two shores are as near): the
/// distance's slope, smoothed over the cells around (twice over three by three). `water` is
/// one more than the terrain of the water a cell is (the water's own; the sea's,
/// `sea_terrain`, for a cell under level 0 that isn't water), or of the nearest water whose
/// surface is on its level within three cells (the land's), else 0. A cell under level 0 is
/// under the sea, whose surface is at 0: it is water, and a beach at 0 knows it. On the Abyss
/// `water` is that, plus one, negated (-1: the sea with no terrain to say it), so the shader
/// tells the Abyss from the fields' four nearest texels it already reads, and blends its dark
/// across a cell's edge.
pub fn shore_texels(cells: &[u8], width: usize, height: usize, kinds: &[u8]) -> Vec<[f32; 4]> {
    texels_under(cells, width, height, kinds, sea_terrain(cells, kinds))
}

/// `shore_texels` with the sea over the cells under level 0 given (the whole map's).
fn texels_under(cells: &[u8], width: usize, height: usize, kinds: &[u8], sea: Option<usize>) -> Vec<[f32; 4]> {
    let n = width * height;
    if cells.len() != n * 4 || n == 0 {
        return vec![[SHORE_FAR, 0.0, 0.0, 0.0]; n];
    }
    let terrain = |i: usize| cells[i * 4] as usize;
    let level = |i: usize| surface(cells[i * 4 + 1]);
    let own_water = |i: usize| kinds.get(terrain(i)).is_some_and(|&k| k > 0);
    let wet = |i: usize| own_water(i) || signed(cells[i * 4 + 1]) < 0;
    // which water a wet cell is, plus one (0: the sea, with no terrain to say it)
    let water_of = |i: usize| if own_water(i) { (terrain(i) + 1) as f32 } else { sea.map_or(0.0, |s| (s + 1) as f32) };
    let water: Vec<bool> = (0..n).map(wet).collect();
    let d = shore_field(&water, width, height);
    let at = |x: i64, z: i64| d[(z.clamp(0, height as i64 - 1) as usize) * width + x.clamp(0, width as i64 - 1) as usize];
    let mut way: Vec<[f32; 2]> = (0..n)
        .map(|i| {
            let (x, z) = ((i % width) as i64, (i / width) as i64);
            [(at(x + 1, z) - at(x - 1, z)) * 0.5, (at(x, z + 1) - at(x, z - 1)) * 0.5]
        })
        .collect();
    for _ in 0..2 {
        let before = way.clone();
        for (i, w) in way.iter_mut().enumerate() {
            let (x, z) = ((i % width) as i64, (i / width) as i64);
            let mut sum = [0.0f32; 2];
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let (xx, zz) = ((x + dx).clamp(0, width as i64 - 1) as usize, (z + dz).clamp(0, height as i64 - 1) as usize);
                    let v = before[zz * width + xx];
                    sum = [sum[0] + v[0], sum[1] + v[1]];
                }
            }
            *w = sum;
        }
    }
    // which water each cell is, or is near on its level
    let near = |i: usize| -> f32 {
        if water[i] {
            return water_of(i);
        }
        if d[i] > NEAR as f32 {
            return 0.0;
        }
        let (x, z) = ((i % width) as i64, (i / width) as i64);
        let mut best: Option<(i64, usize)> = None;
        for dz in -NEAR..=NEAR {
            for dx in -NEAR..=NEAR {
                let (xx, zz) = (x + dx, z + dz);
                if xx < 0 || zz < 0 || xx >= width as i64 || zz >= height as i64 {
                    continue;
                }
                let j = zz as usize * width + xx as usize;
                if water[j] && level(j) == level(i) && best.is_none_or(|(b, _)| dx * dx + dz * dz < b) {
                    best = Some((dx * dx + dz * dz, j));
                }
            }
        }
        best.map_or(0.0, |(_, j)| water_of(j))
    };
    d.iter()
        .zip(way)
        .enumerate()
        .map(|(i, (&d, [x, z]))| {
            let len = (x * x + z * z).sqrt();
            let (wx, wz) = if len > 1e-3 { (x / len, z / len) } else { (0.0, 0.0) };
            let water = near(i);
            [d, wx, wz, if cells[i * 4 + 1] == ABYSS { -(water + 1.0) } else { water }]
        })
        .collect()
}

/// How far round a change in the cells the field can change: as far as it reaches, and the
/// way's smoothing and the land's look round for its water.
const WINDOW: usize = SHORE_FAR as usize + 6;

/// What changed in a world map's shore field from one of its cells' textures to the next
/// (`old`, `new`; as `shore_texels` has them): the rectangle round the cells whose water or
/// level changed, as far as the field can change round them (x0, z0, x1, z1, out), and the
/// field's texels there, worked out from the cells round it as far again (as the whole map's
/// would be). None when nothing the field is made from changed; the whole map when `old`
/// isn't the same size, or when the sea over the cells under level 0 (`sea_terrain`) isn't the
/// same water any more. Only the cells in `look` (x0, z0, x1, z1, out) can have changed.
pub fn shore_window(old: &[u8], new: &[u8], width: usize, height: usize, kinds: &[u8], look: [usize; 4]) -> Option<([usize; 4], Vec<[f32; 4]>)> {
    if old.len() != new.len() || new.len() != width * height * 4 {
        return Some(([0, 0, width, height], shore_texels(new, width, height, kinds)));
    }
    // (only a map with cells under the sea minds which water it is)
    let under = |c: &[u8]| c.as_chunks::<4>().0.iter().any(|t| signed(t[1]) < 0);
    let sea = sea_terrain(new, kinds);
    if (under(old) || under(new)) && sea_terrain(old, kinds) != sea {
        return Some(([0, 0, width, height], texels_under(new, width, height, kinds, sea)));
    }
    let wet = |c: &[u8]| kinds.get(c[0] as usize).is_some_and(|&k| k > 0) || signed(c[1]) < 0;
    let mut changed: Option<[usize; 4]> = None;
    for z in look[1]..look[3].min(height) {
        let row = z * width;
        let (from, to) = ((row + look[0]) * 4, (row + look[2].min(width)) * 4);
        for (k, (a, b)) in old[from..to].as_chunks::<4>().0.iter().zip(new[from..to].as_chunks::<4>().0).enumerate() {
            let (wa, wb) = (wet(a), wet(b));
            if wa != wb || a[1] != b[1] || (wb && a[0] != b[0]) {
                let x = look[0] + k;
                changed = Some(match changed {
                    None => [x, z, x + 1, z + 1],
                    Some(r) => [r[0].min(x), r[1].min(z), r[2].max(x + 1), r[3].max(z + 1)],
                });
            }
        }
    }
    let grow = |r: [usize; 4], by: usize| [r[0].saturating_sub(by), r[1].saturating_sub(by), (r[2] + by).min(width), (r[3] + by).min(height)];
    let write = grow(changed?, WINDOW);
    let read = grow(write, SHORE_FAR as usize + 8);
    let (rw, rh) = (read[2] - read[0], read[3] - read[1]);
    let mut cells = Vec::with_capacity(rw * rh * 4);
    for z in read[1]..read[3] {
        cells.extend_from_slice(&new[(z * width + read[0]) * 4..(z * width + read[2]) * 4]);
    }
    let field = texels_under(&cells, rw, rh, kinds, sea);
    let ww = write[2] - write[0];
    let mut out = Vec::with_capacity(ww * (write[3] - write[1]));
    for z in write[1]..write[3] {
        let row = (z - read[1]) * rw + (write[0] - read[0]);
        out.extend_from_slice(&field[row..row + ww]);
    }
    Some((write, out))
}

/// Every cell's squared distance (in cells) to the nearest cell where `on` is, exactly: the
/// distance transform done along the rows, then down the columns (Felzenszwalb and
/// Huttenlocher's lower envelope of parabolas).
fn squared_distances(on: &[bool], width: usize, height: usize) -> Vec<f64> {
    let mut grid: Vec<f64> = on.iter().map(|&o| if o { 0.0 } else { f64::INFINITY }).collect();
    let mut line = vec![0.0; width.max(height)];
    for z in 0..height {
        let row = &grid[z * width..(z + 1) * width];
        line[..width].copy_from_slice(row);
        let done = along(&line[..width]);
        grid[z * width..(z + 1) * width].copy_from_slice(&done);
    }
    for x in 0..width {
        for z in 0..height {
            line[z] = grid[z * width + x];
        }
        let done = along(&line[..height]);
        for z in 0..height {
            grid[z * width + x] = done[z];
        }
    }
    grid
}

/// One line's squared distances: `f` is each place's own (0 where it is, infinite where not,
/// or what the other direction found).
fn along(f: &[f64]) -> Vec<f64> {
    let n = f.len();
    // the parabolas of the lower envelope (their places) and where each begins
    let mut v: Vec<usize> = Vec::with_capacity(n);
    let mut z: Vec<f64> = Vec::with_capacity(n);
    for q in 0..n {
        if !f[q].is_finite() {
            continue;
        }
        loop {
            match v.last() {
                None => {
                    v.push(q);
                    z.push(f64::NEG_INFINITY);
                    break;
                }
                Some(&p) => {
                    let s = ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q - p) as f64);
                    if s <= *z.last().unwrap() {
                        v.pop();
                        z.pop();
                    } else {
                        v.push(q);
                        z.push(s);
                        break;
                    }
                }
            }
        }
    }
    if v.is_empty() {
        return vec![f64::INFINITY; n];
    }
    let mut out = vec![0.0; n];
    let mut k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        while k + 1 < v.len() && z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k];
        *o = (q as f64 - p as f64).powi(2) + f[p];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The distances against the slow way (every cell to every cell of the other kind).
    #[test]
    fn the_field_is_the_distance_to_the_shore() {
        let (w, h) = (9, 7);
        // a pond, a bay off it, and a lone puddle
        let rows = ["........~", "..~~~....", ".~~~~~...", ".~~~~~~..", "..~~~~...", "...~~....", "........."];
        let water: Vec<bool> = rows.iter().flat_map(|r| r.chars().map(|c| c == '~')).collect();
        let field = shore_field(&water, w, h);
        for z in 0..h {
            for x in 0..w {
                let me = water[z * w + x];
                let mut best = f64::INFINITY;
                for zz in 0..h {
                    for xx in 0..w {
                        if water[zz * w + xx] != me {
                            best = best.min(((x as f64 - xx as f64).powi(2) + (z as f64 - zz as f64).powi(2)).sqrt());
                        }
                    }
                }
                let want = (best as f32 - 0.5) * if me { -1.0 } else { 1.0 };
                assert!((field[z * w + x] - want).abs() < 1e-4, "{x},{z}: {} for {want}", field[z * w + x]);
            }
        }
        // next to the shore: half a cell either side; the pond's middle deeper than its edge
        assert_eq!(field[w + 2], -0.5);
        assert_eq!(field[w + 1], 0.5);
        assert!(field[3 * w + 3] < -1.0);
    }

    /// Cells as their texture has them: a terrain and a level each.
    fn cells_of(terrain: &[u8], level: &[u8]) -> Vec<u8> {
        terrain.iter().zip(level).flat_map(|(&t, &l)| [t, l, 0, 255]).collect()
    }

    /// The way to the land points to it, and turns gently: next to a straight coast it's
    /// straight across it, and nowhere does it turn round from one cell to the next.
    #[test]
    fn the_way_to_the_land_points_to_it_and_turns_gently() {
        let (w, h) = (12, 10);
        // the sea (terrain 1) on the west, the coast bending; grass is 0
        let terrain: Vec<u8> = (0..w * h).map(|i| ((i % w) < 4 + (i / w) / 3) as u8).collect();
        let t = shore_texels(&cells_of(&terrain, &vec![0; w * h]), w, h, &[0, 2]);
        for z in 0..h {
            let coast = 4 + z / 3;
            let i = z * w + coast - 1;
            assert!(t[i][0] < 0.0 && t[i][1] > 0.7, "{z}: the sea's last cell looks east to the land: {:?}", t[i]);
            let j = z * w + coast;
            assert!(t[j][0] > 0.0 && t[j][1] > 0.7, "{z}: the land's first cell looks east, away from the sea: {:?}", t[j]);
        }
        for z in 0..h - 1 {
            for x in 0..w - 1 {
                let (a, b, c) = (t[z * w + x], t[z * w + x + 1], t[(z + 1) * w + x]);
                for o in [b, c] {
                    if (a[1] != 0.0 || a[2] != 0.0) && (o[1] != 0.0 || o[2] != 0.0) {
                        assert!(a[1] * o[1] + a[2] * o[2] > 0.5, "{x},{z}: {a:?} next to {o:?}");
                    }
                }
            }
        }
    }

    /// Which water a cell is, or is near on its own level: the sea's own, the beach's next
    /// to it, nothing too far off, nor on a cliff over it.
    #[test]
    fn the_land_knows_the_water_it_is_near() {
        let (w, h) = (8, 3);
        // the sea (2: oceanic, terrain 1) on the west, sand (0) then a step up (level 1)
        let terrain = [1, 1, 0, 0, 0, 0, 0, 0].repeat(h);
        let level = [0, 0, 0, 0, 1, 0, 0, 0].repeat(h);
        let t = shore_texels(&cells_of(&terrain, &level), w, h, &[0, 2]);
        let water = |x: usize| t[w + x][3];
        assert_eq!(water(0), 2.0, "the sea is itself (terrain 1, plus one)");
        assert_eq!((water(2), water(3)), (2.0, 2.0), "the beach next to it knows it");
        assert_eq!(water(4), 0.0, "a step up: not on its level");
        assert_eq!(water(6), 0.0, "too far off");
    }

    /// A change worked out round it alone comes out as the whole map's would, and the field
    /// past the window doesn't change.
    #[test]
    fn a_change_is_worked_out_round_it_as_the_whole_map_would_be() {
        let (w, h) = (230, 170);
        // a lake, a river and a step up (level 1) east of x 150; a pond dug in the middle later
        let lake = |x: usize, z: usize| ((x as f32 - 60.0).powi(2) + (z as f32 - 50.0).powi(2)).sqrt() < 25.0 || (x > 100 && x < 106);
        let terrain: Vec<u8> = (0..w * h).map(|i| lake(i % w, i / w) as u8).collect();
        let level: Vec<u8> = (0..w * h).map(|i| (i % w > 150) as u8).collect();
        let old = cells_of(&terrain, &level);
        let mut dug = terrain.clone();
        for z in 120..124 {
            for x in 40..47 {
                dug[z * w + x] = 1;
            }
        }
        let new = cells_of(&dug, &level);
        let kinds = [0, 1];
        let (r, texels) = shore_window(&old, &new, w, h, &kinds, [0, 0, w, h]).expect("a change");
        assert_eq!(r, [40usize.saturating_sub(WINDOW), 120 - WINDOW, (47 + WINDOW).min(w), (124 + WINDOW).min(h)]);
        let (whole, before) = (shore_texels(&new, w, h, &kinds), shore_texels(&old, w, h, &kinds));
        for z in 0..h {
            for x in 0..w {
                let i = z * w + x;
                if x >= r[0] && x < r[2] && z >= r[1] && z < r[3] {
                    let t = texels[(z - r[1]) * (r[2] - r[0]) + x - r[0]];
                    assert!(t.iter().zip(whole[i]).all(|(a, b)| (a - b).abs() < 1e-4), "{x},{z}: {t:?} for {:?}", whole[i]);
                } else {
                    assert_eq!(whole[i], before[i], "{x},{z} changed past the window");
                }
            }
        }
        // grass painted on grass far from water: nothing
        let mut grass = new.clone();
        grass[(10 * w + 200) * 4] = 0;
        assert!(shore_window(&new, &grass, w, h, &kinds, [0, 0, w, h]).is_none());
        // and looked for only where the cells changed: the same
        assert_eq!(shore_window(&old, &new, w, h, &kinds, [40, 120, 47, 124]), Some((r, texels)));
    }

    /// The floor shows through the water whole to three levels down, half of it at five, a
    /// trace at six, fading smoothly, and none of it from seven levels down.
    #[test]
    fn the_floor_fades_out_by_seven_levels_down() {
        assert_eq!((floor_visibility(0.0), floor_visibility(2.0), floor_visibility(FLOOR_FULL)), (1.0, 1.0, 1.0));
        assert_eq!((floor_visibility(FLOOR_GONE), floor_visibility(7.0), floor_visibility(20.0)), (0.0, 0.0, 0.0));
        assert!((floor_visibility(5.0) - 0.5).abs() < 1e-6, "halfway down the fade, half of it");
        assert!(floor_visibility(4.0) > 0.8 && (0.1..0.2).contains(&floor_visibility(6.0)), "clear at four, faint at six");
        let steps: Vec<f32> = (0..=80).map(|k| floor_visibility(k as f32 * 0.1)).collect();
        assert!(steps.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.05), "less and less, never a jump: {steps:?}");
    }

    /// The water darkens with its depth: not at all at its surface's level, all the way from
    /// eight levels down, smoothly between, and on past where the floor has gone from sight.
    #[test]
    fn the_water_darkens_with_its_depth() {
        assert_eq!((depth_shade(0.0), depth_shade(DEEP_FULL), depth_shade(20.0)), (0.0, 1.0, 1.0));
        assert!((depth_shade(DEEP_FULL / 2.0) - 0.5).abs() < 1e-6, "halfway down, half of it");
        assert!(depth_shade(FLOOR_GONE) < 1.0 && floor_visibility(FLOOR_GONE) == 0.0, "still darkening where no floor shows");
        let steps: Vec<f32> = (0..=150).map(|k| depth_shade(k as f32 * 0.1)).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.03), "more and more, never a jump: {steps:?}");
    }

    /// Looking straight down, the floor's light comes through whole at the surface, then less
    /// and less of it, red going first (teal, then dark), and none from seven levels down.
    #[test]
    fn the_water_drinks_the_floors_light_red_first() {
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
        assert_eq!(absorb(0.0, 1.0), [1.0, 1.0, 1.0], "nothing at the surface");
        assert!(near(absorb(1.0, 1.0), [0.657, 0.819, 0.951]), "{:?}", absorb(1.0, 1.0));
        assert!(near(absorb(3.0, 1.0), [0.284, 0.549, 0.861]), "{:?}", absorb(3.0, 1.0));
        assert!(near(absorb(5.0, 1.0), [0.061, 0.184, 0.389]), "{:?}", absorb(5.0, 1.0));
        assert_eq!(absorb(FLOOR_GONE, 1.0), [0.0, 0.0, 0.0], "gone at seven");
        assert_eq!(absorb(20.0, 1.0), [0.0, 0.0, 0.0]);
        for d in [1.0, 3.0, 5.0, 6.0] {
            let [r, g, b] = absorb(d, 1.0);
            assert!(r < g && g < b, "red first, then green, blue last at {d}: {r} {g} {b}");
        }
        // darker with depth, every channel, never a jump
        let steps: Vec<[f32; 3]> = (0..=80).map(|k| absorb(k as f32 * 0.1, 1.0)).collect();
        for c in 0..3 {
            assert!(steps.windows(2).all(|w| w[1][c] <= w[0][c] && w[0][c] - w[1][c] < 0.05), "channel {c}: {steps:?}");
        }
        // and the floor under it with the water's own colour the rest, darker with depth too:
        // lit sand and the lit sea over it at noon, linear, as the game draws them (fitted to
        // band colours shot in the browser), and how bright that looks (Rec. 709)
        let sand = [0.751, 0.607, 0.296];
        let sea = [0.054, 0.326, 0.674];
        let seen = |d: f32| {
            let t = absorb(d, 1.0);
            let c: Vec<f32> = (0..3).map(|k| sand[k] * t[k] + sea[k] * (1.0 - (1.0 - DEEP_TINT[k]) * depth_shade(d)) * (1.0 - t[k])).collect();
            [c[0], c[1], c[2]]
        };
        let lum = |d: f32| {
            let [r, g, b] = seen(d);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let steps: Vec<f32> = (0..=120).map(|k| lum(k as f32 * 0.1)).collect();
        assert!(steps.windows(2).all(|w| w[1] <= w[0]), "darker and darker: {steps:?}");
        assert!(lum(3.0) <= 0.8 * lum(1.0) && lum(5.0) <= 0.52 * lum(1.0), "a fifth darker at three, about half at five: {} {} {}", lum(1.0), lum(3.0), lum(5.0));
        let [r, g, b] = seen(3.0);
        assert!(g > r && b > r, "teal at three, not grey: {r} {g} {b}");
        // bluer the deeper, every tenth of a level, and bluer than the water was drawn before
        // (ABSORB 0.36, 0.21, 0.07 and the body 0.55 of itself, every channel)
        let blue = |c: [f32; 3]| c[2] / c[0];
        let steps: Vec<f32> = (0..=120).map(|k| blue(seen(k as f32 * 0.1))).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0]), "bluer and bluer: {steps:?}");
        let before = |d: f32| {
            let t = [0.36f32, 0.21, 0.07].map(|a| (-a * d).exp() * floor_visibility(d));
            let body = 1.0 - 0.45 * depth_shade(d);
            let c: Vec<f32> = (0..3).map(|k| sand[k] * t[k] + sea[k] * body * (1.0 - t[k])).collect();
            [c[0], c[1], c[2]]
        };
        for (d, more) in [(1.0, 1.02), (3.0, 1.1), (5.0, 1.3), (8.0, 1.8)] {
            assert!(blue(seen(d)) >= more * blue(before(d)), "at {d}, {more} times as blue at least: {} against {}", blue(seen(d)), blue(before(d)));
        }
        // the deep body: darker and bluer, red kept least
        const { assert!(DEEP_TINT[0] < DEEP_TINT[1] && DEEP_TINT[1] < DEEP_TINT[2]) };
    }

    /// The caustics are all there a level down, about half at three, and gone where the
    /// floor is gone from sight.
    #[test]
    fn the_caustics_fade_with_depth_and_are_gone_with_the_floor() {
        assert_eq!((caustic_fade(0.0), caustic_fade(1.0)), (1.0, 1.0), "all of them to a level down");
        assert!((0.45..0.6).contains(&caustic_fade(3.0)), "about half at three: {}", caustic_fade(3.0));
        assert_eq!((caustic_fade(FLOOR_GONE), caustic_fade(20.0)), (0.0, 0.0), "none where the floor's gone");
        assert!(caustic_fade(5.0) <= floor_visibility(5.0), "never more than the floor that shows");
        let steps: Vec<f32> = (0..=80).map(|k| caustic_fade(k as f32 * 0.1)).collect();
        assert!(steps.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.05), "less and less, never a jump: {steps:?}");
    }

    /// The caustics are the sun's: on by day (dawn to dusk, its light warm), off by the
    /// moon and the twilight's blue (the day's keys in `engine-game`'s stage, linear).
    #[test]
    fn the_caustics_are_the_suns_not_the_moons() {
        let lin = |hex: u32| {
            let c = |v: u32| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            [c(hex >> 16 & 255), c(hex >> 8 & 255), c(hex & 255)]
        };
        for (what, sun) in [("noon", 0xfff2dc), ("dawn", 0xffb98a), ("morning", 0xffd2a0), ("dusk", 0xffa060)] {
            assert_eq!(daylight(lin(sun)), 1.0, "{what}");
        }
        for (what, sun) in [("night", 0x8fa8ff), ("twilight", 0xb0a0e0)] {
            assert_eq!(daylight(lin(sun)), 0.0, "{what}");
        }
        // (its intensity doesn't count: only its colour)
        assert_eq!(daylight(lin(0xfff2dc).map(|c| c * 0.1)), 1.0);
    }

    /// A water cell right at its surface has its floor a level down, deeper toward a
    /// deeper cell beside it, and as deep as that cell's at their shared edge: the floor seen
    /// through the water is the same on both sides of it, no line.
    #[test]
    fn a_cell_at_its_surface_meets_a_deeper_one_with_no_line() {
        assert_eq!((surface_depth(0.0), surface_depth(0.1)), (SURFACE_DEPTH, SURFACE_DEPTH), "a level, away from deeper water");
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6);
        for deeper in 1..=8 {
            let d = deeper as f32;
            // at the edge the four nearest cells' centres are half this cell's (0), half that
            // one's (d): the smoothed depth is d / 2, and the floor as deep as that cell's
            assert_eq!(surface_depth(d / 2.0), d);
            assert!(near(absorb(surface_depth(d / 2.0), 0.8), absorb(d, 0.8)), "the same floor seen at {d}");
        }
        // and deeper, never a jump, from the cell's middle to its edge
        let steps: Vec<f32> = (0..=50).map(|k| surface_depth(k as f32 * 0.01)).collect();
        assert!(steps.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.03), "{steps:?}");
        // the floor shows through it as through a level of water: sand, teal-tinted
        assert_eq!(absorb(SURFACE_DEPTH, 1.0), absorb(1.0, 1.0));
    }

    /// Seen through the see-through water, a cell at its surface (its floor's bevel, its face
    /// down to a cell D deeper) is as deep as its solid part shows it, at least: so its face
    /// is one shade from the surface down to its foot, that shade the deeper floor's there,
    /// and the edge shows once, wherever the view comes from (no band of a shallower shade
    /// down the face, whose foot would move as the view turns).
    #[test]
    fn a_cell_at_its_surface_is_one_depth_down_its_face_to_the_deeper_floor() {
        for deeper in 1..=4 {
            let d = deeper as f32;
            // on the face, at the cells' shared edge (`under` is d / 2 there), from the surface
            // down to its foot: all of it as deep as the deeper floor
            for k in 0..=10 {
                let real = d * k as f32 / 10.0;
                assert_eq!(shallow_depth(real, d / 2.0), d, "{real} down a face of {d}");
            }
        }
        // its floor, a hair under it, as its solid part shows it, and its bevel too
        assert_eq!(shallow_depth(0.02, 0.0), SURFACE_DEPTH);
        assert_eq!(shallow_depth(0.24, 0.3), surface_depth(0.3));
    }

    /// A cell's floor is bevelled within BEVEL of a side down to lower ground, and across a
    /// corner where only the cell across it is lower, as the world's mesh bevels it: nowhere
    /// else, so the surface over a level floor stays solid.
    #[test]
    fn the_bevel_is_where_the_floor_steps_down() {
        let level = [0i8; 4];
        // level all round: no bevel anywhere
        for (u, v) in [(0.01, 0.01), (0.5, 0.5), (0.99, 0.1), (0.1, 0.99)] {
            assert!(!over_bevel(0, level, level, u, v), "{u}, {v}");
        }
        // east steps down: a strip BEVEL wide along the east side, the rest level
        let east = [0, 0, 0, -1];
        assert!(over_bevel(0, east, level, 0.9, 0.5) && over_bevel(0, east, level, 0.79, 0.02));
        assert!(!over_bevel(0, east, level, 0.77, 0.5) && !over_bevel(0, east, level, 0.1, 0.5));
        // higher ground beside it (a bank): no bevel, the water stays solid there
        assert!(!over_bevel(0, [1, 1, 1, 1], [1; 4], 0.05, 0.05));
        // the Abyss, and the deeper floor, are lower
        assert!(over_bevel(0, [i8::MIN, 0, 0, 0], level, 0.5, 0.1));
        // only the cell across the south-east corner lower: that corner cut, across it
        let se = [0, 0, 0, -1];
        assert!(over_bevel(0, level, se, 0.9, 0.9) && !over_bevel(0, level, se, 0.85, 0.9));
        assert!(!over_bevel(0, level, se, 0.1, 0.1));
        // lower all round past a south side that steps down: its strip, and the north corners
        // cut, their sides level
        let south = [0, -1, 0, 0];
        assert!(over_bevel(0, south, [-1; 4], 0.5, 0.9) && over_bevel(0, south, [-1; 4], 0.1, 0.1) && over_bevel(0, south, [-1; 4], 0.9, 0.05));
        assert!(!over_bevel(0, south, [-1; 4], 0.5, 0.5) && !over_bevel(0, south, [-1; 4], 0.15, 0.15));
    }

    /// The water's colour darkens in painted bands: flat-ish inside a band, stepping softly
    /// at its edges, never back up, never far off the true depth, and none of it at the
    /// surface (a cell at its surface meets the shore's dry tops with no line).
    #[test]
    fn the_water_darkens_in_soft_bands() {
        for w in [-0.24, 0.0, 0.24] {
            assert_eq!(painted_depth(0.0, w), 0.0, "at the surface, wobble {w}");
            let d: Vec<f32> = (0..=900).map(|k| painted_depth(k as f32 * 0.01, w)).collect();
            assert!(d.windows(2).all(|p| p[1] >= p[0]), "never back up, wobble {w}");
            assert!(d.iter().enumerate().all(|(k, &p)| (p - k as f32 * 0.01).abs() <= BANDED * 3.1), "near the true depth, wobble {w}");
        }
        // inside a band it barely darkens; across its edge it steps
        let flat = painted_depth(1.8, 0.0) - painted_depth(1.2, 0.0);
        let step = painted_depth(2.4, 0.0) - painted_depth(2.0, 0.0);
        assert!(flat < 0.6 * (1.0 - BANDED) * 1.01 && step > 1.0, "{flat} inside, {step} across");
        // the deepest band's top darkens it nearly all the way
        assert!(depth_shade(painted_depth(DEEP_FULL, 0.0)) > 0.95);
    }

    /// Looking aslant, the view crosses more water to the same floor (darker), but never more
    /// than twice its depth: the far shallows don't go black at once.
    #[test]
    fn a_slanting_view_crosses_more_water_to_twice_its_depth() {
        let straight = absorb(2.0, 1.0);
        let slant = absorb(2.0, 0.7);
        let grazing = absorb(2.0, 0.1);
        assert!((0..3).all(|c| slant[c] < straight[c] && grazing[c] < slant[c]));
        assert_eq!(grazing, absorb(2.0, 0.5), "no longer than twice the depth");
    }

    /// Levels as the cells' texture has them: signed bytes.
    fn levels(l: &[i8]) -> Vec<u8> {
        l.iter().map(|&l| l as u8).collect()
    }

    /// Cells under level 0 are under the sea: water, the sea's (the map's oceanic water) where
    /// they're not water themselves, the Abyss too; a beach on 0 next to them knows it, a cliff
    /// over them doesn't.
    #[test]
    fn the_cells_under_level_0_are_under_the_sea() {
        let (w, h) = (9, 3);
        // the sea (terrain 1, oceanic) far west, then floors of sand (0) going up to a beach on
        // 0, the Abyss among them, and a cliff (level 2) past the beach
        let terrain = [1, 0, 0, 0, 0, 0, 0, 0, 0].repeat(h);
        let level = levels(&[0, -6, -3, -128, -1, 0, 0, 2, 2].repeat(h));
        let t = shore_texels(&cells_of(&terrain, &level), w, h, &[0, 2]);
        let at = |x: usize| t[w + x];
        for x in [0, 1, 2, 4] {
            assert!(at(x)[0] < 0.0 && at(x)[3] == 2.0, "{x}: under the sea, the sea's (terrain 1, plus one): {:?}", at(x));
        }
        assert!(at(3)[0] < 0.0 && at(3)[3] == -3.0, "the Abyss: the sea's, plus one, negated: {:?}", at(3));
        assert!(at(5)[0] > 0.0 && at(5)[3] == 2.0, "the beach on 0 knows the sea next to it: {:?}", at(5));
        assert_eq!(at(7)[3], 0.0, "the cliff over it doesn't");
        // the same map with its levels 0 and up only: the floors are land, as ever
        let flat = levels(&[0, 0, 0, 0, 0, 0, 0, 2, 2].repeat(h));
        let t = shore_texels(&cells_of(&terrain, &flat), w, h, &[0, 2]);
        assert!(t[w + 1][0] > 0.0 && t[w + 1][3] == 2.0 && t[w + 4][3] == 0.0);
    }

    /// The sea over the floors: the map's most common oceanic water, else its most common
    /// water, else none (then the floors' water says 0, and the shader has its own blue).
    #[test]
    fn the_sea_is_the_maps_own_ocean() {
        let kinds = [0, 1, 2, 2];
        let cells = |t: &[u8]| cells_of(t, &vec![0; t.len()]);
        assert_eq!(sea_terrain(&cells(&[1, 1, 1, 3, 2, 2, 0]), &kinds), Some(2), "oceanic, however much inland water");
        assert_eq!(sea_terrain(&cells(&[1, 0, 0]), &kinds), Some(1), "no ocean: the water there is");
        assert_eq!(sea_terrain(&cells(&[0, 0]), &kinds), None);
        let floors = cells_of(&[0, 0, 0, 0], &levels(&[0, -1, -2, 0]));
        let t = shore_texels(&floors, 4, 1, &kinds);
        assert!(t[1][0] < 0.0 && t[1][3] == 0.0, "under the sea, which is no water of the map's: {:?}", t[1]);
    }

    /// The Abyss says so in the field's fourth, below 0 (the water over it, plus one, negated),
    /// and nothing else does: with the sea's terrain or none, in water painted on it, and a
    /// change to or from it comes out round it as the whole map's would.
    #[test]
    fn the_abyss_is_marked_below_0_and_nothing_else_is() {
        let (w, h) = (6, 2);
        let kinds = [0, 2, 1];
        // the sea (terrain 1), the Abyss under sand (0) and under inland water (2), a floor at
        // -4, a beach on 0
        let terrain = [1, 0, 2, 0, 0, 0].repeat(h);
        let level = levels(&[0, -128, -128, -4, 0, 0].repeat(h));
        let t = shore_texels(&cells_of(&terrain, &level), w, h, &kinds);
        assert_eq!(t[1][3], -3.0, "under sand: the sea's (terrain 1), plus one, negated");
        assert_eq!(t[2][3], -4.0, "painted with water: that water's own (terrain 2)");
        assert!([0, 3, 4, 5].iter().all(|&x| t[x][3] >= 0.0), "only the Abyss: {t:?}");
        // a map with no water at all: the Abyss is still told, the sea with no terrain
        let dry = cells_of(&[0, 0, 0], &levels(&[0, -128, -2]));
        let t = shore_texels(&dry, 3, 1, &kinds);
        assert_eq!((t[1][3], t[2][3]), (-1.0, 0.0));
        // the Abyss dug in a floor, and filled back: worked out round it as the whole map's
        let (w, h) = (100, 80);
        let terrain: Vec<u8> = (0..w * h).map(|i| (i % w < 10) as u8).collect();
        let floor: Vec<i8> = vec![-3; w * h];
        let mut dug = floor.clone();
        dug[40 * w + 50] = -128;
        let (old, new) = (cells_of(&terrain, &levels(&floor)), cells_of(&terrain, &levels(&dug)));
        for (a, b) in [(&old, &new), (&new, &old)] {
            let (r, texels) = shore_window(a, b, w, h, &kinds, [0, 0, w, h]).expect("a change");
            let whole = shore_texels(b, w, h, &kinds);
            for z in r[1]..r[3] {
                for x in r[0]..r[2] {
                    assert_eq!(texels[(z - r[1]) * (r[2] - r[0]) + x - r[0]], whole[z * w + x], "{x},{z}");
                }
            }
        }
        assert_eq!(shore_texels(&new, w, h, &kinds)[40 * w + 50][3], -3.0);
    }

    /// A floor dug under the sea, or the sea's water changed, comes out round the change as the
    /// whole map's would.
    #[test]
    fn a_change_under_the_sea_is_worked_out_as_the_whole_map_would_be() {
        let (w, h) = (120, 90);
        let kinds = [0, 2, 2];
        // the sea (terrain 1) west of x 20, floors of sand at -2 from there to x 40, land on 0
        let terrain: Vec<u8> = (0..w * h).map(|i| (i % w < 20) as u8).collect();
        let level: Vec<i8> = (0..w * h).map(|i| if (20..40).contains(&(i % w)) { -2 } else { 0 }).collect();
        let old = cells_of(&terrain, &levels(&level));
        // a pit dug on the land, deeper under the floor (no wetter), and a floor raised to 0
        let mut dug = level.clone();
        for z in 60..63 {
            for x in 80..84 {
                dug[z * w + x] = -1;
            }
        }
        dug[10 * w + 30] = -5;
        dug[11 * w + 39] = 0;
        let new = cells_of(&terrain, &levels(&dug));
        let (r, texels) = shore_window(&old, &new, w, h, &kinds, [0, 0, w, h]).expect("a change");
        let whole = shore_texels(&new, w, h, &kinds);
        for z in r[1]..r[3] {
            for x in r[0]..r[2] {
                let t = texels[(z - r[1]) * (r[2] - r[0]) + x - r[0]];
                assert!(t.iter().zip(whole[z * w + x]).all(|(a, b)| (a - b).abs() < 1e-4), "{x},{z}: {t:?} for {:?}", whole[z * w + x]);
            }
        }
        assert!(whole[61 * w + 81][0] < 0.0 && whole[61 * w + 81][3] == 2.0, "the pit is under the sea");
        // more of another ocean than the old one: the sea is another water, all over the map
        let mut other = terrain.clone();
        for t in other.iter_mut().skip(w * 30).take(w * 40) {
            if *t == 0 {
                *t = 2;
            }
        }
        let changed = cells_of(&other, &levels(&level));
        let (r, texels) = shore_window(&old, &changed, w, h, &kinds, [0, 30, w, 70]).expect("a change");
        assert_eq!(r, [0, 0, w, h]);
        assert_eq!(texels[5 * w + 30][3], 3.0, "a floor far from the change is under the new sea");
    }

    // the shader's noise, as it has it (`hash2`, `noise`, `fbm`, `shore_wobble`)
    fn fract(x: f32) -> f32 {
        x - x.floor()
    }

    fn hash2(p: [f32; 2]) -> f32 {
        let q = [fract(p[0] * 0.1031), fract(p[1] * 0.1030)];
        let d = q[0] * (q[1] + 33.33) + q[1] * (q[0] + 33.33);
        let r = [q[0] + d, q[1] + d];
        fract((r[0] + r[1]) * r[0])
    }

    fn noise(p: [f32; 2]) -> f32 {
        let i = [p[0].floor(), p[1].floor()];
        let f = [p[0] - i[0], p[1] - i[1]];
        let u = f.map(|f| f * f * (3.0 - 2.0 * f));
        let a = hash2(i);
        let b = hash2([i[0] + 1.0, i[1]]);
        let c = hash2([i[0], i[1] + 1.0]);
        let d = hash2([i[0] + 1.0, i[1] + 1.0]);
        let mix = |x: f32, y: f32, t: f32| x + (y - x) * t;
        mix(mix(a, b, u[0]), mix(c, d, u[0]), u[1])
    }

    fn fbm(p: [f32; 2]) -> f32 {
        let at = |k: f32, o: f32| noise([p[0] * k + o, p[1] * k + o]);
        (at(1.0, 0.0) * 0.5 + at(2.03, 17.1) * 0.25 + at(4.1, 31.7) * 0.125) / 0.875
    }

    fn shore_wobble(pg: [f32; 2]) -> f32 {
        (noise([pg[0] * 1.7, pg[1] * 1.7]) - 0.5) * 0.36 + (noise([pg[0] * 4.3 + 9.1, pg[1] * 4.3 + 9.1]) - 0.5) * 0.12
    }

    /// The shader's `shore_at` (its distance and its way to the land) over `texels` (no ring of
    /// cells round them: a cell's centre is at its corner plus a half).
    fn shore_at(texels: &[[f32; 4]], w: usize, h: usize, p: [f32; 2]) -> (f32, [f32; 2]) {
        let q = [p[0] - 0.5, p[1] - 0.5];
        let b = [q[0].floor(), q[1].floor()];
        let f = [q[0] - b[0], q[1] - b[1]];
        let t = |dx: f32, dz: f32| texels[((b[1] + dz).clamp(0.0, h as f32 - 1.0) as usize) * w + (b[0] + dx).clamp(0.0, w as f32 - 1.0) as usize];
        let v: Vec<f32> = (0..3).map(|k| {
            let row0 = t(0.0, 0.0)[k] + (t(1.0, 0.0)[k] - t(0.0, 0.0)[k]) * f[0];
            let row1 = t(0.0, 1.0)[k] + (t(1.0, 1.0)[k] - t(0.0, 1.0)[k]) * f[0];
            row0 + (row1 - row0) * f[1]
        }).collect();
        let len = (v[1] * v[1] + v[2] * v[2]).sqrt();
        (v[0], if len > 0.05 { [v[1] / len, v[2] / len] } else { [0.0, 0.0] })
    }

    /// The inland ripples' phases at `p` of the map (its origin `o` in the world's grid), the
    /// wind blowing `way`, time left out: the shader `water`'s (the wind's set, the shore's set),
    /// and the one it had before, along a way turning from the wind's to the shore's.
    fn ripple_phases(texels: &[[f32; 4]], w: usize, h: usize, o: [f32; 2], way: [f32; 2], p: [f32; 2]) -> [f32; 3] {
        let pg = [p[0] + o[0], p[1] + o[1]];
        let (sd, land_way) = shore_at(texels, w, h, p);
        let wob = shore_wobble(pg);
        let depth = -(sd + wob).min(0.0);
        let near = 1.0 - smoothstep(3.0, 5.0, depth);
        let (u, v) = (pg[0] * way[0] + pg[1] * way[1], -pg[0] * way[1] + pg[1] * way[0]);
        let ph = u * STROKES + fbm([u * 0.3, v * 0.5]) * 1.6;
        let shore_d = depth + wob;
        let ph_shore = -shore_d * STROKES + fbm([pg[0] * 0.35 + 5.3, pg[1] * 0.35 + 5.3]) * 1.2;
        // before: the way itself turned
        let to_land = if land_way[0] * land_way[0] + land_way[1] * land_way[1] > 0.5 { land_way } else { way };
        let flip = if to_land[0] * way[0] + to_land[1] * way[1] < 0.0 { -1.0 } else { 1.0 };
        let g = [way[0] + (to_land[0] * flip - way[0]) * near + 0.0001, way[1] + (to_land[1] * flip - way[1]) * near];
        let len = (g[0] * g[0] + g[1] * g[1]).sqrt();
        let go = [g[0] / len, g[1] / len];
        let (u, v) = (pg[0] * go[0] + pg[1] * go[1], -pg[0] * go[1] + pg[1] * go[0]);
        let old = u * STROKES + fbm([u * 0.3, v * 0.5]) * 1.6;
        [ph, ph_shore, old]
    }

    /// The inland ripples near a shore that turns (round an island, into a bay) keep their
    /// strokes' spacing, about `STROKES` to a cell, however far from the world's middle the map
    /// lies: each set's phase rises by between half and twice that a cell for nearly every point
    /// 1.6 to 5 cells out on the water, the same at the world's middle as 1000 cells off. The
    /// phase the shader had before (along a way that turned) packed the strokes far out.
    #[test]
    fn the_ripples_keep_their_spacing_by_a_turning_shore_anywhere_in_the_world() {
        let (w, h) = (48, 40);
        // an island (a disc) and a headland in an L, in a lake
        let land = |x: usize, z: usize| {
            let (dx, dz) = (x as f32 - 14.0, z as f32 - 20.0);
            dx * dx + dz * dz <= 25.0 || ((30..38).contains(&x) && (8..12).contains(&z)) || ((30..34).contains(&x) && (8..22).contains(&z))
        };
        let terrain: Vec<u8> = (0..w * h).map(|i| if land(i % w, i / w) { 0 } else { 1 }).collect();
        let texels = shore_texels(&cells_of(&terrain, &vec![0; w * h]), w, h, &[0, 1]);
        let way = [(150f32).to_radians().cos(), (150f32).to_radians().sin()];
        let spread = |o: [f32; 2], set: usize| {
            let mut rates = vec![];
            let e = 0.02;
            for zi in 0..((h - 4) * 3) {
                for xi in 0..((w - 4) * 3) {
                    let p = [2.0 + xi as f32 / 3.0 + 0.13, 2.0 + zi as f32 / 3.0 + 0.07];
                    let (sd, _) = shore_at(&texels, w, h, p);
                    if !(-5.0..=-1.6).contains(&sd) {
                        continue;
                    }
                    let at = |dx: f32, dz: f32| ripple_phases(&texels, w, h, o, way, [p[0] + dx, p[1] + dz])[set];
                    let g = [(at(e, 0.0) - at(-e, 0.0)) / (2.0 * e), (at(0.0, e) - at(0.0, -e)) / (2.0 * e)];
                    rates.push((g[0] * g[0] + g[1] * g[1]).sqrt() / STROKES);
                }
            }
            rates.sort_by(f32::total_cmp);
            let q = |f: f32| rates[((rates.len() - 1) as f32 * f) as usize];
            assert!(rates.len() > 500, "{} points by the shore", rates.len());
            [q(0.03), q(0.5), q(0.97)]
        };
        for set in [0, 1] {
            let here = spread([0.0, 0.0], set);
            let far = spread([1000.0, 1000.0], set);
            for [low, mid, high] in [here, far] {
                assert!(low >= 0.5 && high <= 2.0, "set {set}: the strokes' spacing between half and twice: {here:?} at the middle, {far:?} far out");
                assert!((0.75..=1.35).contains(&mid), "set {set}: about STROKES a cell: {here:?}, {far:?}");
            }
            assert!((here[1] - far[1]).abs() < 0.1, "set {set}: the same anywhere: {here:?}, {far:?}");
        }
        let far = spread([1000.0, 1000.0], 2);
        assert!(far[2] > 4.0, "the old phase packed the strokes far out: {far:?}");
    }

    /// The shader's swash: how far up a beach inland water goes (`onshore`: how hard the wind
    /// pushes onto it, 0 to 1), and its edge at `cycle` of its come-and-go (`swash_up`,
    /// `swash_front`).
    fn swash_reach_inland(onshore: f32) -> f32 {
        0.38 + (1.2 * onshore).min(0.5)
    }

    fn swash_front(reach: f32, cycle: f32) -> f32 {
        let up = smoothstep(0.0, 0.3, cycle) * (1.0 - smoothstep(0.3, 1.0, cycle));
        let back = smoothstep(0.45, 0.75, cycle) * (1.0 - smoothstep(0.8, 1.0, cycle));
        reach * up + (-BACKWASH - reach * up) * back
    }

    /// The water at the shore comes and goes slowly (no faster than every 4 s: the inland
    /// foam lines run on the swash's time, not the wind's quick laps), goes some way up every
    /// inland beach and further where the default breeze (0.2) pushes onto it, and draws back
    /// below its line, a quarter of a cell or more, before the next wave: smooth all the way
    /// round, from one wave to the next.
    #[test]
    fn the_swash_goes_up_the_beach_and_draws_back_below_the_line_slowly() {
        for period in [SWASH_INLAND, SWASH_SEA] {
            assert!((4.0..=6.0).contains(&period), "a wave every 4 to 6 s: {period}");
        }
        assert!(swash_reach_inland(0.0) >= 0.35, "up every beach: {}", swash_reach_inland(0.0));
        assert!(swash_reach_inland(0.2) >= 0.6, "further where the breeze pushes: {}", swash_reach_inland(0.2));
        assert!(swash_reach_inland(1.0) <= 1.0, "within the cells that know their water: {}", swash_reach_inland(1.0));
        for reach in [swash_reach_inland(0.0), swash_reach_inland(0.2), 1.3] {
            let n = 1000;
            let fronts: Vec<f32> = (0..=n).map(|k| swash_front(reach, k as f32 / n as f32)).collect();
            let top = fronts.iter().copied().fold(f32::MIN, f32::max);
            let low = fronts.iter().copied().fold(f32::MAX, f32::min);
            assert!(top >= reach * 0.8, "up to its reach: {top} of {reach}");
            assert!(low <= -0.25, "drawn back below the line: {low}");
            let back = fronts.iter().filter(|&&f| f <= -0.2).count() as f32 / n as f32;
            assert!(back >= 0.1, "drawn back a while: {back} of the cycle");
            assert!(fronts[0].abs() < 1e-6 && fronts[n].abs() < 1e-6, "from one wave to the next with no jump");
            let jump = fronts.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.01, "smooth all the way round: {jump}");
        }
    }

    #[test]
    fn with_no_shore_everything_is_far() {
        assert!(shore_field(&[false; 12], 4, 3).iter().all(|&d| d == SHORE_FAR));
        assert!(shore_field(&[true; 12], 4, 3).iter().all(|&d| d == -SHORE_FAR));
        assert!(shore_field(&[true; 5], 4, 3).iter().all(|&d| d == SHORE_FAR), "a field that doesn't fit: nothing known");
    }
}
