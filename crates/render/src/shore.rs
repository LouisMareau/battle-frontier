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
/// below its line between waves: the shader's `SWASH_INLAND`, `SWASH_SEA` and `BACKWASH`. The
/// sea's is two of its waves' periods (1 / 0.38 s): a swash each second wave.
pub const SWASH_INLAND: f32 = 5.0;
pub const SWASH_SEA: f32 = 5.263158;
pub const BACKWASH: f32 = 0.4;

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The sea's waves' wavenumber (cycles a cell): `SEA_K_OPEN` out at sea, growing smoothly to
/// `SEA_K_SHORE` at the shore from `SEA_SHOAL` cells out: the shader's `SEA_K_OPEN`,
/// `SEA_K_SHORE` and `SEA_SHOAL`.
pub const SEA_K_OPEN: f32 = 0.45;
pub const SEA_K_SHORE: f32 = 1.25;
pub const SEA_SHOAL: f32 = 9.0;

/// The sea's wavenumber `depth` cells out from its edge (shorter waves as they shoal).
pub fn sea_k(depth: f32) -> f32 {
    SEA_K_OPEN + (SEA_K_SHORE - SEA_K_OPEN) * smoothstep(SEA_SHOAL, 0.0, depth)
}

/// The sea's phase (cycles) `d` from its edge (cells, negative out on it): `sea_k` summed over
/// the way in, its integral in closed form (the smoothstep's is t^3 (1 - t/2)), so the crests
/// keep the spacing the wavenumber gives them; past the edge, the shore's. Out at sea
/// (`SEA_SHOAL` out and further) the open sea's as it always was, `d * SEA_K_OPEN`: nearer,
/// the cycles the shoaling adds (the shader's `sea_phase`).
pub fn sea_phase(d: f32) -> f32 {
    let depth = (-d).max(0.0);
    let t = (depth / SEA_SHOAL).min(1.0);
    let more = SEA_SHOAL * (t - t * t * t * (1.0 - 0.5 * t) - 0.5);
    d.max(0.0) * SEA_K_SHORE - SEA_K_OPEN * depth - (SEA_K_SHORE - SEA_K_OPEN) * more
}

/// How steep the sea's shore wave is (its height times its wavenumber, radians; the old
/// painted slope was 0.22 of the swell), each of the wind's two swells, and how far a wave's
/// horizontal displacement goes along its way for its height: the shader's `SHORE_STEEP`,
/// `SWELL_STEEP` and `CHOP`.
pub const SHORE_STEEP: f32 = 0.14;
pub const SWELL_STEEP: f32 = 0.03;
pub const CHOP: f32 = 1.0;
/// The wind's two swells: cycles a cell, turned from the wind's way (radians), cycles a
/// second: the shader's `SWELL_A` and `SWELL_B`.
pub const SWELL_A: [f32; 3] = [0.55, 0.0, 0.42];
pub const SWELL_B: [f32; 3] = [0.8, 0.6, 0.51];

/// The sea's waves summed at a point (the shader's `Waves`): the height (cells), its
/// gradient, the horizontal displacement's derivatives (the surface's map is the identity less
/// `[[dxx, dxz], [dxz, dzz]]`: it folds where that's singular, the foam's signal), the
/// height's second derivatives (the caustics'), and the waves' heights added up (`amp`). Each
/// wave is `A sin(k.p + phase)`, its displacement `CHOP k/|k| A cos(k.p + phase)`
/// (Tessendorf's Gerstner sum, eq. 26 to 30 and 44 to 49, with the height on the sine).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Waves {
    pub h: f32,
    pub grad: [f32; 2],
    pub dxx: f32,
    pub dxz: f32,
    pub dzz: f32,
    pub hxx: f32,
    pub hxz: f32,
    pub hzz: f32,
    pub amp: f32,
    /// the shore's wave's own height (the first added), what the paint's crests are keyed to
    pub main: f32,
}

/// One wave more in the sum: its wavevector `k` (radians a cell), height `a`, phase here `th`
/// (the shader's `wave_add`).
pub fn wave_add(w: &mut Waves, k: [f32; 2], a: f32, th: f32) {
    let (s, c) = th.sin_cos();
    let kl = (k[0] * k[0] + k[1] * k[1]).sqrt().max(0.0001);
    let u = [k[0] / kl, k[1] / kl];
    let q = CHOP * kl * a * s;
    w.h += a * s;
    w.grad = [w.grad[0] + k[0] * (a * c), w.grad[1] + k[1] * (a * c)];
    w.dxx += q * u[0] * u[0];
    w.dxz += q * u[0] * u[1];
    w.dzz += q * u[1] * u[1];
    w.hxx -= a * s * k[0] * k[0];
    w.hxz -= a * s * k[0] * k[1];
    w.hzz -= a * s * k[1] * k[1];
    w.amp += a;
}

/// A swell's wavevector (radians a cell): `sw` turned from the wind's way `way` (the shader's
/// `swell_k`).
pub fn swell_k(way: [f32; 2], sw: [f32; 3]) -> [f32; 2] {
    let (s, c) = sw[1].sin_cos();
    let f = std::f32::consts::TAU * sw[0];
    [(way[0] * c - way[1] * s) * f, (way[0] * s + way[1] * c) * f]
}

/// The sea's waves at `pg`, `depth` cells out, at `time` (the shader's `waves`): the shore's
/// wave on the sea's phase `ph` (turns), its wavevector along the way to the land `land` (a
/// unit), and the wind's two swells along the wind's way `way` (a unit; `strength` 0 to 1),
/// fading out in the last cells to the shore, all as big as `size` (the swell there, a
/// gust's) says.
#[allow(clippy::too_many_arguments)]
pub fn sea_waves(pg: [f32; 2], ph: f32, depth: f32, land: [f32; 2], way: [f32; 2], strength: f32, size: f32, time: f32) -> Waves {
    let tau = std::f32::consts::TAU;
    let mut w = Waves::default();
    let k0 = [land[0] * tau * sea_k(depth), land[1] * tau * sea_k(depth)];
    wave_add(&mut w, k0, SHORE_STEEP * size / (k0[0] * k0[0] + k0[1] * k0[1]).sqrt(), ph * tau);
    w.main = w.amp;
    let steep = SWELL_STEEP * size * (0.4 + 0.6 * strength) * smoothstep(1.0, 4.0, depth);
    for sw in [SWELL_A, SWELL_B] {
        let k = swell_k(way, sw);
        let kl = (k[0] * k[0] + k[1] * k[1]).sqrt();
        wave_add(&mut w, k, steep / kl, k[0] * pg[0] + k[1] * pg[1] - tau * sw[2] * time);
    }
    w
}

/// How much the waves' map (the identity less the displacement's derivatives) squeezes the
/// water where it squeezes it most: its smaller eigenvalue, 1 flat, 0 where a displaced
/// surface would fold over (the shader's `folding`).
pub fn folding(w: &Waves) -> f32 {
    let half = 0.5 * (w.dxx - w.dzz);
    1.0 - 0.5 * (w.dxx + w.dzz) - (half * half + w.dxz * w.dxz).sqrt()
}

/// The open sea's foam where the waves squeeze the water: none at `FOLD_FOAM[0]` of
/// `folding` and over, all at `FOLD_FOAM[1]` and under; its trail the same `FOAM_TAPS - 1`
/// more times `FOAM_TAP` seconds back, each `FOAM_FADE` less a second older: the shader's
/// constants of the same names.
pub const FOLD_FOAM: [f32; 2] = [0.82, 0.78];
pub const FOAM_TAPS: i32 = 4;
pub const FOAM_TAP: f32 = 0.3;
pub const FOAM_FADE: f32 = 0.4;

/// The foam (0 to 1, before its noise and cut) where the waves squeeze the water to
/// `squeeze`, `back` seconds ago (the shader's `fold_foam`).
pub fn fold_foam(squeeze: f32, back: f32) -> f32 {
    smoothstep(FOLD_FOAM[0], FOLD_FOAM[1], squeeze) * (1.0 - back * FOAM_FADE)
}

/// The open sea's foam at `pg` and its trail (the shader's loop in `water`, before its noise):
/// `fold_foam` now and `FOAM_TAPS - 1` taps back, the most of them; the arguments as
/// `sea_waves`' (`ph` the phase now: it runs 0.38 turns a second).
#[allow(clippy::too_many_arguments)]
pub fn fold_trail(pg: [f32; 2], ph: f32, depth: f32, land: [f32; 2], way: [f32; 2], strength: f32, size: f32, time: f32) -> f32 {
    (0..FOAM_TAPS)
        .map(|k| {
            let back = k as f32 * FOAM_TAP;
            fold_foam(folding(&sea_waves(pg, ph + back * 0.38, depth, land, way, strength, size, time - back)), back)
        })
        .fold(0.0, f32::max)
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// The shader's `hash2`: 0 to 1 for a point.
fn hash2(p: [f32; 2]) -> f32 {
    let q = [fract(p[0] * 0.1031), fract(p[1] * 0.1030)];
    let d = q[0] * (q[1] + 33.33) + q[1] * (q[0] + 33.33);
    let r = [q[0] + d, q[1] + d];
    fract((r[0] + r[1]) * r[0])
}

/// The water's grain: two octaves of Perlin noise, `GRAIN_CELL` cycles a cell and twice that
/// at half as much; as much of it as `GRAIN_SHORE` by the shore, up to `GRAIN_SEA` from
/// `GRAIN_NEAR[1]` cells out (from `GRAIN_NEAR[0]`), tilting the water's normal `GRAIN_TILT`
/// in a full wind (`GRAIN_CALM` of that in the calm) and shading its colour `GRAIN_TONE` for
/// each of its own, drifting `GRAIN_DRIFT` cells a second the wind's way: the shader's
/// constants of the same names.
pub const GRAIN_CELL: f32 = 0.7;
pub const GRAIN_CALM: f32 = 0.5;
pub const GRAIN_SHORE: f32 = 0.1;
pub const GRAIN_SEA: f32 = 1.0;
pub const GRAIN_NEAR: [f32; 2] = [2.0, 10.0];
pub const GRAIN_TILT: f32 = 0.06;
pub const GRAIN_TONE: f32 = 0.08;
pub const GRAIN_DRIFT: f32 = 0.15;

fn grain_way(i: [f32; 2]) -> [f32; 2] {
    [hash2(i) * 2.0 - 1.0, hash2([i[0] + 19.19, i[1] + 7.31]) * 2.0 - 1.0]
}

/// Perlin's gradient noise at `p`: its value and its slope (the shader's `perlin`).
pub fn perlin(p: [f32; 2]) -> [f32; 3] {
    let i = [p[0].floor(), p[1].floor()];
    let f = [p[0] - i[0], p[1] - i[1]];
    let u = f.map(|f| f * f * f * (f * (f * 6.0 - 15.0) + 10.0));
    let du = f.map(|f| 30.0 * f * f * (f * (f - 2.0) + 1.0));
    let ga = grain_way(i);
    let gb = grain_way([i[0] + 1.0, i[1]]);
    let gc = grain_way([i[0], i[1] + 1.0]);
    let gd = grain_way([i[0] + 1.0, i[1] + 1.0]);
    let dot = |g: [f32; 2], x: f32, y: f32| g[0] * x + g[1] * y;
    let va = dot(ga, f[0], f[1]);
    let vb = dot(gb, f[0] - 1.0, f[1]);
    let vc = dot(gc, f[0], f[1] - 1.0);
    let vd = dot(gd, f[0] - 1.0, f[1] - 1.0);
    let k = va - vb - vc + vd;
    let v = va + u[0] * (vb - va) + u[1] * (vc - va) + u[0] * u[1] * k;
    let d = |c: usize, by: f32| ga[c] + u[0] * (gb[c] - ga[c]) + u[1] * (gc[c] - ga[c]) + u[0] * u[1] * (ga[c] - gb[c] - gc[c] + gd[c]) + du[c] * by;
    [v, d(0, vb - va + u[1] * k), d(1, vc - va + u[0] * k)]
}

/// The water's grain at `pg`, drifted `drift` cells: its value and its slope a cell (the
/// shader's `water_grain`).
pub fn water_grain(pg: [f32; 2], drift: [f32; 2]) -> [f32; 3] {
    let p = [(pg[0] - drift[0]) * GRAIN_CELL, (pg[1] - drift[1]) * GRAIN_CELL];
    let a = perlin(p);
    let b = perlin([p[0] * 2.0 + 5.3, p[1] * 2.0 + 1.7]);
    [a[0] + 0.5 * b[0], (a[1] + b[1]) * GRAIN_CELL, (a[2] + b[2]) * GRAIN_CELL]
}

/// The shore's meander: the water's edge `MEANDER` either way off its field's line, some
/// 1 / `MEANDER_CELL` cells long, over its short wobble (within 0.44 together: the four
/// nearest cells always hold land and water); the swash's cusps along a beach, its reach
/// `CUSP` more or less, some 1 / `CUSP_CELL` cells apart: the shader's constants of the same
/// names (its `shore_wobble` and `cusps`).
pub const MEANDER: f32 = 0.2;
pub const MEANDER_CELL: f32 = 0.3;
pub const CUSP: f32 = 0.25;
pub const CUSP_CELL: f32 = 0.25;
/// Out on the water: the shallows' painted bands `SHOAL_WANDER` cells wider or narrower
/// along the shore (none at its edge), some 1 / `SHOAL_CELL` cells long, and the sea's foam
/// along its edge `EDGE_FOAM` wider or narrower, some 1 / `EDGE_FOAM_CELL` cells long: the
/// shader's constants of the same names.
pub const SHOAL_WANDER: f32 = 1.0;
pub const SHOAL_CELL: f32 = 0.1;
pub const EDGE_FOAM: f32 = 0.5;
pub const EDGE_FOAM_CELL: f32 = 0.2;

/// How much grain the water has `depth` cells out from its shore (the shader's `grain_amount`).
pub fn grain_amount(depth: f32) -> f32 {
    GRAIN_SHORE + (GRAIN_SEA - GRAIN_SHORE) * smoothstep(GRAIN_NEAR[0], GRAIN_NEAR[1], depth)
}

/// The sky the water mirrors, painted as a Fresnel puts it: `SKY_F0` of it looking straight
/// down, up to `SKY_F0 + SKY_WASH` from `SKY_GRAZE` (1 - the cosine of the view from the
/// normal) on, in soft bands; the sun's streak where the water faces half-way between the sun
/// and the view within `STREAK_CALM` (1 - the cosine) in the calm, `STREAK_WINDY` in a full
/// wind, in three flat steps to `STREAK_LIGHT` of the sun at its middle: the shader's
/// constants of the same names.
pub const SKY_F0: f32 = 0.02;
pub const SKY_WASH: f32 = 0.3;
pub const SKY_GRAZE: f32 = 0.75;
pub const STREAK_CALM: f32 = 0.002;
pub const STREAK_WINDY: f32 = 0.012;
pub const STREAK_LIGHT: f32 = 1.2;

/// `t` (0 to 1) in three soft washes, `BANDED` of the bands, the rest the smooth run (the
/// shader's `washes`).
pub fn washes(t: f32) -> f32 {
    let bands = (smoothstep(0.24, 0.36, t) + smoothstep(0.56, 0.68, t) + smoothstep(0.88, 1.0, t)) / 3.0;
    t + (bands - t) * BANDED
}

/// How much of the sky the water mirrors, the cosine of the view from its normal `c` (the
/// shader's `sky_fresnel`).
pub fn sky_fresnel(c: f32) -> f32 {
    SKY_F0 + SKY_WASH * washes(smoothstep(0.0, SKY_GRAZE, 1.0 - c))
}

/// The sun's streak (0 to 1, in its steps) where the water faces `facing` (the cosine between
/// its normal and half-way to the sun), the wind `wind` strong (the shader's `sun_streak`).
pub fn sun_streak(facing: f32, wind: f32) -> f32 {
    let x = (1.0 - facing) / (STREAK_CALM + (STREAK_WINDY - STREAK_CALM) * wind);
    (smoothstep(1.0, 0.92, x) + smoothstep(0.55, 0.5, x) + smoothstep(0.22, 0.19, x)) / 3.0
}

/// Every `SWASH_SETS`-th swash is a set's, going `SET_REACH` times as far up the beach; the
/// sand it wet stays damp, `DAMP` darker than dry at first, drying over `DRY_TIME` seconds;
/// behind a front going back down a band `GLASS_BAND` cells wide stays glassy, `GLASSY` of
/// the sand's light: the shader's constants of the same names.
pub const SWASH_SETS: f32 = 3.0;
pub const SET_REACH: f32 = 1.4;
pub const DAMP: f32 = 0.4;
pub const DRY_TIME: f32 = 12.0;
pub const GLASS_BAND: f32 = 0.3;
pub const GLASSY: f32 = 0.62;

/// 1 while the swash is a set's (`turns`: how many swashes have come, the shader's
/// `swash_turns`), else 0 (the shader's `swash_set`).
pub fn swash_set(turns: f32) -> f32 {
    let n = turns.floor();
    if n - SWASH_SETS * (n / SWASH_SETS).floor() < 0.5 {
        1.0
    } else {
        0.0
    }
}

/// How damp the sand the last set's swash wet still is (`turns` as `swash_set`'s, a swash
/// `period` seconds): `DAMP` from its furthest, 0.3 of its way, drying slowly, then faster,
/// gone by `DRY_TIME` seconds (the shader's `set_damp`).
pub fn set_damp(turns: f32, period: f32) -> f32 {
    let last = SWASH_SETS * (turns / SWASH_SETS).floor() + 0.3;
    let age = (turns - last + if turns < last { SWASH_SETS } else { 0.0 }) * period;
    let t = (age / DRY_TIME).clamp(0.0, 1.0);
    DAMP * (1.0 - t * t)
}

/// The depth the water's colour is darkened by (`depth_shade` of it), `depth` levels over its
/// floor: its band's top, `BANDED` of it, the bands moved by `wobble` (the shader's
/// `shore_wobble`, held within 0.24 either way: its short waver, not the shore's meander)
/// times 1.5 (the shader's `painted_depth`).
pub fn painted_depth(depth: f32, wobble: f32) -> f32 {
    let x = depth + wobble.clamp(-0.24, 0.24) * 1.5;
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

/// How far the sea's share ramps either way from where inland water meets the sea, in cells
/// (the shader reads the share it makes, `mouth_at`): from none `SHARE_BAND` into the inland
/// water to all of it as far into the sea, half on the line between them. The paint, the
/// waves and foam blend across all of it; the sea's swell moving the surface across its sea
/// half only, from none on the line to all of it `SHARE_BAND` out (`mouth_swell`).
pub const SHARE_BAND: f32 = 2.0;

/// How much of the sea a point `x` cells out from where inland water meets it is (negative
/// into the inland water): 0 to 1 across `SHARE_BAND` either way, smoothly.
pub fn sea_share(x: f32) -> f32 {
    let t = ((x + SHARE_BAND) / (2.0 * SHARE_BAND)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of the sea each cell's water is, where inland water meets the sea (`cells`,
/// `width`, `height` and `kinds` as `shore_texels` has them): each cell's [share, inland, sea,
/// 0]. `share` is 1 on the sea (oceanic water, and every other cell under level 0) and 0 on inland
/// water, ramping between them (`sea_share`) as far as `SHARE_BAND` either way from where the
/// two touch: by the distance through the water (whose surface is on one level; never across
/// land, a diagonal step only where both cells beside it are water too) to the nearest cell
/// of the other kind, the line between them half a cell from each. `inland` is one more than
/// the terrain of the inland water the share blends from: a cell's own, else the nearest one
/// in reach on the sea's side (0 none). `sea`, in the band only (0 elsewhere), is the water of
/// the sea it blends to as the shore field's fourth says it (`shore_texels`: an oceanic cell's
/// terrain, plus one; under level 0 the map's sea's, `sea_terrain`, plus one; 0 the sea with
/// none to say it): a sea cell's own, else the nearest one in reach on the inland side. Land
/// takes the nearest water's on its level within three cells (so a shore's texels don't pull
/// the water's share to the land's), else [1, 0, 0, 0] where the map has sea and [0; 4] where
/// it hasn't.
pub fn sea_share_texels(cells: &[u8], width: usize, height: usize, kinds: &[u8]) -> Vec<[f32; 4]> {
    share_under(cells, width, height, kinds, sea_terrain(cells, kinds), has_sea(cells, kinds))
}

/// Whether a cell (its four bytes, as `shore_texels` has them) is the sea's, as the shader
/// draws it: an oceanic terrain, under level 0 too, or any cell under level 0 that is no
/// water of its own (`sea_share_texels`).
fn sea_cell(c: &[u8], kinds: &[u8]) -> bool {
    let kind = kinds.get(c[0] as usize).copied().unwrap_or(0);
    kind == 2 || (kind == 0 && signed(c[1]) < 0)
}

/// Whether any of a map's cells is the sea's (`sea_cell`).
fn has_sea(cells: &[u8], kinds: &[u8]) -> bool {
    cells.as_chunks::<4>().0.iter().any(|c| sea_cell(c, kinds))
}

/// `sea_share_texels` with the sea over the cells under level 0 given, and whether there is
/// any sea (the whole map's, so a window of it says what the whole map would: land far from
/// any water is all the sea's where the map has some).
fn share_under(cells: &[u8], width: usize, height: usize, kinds: &[u8], sea_over: Option<usize>, any_sea: bool) -> Vec<[f32; 4]> {
    let n = width * height;
    if cells.len() != n * 4 || n == 0 {
        return vec![[0.0; 4]; n];
    }
    let terrain = |i: usize| cells[i * 4] as usize;
    let level = |i: usize| surface(cells[i * 4 + 1]);
    let kind = |i: usize| kinds.get(terrain(i)).copied().unwrap_or(0);
    // (as the shader draws them: a water terrain is its own kind, under level 0 too; any other
    // cell under level 0 is under the sea)
    let sea: Vec<bool> = (0..n).map(|i| sea_cell(&cells[i * 4..i * 4 + 4], kinds)).collect();
    let inland: Vec<bool> = (0..n).map(|i| kind(i) == 1).collect();
    let wet = |i: usize| sea[i] || inland[i];
    // a sea cell's water, as the shore field's fourth says it (plus one; 0: none to say it)
    let sea_water = |i: usize| if kind(i) == 2 { terrain(i) + 1 } else { sea_over.map_or(0, |s| s + 1) };
    // the distance through the water to the other kind, and the other kind's water it came
    // from (plus one: an inland cell's sea's, a sea cell's inland terrain's; a cell further
    // than the band's reach, plus a step, is as good as none)
    let reach = SHARE_BAND + 1.5;
    let mut dist = vec![f32::INFINITY; n];
    let mut from = vec![0usize; n];
    let mut queue: Vec<usize> = Vec::new();
    let near = |i: usize| -> Vec<(usize, f32)> {
        let (x, z) = ((i % width) as i64, (i / width) as i64);
        let mut out = Vec::with_capacity(8);
        for dz in -1i64..=1 {
            for dx in -1i64..=1 {
                let (xx, zz) = (x + dx, z + dz);
                if (dx, dz) == (0, 0) || xx < 0 || zz < 0 || xx >= width as i64 || zz >= height as i64 {
                    continue;
                }
                let j = zz as usize * width + xx as usize;
                if !wet(j) || level(j) != level(i) {
                    continue;
                }
                if dx != 0 && dz != 0 {
                    let (a, b) = (z as usize * width + xx as usize, zz as usize * width + x as usize);
                    if !wet(a) || !wet(b) || level(a) != level(i) || level(b) != level(i) {
                        continue;
                    }
                    out.push((j, std::f32::consts::SQRT_2));
                } else {
                    out.push((j, 1.0));
                }
            }
        }
        out
    };
    // the seeds: each cell touching the other kind, one step away
    for i in 0..n {
        if !wet(i) {
            continue;
        }
        for (j, step) in near(i) {
            if sea[j] != sea[i] && step < dist[i] {
                dist[i] = step;
                from[i] = if inland[i] { sea_water(j) } else { terrain(j) + 1 };
                if !queue.contains(&i) {
                    queue.push(i);
                }
            }
        }
    }
    // then out through each kind's own water, the nearest first (few cells: a plain search)
    while let Some(k) = (0..queue.len()).min_by(|&a, &b| dist[queue[a]].total_cmp(&dist[queue[b]])) {
        let i = queue.swap_remove(k);
        for (j, step) in near(i) {
            let d = dist[i] + step;
            if sea[j] == sea[i] && d < dist[j] && d <= reach {
                dist[j] = d;
                from[j] = from[i];
                queue.push(j);
            }
        }
    }
    let water: Vec<[f32; 4]> = (0..n)
        .map(|i| {
            if !wet(i) {
                return [0.0; 4];
            }
            let out = dist[i] - 0.5;
            let share = if !dist[i].is_finite() { if sea[i] { 1.0 } else { 0.0 } } else { sea_share(if sea[i] { out } else { -out }) };
            let band = share > 0.0 && share < 1.0;
            let blends = if inland[i] { terrain(i) + 1 } else if band { from[i] } else { 0 };
            let to = if !band { 0 } else if sea[i] { sea_water(i) } else { from[i] };
            [share, blends as f32, to as f32, 0.0]
        })
        .collect();
    (0..n)
        .map(|i| {
            if wet(i) {
                return water[i];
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
                    if wet(j) && level(j) == level(i) && best.is_none_or(|(b, _)| dx * dx + dz * dz < b) {
                        best = Some((dx * dx + dz * dz, j));
                    }
                }
            }
            best.map_or([if any_sea { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0], |(_, j)| water[j])
        })
        .collect()
}

/// `sea_share_texels` in the rectangle `r` (x0, z0, x1, z1, out) of a world map's cells only:
/// worked out from the cells round it as far as the share can reach (as the whole map's
/// would be), for what `shore_window` says changed.
pub fn sea_share_window(cells: &[u8], width: usize, height: usize, kinds: &[u8], r: [usize; 4]) -> Vec<[f32; 4]> {
    let by = SHARE_BAND as usize + NEAR as usize + 4;
    let read = [r[0].saturating_sub(by), r[1].saturating_sub(by), (r[2] + by).min(width), (r[3] + by).min(height)];
    let (rw, rh) = (read[2] - read[0], read[3] - read[1]);
    let mut part = Vec::with_capacity(rw * rh * 4);
    for z in read[1]..read[3] {
        part.extend_from_slice(&cells[(z * width + read[0]) * 4..(z * width + read[2]) * 4]);
    }
    let field = share_under(&part, rw, rh, kinds, sea_terrain(cells, kinds), has_sea(cells, kinds));
    let ww = r[2] - r[0];
    let mut out = Vec::with_capacity(ww * (r[3] - r[1]));
    for z in r[1]..r[3] {
        let row = (z - read[1]) * rw + (r[0] - read[0]);
        out.extend_from_slice(&field[row..row + ww]);
    }
    out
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

/// The sea's waves on the shore: `SEA_H` cells high (crest to trough) in the calm swell (0.75;
/// as much more as the swell is), `SEA_L` cells long (a 2.63 s wave at real gravity, 1.56 T^2),
/// breaking where they're `BREAK_INDEX` of the water's depth high, that depth no more than
/// `SURF_SLOPE` of the way out: the shader's constants of the same names.
pub const SEA_H: f32 = 0.3;
pub const SEA_L: f32 = 10.8;
pub const BREAK_INDEX: f32 = 0.78;
pub const SURF_SLOPE: f32 = 0.13;

/// How high the sea's waves are (cells) in a swell `size` (the shader's `sea_height`).
pub fn sea_height(size: f32) -> f32 {
    SEA_H * size / 0.75
}

/// How far up a beach the sea's swash runs (cells) in a swell `size` (the shader's
/// `sea_reach`): with the square root of the waves' height times their length.
pub fn sea_reach(size: f32) -> f32 {
    (0.55 * (sea_height(size) * SEA_L).sqrt()).clamp(0.45, 1.3)
}

/// How much the sea's waves break `dist` cells out over a floor `floor` cells down in a swell
/// `size` (the shader's `breaking_at`).
pub fn breaking(dist: f32, floor: f32, size: f32) -> f32 {
    let h = floor.min(SURF_SLOPE * dist).max(0.001);
    smoothstep(1.0, 3.0, sea_height(size) / (BREAK_INDEX * h))
}

/// How many swashes have come on the sea's shore where its shore wave's phase at the water's
/// line is `phase` (turns): one each second wave, each starting as a crest (phase 0.25: the
/// wave's sine at 1) reaches the line (the shader's `swash_turns_of` for the sea).
pub fn sea_swash_turns(phase: f32) -> f32 {
    (0.25 - phase) / 2.0
}

/// How the sea's shore wave moves the water's surface up and down (the shader's `WATER_AMP`,
/// ..., `vs_water` with `waves:4`): WATER_AMP cells in the calm swell (half SEA_H), shoaling as
/// Green's law has it up to WAVE_DEEP's fourth root over the floor's depth, never more than
/// WATER_RISE either way (cells; the boxes its squares are culled by are that much taller);
/// its crests no closer together than WAVE_HEAVE cells out (`heave_line`); from WAVE_NEAR to
/// WAVE_FAR cells from the eye less and less.
pub const WATER_AMP: f32 = 0.15;
pub const WATER_RISE: f32 = 0.5;
pub const WAVE_DEEP: f32 = 4.0;
pub const WAVE_HEAVE: f32 = 6.0;
pub const WAVE_NEAR: f32 = 28.0;
/// How much of the moved surface's slope the light sees over the painted normal (the same
/// shore wave's slope, painted at SHORE_STEEP, is in it already): the shader's `WAVE_LIGHT`.
/// Together no steeper than the old painted 0.22 over the open sea in the calm swell.
pub const WAVE_LIGHT: f32 = 0.12;
pub const WAVE_FAR: f32 = 44.0;

/// Where the sea's shore wave's phase moving the surface is taken, `d` from the shore (cells,
/// negative out on the water): no nearer than WAVE_HEAVE cells out, so its crests are never
/// closer together than its half-cell grid draws them; nearer, the water heaves in place.
pub fn heave_line(d: f32) -> f32 {
    d.min(-WAVE_HEAVE)
}

/// How far the sea's shore wave moves a vertex of the water's surface (the shader's
/// `vertex_wave`, its fields given): `floor` its floor's depth (cells), in a swell `size`, its
/// phase `phase` (turns: `shore_phase` at `heave_line`), `room` the most it may
/// (`world::mesh::wave_room`), `eye` cells from the eye.
pub fn vertex_wave(floor: f32, size: f32, phase: f32, room: f32, eye: f32) -> f32 {
    let near = 1.0 - smoothstep(WAVE_NEAR, WAVE_FAR, eye);
    if room <= 0.0 || near <= 0.0 {
        return 0.0;
    }
    let a = (WATER_AMP * size / 0.75 * (WAVE_DEEP / floor.max(0.01)).clamp(1.0, 2.0).powf(0.25)).min(0.5 * BREAK_INDEX * floor);
    a.min(room) * near * (phase * std::f32::consts::TAU).sin()
}

/// How much of the sea's swell moves the water's surface where the sea's share is `share`
/// (`sea_share`), `mouth` whether it is where inland water meets the sea (the shader's
/// `in_mouth`): none on the line between them (a share of a half), all of it `SHARE_BAND` out
/// into the sea, so the swell fades out across the band instead of stopping at the inland
/// water's edge; all of it off a mouth (the shader's `mouth_swell`).
pub fn mouth_swell(share: f32, mouth: bool) -> f32 {
    if mouth {
        ((share - 0.5) * 2.0).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// The shader's smooth value noise (`noise`): 0 to 1, `hash2` at the lattice's corners.
pub fn noise(p: [f32; 2]) -> f32 {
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

/// The shader's three octaves of `noise` (`fbm`): 0 to 1.
pub fn fbm(p: [f32; 2]) -> f32 {
    let at = |k: f32, o: f32| noise([p[0] * k + o, p[1] * k + o]);
    (at(1.0, 0.0) * 0.5 + at(2.03, 17.1) * 0.25 + at(4.1, 31.7) * 0.125) / 0.875
}

/// `noise` and its slope: [value, along x, along y] (the shader's `noise_d`).
pub fn noise_d(p: [f32; 2]) -> [f32; 3] {
    let i = [p[0].floor(), p[1].floor()];
    let f = [p[0] - i[0], p[1] - i[1]];
    let u = f.map(|f| f * f * (3.0 - 2.0 * f));
    let du = f.map(|f| 6.0 * f * (1.0 - f));
    let a = hash2(i);
    let b = hash2([i[0] + 1.0, i[1]]);
    let c = hash2([i[0], i[1] + 1.0]);
    let d = hash2([i[0] + 1.0, i[1] + 1.0]);
    let k = a - b - c + d;
    [noise(p), du[0] * (b - a + k * u[1]), du[1] * (c - a + k * u[0])]
}

/// `fbm` and its slope: [value, along x, along y] (the shader's `fbm_d`).
pub fn fbm_d(p: [f32; 2]) -> [f32; 3] {
    let mut s = [0.0f32; 2];
    for (k, o, w) in [(1.0, 0.0, 0.5), (2.03, 17.1, 0.25), (4.1, 31.7, 0.125)] {
        let n = noise_d([p[0] * k + o, p[1] * k + o]);
        s = [s[0] + n[1] * w * k, s[1] + n[2] * w * k];
    }
    [fbm(p), s[0] / 0.875, s[1] / 0.875]
}

/// The water's normal `n` (pointing up) on a surface tilted `lift` more (its slope along x, z;
/// the shader's `lifted`).
pub fn lifted(n: [f32; 3], lift: [f32; 2]) -> [f32; 3] {
    let v = [n[0] / n[1] - lift[0], 1.0, n[2] / n[1] - lift[1]];
    let l = (v[0] * v[0] + 1.0 + v[2] * v[2]).sqrt();
    v.map(|c| c / l)
}

/// How far off the field's own line the water's edge runs at `pg`, its meander in (the shader's
/// `shore_wobble` from `waves:3` on).
pub fn shore_wobble(pg: [f32; 2]) -> f32 {
    let w = (noise([pg[0] * 1.7, pg[1] * 1.7]) - 0.5) * 0.36 + (noise([pg[0] * 4.3 + 9.1, pg[1] * 4.3 + 9.1]) - 0.5) * 0.12;
    w + (noise([pg[0] * MEANDER_CELL + 3.7, pg[1] * MEANDER_CELL + 3.7]) * 2.0 - 1.0) * MEANDER
}

/// The sea's shore wave's phase (turns) at `pg`, `d` from its edge, `time` seconds on (the
/// shader's `shore_phase`): what its crests, its swash and the moving surface run on.
pub fn shore_phase(pg: [f32; 2], d: f32, time: f32) -> f32 {
    sea_phase(d) - time * 0.38 + fbm([pg[0] * 0.22, pg[1] * 0.22]) * 0.8
}

/// The sea's swell where the land is `land` (a unit) in the wind `wind` (its way, a unit, and
/// strength; the shader's `swell`): rougher when it blows to the land.
pub fn swell(land: [f32; 2], wind: [f32; 3]) -> f32 {
    0.75 * (1.0 + 0.65 * wind[2] * (wind[0] * land[0] + wind[1] * land[1]))
}

/// A world map's cells as the shader reads them for its water: the cells' texture (`cells`,
/// four bytes a texel as `world::mesh::cells_texture` has them) and the shore's field over it
/// (`shore_texels` of it) and the sea's share where inland water meets it (`sea_share_texels`
/// of it; empty: no mouth anywhere), `width` by `height` texels, the ring of cells round the
/// map first.
pub struct SeaField<'a> {
    pub cells: &'a [u8],
    pub field: &'a [[f32; 4]],
    pub share: &'a [[f32; 4]],
    pub width: usize,
    pub height: usize,
}

impl SeaField<'_> {
    /// The texel of the map's cell `c` (the ring's for the cells just off the map, clamped
    /// past it, as the shader's `cell_at` reads it).
    fn texel(&self, c: [i32; 2]) -> usize {
        let x = (c[0] + 1).clamp(0, self.width as i32 - 1) as usize;
        let z = (c[1] + 1).clamp(0, self.height as i32 - 1) as usize;
        z * self.width + x
    }

    /// The four nearest cells' centres round `p` (the map's own space) and how far along
    /// between them `p` is.
    fn four(p: [f32; 2]) -> ([[i32; 2]; 4], [f32; 2]) {
        let q = [p[0] - 0.5, p[1] - 0.5];
        let b = [q[0].floor() as i32, q[1].floor() as i32];
        ([b, [b[0] + 1, b[1]], [b[0], b[1] + 1], [b[0] + 1, b[1] + 1]], [q[0] - q[0].floor(), q[1] - q[1].floor()])
    }

    /// How far the shore is from `p` (cells, negative out on the water) and which way the land
    /// is (a unit, or none where there's no telling): the shader's `shore_at`.
    pub fn shore_at(&self, p: [f32; 2]) -> (f32, [f32; 2]) {
        let (at, f) = Self::four(p);
        if self.field.len() != self.width * self.height || self.field.is_empty() {
            return (SHORE_FAR, [0.0; 2]);
        }
        let v = at.map(|c| self.field[self.texel(c)]);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let k = |i: usize| mix(mix(v[0][i], v[1][i], f[0]), mix(v[2][i], v[3][i], f[0]), f[1]);
        let way = [k(1), k(2)];
        let len = (way[0] * way[0] + way[1] * way[1]).sqrt();
        (k(0), if len > 0.05 { [way[0] / len, way[1] / len] } else { [0.0; 2] })
    }

    /// How much of the sea's swell moves the surface at `p` (`mouth_swell` of the share read
    /// as the shader's `mouth_at` reads it: bilinear across the four nearest cells, inland and
    /// sea from whichever of them says; all of it with no share given).
    pub fn swell_share(&self, p: [f32; 2]) -> f32 {
        if self.share.len() != self.width * self.height || self.share.is_empty() {
            return 1.0;
        }
        let (at, f) = Self::four(p);
        let v = at.map(|c| self.share[self.texel(c)]);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let s = mix(mix(v[0][0], v[1][0], f[0]), mix(v[2][0], v[3][0], f[0]), f[1]);
        let says = |i: usize| v.iter().map(|t| t[i]).fold(0.0f32, f32::max).round() as i32 - 1;
        mouth_swell(s, s > 0.0 && s < 1.0 && says(1) >= 0 && says(2) >= 0)
    }

    /// How deep (levels) the floor is under `p` on a surface at level `surface`, smoothed across
    /// the four nearest cells, the Abyss DEEP_FULL: the shader's `depth_under`.
    pub fn depth_under(&self, p: [f32; 2], surface: f32) -> f32 {
        let (at, f) = Self::four(p);
        if self.cells.len() != self.width * self.height * 4 || self.cells.is_empty() {
            return 0.0;
        }
        let d = at.map(|c| match self.cells[self.texel(c) * 4 + 1] {
            ABYSS => DEEP_FULL,
            l => (surface - signed(l) as f32).max(0.0),
        });
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        mix(mix(d[0], d[1], f[0]), mix(d[2], d[3], f[0]), f[1])
    }

    /// How far the sea's waves move the water's surface up or down at `p` (the map's own
    /// space; `grid` where the map lies on the world's grid), its surface `surface_y` high
    /// (world units, `level_height` a level), with `room` to move (`world::mesh::wave_room`, as
    /// its vertices carry it), in the wind `wind` (as `swell`'s), `time` seconds on, `eye` cells
    /// from the eye: the shader's `vertex_wave` as `vs_water` clamps it (`waves:4`), so what
    /// swims there bobs with the water drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn surface_wave(&self, p: [f32; 2], grid: [f32; 2], surface_y: f32, level_height: f32, room: f32, wind: [f32; 3], time: f32, eye: f32) -> f32 {
        if room <= 0.0 {
            return 0.0;
        }
        let pg = [p[0] + grid[0], p[1] + grid[1]];
        let (d, land) = self.shore_at(p);
        let d = heave_line(d + shore_wobble(pg));
        let land = if land[0] * land[0] + land[1] * land[1] > 0.5 { land } else { [wind[0], wind[1]] };
        let floor = self.depth_under(p, surface_y / level_height) * level_height;
        (vertex_wave(floor, swell(land, wind), shore_phase(pg, d, time), room, eye) * self.swell_share(p)).clamp(-WATER_RISE, WATER_RISE)
    }

    /// The slope (along x, z) the sea's waves give the water's surface where they move it, the
    /// arguments as `surface_wave`'s (the shader's `vertex_wave`'s yz, its `lift`): the wave's
    /// height times its phase's slope, that phase running `sea_k` turns a cell to the land
    /// with its meander and its noise (the wobble's two finer noises left out, finer than the
    /// half-cell grid draws), none where it heaves in place by the shore; its height taken as
    /// the same all round.
    #[allow(clippy::too_many_arguments)]
    pub fn surface_slope(&self, p: [f32; 2], grid: [f32; 2], surface_y: f32, level_height: f32, room: f32, wind: [f32; 3], time: f32, eye: f32) -> [f32; 2] {
        if room <= 0.0 {
            return [0.0; 2];
        }
        let pg = [p[0] + grid[0], p[1] + grid[1]];
        let (d, to_land) = self.shore_at(p);
        let out = d + shore_wobble(pg);
        let d = heave_line(out);
        let land = if to_land[0] * to_land[0] + to_land[1] * to_land[1] > 0.5 { to_land } else { [wind[0], wind[1]] };
        let floor = self.depth_under(p, surface_y / level_height) * level_height;
        // the wave's height: its sine's at a quarter turn
        let amp = vertex_wave(floor, swell(land, wind), 0.25, room, eye) * self.swell_share(p);
        let swirl = fbm_d([pg[0] * 0.22, pg[1] * 0.22]);
        let meander = noise_d([pg[0] * MEANDER_CELL + 3.7, pg[1] * MEANDER_CELL + 3.7]);
        let k = if out < -WAVE_HEAVE { sea_k(-d) } else { 0.0 };
        let run = [0, 1].map(|i| (to_land[i] + meander[i + 1] * 2.0 * MEANDER * MEANDER_CELL) * k + swirl[i + 1] * 0.8 * 0.22);
        let ph = shore_phase(pg, d, time) * std::f32::consts::TAU;
        run.map(|r| r * amp * ph.cos() * std::f32::consts::TAU)
    }
}

/// The light through the sea's waves on a floor (the shader's `WATER_ETA`, ...): 1 over the
/// water's index of refraction (1.333), its lines `CAUSTIC_W` wide, `CAUSTIC_LINES` of the light
/// the lines and glow (the bent web the rest), `CAUSTIC_ROUGH` less of it in the strongest wind.
pub const WATER_ETA: f32 = 0.75019;
pub const CAUSTIC_W: f32 = 0.2;
pub const CAUSTIC_LINES: f32 = 0.6;
pub const CAUSTIC_ROUGH: f32 = 0.5;

/// How far the sun's light through the water leans along the floor a cell down for the
/// surface's slope, a 2 x 2 (xx, xz, zx, zz), `sun` towards it: Snell's law at a flat surface,
/// its change with the normal (the shader's `caustic_lean`). With the sun straight up a quarter
/// of the slope each way (1 - `WATER_ETA`); lower, more along its way.
pub fn caustic_lean(sun: [f32; 3]) -> [f32; 4] {
    let e = WATER_ETA;
    let c = sun[1].max(0.05);
    let ct = (1.0 - e * e * (1.0 - c * c)).sqrt();
    let a = (e * c - ct) / -ct;
    let q = e * (e - e * e * c / ct) / (ct * ct);
    [a + q * sun[0] * sun[0], q * sun[0] * sun[2], q * sun[2] * sun[0], a + q * sun[2] * sun[2]]
}

/// The determinant of the map `x + dc m grad h(x)` of the surface onto a floor `dc` cells down
/// (`m`: `caustic_lean`) for the waves `w`: from their Hessian (the shader's `caustic_det`). The
/// light there is its inverse: lines where it's nothing.
pub fn caustic_det(w: &Waves, m: [f32; 4], dc: f32) -> f32 {
    let jxx = 1.0 + dc * (m[0] * w.hxx + m[1] * w.hxz);
    let jxz = dc * (m[0] * w.hxz + m[1] * w.hzz);
    let jzx = dc * (m[2] * w.hxx + m[3] * w.hxz);
    let jzz = 1.0 + dc * (m[2] * w.hxz + m[3] * w.hzz);
    jxx * jzz - jxz * jzx
}

/// The light the map's determinant `det` gathers on a floor `dc` cells down, 0 to 1.6: a line
/// where it's nothing, a glow where the light narrows (the shader's `caustic_light`).
pub fn caustic_light(det: f32, dc: f32) -> f32 {
    let lines = 1.0 - smoothstep(0.0, CAUSTIC_W * (1.0 + 0.15 * dc), det.abs());
    lines + 0.6 * smoothstep(1.0, 0.5, det)
}

/// How strong the caustics are on a floor `depth` levels down (`caustic_fade`), in sunlight
/// `sun` (its shadow's share), by day `day` (`daylight`), in a wind `wind` strong (0 to 1): the
/// shader's `caustics_at`'s `k`.
pub fn caustic_strength(depth: f32, sun: f32, day: f32, wind: f32) -> f32 {
    CAUSTIC_LIGHT * caustic_fade(depth) * sun * day * (1.0 - CAUSTIC_ROUGH * wind)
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

    /// Where a river meets the sea, the sea's share ramps from none to all of it across
    /// SHARE_BAND either way, half on the line between them, and says which inland water it
    /// blends from; past the band each is all itself.
    #[test]
    fn a_river_fades_into_the_sea_across_the_band() {
        let (w, h) = (12, 3);
        // the river (1: inland) west of x 6, the sea (2: oceanic) from it
        let terrain = [1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2].repeat(h);
        let t = sea_share_texels(&cells_of(&terrain, &vec![0; w * h]), w, h, &[0, 1, 2]);
        let share: Vec<f32> = (0..w).map(|x| t[w + x][0]).collect();
        assert!(share[..4].iter().all(|&s| s == 0.0), "the river past the band: {share:?}");
        assert!(share[8..].iter().all(|&s| s == 1.0), "the sea past the band: {share:?}");
        assert!(share.windows(2).all(|p| p[1] >= p[0]) && share[4..8].iter().all(|&s| s > 0.0 && s < 1.0), "a ramp: {share:?}");
        assert!((share[5] + share[6] - 1.0).abs() < 1e-6, "half on the line: {share:?}");
        assert!((share[5] - sea_share(-0.5)).abs() < 1e-6 && (share[7] - sea_share(1.5)).abs() < 1e-6, "{share:?}");
        // the river's terrain (1, plus one) as far as the band goes into the sea
        let inland: Vec<f32> = (0..w).map(|x| t[w + x][1]).collect();
        assert_eq!(inland, [2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 0.0, 0.0, 0.0, 0.0]);
        // and the sea's (2, plus one) across the band, into the river too
        let sea: Vec<f32> = (0..w).map(|x| t[w + x][2]).collect();
        assert_eq!(sea, [0.0, 0.0, 0.0, 0.0, 3.0, 3.0, 3.0, 3.0, 0.0, 0.0, 0.0, 0.0]);
        // every row alike (the line runs straight down the map)
        assert!((0..h).all(|z| (0..w).all(|x| t[z * w + x] == t[w + x])));
    }

    /// With one kind of water only, the share is all the sea's (or none of it) everywhere, the
    /// land's too: nothing to blend.
    #[test]
    fn one_kind_of_water_is_all_itself() {
        let (w, h) = (6, 4);
        // sand (0) on the west, the water east of it
        let terrain: Vec<u8> = (0..w * h).map(|i| if i % w < 2 { 0 } else { 1 }).collect();
        let cells = cells_of(&terrain, &vec![0; w * h]);
        assert!(sea_share_texels(&cells, w, h, &[0, 2]).iter().all(|t| *t == [1.0, 0.0, 0.0, 0.0]), "only the sea");
        let lake = sea_share_texels(&cells, w, h, &[0, 1]);
        assert!(lake.iter().all(|t| *t == [0.0, 2.0, 0.0, 0.0]), "only a lake (the sand by it takes its): {lake:?}");
        assert!(sea_share_texels(&cells, w, h, &[0, 0]).iter().all(|t| *t == [0.0; 4]), "no water");
    }

    /// Water doesn't blend across land, nor down a step to water on another level; land next
    /// to water takes that water's share (so the field doesn't sag towards it at a shore).
    #[test]
    fn the_share_never_crosses_land_or_a_step() {
        let (w, h) = (9, 3);
        // a lake (1) west of a strip of sand (0) at x 4, the sea (2) east of it
        let terrain = [1, 1, 1, 1, 0, 2, 2, 2, 2].repeat(h);
        let t = sea_share_texels(&cells_of(&terrain, &vec![0; w * h]), w, h, &[0, 1, 2]);
        let share: Vec<f32> = (0..w).map(|x| t[w + x][0]).collect();
        assert_eq!(share[..4], [0.0; 4], "the lake: {share:?}");
        assert_eq!(share[5..], [1.0; 4], "the sea: {share:?}");
        assert!(share[4] == 0.0 || share[4] == 1.0, "the sand takes a water's: {share:?}");
        // a river up on level 1 next to the sea on 0: no blend
        let terrain = [1, 1, 1, 1, 2, 2, 2, 2, 2].repeat(h);
        let level = [1, 1, 1, 1, 0, 0, 0, 0, 0].repeat(h);
        let t = sea_share_texels(&cells_of(&terrain, &level), w, h, &[0, 1, 2]);
        assert!((0..w).all(|x| t[w + x][0] == if x < 4 { 0.0 } else { 1.0 }), "{t:?}");
        // and no sea to blend to on either side (the shader blends only beside a band's texel,
        // `in_mouth`: a bilinear read across this bank, between 0 and 1, is no band)
        assert!(t.iter().all(|t| t[2] == 0.0), "{t:?}");
        // land under level 0 is the sea's floor: a river at 0 meets it as the sea
        let terrain = [1, 1, 1, 1, 0, 0, 0, 0, 0].repeat(h);
        let level = [0, 0, 0, 0, 254, 254, 254, 254, 254].repeat(h);
        let t = sea_share_texels(&cells_of(&terrain, &level), w, h, &[0, 1]);
        assert!((t[w + 3][0] - sea_share(-0.5)).abs() < 1e-6 && (t[w + 4][0] - sea_share(0.5)).abs() < 1e-6, "{t:?}");
        // its water the shore field's (`sea_terrain`: no ocean, so the river's own, plus one)
        assert!(t[w + 3][2] == 2.0 && t[w + 4][2] == 2.0, "{t:?}");
        // and with an ocean somewhere on the map, that
        let mut terrain = terrain.clone();
        terrain[0] = 2;
        let t = sea_share_texels(&cells_of(&terrain, &level), w, h, &[0, 1, 2]);
        assert!(t[w + 3][2] == 3.0 && t[w + 4][2] == 3.0, "{t:?}");
    }

    /// The share worked out in a window of the map alone is the whole map's there.
    #[test]
    fn the_share_in_a_window_is_the_whole_maps() {
        let (w, h) = (40, 30);
        // a river winding south into the sea at z 18 and below
        let terrain: Vec<u8> = (0..w * h).map(|i| if i / w >= 18 { 2 } else { (((i % w) as i64 - 20 - (i / w) as i64 / 3).abs() < 3) as u8 }).collect();
        let kinds = [0, 1, 2];
        let r = [15, 14, 30, 22];
        let same = |cells: &[u8]| {
            let whole = sea_share_texels(cells, w, h, &kinds);
            assert!(whole.iter().any(|t| t[0] > 0.0 && t[0] < 1.0), "a band to look at");
            let part = sea_share_window(cells, w, h, &kinds, r);
            for z in r[1]..r[3] {
                for x in r[0]..r[2] {
                    assert_eq!(part[(z - r[1]) * (r[2] - r[0]) + x - r[0]], whole[z * w + x], "{x},{z}");
                }
            }
        };
        same(&cells_of(&terrain, &vec![0; w * h]));
        // the sea there a floor under level 0, its water the map's ocean's, far off in a corner
        let mut floor: Vec<u8> = terrain.iter().map(|&t| if t == 2 { 0 } else { t }).collect();
        floor[29 * w] = 2;
        let level: Vec<u8> = (0..w * h).map(|i| if i / w >= 18 { 254 } else { 0 }).collect();
        same(&cells_of(&floor, &level));
        // the sea a column on the map's west edge, far out of the window's reach: the land in
        // the window far from any water is still the sea's, as the whole map has it
        let terrain: Vec<u8> = (0..w * h).map(|i| if i % w == 0 { 2 } else if i % w >= 31 && i % w <= 33 && i / w <= 2 { 1 } else { 0 }).collect();
        let cells = cells_of(&terrain, &vec![0; w * h]);
        let whole = sea_share_texels(&cells, w, h, &kinds);
        let r = [28, 10, 38, 20];
        let part = sea_share_window(&cells, w, h, &kinds, r);
        assert_eq!(whole[15 * w + 33], [1.0, 0.0, 0.0, 0.0], "land far from water, on a map with sea");
        for z in r[1]..r[3] {
            for x in r[0]..r[2] {
                assert_eq!(part[(z - r[1]) * (r[2] - r[0]) + x - r[0]], whole[z * w + x], "{x},{z}");
            }
        }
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
        for w in [-0.44, -0.24, 0.0, 0.24, 0.44] {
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

    fn cusps(pg: [f32; 2]) -> f32 {
        1.0 + (noise([pg[0] * CUSP_CELL + 2.9, pg[1] * CUSP_CELL + 2.9]) * 2.0 - 1.0) * CUSP
    }

    /// The shader's `cusped_reach`: `base` times the cusps, a set's SET_REACH - 1 of `base`
    /// further.
    fn cusped_reach(base: f32, pg: [f32; 2], set: f32) -> f32 {
        base * cusps(pg) + base * (SET_REACH - 1.0) * set
    }

    /// The sea's shore wave moves the surface up and down with its crests where its phase puts
    /// them, never more than its room nor WATER_RISE, never more than BREAK_INDEX of its floor's
    /// depth, nor far from the eye; all of WATER_AMP over a deep floor in the calm swell. Its
    /// crests never closer together than its half-cell grid draws with some 3 points a wave:
    /// held at WAVE_HEAVE cells out nearer the shore.
    #[test]
    fn the_sea_s_wave_moves_the_surface_within_its_room() {
        let calm = 0.75;
        assert!((vertex_wave(8.0, calm, 0.25, WATER_RISE, 5.0) - WATER_AMP).abs() < 1e-6, "a crest over deep water");
        assert!((vertex_wave(8.0, calm, 0.75, WATER_RISE, 5.0) + WATER_AMP).abs() < 1e-6, "a trough");
        assert!(vertex_wave(8.0, calm, 0.0, WATER_RISE, 5.0).abs() < 1e-6, "rest between them");
        assert_eq!(vertex_wave(8.0, calm, 0.25, 0.0, 5.0), 0.0, "no room");
        assert_eq!(vertex_wave(8.0, calm, 0.25, WATER_RISE, WAVE_FAR), 0.0, "far from the eye");
        assert!(vertex_wave(8.0, calm, 0.25, WATER_RISE, (WAVE_NEAR + WAVE_FAR) / 2.0) < WATER_AMP * 0.6, "fading");
        let mut grows = 0.0f32;
        for floor in [0.05, 0.2, 0.5, 1.0, 2.0, 4.0, 8.0] {
            for size in [0.5, 0.75, 1.24] {
                for room in [0.05, 0.2, WATER_RISE] {
                    let a = vertex_wave(floor, size, 0.25, room, 5.0);
                    assert!(a <= room + 1e-6 && a <= WATER_RISE, "{floor} {size} {room}: {a}");
                    assert!(a <= 0.5 * BREAK_INDEX * floor + 1e-6, "breaking past its depth: {a}");
                    grows = grows.max(a);
                }
            }
        }
        assert!(grows > WATER_AMP && grows < WATER_AMP * 2.0, "shoaling and the swell: at most {grows}");
        // where its phase is taken: never nearer than WAVE_HEAVE out, its crests there some 3
        // half-cells apart at least
        for k in 0..400 {
            let d = -(k as f32) * 0.05;
            let line = heave_line(d);
            assert!(line <= -WAVE_HEAVE && (d > -WAVE_HEAVE || line == d));
            assert!(sea_k(-line) <= 0.7, "{d}: {} cycles a cell", sea_k(-line));
        }
    }

    /// What swims on the sea bobs with its drawn surface (`SeaField::surface_wave`, the
    /// shader's `vertex_wave` from its fields): on a straight coast, 3 levels deep out at sea, it
    /// rises and falls WATER_AMP each way in the calm swell over a wave's period (2.63 s),
    /// smoothly from frame to frame; nothing where the water has no room, nor far from the eye;
    /// the field and the floor read as the shader reads them (the ring of cells round the map
    /// first).
    #[test]
    fn a_swimmer_bobs_with_the_sea_s_drawn_surface() {
        // a beach at level 0 (x under 4), the sea's floor 3 levels down past it; 20 x 12 cells
        let (w, h) = (20usize, 12usize);
        let (tw, th) = (w + 2, h + 2);
        let mut cells = vec![0u8; tw * th * 4];
        for z in 0..th {
            for x in 0..tw {
                let at = (z * tw + x) * 4;
                cells[at + 1] = if x >= 5 { (-3i8) as u8 } else { 0 };
                cells[at + 3] = 255;
            }
        }
        let field = shore_texels(&cells, tw, th, &[0]);
        let sea = SeaField { cells: &cells, field: &field, share: &[], width: tw, height: th };
        let (d, land) = sea.shore_at([14.5, 6.5]);
        assert!((d + 10.5).abs() < 0.01 && (land[0] + 1.0).abs() < 1e-3 && land[1].abs() < 1e-3, "10.5 cells out, the land west: {d} {land:?}");
        assert!((sea.depth_under([14.5, 6.5], 0.0) - 3.0).abs() < 1e-6, "3 levels deep");
        assert_eq!(sea.depth_under([1.5, 6.5], 0.0), 0.0, "none on the beach");
        let lh = 2.0;
        let calm = [1.0, 0.0, 0.0];
        let bob = |t: f32| sea.surface_wave([14.5, 6.5], [0.0, 0.0], 0.0, lh, WATER_RISE, calm, t, 5.0);
        let (mut low, mut high, mut was) = (f32::MAX, f32::MIN, bob(0.0));
        for k in 1..=180 {
            let y = bob(k as f32 / 60.0);
            assert!(y.abs() <= WATER_AMP + 1e-5, "within its height: {y}");
            assert!((y - was).abs() < 0.02, "smooth from frame to frame: {was} to {y}");
            (low, high, was) = (low.min(y), high.max(y), y);
        }
        assert!(high > WATER_AMP * 0.97 && low < -WATER_AMP * 0.97, "up and down WATER_AMP: {low} to {high}");
        // the same as the shader's parts put together there
        let ph = shore_phase([14.5, 6.5], heave_line(d + shore_wobble([14.5, 6.5])), 1.3);
        assert_eq!(bob(1.3), vertex_wave(3.0 * lh, swell(land, calm), ph, WATER_RISE, 5.0));
        // no room, far from the eye: still; the map's place on the world's grid moves its phase
        assert_eq!(sea.surface_wave([14.5, 6.5], [0.0, 0.0], 0.0, lh, 0.0, calm, 1.3, 5.0), 0.0);
        assert_eq!(sea.surface_wave([14.5, 6.5], [0.0, 0.0], 0.0, lh, WATER_RISE, calm, 1.3, WAVE_FAR), 0.0);
        assert_ne!(sea.surface_wave([14.5, 6.5], [40.0, 7.0], 0.0, lh, WATER_RISE, calm, 1.3, 5.0), bob(1.3));
    }

    /// Where a river meets the sea, the sea's swell fades out across the band instead of
    /// stopping at the river's edge (`mouth_swell`, `SeaField::swell_share`): none on the line
    /// between them, more and more out into the sea, all of it SHARE_BAND out and past; the
    /// surface's height and slope scaled by it, and nothing changed where there's no mouth.
    #[test]
    fn the_sea_s_swell_fades_out_across_a_river_mouth() {
        assert_eq!(mouth_swell(0.5, true), 0.0, "none on the line");
        assert_eq!(mouth_swell(0.2, true), 0.0, "none in the river");
        assert_eq!(mouth_swell(1.0, true), 1.0, "all of it at the band's end");
        assert_eq!(mouth_swell(0.7, false), 1.0, "all of it off a mouth (a bank)");
        let ramp: Vec<f32> = (0..=10).map(|k| mouth_swell(0.5 + k as f32 * 0.05, true)).collect();
        assert!(ramp.windows(2).all(|p| p[1] > p[0]), "rising with the share: {ramp:?}");
        // a river (1: inland) west of map x 7, the sea (2: oceanic) from it, both over a floor
        // 3 levels down; the ring of cells round the map first, as the shader reads them
        let (w, h) = (16usize, 6usize);
        let (tw, th) = (w + 2, h + 2);
        let mut cells = vec![0u8; tw * th * 4];
        for z in 0..th {
            for x in 0..tw {
                let at = (z * tw + x) * 4;
                cells[at] = if x < 8 { 1 } else { 2 };
                cells[at + 1] = (-3i8) as u8;
                cells[at + 3] = 255;
            }
        }
        let kinds = [0, 1, 2];
        let field = shore_texels(&cells, tw, th, &kinds);
        let share = sea_share_texels(&cells, tw, th, &kinds);
        let sea = SeaField { cells: &cells, field: &field, share: &share, width: tw, height: th };
        let plain = SeaField { share: &[], ..sea };
        let at = |x: f32| sea.swell_share([x, 3.5]);
        assert!(at(7.0).abs() < 1e-6, "none on the line: {}", at(7.0));
        // (the river past the band is off the mouth: its water has no room to move anyway,
        // `world::mesh::wave_room`)
        assert!(at(6.0) == 0.0 && at(5.5) == 0.0, "none in the river's side of the band");
        assert!(at(8.0) > 0.2 && at(8.0) < 0.8, "partly a cell out: {}", at(8.0));
        assert!([9.5, 11.0, 13.5].iter().all(|&x| at(x) == 1.0), "all of it SHARE_BAND out and past");
        let along: Vec<f32> = (0..=30).map(|k| at(7.0 + k as f32 * 0.1)).collect();
        assert!(along.windows(2).all(|p| p[1] >= p[0]), "rising out to sea: {along:?}");
        assert!(along.iter().filter(|&&s| s > 0.0 && s < 1.0).count() >= 15, "spread over 1.5 cells and more, not a step: {along:?}");
        // the surface's height and slope: the plain sea's times the ramp
        let (lh, calm, eye) = (2.0, [1.0, 0.0, 0.0], 5.0);
        for x in [7.0, 7.6, 8.2, 8.8, 9.5, 12.0] {
            let p = [x, 3.5];
            let (mut most, mut most_plain) = (0.0f32, 0.0f32);
            for k in 0..160 {
                let t = k as f32 / 60.0;
                let (y, y0) = (sea.surface_wave(p, [0.0, 0.0], 0.0, lh, WATER_RISE, calm, t, eye), plain.surface_wave(p, [0.0, 0.0], 0.0, lh, WATER_RISE, calm, t, eye));
                assert!((y - y0 * at(x)).abs() < 1e-6, "{x}: {y} against {y0}");
                (most, most_plain) = (most.max(y.abs()), most_plain.max(y0.abs()));
            }
            assert!(most_plain > WATER_AMP * 0.5, "{x}: the plain sea heaves there ({most_plain})");
            assert!((most - most_plain * at(x)).abs() < 1e-6, "{x}: its height ramps with the share, {most} of {most_plain}");
            let (s, s0) = (sea.surface_slope(p, [0.0, 0.0], 0.0, lh, WATER_RISE, calm, 1.0, eye), plain.surface_slope(p, [0.0, 0.0], 0.0, lh, WATER_RISE, calm, 1.0, eye));
            assert!((s[0] - s0[0] * at(x)).abs() < 1e-6 && (s[1] - s0[1] * at(x)).abs() < 1e-6, "{x}: its slope too");
        }
    }

    /// The moved surface's slope (`SeaField::surface_slope`, the shader's `lift`) is the slope
    /// of its height: against a finite difference of the wave (the wobble's two finer noises
    /// left out) out at sea; none where it heaves in place; the noises' slopes their finite
    /// differences. The water's normal tilted by it (`lifted`) is the tilted surface's, and
    /// the sun's streak there steps up and down as the wave runs by.
    #[test]
    fn the_moved_surface_s_light_takes_its_slope() {
        for p in [[0.3f32, 0.7], [12.25, -3.5], [101.9, 47.1]] {
            let e = 1e-3;
            let fd = |f: &dyn Fn([f32; 2]) -> f32| [(f([p[0] + e, p[1]]) - f([p[0] - e, p[1]])) / (2.0 * e), (f([p[0], p[1] + e]) - f([p[0], p[1] - e])) / (2.0 * e)];
            let (n, f) = (noise_d(p), fbm_d(p));
            let (dn, df) = (fd(&noise), fd(&fbm));
            assert!((n[0] - noise(p)).abs() < 1e-6 && (f[0] - fbm(p)).abs() < 1e-6, "the same values");
            assert!((n[1] - dn[0]).abs() < 0.01 && (n[2] - dn[1]).abs() < 0.01, "noise's slope {n:?} {dn:?}");
            assert!((f[1] - df[0]).abs() < 0.01 && (f[2] - df[1]).abs() < 0.01, "fbm's slope {f:?} {df:?}");
        }
        // the straight coast of `a_swimmer_bobs_with_the_sea_s_drawn_surface`
        let (w, h) = (40usize, 12usize);
        let (tw, th) = (w + 2, h + 2);
        let mut cells = vec![0u8; tw * th * 4];
        for z in 0..th {
            for x in 0..tw {
                cells[(z * tw + x) * 4 + 1] = if x >= 5 { (-3i8) as u8 } else { 0 };
            }
        }
        let field = shore_texels(&cells, tw, th, &[0]);
        let sea = SeaField { cells: &cells, field: &field, share: &[], width: tw, height: th };
        let (lh, calm, eye) = (2.0, [0.0, 1.0, 0.3], 5.0);
        let amp = vertex_wave(3.0 * lh, swell([-1.0, 0.0], calm), 0.25, WATER_RISE, eye);
        let tau = std::f32::consts::TAU;
        for (p, t) in [([14.3f32, 6.2], 0.4f32), ([22.7, 4.9], 1.7), ([30.1, 7.6], 2.9)] {
            // the wave as `surface_wave` has it, the wobble's finer noises held at p's
            let meander = |q: [f32; 2]| (noise([q[0] * MEANDER_CELL + 3.7, q[1] * MEANDER_CELL + 3.7]) * 2.0 - 1.0) * MEANDER;
            let fine = shore_wobble(p) - meander(p);
            let smooth = |q: [f32; 2]| amp * (shore_phase(q, heave_line(sea.shore_at(q).0 + meander(q) + fine), t) * tau).sin();
            let e = 2e-3;
            let fd = [(smooth([p[0] + e, p[1]]) - smooth([p[0] - e, p[1]])) / (2.0 * e), (smooth([p[0], p[1] + e]) - smooth([p[0], p[1] - e])) / (2.0 * e)];
            assert!((smooth(p) - sea.surface_wave(p, [0.0, 0.0], 0.0, lh, WATER_RISE, calm, t, eye)).abs() < 1e-5, "the same wave");
            let s = sea.surface_slope(p, [0.0, 0.0], 0.0, lh, WATER_RISE, calm, t, eye);
            assert!((s[0] - fd[0]).abs() < 0.01 && (s[1] - fd[1]).abs() < 0.01, "{p:?} at {t}: {s:?} against {fd:?}");
            assert!(s[0].abs() > 0.0, "a slope out at sea");
        }
        // by the shore it heaves in place: only its noise tilts it a little
        let s = sea.surface_slope([6.5, 6.5], [0.0, 0.0], 0.0, lh, WATER_RISE, calm, 1.0, eye);
        assert!(s[0].abs() < 0.3 * amp * tau && s[1].abs() < 0.3 * amp * tau, "{s:?}");
        assert_eq!(sea.surface_slope([14.5, 6.5], [0.0, 0.0], 0.0, lh, 0.0, calm, 1.0, eye), [0.0, 0.0], "no room, no slope");
        // the normal tilted: the tilted surface's
        let n = lifted([0.0, 1.0, 0.0], [0.3, -0.1]);
        let want = [-0.3f32, 1.0, 0.1];
        let l = (want[0] * want[0] + want[1] * want[1] + want[2] * want[2]).sqrt();
        assert!(n.iter().zip(want).all(|(a, b)| (a - b / l).abs() < 1e-6), "{n:?}");
        // (a normal's x over its y is minus its slope: the two slopes add)
        let on = lifted([0.1, 0.99, 0.0].map(|c: f32| c / (0.01f32 + 0.9801).sqrt()), [0.2, 0.0]);
        assert!((on[0] / on[1] - (0.1 / 0.99 - 0.2)).abs() < 1e-5, "slopes add: {on:?}");
        // the streak at a point of the sea steps up and down as the moved surface runs by (the
        // light seeing WAVE_LIGHT of its slope), a sun
        // low in the west (the land's way) mirrored to an eye out over the sea
        let sun = [-0.9f32, 0.43, 0.0];
        let view = [0.9f32, 0.43, 0.0];
        let half = {
            let v = [sun[0] + view[0], sun[1] + view[1], sun[2] + view[2]];
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            v.map(|c| c / l)
        };
        let lit: Vec<f32> = (0..60)
            .map(|k| {
                let s = sea.surface_slope([22.5, 6.5], [0.0, 0.0], 0.0, lh, WATER_RISE, calm, k as f32 * 0.05, eye);
                let n = lifted([0.0, 1.0, 0.0], [s[0] * WAVE_LIGHT, s[1] * WAVE_LIGHT]);
                sun_streak(n[0] * half[0] + n[1] * half[1] + n[2] * half[2], calm[2])
            })
            .collect();
        assert!(lit.iter().any(|&l| l > 0.9) && lit.iter().any(|&l| l < 0.7), "the streak steps up and down with the wave: {lit:?}");
        // the light sees WAVE_LIGHT of its slope: with the painted shore wave's, no steeper
        // than the old painted 0.22 over the open sea in the calm swell
        assert!(WATER_AMP * SEA_K_OPEN * tau * WAVE_LIGHT + SHORE_STEEP <= 0.22);
    }

    /// Along a straight coast the water's edge meanders: never past 0.44 cell off its line
    /// (the four nearest cells always hold land and water), but some 0.3 cell between its
    /// furthest in and out within every ten cells, its slower swings cells long; and the
    /// swash runs up the beach further in some stretches than others, by its cusps.
    #[test]
    fn a_straight_coast_draws_no_straight_line() {
        let mut most: f32 = 0.0;
        for start in [0.0f32, 37.0, 412.0, -95.0] {
            let along: Vec<f32> = (0..400).map(|k| shore_wobble([start + k as f32 * 0.025, 13.0])).collect();
            most = along.iter().fold(most, |m, w| m.max(w.abs()));
            assert!(most <= 0.44, "within the four nearest cells: {most}");
            let spread = along.iter().cloned().fold(f32::MIN, f32::max) - along.iter().cloned().fold(f32::MAX, f32::min);
            assert!(spread >= 0.3, "the edge swings {spread} cell over ten from {start}");
            let reach: Vec<f32> = (0..400).map(|k| cusps([start + k as f32 * 0.025, 13.0])).collect();
            assert!(reach.iter().all(|c| (1.0 - CUSP..=1.0 + CUSP).contains(c)));
            let swing = reach.iter().cloned().fold(f32::MIN, f32::max) - reach.iter().cloned().fold(f32::MAX, f32::min);
            assert!(swing >= 0.1, "the swash's reach varies along the beach: {swing}");
            // a set goes as much further everywhere, on a cusp's horn too: the damp strip it
            // leaves keeps its width
            for k in 0..400 {
                let pg = [start + k as f32 * 0.025, 13.0];
                let more = cusped_reach(0.99, pg, 1.0) - cusped_reach(0.99, pg, 0.0);
                assert!((more - 0.99 * (SET_REACH - 1.0)).abs() < 1e-5, "{more}");
            }
        }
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

    /// The sea's crests keep their spacing as it shoals: its phase's slope (the local
    /// wavenumber, a central difference) is the wavenumber everywhere, within 0.2 to 1.5
    /// cycles a cell from the shore to 16 cells out (the distance times the wavenumber had it
    /// fall to nothing some 6 cells out and turn back 6 to 8: the crests stretched there), and
    /// grows to the shore; the phase is continuous over the edge and past the shoal.
    #[test]
    fn the_seas_crests_keep_their_spacing_as_it_shoals() {
        let h = 1e-3;
        let local = |depth: f32| (sea_phase(-depth + h) - sea_phase(-depth - h)) / (2.0 * h);
        let mut last = f32::MAX;
        for k in 0..=160 {
            let depth = k as f32 * 0.1;
            let wn = local(depth);
            assert!((0.2..=1.5).contains(&wn), "{wn} cycles a cell {depth} cells out");
            assert!((wn - sea_k(depth)).abs() < 0.01, "the slope is the wavenumber {depth} cells out: {wn} vs {}", sea_k(depth));
            assert!(wn <= last + 0.01, "no longer waves nearer the shore: {wn} {depth} cells out after {last}");
            last = wn;
        }
        // the old phase (distance times wavenumber): its slope fell under 0.2 out there
        let old = |depth: f32| -depth * sea_k(depth);
        let old_local = |depth: f32| (old(depth - h) - old(depth + h)) / (2.0 * h);
        assert!(old_local(6.0) < 0.2 && local(6.0) > 0.5, "6 cells out: {} before, {} now", old_local(6.0), local(6.0));
        // the crests 5 to 8 cells out no further apart than 8 to 11 out
        let cycles = |a: f32, b: f32| sea_phase(-a) - sea_phase(-b);
        assert!(cycles(5.0, 8.0) >= cycles(8.0, 11.0), "{} vs {}", cycles(5.0, 8.0), cycles(8.0, 11.0));
        // out at sea the open sea's phase as it always was (the distance times its wavenumber)
        for depth in [SEA_SHOAL, 12.0, 30.0, 64.0] {
            assert!((sea_phase(-depth) + depth * SEA_K_OPEN).abs() < 1e-4, "{depth} cells out: {}", sea_phase(-depth));
        }
        // continuous: at the shoal's end, and the shore's past the edge
        assert!((sea_phase(-SEA_SHOAL + 1e-3) - sea_phase(-SEA_SHOAL - 1e-3)).abs() < 1e-3);
        assert!((sea_phase(0.5) - sea_phase(0.0) - 0.5 * SEA_K_SHORE).abs() < 1e-5);
    }

    /// A sum of waves at `p` (`wave_add` with each wave's phase at the origin), and its
    /// horizontal displacement there (`CHOP k/|k| A cos`), for the finite differences.
    fn summed(set: &[([f32; 2], f32, f32)], p: [f32; 2]) -> Waves {
        let mut w = Waves::default();
        for &(k, a, phase) in set {
            wave_add(&mut w, k, a, k[0] * p[0] + k[1] * p[1] + phase);
        }
        w
    }

    fn displaced(set: &[([f32; 2], f32, f32)], p: [f32; 2]) -> [f32; 2] {
        let mut d = [0.0f32; 2];
        for &(k, a, phase) in set {
            let kl = (k[0] * k[0] + k[1] * k[1]).sqrt();
            let c = (k[0] * p[0] + k[1] * p[1] + phase).cos();
            d = [d[0] + CHOP * k[0] / kl * a * c, d[1] + CHOP * k[1] / kl * a * c];
        }
        d
    }

    /// Every output of the waves' sum is what it says: the gradient the height's finite
    /// difference, the Hessian the gradient's, the displacement's derivatives (the identity
    /// less them its map) the displacement's, at points round three wave sets.
    #[test]
    fn the_waves_outputs_are_their_sums_derivatives() {
        let sets: [Vec<([f32; 2], f32, f32)>; 3] = [
            vec![([2.8, 0.0], 0.05, 0.3)],
            vec![([3.1, -1.2], 0.04, 1.1), ([0.9, 1.1], 0.02, -0.4), ([-1.4, 0.8], 0.015, 2.0)],
            vec![([7.8, 0.4], 0.018, 0.0), ([1.38, 0.0], 0.02, 0.7)],
        ];
        let e = 1e-3;
        for set in &sets {
            for p in [[0.3, 0.7], [5.2, -3.1], [-11.0, 4.4], [2.0, 2.0]] {
                let w = summed(set, p);
                let at = |dx: f32, dz: f32| summed(set, [p[0] + dx, p[1] + dz]);
                let close = |a: f32, b: f32, what: &str| assert!((a - b).abs() < 2e-3 * (1.0 + b.abs()), "{what}: {a} vs {b} at {p:?}");
                close(w.grad[0], (at(e, 0.0).h - at(-e, 0.0).h) / (2.0 * e), "dh/dx");
                close(w.grad[1], (at(0.0, e).h - at(0.0, -e).h) / (2.0 * e), "dh/dz");
                close(w.hxx, (at(e, 0.0).grad[0] - at(-e, 0.0).grad[0]) / (2.0 * e), "hxx");
                close(w.hxz, (at(0.0, e).grad[0] - at(0.0, -e).grad[0]) / (2.0 * e), "hxz");
                close(w.hxz, (at(e, 0.0).grad[1] - at(-e, 0.0).grad[1]) / (2.0 * e), "hzx");
                close(w.hzz, (at(0.0, e).grad[1] - at(0.0, -e).grad[1]) / (2.0 * e), "hzz");
                let d = |dx: f32, dz: f32| displaced(set, [p[0] + dx, p[1] + dz]);
                close(-w.dxx, (d(e, 0.0)[0] - d(-e, 0.0)[0]) / (2.0 * e), "dDx/dx");
                close(-w.dxz, (d(0.0, e)[0] - d(0.0, -e)[0]) / (2.0 * e), "dDx/dz");
                close(-w.dxz, (d(e, 0.0)[1] - d(-e, 0.0)[1]) / (2.0 * e), "dDz/dx");
                close(-w.dzz, (d(0.0, e)[1] - d(0.0, -e)[1]) / (2.0 * e), "dDz/dz");
                assert!(w.h.abs() <= w.amp + 1e-6, "no higher than the heights added up");
            }
        }
    }

    /// The sea's waves out at sea (the wavenumber steady, the swells whole) are the sum of
    /// their plane waves: the gradient the height's finite difference with the shore's phase
    /// running as the sea's does; and nowhere steeper than the old painted slope (0.22 of the
    /// swell), whatever the wind, the shore's way, the depth and the moment, yet not flat.
    #[test]
    fn the_seas_waves_are_their_sum_and_no_steeper_than_the_painted_slope() {
        let (land, way) = ([0.6f32, 0.8f32], [1.0f32, 0.0f32]);
        let e = 1e-3;
        for (x, z, t) in [(3.0f32, -20.0f32, 0.0f32), (-7.5, -31.0, 4.2), (12.0, -24.0, 9.9)] {
            // a straight shore: `d` is minus the distance out along the way to the land
            let wave_at = |px: f32, pz: f32| {
                let d = px * land[0] + pz * land[1];
                sea_waves([px, pz], sea_phase(d) - t * 0.38, -d, land, way, 0.5, 1.0, t)
            };
            let w = wave_at(x, z);
            assert!(-(x * land[0] + z * land[1]) > SEA_SHOAL, "out at sea");
            let gx = (wave_at(x + e, z).h - wave_at(x - e, z).h) / (2.0 * e);
            let gz = (wave_at(x, z + e).h - wave_at(x, z - e).h) / (2.0 * e);
            assert!((w.grad[0] - gx).abs() < 3e-3 && (w.grad[1] - gz).abs() < 3e-3, "{:?} vs {gx} {gz}", w.grad);
        }
        let mut steepest = 0.0f32;
        for strength in [0.0f32, 0.5, 1.0] {
            for size in [0.4f32, 1.0, 1.6] {
                for depth in [0.0f32, 2.0, 5.0, 12.0] {
                    for k in 0..48 {
                        let th = k as f32 / 48.0;
                        let w = sea_waves([k as f32 * 0.37, k as f32 * -0.21], th, depth, [0.0, 1.0], [0.8, 0.6], strength, size, k as f32 * 0.13);
                        let tilt = (w.grad[0] * w.grad[0] + w.grad[1] * w.grad[1]).sqrt();
                        assert!(tilt <= 0.22 * size, "tilt {tilt} over 0.22 of {size}");
                        steepest = steepest.max(tilt / size);
                    }
                }
            }
        }
        assert!(steepest >= 0.12, "the waves still tilt the light: {steepest}");
    }

    /// `folding` is the smaller eigenvalue of the waves' map, the map's Jacobian taken by
    /// finite differences of the displaced points (p plus the displacement), at points round
    /// three wave sets, one of them steep enough to fold (under 0).
    #[test]
    fn the_folding_is_the_maps_smaller_stretch() {
        let sets: [Vec<([f32; 2], f32, f32)>; 3] = [
            vec![([2.8, 0.0], 0.05, 0.3)],
            vec![([3.1, -1.2], 0.04, 1.1), ([0.9, 1.1], 0.02, -0.4), ([-1.4, 0.8], 0.015, 2.0)],
            vec![([3.0, 1.0], 0.4, 0.2), ([-1.0, 2.5], 0.25, 1.3)],
        ];
        let e = 1e-3;
        let mut folded = false;
        for set in &sets {
            for p in [[0.3, 0.7], [5.2, -3.1], [-11.0, 4.4], [2.0, 2.0], [0.55, -0.1]] {
                let map = |dx: f32, dz: f32| {
                    let d = displaced(set, [p[0] + dx, p[1] + dz]);
                    [p[0] + dx + d[0], p[1] + dz + d[1]]
                };
                let (xp, xm, zp, zm) = (map(e, 0.0), map(-e, 0.0), map(0.0, e), map(0.0, -e));
                let j = [[(xp[0] - xm[0]) / (2.0 * e), (zp[0] - zm[0]) / (2.0 * e)], [(xp[1] - xm[1]) / (2.0 * e), (zp[1] - zm[1]) / (2.0 * e)]];
                let tr = 0.5 * (j[0][0] + j[1][1]);
                let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
                let smaller = tr - (tr * tr - det).max(0.0).sqrt();
                let f = folding(&summed(set, p));
                assert!((f - smaller).abs() < 3e-3 * (1.0 + smaller.abs()), "folding {f} vs the map's {smaller} at {p:?}");
                assert!((j[0][1] - j[1][0]).abs() < 3e-3, "the map's Jacobian is symmetric");
                folded |= f < 0.0;
            }
        }
        assert!(folded, "a steep enough set folds");
    }

    /// The water's grain is Perlin's noise: 0 on its lattice, its slope the derivative of its
    /// value (finite differences), never past 1 or so; its two octaves' slope a cell as well.
    #[test]
    fn the_grain_is_perlins_noise_and_its_slope() {
        let e = 1e-3;
        let mut biggest: f32 = 0.0;
        for k in 0..400 {
            let p = [(k as f32) * 0.173 - 31.0, (k as f32 * 0.61).sin() * 40.0 + 3.3];
            if k < 20 {
                let lattice = [(k as f32) - 7.0, (k as f32 * 3.0) - 11.0];
                assert!(perlin(lattice)[0].abs() < 1e-6, "0 on its lattice at {lattice:?}");
            }
            let n = perlin(p);
            biggest = biggest.max(n[0].abs());
            let dx = (perlin([p[0] + e, p[1]])[0] - perlin([p[0] - e, p[1]])[0]) / (2.0 * e);
            let dz = (perlin([p[0], p[1] + e])[0] - perlin([p[0], p[1] - e])[0]) / (2.0 * e);
            assert!((n[1] - dx).abs() < 2e-2 && (n[2] - dz).abs() < 2e-2, "slope {:?} vs {dx}, {dz} at {p:?}", &n[1..]);
            let drift = [0.4, -1.3];
            let g = water_grain(p, drift);
            let gx = (water_grain([p[0] + e, p[1]], drift)[0] - water_grain([p[0] - e, p[1]], drift)[0]) / (2.0 * e);
            let gz = (water_grain([p[0], p[1] + e], drift)[0] - water_grain([p[0], p[1] - e], drift)[0]) / (2.0 * e);
            assert!((g[1] - gx).abs() < 2e-2 && (g[2] - gz).abs() < 2e-2, "the grain's slope {:?} vs {gx}, {gz} at {p:?}", &g[1..]);
        }
        assert!(biggest > 0.2 && biggest < 1.0, "Perlin's noise within its range: {biggest}");
    }

    /// The grain is light by the shore and stronger out on the open water: its tilt there no
    /// more than a quarter of the open water's, and the open water's never steeper than the
    /// sea's waves themselves (the old painted slope, 0.22).
    #[test]
    fn the_grain_is_light_by_the_shore_and_stronger_out_at_sea() {
        assert_eq!(grain_amount(0.0), GRAIN_SHORE);
        assert_eq!(grain_amount(GRAIN_NEAR[1] + 5.0), GRAIN_SEA);
        assert!(grain_amount(0.0) <= 0.25 * grain_amount(20.0));
        let mut depth = 0.0;
        while depth < 16.0 {
            assert!(grain_amount(depth + 0.25) >= grain_amount(depth), "more grain further out");
            depth += 0.25;
        }
        let steepest = (0..2000)
            .map(|k| {
                let g = water_grain([k as f32 * 0.37, (k as f32 * 0.13).cos() * 25.0], [0.0, 0.0]);
                (g[1] * g[1] + g[2] * g[2]).sqrt() * GRAIN_TILT * GRAIN_SEA
            })
            .fold(0.0, f32::max);
        assert!(steepest > 0.05 && steepest < 0.22, "the open water's grain tilts it, never past the waves' slope: {steepest}");
    }

    /// The open sea foams where the waves squeeze the water, in a strong wind to the land,
    /// in patches (where the swells cross the shore's wave on its crest), not all over; in
    /// the calm, and with the wind blowing out to sea, not at all.
    #[test]
    fn the_open_sea_foams_where_the_waves_squeeze_it_in_a_wind_to_the_land() {
        let land = [0.0f32, 1.0];
        // the shader's `swell`: 0.75 (1 + 0.65 strength (wind . land))
        let foam_share = |way: [f32; 2], strength: f32| {
            let size = 0.75 * (1.0 + 0.65 * strength * (way[0] * land[0] + way[1] * land[1]));
            let mut n = 0;
            let mut all = 0;
            for i in 0..40 {
                for k in 0..40 {
                    let (x, z, t) = (i as f32 * 0.31, -20.0 - k as f32 * 0.27, (i * 7 + k * 3) as f32 * 0.11);
                    let w = sea_waves([x, z], sea_phase(z) - t * 0.38, -z, land, way, strength, size, t);
                    n += usize::from(fold_foam(folding(&w), 0.0) >= 0.5);
                    all += 1;
                }
            }
            n as f32 / all as f32
        };
        let onshore = foam_share(land, 1.0);
        assert!(onshore > 0.01 && onshore < 0.25, "foam in patches out at sea: {onshore}");
        assert_eq!(foam_share(land, 0.0), 0.0, "none in the calm");
        assert_eq!(foam_share([0.0, -1.0], 1.0), 0.0, "none with the wind out to sea");
    }

    /// A crest's foam stays on the water after the crest has gone by: half a second after any
    /// moment its foam is at its most, the trail still holds most of it, where the foam of that
    /// moment alone has gone.
    #[test]
    fn a_crests_foam_trails_it_for_half_a_second() {
        let (land, way, strength) = ([0.0f32, 1.0], [0.0f32, 1.0], 1.0);
        let size = 0.75 * 1.65;
        let mut crests = 0;
        let mut gone_on = 0;
        for p in [[1.0f32, -20.0], [4.3, -23.5], [7.7, -26.1], [2.2, -31.0]] {
            let now = |t: f32| fold_foam(folding(&sea_waves(p, sea_phase(p[1]) - t * 0.38, -p[1], land, way, strength, size, t)), 0.0);
            let trail = |t: f32| fold_trail(p, sea_phase(p[1]) - t * 0.38, -p[1], land, way, strength, size, t);
            for k in 1..500 {
                let t = k as f32 * 0.02;
                let f = now(t);
                // the foam at its most at `t`
                if f >= 0.6 && f >= now(t - 0.02) && f >= now(t + 0.02) {
                    crests += 1;
                    assert!(trail(t + 0.5) >= 0.6 * f, "half a second on, the trail holds {} of {f} at {p:?}, {t} s", trail(t + 0.5));
                    gone_on += usize::from(now(t + 0.5) < 0.5 * f);
                }
            }
        }
        assert!(crests >= 4 && gone_on * 2 >= crests, "{gone_on} of {crests} crests gone on half a second later");
    }

    /// The water mirrors more of the sky the more slanting the view, from `SKY_F0` straight
    /// down to `SKY_F0 + SKY_WASH` from `SKY_GRAZE` on, never less as it slants, in bands (it
    /// changes some three times as fast across a band's edge as on a band); seen from the
    /// play camera (17 to 47 degrees off the normal), a soft wash, not a mirror.
    #[test]
    fn the_sky_is_mirrored_more_the_more_slanting_the_view_in_bands() {
        assert!((sky_fresnel(1.0) - SKY_F0).abs() < 1e-6);
        assert!((sky_fresnel(1.0 - SKY_GRAZE) - (SKY_F0 + SKY_WASH)).abs() < 1e-5);
        let mut last = sky_fresnel(1.0);
        for k in 1..=200 {
            let f = sky_fresnel(1.0 - k as f32 / 200.0);
            assert!(f >= last - 1e-6, "never less as the view slants");
            last = f;
        }
        let slope = |t: f32| (washes(t + 0.01) - washes(t - 0.01)) / 0.02;
        assert!(slope(0.3) > 3.0 * slope(0.46) && slope(0.62) > 3.0 * slope(0.78), "in bands: {} and {} across the edges, {} and {} on the bands", slope(0.3), slope(0.62), slope(0.46), slope(0.78));
        let play = [17.0f32, 47.0].map(|deg| sky_fresnel(deg.to_radians().cos()));
        assert!(play[0] < 0.05 && play[1] > 0.08 && play[1] < 0.25, "a soft wash at the play camera: {play:?}");
    }

    /// The sun's streak is three flat steps (a toon light: everywhere but on a step's thin edge
    /// it is 0, a third, two thirds or all of it), brightest where the water faces half-way
    /// to the sun, and six times as wide in a full wind as in the calm.
    #[test]
    fn the_suns_streak_is_three_flat_steps_and_widens_with_the_wind() {
        let width = |wind: f32| (0..20000).map(|k| k as f32 * 2e-6).take_while(|&x| sun_streak(1.0 - x, wind) > 0.0).last().unwrap();
        let (calm, windy) = (width(0.0), width(1.0));
        assert!(windy > 5.0 * calm, "wider in the wind: {calm} calm, {windy} windy");
        assert!((sun_streak(1.0, 0.5) - 1.0).abs() < 1e-6, "all of it facing half-way");
        let mut flat = 0;
        for k in 0..1000 {
            let s = sun_streak(1.0 - k as f32 * 2e-6, 0.0);
            flat += usize::from([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0].iter().any(|v| (s - v).abs() < 0.02));
        }
        assert!(flat >= 800, "{flat} of 1000 across the streak on a step");
    }

    /// Every third swash goes further, starting and ending at the water's line (no jump); the
    /// sand it wet stays darker than dry by at least 6% (what the watercheck sees as wet) for
    /// 5 s and more after it went furthest, and is dry again before the next set's.
    #[test]
    fn a_sets_swash_leaves_damp_sand_drying_for_seconds() {
        let sets: Vec<f32> = (0..9).map(|n| swash_set(n as f32 + 0.5)).collect();
        assert_eq!(sets, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let period = SWASH_SEA;
        // seconds after a set's furthest point (turns 3.3) the sand stays damp
        let damp_for = (0..400).map(|k| k as f32 * 0.05).take_while(|&s| set_damp(3.3 + s / period, period) >= 0.06).last().unwrap();
        assert!(damp_for >= 5.0, "damp for {damp_for} s");
        assert!(set_damp(3.3, period) >= DAMP * 0.99, "as damp as it gets at its furthest");
        assert!(set_damp(6.29, period) < 0.01, "dry before the next set's: {}", set_damp(6.29, period));
        assert!((10.0..=20.0).contains(&DRY_TIME) && (0.35..=0.45).contains(&DAMP), "drying over 10 to 20 s, toward 0.6 of dry");
    }

    /// A sea's waves for the caustics' tests: the shore's wave 4.5 cells out in the calm
    /// (0.85 cycles a cell, steepness `SHORE_STEEP`) and a chop turned 0.6 from it, as
    /// (wavevector, height, phase at the origin).
    fn sea_set() -> Vec<([f64; 2], f64, f64)> {
        let tau = std::f64::consts::TAU;
        let k0 = tau * 0.85;
        let kc = tau * 0.55;
        vec![([k0, 0.0], SHORE_STEEP as f64 / k0, 0.3), ([kc * 0.6f64.cos(), kc * 0.6f64.sin()], 0.025 / kc, 1.1)]
    }

    /// The light's way through the real surface: Snell's law (`eta` = 1/1.333), `i` coming in,
    /// `n` the surface's normal (up).
    fn refract(i: [f64; 3], n: [f64; 3], eta: f64) -> [f64; 3] {
        let c = -(n[0] * i[0] + n[1] * i[1] + n[2] * i[2]);
        let k = 1.0 - eta * eta * (1.0 - c * c);
        let f = eta * c - k.sqrt();
        [eta * i[0] + f * n[0], eta * i[1] + f * n[1], eta * i[2] + f * n[2]]
    }

    /// Where the sun's light through the surface at `p` lands on a floor `depth` cells down
    /// (`sun`: towards it), refracted by the real normal there.
    fn landed(set: &[([f64; 2], f64, f64)], p: [f64; 2], depth: f64, sun: [f64; 3]) -> [f64; 2] {
        let mut g = [0.0f64; 2];
        for &(k, a, phase) in set {
            let c = (k[0] * p[0] + k[1] * p[1] + phase).cos();
            g = [g[0] + a * k[0] * c, g[1] + a * k[1] * c];
        }
        let l = (1.0 + g[0] * g[0] + g[1] * g[1]).sqrt();
        let r = refract([-sun[0], -sun[1], -sun[2]], [-g[0] / l, 1.0 / l, -g[1] / l], 1.0 / 1.333);
        [p[0] + r[0] * depth / -r[1], p[1] + r[2] * depth / -r[1]]
    }

    /// The caustics' closed form (the map's determinant from the waves' Hessian) is the real
    /// refraction's: against a finite difference of where the light through the real normal
    /// lands, at depths of 1, 3 and 6 cells, the sun straight up and 40 degrees up (there the
    /// light leans further along the sun's way, `caustic_lean`, and what it leaves, second order in
    /// the slope, grows: 0.13 at 6 cells down, the determinant swinging some 0.3 to 1.7 there);
    /// straight up (0.0033 off), the lean a
    /// quarter of the slope each way.
    #[test]
    fn the_caustics_closed_form_is_the_real_refractions() {
        let set = sea_set();
        let e = 1e-4;
        for (elevation, bound) in [(90.0f64, 0.01f64), (40.0, 0.15)] {
            let r = elevation.to_radians();
            let sun = [r.cos(), r.sin(), 0.0];
            let mut worst = 0.0f64;
            for depth in [1.0f64, 3.0, 6.0] {
                for k in 0..40 {
                    let p = [k as f64 * 0.137, k as f64 * -0.071];
                    let fx = |dx: f64, dz: f64| landed(&set, [p[0] + dx, p[1] + dz], depth, sun);
                    let (ax, bx) = (fx(e, 0.0), fx(-e, 0.0));
                    let (az, bz) = (fx(0.0, e), fx(0.0, -e));
                    let j = [[(ax[0] - bx[0]) / (2.0 * e), (az[0] - bz[0]) / (2.0 * e)], [(ax[1] - bx[1]) / (2.0 * e), (az[1] - bz[1]) / (2.0 * e)]];
                    let real = j[0][0] * j[1][1] - j[0][1] * j[1][0];
                    let mut w = Waves::default();
                    for &(kv, a, phase) in &set {
                        wave_add(&mut w, [kv[0] as f32, kv[1] as f32], a as f32, (kv[0] * p[0] + kv[1] * p[1] + phase) as f32);
                    }
                    let closed = caustic_det(&w, caustic_lean([sun[0] as f32, sun[1] as f32, sun[2] as f32]), depth as f32) as f64;
                    worst = worst.max((closed - real).abs());
                }
            }
            eprintln!("sun {elevation} degrees up: the closed form within {worst:.4} of the real refraction's determinant");
            assert!(worst <= bound, "sun {elevation}: {worst} off");
        }
    }

    /// On a one-wave sea the floor is brightest under the crest (the surface highest): where
    /// the light narrows (a floor short of the focus) its glow is there, and past the focus the
    /// two lines frame it, within a sixth of a wave of it.
    #[test]
    fn on_a_one_wave_sea_the_light_gathers_under_the_crest() {
        let tau = std::f32::consts::TAU;
        let (k, a) = (tau * 0.85, 0.03f32);
        for focus in [0.6f32, 1.5] {
            // a floor `focus` times as deep as where this wave focuses the light, cD A k^2 = 1
            let dc = focus / ((1.0 - WATER_ETA) * a * k * k);
            let n = 400;
            let (mut best, mut at) = (f32::MIN, 0.0f32);
            for i in 0..n {
                let th = i as f32 / n as f32 * tau;
                let mut w = Waves::default();
                wave_add(&mut w, [k, 0.0], a, th);
                let light = caustic_light(caustic_det(&w, caustic_lean([0.0, 1.0, 0.0]), dc), dc);
                if light > best {
                    (best, at) = (light, th);
                }
            }
            // the crest: the wave's sine at 1, a quarter of the way round
            let off = ((at - tau / 4.0) / tau).abs();
            assert!(off <= 1.0 / 6.0, "{focus} of the focus: brightest {off} of a wave from the crest");
            assert!(best >= 0.4, "{focus} of the focus: light {best}");
        }
    }

    /// The caustics need the sun: none at night, none in its shadow, none from `FLOOR_GONE`
    /// levels down; and they flatten as the wind roughens the water.
    #[test]
    fn the_caustics_need_the_sun_and_flatten_in_the_wind() {
        assert!(caustic_strength(2.0, 1.0, 1.0, 0.0) > 0.1);
        assert_eq!(caustic_strength(2.0, 1.0, 0.0, 0.0), 0.0, "night");
        assert_eq!(caustic_strength(2.0, 0.0, 1.0, 0.0), 0.0, "shadow");
        assert_eq!(caustic_strength(FLOOR_GONE, 1.0, 1.0, 0.0), 0.0, "past the floor's sight");
        let (calm, windy) = (caustic_strength(2.0, 1.0, 1.0, 0.0), caustic_strength(2.0, 1.0, 1.0, 1.0));
        assert!(windy < calm * 0.6, "{windy} vs {calm}");
        // lines thinner a cell down than five
        let width = |dc: f32| (0..1000).map(|i| i as f32 / 1000.0).filter(|&d| caustic_light(d, dc) - 0.6 * smoothstep(1.0, 0.5, d) > 0.5).count();
        assert!(width(1.0) < width(5.0), "{} vs {}", width(1.0), width(5.0));
    }

    /// The sea's swash on its waves: as far up a beach in the calm swell as it always went
    /// (0.98 cells), further in a bigger one, within 0.45 to 1.3; a swash every second wave,
    /// 4 to 6 s, each starting within a tenth of its time after a crest reaches the line.
    #[test]
    fn the_seas_swash_runs_on_its_waves() {
        assert!((sea_reach(0.75) - 0.98).abs() < 0.05, "calm reach {}", sea_reach(0.75));
        assert!(sea_reach(1.3) > sea_reach(0.75) && sea_reach(5.0) <= 1.3 && sea_reach(0.05) >= 0.45);
        assert!((4.0..=6.0).contains(&SWASH_SEA) && (SWASH_SEA - 2.0 / 0.38).abs() < 1e-4, "{SWASH_SEA}");
        let phase = |t: f32| 3.6 - 0.38 * t + 0.37;
        assert!((sea_swash_turns(phase(SWASH_SEA)) - sea_swash_turns(phase(0.0)) - 1.0).abs() < 1e-4, "a swash each SWASH_SEA");
        // over 30 s: when a crest reaches the line (the wave's sine at its top) and when an
        // uprush starts (the swash's cycle back to 0)
        let dt = 0.005f32;
        let at = |i: i32| i as f32 * dt;
        let sine = |i: i32| (std::f32::consts::TAU * phase(at(i))).sin();
        let crests: Vec<f32> = (1..6000).filter(|&i| sine(i) >= sine(i - 1) && sine(i) > sine(i + 1)).map(at).collect();
        let starts: Vec<f32> = (1..6000).filter(|&i| sea_swash_turns(phase(at(i))).fract() < sea_swash_turns(phase(at(i - 1))).fract()).map(at).collect();
        for &t in &starts {
            let lag = crests.iter().map(|&c| (t - c) / SWASH_SEA).filter(|&l| l >= -dt).fold(f32::MAX, f32::min);
            assert!(lag <= 0.1, "the uprush at {t} s, {lag} of a swash after a crest");
        }
        assert!(starts.len() >= 4 && crests.len() >= 2 * starts.len() - 1, "{} uprushes, {} crests over 30 s", starts.len(), crests.len());
        let m = caustic_lean([0.0, 1.0, 0.0]);
        assert!((m[0] - (1.0 - WATER_ETA)).abs() < 1e-5 && m[1].abs() < 1e-6 && (m[3] - m[0]).abs() < 1e-6, "{m:?}");
    }

    /// The sea's waves break where they're as high as `BREAK_INDEX` of the water's depth: the
    /// waves breaking from some 3 cells out in the calm, half of them 1.5 out, further out in a bigger swell, and out on a
    /// shallow ledge far from the shore.
    #[test]
    fn the_seas_waves_break_where_the_water_is_shallow_for_them() {
        let line = |size: f32| (0..2000).map(|i| 20.0 - i as f32 * 0.01).find(|&d| breaking(d, 100.0, size) >= 0.5).unwrap();
        assert!((1.0..=3.5).contains(&line(0.75)), "calm breaker line {} cells out", line(0.75));
        assert!(line(1.3) > line(0.75) + 0.5, "{} vs {}", line(1.3), line(0.75));
        assert!(breaking(8.0, 0.15, 0.75) > 0.5 && breaking(8.0, 8.0, 0.75) < 0.05, "a ledge 8 cells out: {} over 0.15, {} over 8", breaking(8.0, 0.15, 0.75), breaking(8.0, 8.0, 0.75));
    }

    #[test]
    fn with_no_shore_everything_is_far() {
        assert!(shore_field(&[false; 12], 4, 3).iter().all(|&d| d == SHORE_FAR));
        assert!(shore_field(&[true; 12], 4, 3).iter().all(|&d| d == -SHORE_FAR));
        assert!(shore_field(&[true; 5], 4, 3).iter().all(|&d| d == SHORE_FAR), "a field that doesn't fit: nothing known");
    }
}
