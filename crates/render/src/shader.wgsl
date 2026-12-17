// The scene's shaders: the map (lit, with the sun's shadow, the lamps and the indirect light
// of what glows), sprites and effects (unlit, tinted), the shadow pass, the bloom, and the
// blit to the screen (the picture exposed and tone mapped) with the toon look's ink lines.
// What's solid also writes its look (toon or not, how far, which way it faces) to a second
// target, which the lines are found in, and what shines of it to a third, which the bloom
// blurs and the indirect light (`gi.wgsl`, after this) bounces.
// Everything here works on WebGL 2 as well as WebGPU: uniform buffers only, but for the
// skinned models' joints, which WebGPU's draws read from storage (WebGL 2's from a uniform buffer);
// the indirect light's compute shaders run on WebGPU alone (WebGL 2 reads blank probes).

struct Globals {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,      // xyz: towards the sun
    sun_color: vec4<f32>,    // rgb: colour x intensity / pi
    ambient: vec4<f32>,      // rgb: ambient light / pi
    hemi_sky: vec4<f32>,     // rgb: hemisphere light from above / pi
    hemi_ground: vec4<f32>,  // rgb: ... from below / pi
    fog_color: vec4<f32>,    // rgb, w: fog start
    params: vec4<f32>,       // x: fog end, y: shadows on, z: encode sRGB in the blit
    camera: vec4<f32>,
    world: vec4<f32>,        // the map: x: width, y: height (cells), z: level height, w: time (s)
    editor: vec4<f32>,       // x: grid lines on, y: darken cells outside the focus, z: how much of the water is drawn (`water_thinned`)
    shadow: vec4<f32>,       // x: normal offset (world), y: depth margin (light depth), z: a texel (uv)
    focus: vec4<f32>,        // the editor's focus box: x0, z0, x1, z1 (when editor.y is on)
    light_count: vec4<f32>,  // x: how many lamps
    tint: vec4<f32>,         // rgb: the pictures' tint, what lights a lit particle besides the lamps
    // the toon look: a: bands, softness, shadow tint's strength, rim; b: shadow tint (rgb),
    // rim width; c: glint, glint size, ink width (pixels of the scene), ink opacity;
    // d: ink colour (rgb), depth step that draws a line (share of the distance);
    // e: x: cos of the fold that draws a line (over 1: none), y: ink lines on, z: colour
    // steps over the whole picture (0: none), w: how soft their edges are
    toon_a: vec4<f32>,
    toon_b: vec4<f32>,
    toon_c: vec4<f32>,
    toon_d: vec4<f32>,
    toon_e: vec4<f32>,
    // the screen back to the world, for the post-process
    inv_view_proj: mat4x4<f32>,
    // the clouds' shadows: a: x how dark (0: none), y 1 / a cloud's width, z how much of the
    // sky, w how soft their edges; b: xy how far they've drifted (cells), z their height, w
    // how far they've morphed
    clouds_a: vec4<f32>,
    clouds_b: vec4<f32>,
    // the old handhelds' screens: a: x their pixel's size in the screen's pixels (0: the
    // screen's own), y the LCD's colours (0: as they are, 1: the GBA's, 2: the GBC's), z how
    // dark the gaps between the pixels, w a channel's steps (31: 15-bit colour; 0: all);
    // b: xy the screen's size in pixels, zw the scene's as it's drawn (the pixelation's few big
    // pixels, or the quality's resolution)
    retro_a: vec4<f32>,
    retro_b: vec4<f32>,
    // the wind: xy the way it blows on the ground (x, z), z how strong (0 to 1), w how gusty;
    // b: xy how far its gusts have gone (cells), z the sway's phase, w the flutter's
    // (radians); c: x the ripples' phase (turns), z how far it has blown (cells, whichever
    // way: the gusts' fronts go that far downwind), w the sea's waves summed (1, `waves`) or
    // painted on its phase alone as they were (0: the `waves:0` hook). Its clocks are added up frame
    // by frame (a change of the wind turns them, never jumps them).
    wind: vec4<f32>,
    wind_b: vec4<f32>,
    wind_c: vec4<f32>,
    // what's kept in sight through the trees and props in front of it (the walker): xyz where,
    // w the see-through cone's radius there (cells; 0: none)
    see_through: vec4<f32>,
    // the ground cut away over a walker under it (a tunnel's, a cavern's): xyz where they're
    // seen (their chest), w the cylinder's radius round the line to them (cells); b: x their
    // room's ceiling (world height), y their feet's, z how much (0: nothing cut, as on the
    // surface), w the tube's radius (what's in front of them)
    cut: vec4<f32>,
    cut_b: vec4<f32>,
    // the picture's light: x the exposure, y how much of the glow's blur (the bloom) is added,
    // z the tone map (0: a soft shoulder, 1: filmic), w what else blooms (the colour's
    // brightness past this)
    tone: vec4<f32>,
    // the indirect light (the radiance cascades, `gi.wgsl`): x how strong (0: none), y 1 / the
    // region's width (cells), z the region's width, w the probes' spacing (cells); b: xy the
    // region's north-west corner (x, z), z the lamps' bounce, w the screen's glow's share
    gi: vec4<f32>,
    gi_b: vec4<f32>,
    // who tramples the grass (the walker, the actors, the creatures roaming), and ghosts of
    // them where they've just been: x how many; each: xyz where they stand (their feet), w how
    // wide they push (cells); `pushed`: x how much each bends it (1 standing there, less the
    // longer gone, as the grass springs back)
    push: vec4<f32>,
    pushers: array<vec4<f32>, 48>,
    pushed: array<vec4<f32>, 48>,
    lights: array<vec4<f32>, 96>, // per lamp: xyz + range, direction + cos outer, colour + cos inner
};

@group(0) @binding(0) var<uniform> g: Globals;

// where a world map's own space sits in the scene (the globals' bind group picks one per
// map; what isn't a world map's reads one of zeros): moved by `offset.xyz`, its north-west
// corner on the world's grid at `grid.xy` (the ground's patterns run on across maps),
// dimmed by `grid.z`
struct Place {
    offset: vec4<f32>,
    grid: vec4<f32>,
};

@group(0) @binding(1) var<uniform> place: Place;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;
@group(2) @binding(0) var shadow_map: texture_depth_2d;
@group(2) @binding(1) var shadow_samp: sampler_comparison;
// the indirect light's probes (`gi.wgsl`'s `gi_resolve`): a: rgb the light from all round, w
// the ground's height at the probe; b: xy the way most of it comes from (x, z, a unit when
// all of it comes one way), z 1 when the probe stands under something (in a wall, where it
// carries the light of the probes round it)
@group(2) @binding(2) var gi_a: texture_2d<f32>;
@group(2) @binding(3) var gi_b: texture_2d<f32>;

// the indirect light on a point facing `n`: the four probes round it, each as much as it
// stands near (and none that stands on something higher than the point: a roof's, a crate's
// top), the light from all round plus what comes its way; fading up off the ground (what
// stands high over the probes is lit by them less), and at the region's edge
fn indirect(world: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    if (g.gi.x <= 0.0) {
        return vec3<f32>(0.0);
    }
    let uv = (world.xz - g.gi_b.xy) * g.gi.y;
    if (uv.x <= 0.0 || uv.y <= 0.0 || uv.x >= 1.0 || uv.y >= 1.0) {
        return vec3<f32>(0.0);
    }
    let edge = smoothstep(0.0, 0.12, min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y)));
    let size = vec2<i32>(textureDimensions(gi_a));
    let q = uv * vec2<f32>(size) - 0.5;
    let b = vec2<i32>(floor(q));
    let f = q - floor(q);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    var ground = 0.0;
    for (var k = 0; k < 4; k = k + 1) {
        let o = vec2<i32>(k & 1, k >> 1);
        let p = clamp(b + o, vec2<i32>(0, 0), size - vec2<i32>(1, 1));
        let a = textureLoad(gi_a, p, 0);
        let d = textureLoad(gi_b, p, 0);
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1) * (1.0 - smoothstep(0.25, 1.0, a.w - world.y));
        // more of it on the side it comes from, less on the other (a wall's two faces)
        sum = sum + a.rgb * (1.0 + 0.707 * (n.x * d.x + n.z * d.y)) * w;
        weight = weight + w;
        ground = ground + a.w * w;
    }
    if (weight <= 0.0001) {
        return vec3<f32>(0.0);
    }
    let above = max(world.y - ground / weight, 0.0);
    return sum / weight * edge * (1.0 - smoothstep(1.5, 4.0, above)) * g.gi.x;
}

// how much of the fog's colour is over a point of the world
fn fog_share(world: vec3<f32>) -> f32 {
    return smoothstep(g.fog_color.w, g.params.x, distance(world, g.camera.xyz));
}

fn fog(rgb: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    return mix(rgb, g.fog_color.rgb, fog_share(world));
}

// darker outside the editor's focus box, by g.editor.y (0: not at all)
fn focus_dim(rgb: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    if (g.editor.y > 0.001 && (world.x < g.focus.x || world.z < g.focus.y || world.x > g.focus.z || world.z > g.focus.w)) {
        return rgb * mix(1.0, 0.16, g.editor.y);
    }
    return rgb;
}

// a fading mesh's shadow: vertex alpha under 1 thins it, speck by speck, in the world
fn dissolved(world: vec3<f32>, alpha: f32) -> bool {
    if (alpha >= 0.999) {
        return false;
    }
    let cell = floor(world * 24.0);
    return hash2(cell.xz + vec2<f32>(cell.y * 7.31, cell.y * 1.17)) > alpha;
}

fn lit_by_sun(light_pos: vec4<f32>) -> f32 {
    if (g.params.y < 0.5) {
        return 1.0;
    }
    let p = light_pos.xyz / light_pos.w;
    let uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || p.z > 1.0) {
        return 1.0;
    }
    let texel = g.shadow.z;
    let z = p.z - g.shadow.y;
    var sum = 0.0;
    sum += textureSampleCompareLevel(shadow_map, shadow_samp, uv + vec2<f32>(-0.5, -0.5) * texel, z);
    sum += textureSampleCompareLevel(shadow_map, shadow_samp, uv + vec2<f32>(0.5, -0.5) * texel, z);
    sum += textureSampleCompareLevel(shadow_map, shadow_samp, uv + vec2<f32>(-0.5, 0.5) * texel, z);
    sum += textureSampleCompareLevel(shadow_map, shadow_samp, uv + vec2<f32>(0.5, 0.5) * texel, z);
    return sum * 0.25;
}

// ---------------------------------------------------------------- the map

struct MapIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    // 1: drawn with the toon look; 2: unlit, as drawn (an FX)
    @location(4) toon: f32,
    // how it moves in the wind: sway, flutter, phase, height above its foot (8 cells: 1)
    @location(5) wind: vec4<f32>,
};

struct MapOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) world: vec3<f32>,
    @location(3) light_pos: vec4<f32>,
    @location(4) color: vec4<f32>,
    @location(5) toon: f32,
    // where it lies at rest (the water's surface before its waves move it, `vs_water`; else
    // where it is): what the water's tests against its floor and its depth go by
    @location(6) rest: vec3<f32>,
    // the slope the sea's waves give the water's surface where they move it (`vs_water`;
    // nothing elsewhere): what its normal tilts by more, so its light is the moved surface's
    @location(7) lift: vec2<f32>,
};

// what something solid writes: its colour, its look for the ink lines, and what shines of it
// (rgb: lit by nothing; a: 1 on the ground, whose glow the indirect light knows of itself,
// 0 elsewhere), which the bloom blurs and the indirect light bounces
struct Solid {
    @location(0) color: vec4<f32>,
    @location(1) look: vec4<u32>,
    @location(2) emit: vec4<f32>,
};

// how far the look's distances reach
const LOOK_FAR: f32 = 1000.0;

// a direction folded onto a square, -1 to 1 (octahedral)
fn octa(n: vec3<f32>) -> vec2<f32> {
    let p = n.xy / (abs(n.x) + abs(n.y) + abs(n.z));
    if (n.z < 0.0) {
        return (1.0 - abs(p.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    }
    return p;
}

fn unocta(e: vec2<f32>) -> vec3<f32> {
    var n = vec3<f32>(e.x, e.y, 1.0 - abs(e.x) - abs(e.y));
    let t = max(-n.z, 0.0);
    n.x = n.x + select(t, -t, n.x >= 0.0);
    n.y = n.y + select(t, -t, n.y >= 0.0);
    return normalize(n);
}

// the look of a point: toon or not, how far from the eye (near: high; nothing: 0), and
// the way it faces
fn look(world: vec3<f32>, n: vec3<f32>, toon: f32) -> vec4<u32> {
    let d = distance(world, g.camera.xyz);
    let depth = u32(clamp(1.0 - sqrt(d / LOOK_FAR), 0.0, 1.0) * 65535.0);
    let e = vec2<u32>(clamp((octa(normalize(n)) * 0.5 + 0.5) * 65535.0, vec2<f32>(0.0), vec2<f32>(65535.0)));
    return vec4<u32>(select(0u, 1u, toon > 0.5 && toon < 1.5), depth, e.x, e.y);
}

// ---------------------------------------------------------------- the wind

// how much stronger the wind is at a point just now, about 1: gusts are fronts of stronger
// wind rolling by with it (as much of it as `g.wind.w` says), long across the wind (some 30
// cells) and short along it (some 10), going downwind as far as it has blown (`g.wind_c.z`,
// cells); a finer part of them a little slower, so a front grows and fades as it goes
fn gust_at(p: vec2<f32>) -> f32 {
    let way = g.wind.xy;
    let along = dot(p, way) - g.wind_c.z;
    let across = dot(p, vec2<f32>(-way.y, way.x));
    let n = noise(vec2<f32>(along * 0.1, across * 0.035)) * 0.65
        + noise(vec2<f32>((along + 0.3 * g.wind_c.z) * 0.23, across * 0.08) + 7.1) * 0.35;
    return mix(1.0, 0.35 + 1.45 * n, g.wind.w);
}

// how far a point of the grass is pushed aside by whoever stands on it or has just walked
// through it (`g.pushers`: where each stands, and ghosts of it where it has just been, each
// bending the grass as much as is left as it springs back, `g.pushed`): away from whichever
// bends it most, the more the nearer (nothing past their reach), only what's about their feet
// (never a crown over their heads, nor a foot's grass under a cliff they stand on), `bend` how
// far the point gives (0 at a root, 1 at a tip)
fn trampled(p: vec3<f32>, bend: f32) -> vec3<f32> {
    var out = vec3<f32>(0.0);
    var most = 0.0;
    let n = i32(g.push.x);
    for (var k = 0; k < n; k++) {
        let q = g.pushers[k];
        let d = p.xz - q.xz;
        let dist = length(d);
        if (dist >= q.w) {
            continue;
        }
        let up = p.y - q.y;
        let near = (1.0 - smoothstep(1.1, 1.8, up)) * smoothstep(-0.8, -0.3, up);
        let away = select(normalize(d), vec2<f32>(1.0, 0.0), dist < 0.001);
        let s = 1.0 - (dist / q.w) * (dist / q.w);
        let push = s * q.w * 0.4 * near * bend * g.pushed[k].x;
        if (push > most) {
            most = push;
            out = vec3<f32>(away.x, 0.0, away.y) * push;
        }
    }
    return out;
}

// how far the wind at strength `s` (0 to 1) bends what gives to it, as a share of its height
// at the tip: a breeze shows (a fifth at 0.1, a third at 0.2), a gale lays it nearly flat;
// what's stiffer gives less by its weights (a painted model's, a terrain's rigidity), never
// by a setting of its own
fn wind_give(s: f32) -> f32 {
    return 0.9 * pow(max(s, 0.0), 0.6);
}

// how far the wind leans what gives to it at `p`, as a share of `wind_give`: by the gust
// where it stands (`gust`, `gust_at`: half way in a steady wind, nearly all the way in a gust,
// little in a lull), swinging about that with its neighbours in waves rolling downwind with
// the fronts (as far as it has blown, `g.wind_c.z`; some 29 cells apart, three quarters of its
// lean each way, even with no gusts), each a little in its own time (`ph` its own phase), so
// a field sways together, never in step
fn gust_lean(p: vec2<f32>, gust: f32, ph: f32) -> f32 {
    let lean = clamp(0.5 + 1.4 * (gust - 1.0), 0.05, 1.1);
    let wave = sin(0.22 * (g.wind_c.z - dot(p, g.wind.xy)) + 0.15 * ph);
    return lean * (1.0 + 0.75 * wave) + 0.05 * sin(1.3 * g.wind_b.z + ph);
}

// a point of something painted for the wind, moved by it: `w` its weights (sway, flutter,
// phase, its height above its foot over 8 cells). It leans downwind as far as its sway, its
// height and the wind (with its gust) say, swaying about that, and flutters quickly up and
// down and across the wind; whatever isn't painted stays. Nothing in it goes by the way a
// point faces: the points of one place (where a mesh's faces meet at an edge, as all round a
// leaf made thick, its two faces and its rim) carry the same paint, so they move as one and
// the mesh never comes apart. And whoever walks through it pushes it aside (`trampled`), as
// far as its sway weight gives.
// It bends about its foot (straight under it, its height down), never stretched: pushed
// across as far as the wind and whoever tramples it say, it swings over that far on its
// height's circle (never past about 80 degrees), so it comes down as it goes over; its
// flutter added, it never goes under its foot nor further from it than it stands. Last, seen
// from the eye (the way up the screen at its foot, as `blown`'s) it never looks further up or
// down the screen from its foot than it does calm: drawn in towards its foot as much as it
// would.
fn swayed(p: vec3<f32>, w: vec4<f32>) -> vec3<f32> {
    if (w.x <= 0.0 && w.y <= 0.0) {
        return p;
    }
    let height = w.w * 8.0;
    var push = vec3<f32>(0.0);
    var f = vec3<f32>(0.0);
    if (g.push.x > 0.0 && w.x > 0.0) {
        push = trampled(p, w.x);
    }
    let s = g.wind.z;
    if (s > 0.0) {
        let way = vec3<f32>(g.wind.x, 0.0, g.wind.y);
        // its own time, and a little of where it stands
        let phase = w.z * 6.2832 + dot(p.xz, vec2<f32>(0.11, 0.07));
        let gust = gust_at(p.xz);
        let lean = wind_give(s) * gust_lean(p.xz, gust, phase);
        let bend = w.x * lean * (0.18 + 0.22 * height);
        push = push + way * bend;
        let across = vec3<f32>(-way.z, 0.0, way.x);
        let wave = w.y * (0.25 + 0.75 * s) * gust * 0.07 * sin(g.wind_b.w + phase * 3.1 + dot(p, vec3<f32>(2.9, 2.1, 3.3)));
        // up and down and across the wind, each piece a little its own way round (by its
        // phase): the same for both faces of what's made two-sided (a leaf with a back a hair
        // behind it), the front staying in front
        let turn = w.z * 37.7;
        f = normalize(vec3<f32>(0.0, 0.8, 0.0) + across * (0.6 + 0.3 * cos(turn)) + way * (0.3 * sin(turn))) * wave;
    }
    let foot = p - vec3<f32>(0.0, height, 0.0);
    var q = p;
    let over = length(push);
    if (over > 0.0) {
        let lean = min(over / max(height, 0.0001), 0.985);
        q = foot + push * (height * lean / over) + vec3<f32>(0.0, height * sqrt(1.0 - lean * lean), 0.0);
    }
    q = q + f;
    q.y = max(q.y, foot.y);
    let off = q - foot;
    let far = length(off);
    var keep = select(1.0, height / far, far > height);
    let vp = g.view_proj;
    let at = vp * vec4<f32>(foot, 1.0);
    let eye = vec3<f32>(vp[0].y, vp[1].y, vp[2].y) * at.w - vec3<f32>(vp[0].w, vp[1].w, vp[2].w) * at.y;
    let calm = abs(height * eye.y);
    let seen = abs(dot(off, eye)) * keep;
    if (seen > calm) {
        keep = keep * calm / seen;
    }
    return foot + off * keep;
}

@vertex
fn vs_map(v: MapIn) -> MapOut {
    return mapped(v);
}

// a vertex of the map, placed, moved by the wind
fn mapped(v: MapIn) -> MapOut {
    var o: MapOut;
    let pos = swayed(v.pos + place.offset.xyz, v.wind);
    o.clip = g.view_proj * vec4<f32>(pos, 1.0);
    o.uv = v.uv;
    o.normal = v.normal;
    o.world = pos;
    o.rest = pos;
    // looked up a little off the surface, along its normal: no acne, and no margin wide
    // enough to part a shadow from its caster
    o.light_pos = g.light_view_proj * vec4<f32>(pos + v.normal * g.shadow.x, 1.0);
    o.color = v.color;
    o.toon = v.toon;
    return o;
}

// The water's surface moved by the sea's shore wave (`vs_water`, `waves:4`; `shore::WATER_AMP`,
// ...): WATER_AMP cells up and down in the calm swell (half the sea's SEA_H, as much more as the
// swell is), shoaling as Green's law has it over the floor's depth (up to WAVE_DEEP's fourth
// root over it) and never higher than BREAK_INDEX of that depth; never more than the room
// baked into the vertex (`world::mesh::wave_room`: 0.39 of the depth under it, none at every
// shore, water at its surface, ramp, inland water and the map's edge) nor WATER_RISE cells
// (its squares' boxes padded by that much). Within WAVE_HEAVE cells of the shore its crests
// come no closer together than there (its half-cell grid draws some 3 points a wave there; the
// shoaling crests nearer are painted alone): the water heaves there, up and down against a
// cliff. Only near the eye: all of it within WAVE_NEAR, none past WAVE_FAR (the squares built
// in full reach further: the flat stand-ins beyond never meet a moving edge)
const WATER_AMP: f32 = 0.15;
const WATER_RISE: f32 = 0.5;
const WAVE_DEEP: f32 = 4.0;
const WAVE_HEAVE: f32 = 6.0;
const WAVE_NEAR: f32 = 28.0;
const WAVE_LIGHT: f32 = 0.12;
const WAVE_FAR: f32 = 44.0;

// how far the sea's shore wave moves a vertex of the water's surface at rest `rest` up or
// down (x), `room` the most it may (its crests where the painted ones are: the same phase,
// `shore_phase`; the wind's short swells left to the shading), and the slope that gives the
// surface there (yz: x, z), the phase's own as it runs to the land, `sea_k` turns a cell,
// with its meander's and its noise's (the wobble's two finer noises left out: finer than the
// half-cell grid draws), none where it heaves in place nearer the shore; the wave's height
// taken as the same all round (it changes over cells); where inland water meets the sea, less
// and less towards it across the band (`mouth_swell`). Light enough for the vertex stage: the
// shore field's four texels, the floor's four, the share's four, seven smooth noises
// (`shore::vertex_wave`, `shore::SeaField::surface_wave` and `surface_slope`)
fn vertex_wave(rest: vec3<f32>, room: f32) -> vec3<f32> {
    let near = 1.0 - smoothstep(WAVE_NEAR, WAVE_FAR, distance(rest, g.camera.xyz));
    if (room <= 0.0 || near <= 0.0 || g.wind_c.w < 3.5) {
        return vec3<f32>(0.0);
    }
    let p = rest.xz - place.offset.xz;
    let pg = p + place.grid.xy;
    let sh = shore_at(p);
    let out = sh.d + shore_wobble(pg);
    let d = min(out, -WAVE_HEAVE);
    let land = select(g.wind.xy, sh.land, dot(sh.land, sh.land) > 0.5);
    let h = depth_under(p, rest.y) * g.world.z;
    let a = min(WATER_AMP * swell(land) / 0.75 * pow(clamp(WAVE_DEEP / max(h, 0.01), 1.0, 2.0), 0.25), 0.5 * BREAK_INDEX * h);
    let amp = min(a, room) * near * mouth_swell(mouth_at(p));
    let swirl = fbm_d(pg * 0.22);
    let ph = (sea_phase(d) - g.world.w * 0.38 + swirl.x * 0.8) * TAU;
    let to_land = select(vec2<f32>(0.0), sh.land, dot(sh.land, sh.land) > 0.5);
    let meander = noise_d(pg * MEANDER_CELL + 3.7).yz * (2.0 * MEANDER * MEANDER_CELL);
    let run = select(vec2<f32>(0.0), (to_land + meander) * sea_k(-d), out < -WAVE_HEAVE) + swirl.yz * (0.8 * 0.22);
    return vec3<f32>(amp * sin(ph), run * (amp * cos(ph) * TAU));
}

// a vertex of the water's surface (its `wind`'s x: how far the sea's waves may move it, of
// WATER_RISE): moved up and down by the sea's waves there, its rest where it was (the light's
// lookup from where it's moved to), the slope they give it (`lift`)
@vertex
fn vs_water(v: MapIn) -> MapOut {
    var o: MapOut;
    let rest = v.pos + place.offset.xyz;
    var pos = rest;
    let wave = vertex_wave(rest, v.wind.x * WATER_RISE);
    pos.y = pos.y + clamp(wave.x, -WATER_RISE, WATER_RISE);
    o.lift = wave.yz;
    o.clip = g.view_proj * vec4<f32>(pos, 1.0);
    o.uv = v.uv;
    o.normal = v.normal;
    o.world = pos;
    o.rest = rest;
    o.light_pos = g.light_view_proj * vec4<f32>(pos + v.normal * g.shadow.x, 1.0);
    o.color = v.color;
    o.toon = v.toon;
    return o;
}

// a lamp's light on a point: by how far it is and how far off the lamp's axis
fn lamp(k: i32, world: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let p = g.lights[k * 3];
    let d = g.lights[k * 3 + 1];
    let c = g.lights[k * 3 + 2];
    let to = p.xyz - world;
    let dist = length(to);
    if (dist >= p.w) {
        return vec3<f32>(0.0);
    }
    let l = to / max(dist, 0.001);
    let falloff = pow(1.0 - dist / p.w, 1.5);
    let cone = smoothstep(d.w, c.w, dot(-l, d.xyz));
    return c.rgb * falloff * cone * max(dot(n, l), 0.0);
}

fn sunlit(normal: vec3<f32>, light_pos: vec4<f32>, world: vec3<f32>) -> vec3<f32> {
    return sunlit_with(normal, light_pos, world, 1.0);
}

// ... with `bounced` of the indirect light (what shines of itself takes less of it: a lava
// lake lit by its own glow would go white)
fn sunlit_with(normal: vec3<f32>, light_pos: vec4<f32>, world: vec3<f32>, bounced: f32) -> vec3<f32> {
    let n = normalize(normal);
    let ndl = max(dot(n, g.sun_dir.xyz), 0.0);
    let hemi = mix(g.hemi_ground.rgb, g.hemi_sky.rgb, n.y * 0.5 + 0.5);
    var lit = g.ambient.rgb + hemi + g.sun_color.rgb * ndl * lit_by_sun(light_pos);
    for (var k = 0; k < i32(g.light_count.x); k = k + 1) {
        lit = lit + lamp(k, world, n);
    }
    return lit + indirect(world, n) * bounced;
}

// light in steps: `toon_a.x` of them from dark to lit, each step's edge as soft as
// `toon_a.y` says
fn bands(x: f32) -> f32 {
    let n = max(g.toon_a.x, 1.0);
    let k = clamp(x, 0.0, 1.0) * n;
    let s = max(g.toon_a.y, 0.002) * 0.5;
    return (floor(k) + smoothstep(0.5 - s, 0.5 + s, fract(k))) / n;
}

// the toon look's light: the sun's and the lamps' in steps, the shade tinted, a rim of
// light round the edge and a glint where the sun catches
fn toon_light(normal: vec3<f32>, light_pos: vec4<f32>, world: vec3<f32>) -> vec3<f32> {
    let n = normalize(normal);
    let v = normalize(g.camera.xyz - world);
    let sun = bands(max(dot(n, g.sun_dir.xyz), 0.0) * lit_by_sun(light_pos));
    let hemi = mix(g.hemi_ground.rgb, g.hemi_sky.rgb, select(0.3, 0.8, n.y > 0.0));
    var lamps = vec3<f32>(0.0);
    for (var k = 0; k < i32(g.light_count.x); k = k + 1) {
        let c = g.lights[k * 3 + 2].rgb;
        let amount = dot(lamp(k, world, n), vec3<f32>(1.0)) / max(dot(c, vec3<f32>(1.0)), 0.0001);
        lamps = lamps + c * bands(amount);
    }
    let shade = mix(vec3<f32>(1.0), g.toon_b.rgb, g.toon_a.z * (1.0 - sun));
    var lit = (g.ambient.rgb + hemi) * shade + g.sun_color.rgb * sun + lamps;
    let edge = 1.0 - max(dot(n, v), 0.0);
    let rim = smoothstep(1.0 - g.toon_b.w - 0.03, 1.0 - g.toon_b.w + 0.03, edge) * g.toon_a.w * (0.35 + 0.65 * sun);
    let reach = 1.0 - g.toon_c.y * 0.25;
    let glint = smoothstep(reach - 0.004, reach + 0.004, dot(n, normalize(g.sun_dir.xyz + v))) * g.toon_c.x * sun;
    // (the indirect light smooth, whatever the steps: a glow's soft reach)
    return lit + g.sun_color.rgb * (rim + glint) + indirect(world, n);
}

fn light(normal: vec3<f32>, light_pos: vec4<f32>, world: vec3<f32>, toon: f32) -> vec3<f32> {
    if (toon > 1.5) {
        return vec3<f32>(1.0);
    }
    if (toon > 0.5) {
        return toon_light(normal, light_pos, world);
    }
    return sunlit(normal, light_pos, world);
}

// a point of the map lit, its colour `c` (its texture's times its vertex's)
fn shade_map(i: MapOut, c: vec4<f32>) -> Solid {
    var o: Solid;
    o.color = vec4<f32>(fog(focus_dim(c.rgb * (1.0 - place.grid.z) * light(i.normal, i.light_pos, i.world, i.toon), i.world), i.world), 1.0);
    o.look = look(i.world, i.normal, i.toon);
    o.emit = vec4<f32>(0.0);
    return o;
}

@fragment
fn fs_map(i: MapOut) -> Solid {
    let c = textureSample(tex, samp, i.uv) * i.color;
    if (c.a < 0.5 || ceiling_cut(i.world, i.clip.xy)) {
        discard;
    }
    return shade_map(i, c);
}

// the same without cut-outs (vertex colours on white): with no discard, the GPU can skip
// what's hidden before shading it
@fragment
fn fs_map_opaque(i: MapOut) -> Solid {
    return shade_map(i, textureSample(tex, samp, i.uv) * i.color);
}

// the 4 x 4 ordered dither's step at a pixel, 0 to 1 (Bayer's matrix, from its bits)
fn dither(frag: vec2<f32>) -> f32 {
    let x = u32(frag.x) & 3u;
    let y = u32(frag.y) & 3u;
    let v = x ^ y;
    let b = ((v & 1u) << 3u) | ((y & 1u) << 2u) | (v & 2u) | ((y & 2u) >> 1u);
    return (f32(b) + 0.5) / 16.0;
}

// whether a point of what stands in front of the walker goes, so they stay in sight: in a
// cone from the eye to them (`see_through.w` wide round them), more of it gone the nearer the
// cone's middle, dithered, never quite all; nothing past them, nor right in front of them
fn seen_through(world: vec3<f32>, frag: vec2<f32>) -> bool {
    let r = g.see_through.w;
    if (r <= 0.0) {
        return false;
    }
    let eye = g.camera.xyz;
    let axis = g.see_through.xyz - eye;
    let t = dot(world - eye, axis) / max(dot(axis, axis), 0.0001);
    if (t <= 0.0 || t >= 0.96) {
        return false;
    }
    let reach = r * t;
    let k = 1.0 - smoothstep(reach * 0.5, reach, distance(world, eye + axis * t));
    return k * 0.85 > dither(frag);
}

// whether a point of the ground (or of what stands on it) is cut away so a walker under it is
// seen in their room: in a cylinder round the line from the eye to them (`cut.w` wide, round
// them too), all above their room's ceiling; in a narrower tube round it (`cut_b.w`), all in
// front of them above their feet (the walls on the camera's side). Soft rims, dithered; `cut_b.z`
// of it (0: nothing, the surface's ground as it always was)
fn ceiling_cut(world: vec3<f32>, frag: vec2<f32>) -> bool {
    let amount = g.cut_b.z;
    if (amount <= 0.0) {
        return false;
    }
    let eye = g.camera.xyz;
    let axis = g.cut.xyz - eye;
    let len = max(length(axis), 0.0001);
    let along = dot(world - eye, axis) / len;
    let d = distance(world, eye + axis * clamp(along / len, 0.0, 1.0));
    var k = 0.0;
    if (world.y > g.cut_b.x) {
        k = 1.0 - smoothstep(g.cut.w * 0.66, g.cut.w, d);
    }
    // (in front of them only: never their own body, nor what's behind them)
    if (along < len - 0.8 && world.y > g.cut_b.y + 0.05) {
        k = max(k, 1.0 - smoothstep(g.cut_b.w * 0.6, g.cut_b.w, d));
    }
    return k * amount >= dither(frag);
}

// trees and props, with the walker kept in sight through them
@fragment
fn fs_map_through(i: MapOut) -> Solid {
    let c = textureSample(tex, samp, i.uv) * i.color;
    if (c.a < 0.5 || seen_through(i.world, i.clip.xy) || ceiling_cut(i.world, i.clip.xy)) {
        discard;
    }
    return shade_map(i, c);
}

@fragment
fn fs_map_opaque_through(i: MapOut) -> Solid {
    // (sampled first: a texture is read in uniform control flow)
    let c = textureSample(tex, samp, i.uv) * i.color;
    if (seen_through(i.world, i.clip.xy) || ceiling_cut(i.world, i.clip.xy)) {
        discard;
    }
    return shade_map(i, c);
}

// a fading mesh: its depth alone first (its nearest surfaces, so each pixel blends once)
@fragment
fn fs_map_depth(i: MapOut) -> @location(0) vec4<f32> {
    if (textureSample(tex, samp, i.uv).a < 0.5) {
        discard;
    }
    return vec4<f32>(0.0);
}

// then its colour, as see-through as its vertex alpha says
@fragment
fn fs_map_fade(i: MapOut) -> @location(0) vec4<f32> {
    let t = textureSample(tex, samp, i.uv);
    if (t.a < 0.5) {
        discard;
    }
    let c = t.rgb * i.color.rgb * (1.0 - place.grid.z);
    return vec4<f32>(fog(focus_dim(c * light(i.normal, i.light_pos, i.world, i.toon), i.world), i.world), i.color.a);
}

// ---------------------------------------------------------------- the world's ground
// Cell tops and cliff faces: each vertex carries its cell's centre in uv (a face, the cell
// above it's), and in its colour's alpha how much rock it is: 0 on the tops, 1 on the
// faces, between on the bevels along the cliffs' tops (the faces' rgb darkens their foot).
// The terrain of every cell is in `cells` (r: terrain, g: level); `palette` has a column
// per terrain: row 0 its colour, row 1 its second colour, row 2 (pattern, priority + 128,
// water: 0 none, 1 inland, 2 oceanic; beach), row 3 its cliffs' colour. Where terrains
// meet, the border is drawn here: each of the four nearest cells votes for its terrain by
// closeness, with noise, so borders come out organic and corners round, whatever was
// painted, and the painter never picks border tiles. Where water meets land, `shore` says
// how far each cell's centre is from the shore (negative on the water), and the water's edge
// runs along it, wavering: the waves and the foam, and the swash up a beach, go by it.

@group(1) @binding(2) var cells: texture_2d<f32>;
@group(1) @binding(3) var palette: texture_2d<f32>;
@group(1) @binding(4) var shore: texture_2d<f32>;
// where inland water meets the sea, how much of the sea each cell's water is
// (`shore::sea_share_texels`: r the share, g the inland water's terrain plus one, b the sea's
// as the shore field's fourth says it; laid out as `shore`)
@group(1) @binding(5) var share: texture_2d<f32>;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    return (noise(p) * 0.5 + noise(p * 2.03 + 17.1) * 0.25 + noise(p * 4.1 + 31.7) * 0.125) / 0.875;
}

// `noise` (x) and its slope (yz: along x, y; `shore::noise_d`)
fn noise_d(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let du = 6.0 * f * (1.0 - f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    let k = a - b - c + d;
    return vec3<f32>(mix(mix(a, b, u.x), mix(c, d, u.x), u.y), du * vec2<f32>(b - a + k * u.y, c - a + k * u.x));
}

// `fbm` (x) and its slope (yz; `shore::fbm_d`)
fn fbm_d(p: vec2<f32>) -> vec3<f32> {
    return (noise_d(p) * 0.5 + noise_d(p * 2.03 + 17.1) * vec3<f32>(0.25, 0.5075, 0.5075) + noise_d(p * 4.1 + 31.7) * vec3<f32>(0.125, 0.5125, 0.5125)) / 0.875;
}

// a cell of the map (its own coordinates; the texture has a ring of the cells around the
// map first, the next maps' where there are some); its level is a signed byte (128 up are
// below 0: -1 is 255, the Abyss -128)
fn cell_at(c: vec2<i32>) -> vec2<i32> {
    let size = vec2<i32>(textureDimensions(cells));
    let t = textureLoad(cells, clamp(c + vec2<i32>(1, 1), vec2<i32>(0, 0), size - vec2<i32>(1, 1)), 0);
    let l = i32(round(t.g * 255.0));
    return vec2<i32>(i32(round(t.r * 255.0)), select(l, l - 256, l >= 128));
}

// is the cell in the editor's focus (the cells texture's blue channel)?
fn focused(c: vec2<i32>) -> bool {
    let size = vec2<i32>(textureDimensions(cells));
    return textureLoad(cells, clamp(c + vec2<i32>(1, 1), vec2<i32>(0, 0), size - vec2<i32>(1, 1)), 0).b > 0.5;
}

fn pal(t: i32, row: i32) -> vec4<f32> {
    return textureLoad(palette, vec2<i32>(t, row), 0);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    return pow(c, vec3<f32>(2.2));
}

// a terrain's colour at p; `inside` is 0 on its border and grows further in
fn terrain_color(t: i32, p: vec2<f32>, inside: f32) -> vec3<f32> {
    let c1 = to_linear(pal(t, 0).rgb);
    let c2 = to_linear(pal(t, 1).rgb);
    let kind = i32(round(pal(t, 2).r * 255.0));
    var c = c1;
    switch kind {
        case 1: { // grass
            c = mix(c1, c2, smoothstep(0.35, 0.8, fbm(p * 0.45)) * 0.75);
            c = c * (0.93 + 0.14 * noise(p * vec2<f32>(13.0, 9.0)));
        }
        case 2: { // meadow: grass with flowers
            c = mix(c1, c1 * 0.86, fbm(p * 0.5));
            let q = p * 3.0;
            let k = floor(q);
            let centre = k + vec2<f32>(0.25 + 0.5 * hash2(k + 3.1), 0.25 + 0.5 * hash2(k + 7.7));
            if (hash2(k) > 0.7 && distance(q, centre) < 0.14) {
                c = c2;
            }
        }
        case 3: { // under tall grass
            c = mix(c1, c2, noise(p * 6.0)) * 0.8;
        }
        case 4: { // dirt, with pebbles
            c = mix(c1, c2, smoothstep(0.3, 0.8, fbm(p * 0.9)));
            let q = p * 5.0;
            if (hash2(floor(q)) > 0.86 && distance(fract(q), vec2<f32>(0.5, 0.5)) < 0.2) {
                c = c2 * 0.82;
            }
        }
        case 5: { // sand
            c = mix(c1, c2, fbm(p * 1.3) * 0.6);
            c = c * (0.95 + 0.08 * hash2(floor(p * 24.0)));
            c = c * (0.97 + 0.03 * sin(p.x * 3.0 + fbm(p) * 4.0));
        }
        case 6: { // stones: cobbles
            let q = p * 1.7;
            let base = floor(q);
            var d1 = 9.0;
            var d2 = 9.0;
            var id = vec2<f32>(0.0, 0.0);
            for (var j = -1; j <= 1; j = j + 1) {
                for (var i = -1; i <= 1; i = i + 1) {
                    let k = base + vec2<f32>(f32(i), f32(j));
                    let o = k + vec2<f32>(hash2(k), hash2(k + 5.3)) * 0.8 + 0.1;
                    let d = distance(q, o);
                    if (d < d1) {
                        d2 = d1;
                        d1 = d;
                        id = k;
                    } else if (d < d2) {
                        d2 = d;
                    }
                }
            }
            let stone = c1 * (0.82 + 0.25 * hash2(id + 9.1));
            c = mix(c2 * 0.75, stone, smoothstep(0.03, 0.09, d2 - d1));
        }
        case 7: { // rock
            c = mix(c1, c2, fbm(p * 0.8));
            c = c * mix(0.72, 1.0, smoothstep(0.0, 0.05, abs(noise(p * 2.5) - 0.5)));
        }
        default: {}
    }
    return c;
}

// ---------------------------------------------------------------- a look of a terrain's own

// a terrain at a point as drawn (`terrain_shade`): its colour, what glows of it, how much
// higher it stands, how glossy it is
struct Shade {
    col: vec3<f32>,
    glow: vec3<f32>,
    height: f32,
    shine: f32,
};

// a size from the palette (`world::mesh::size_byte`): cells, 1/64 to 32
fn size_of(v: f32) -> f32 {
    return exp2(v * 11.0 - 6.0);
}

// the way an angle from the palette points (a turn from 0 to 1, clockwise from east seen from
// above: x east, z south)
fn way_of(turn: f32) -> vec2<f32> {
    return vec2<f32>(cos(turn * TAU), sin(turn * TAU));
}

// a point as seen along that way: how far along it, and across it
fn along(p: vec2<f32>, turn: f32) -> vec2<f32> {
    let w = way_of(turn);
    return vec2<f32>(dot(p, w), dot(p, vec2<f32>(-w.y, w.x)));
}

// how bright a glow is just now, pulsing `speed` times a second from its own `phase` (0:
// steady)
fn pulsing(speed: f32, phase: f32) -> f32 {
    if (speed <= 0.0) {
        return 1.0;
    }
    return 0.65 + 0.35 * sin(g.world.w * speed * TAU + phase);
}

// the nearest two points of a Voronoi pattern (one a cell, as far off its middle as `jitter`
// says) to q: how far each is, and the nearest's cell
struct Near {
    d1: f32,
    d2: f32,
    id: vec2<f32>,
};

fn near_points(q: vec2<f32>, jitter: f32) -> Near {
    let base = floor(q);
    var c: Near;
    c.d1 = 9.0;
    c.d2 = 9.0;
    for (var j = -1; j <= 1; j = j + 1) {
        for (var i = -1; i <= 1; i = i + 1) {
            let k = base + vec2<f32>(f32(i), f32(j));
            let o = k + 0.5 + (vec2<f32>(hash2(k + 1.7), hash2(k + 8.3)) - 0.5) * jitter;
            let d = distance(q, o);
            if (d < c.d1) {
                c.d2 = c.d1;
                c.d1 = d;
                c.id = k;
            } else if (d < c.d2) {
                c.d2 = d;
            }
        }
    }
    return c;
}

// a layer's mark at a point of its own (`q`: the point over its size): how much of the layer
// is there (0 to 1), how high it stands there, and a little of its own (0 to 1: one stone's,
// one dot's) to vary its colour and its pulse. Its shapes as `content::LAYER_SHAPES` names
// them, from 1.
struct Mark {
    m: f32,
    h: f32,
    own: f32,
};

fn layer_mark(shape: i32, q: vec2<f32>, amount: f32, softness: f32, turn: f32) -> Mark {
    var k: Mark;
    let s = max(softness, 0.02);
    switch shape {
        case 1: { // patches
            k.m = smoothstep(1.0 - amount - s * 0.5, 1.0 - amount + s * 0.5, fbm(q));
            k.h = k.m;
            k.own = noise(q * 3.1);
        }
        case 2: { // stones: cells with gaps between them, covering as much as `amount` says
            let c = near_points(q, 0.8);
            let gap = (1.0 - amount) * 0.35;
            k.m = smoothstep(gap, gap + 0.02 + s * 0.15, c.d2 - c.d1);
            k.h = k.m * smoothstep(0.0, 0.3, c.d2 - c.d1);
            k.own = hash2(c.id + 4.7);
        }
        case 3: { // cracks: a net of thin lines, wavering
            let w = q + vec2<f32>(noise(q * 1.3), noise(q * 1.3 + 7.7)) * 0.6;
            let c = near_points(w, 0.9);
            let width = 0.02 + amount * 0.2;
            k.m = 1.0 - smoothstep(width, width + 0.02 + s * 0.2, c.d2 - c.d1);
            k.h = k.m;
            k.own = hash2(c.id);
        }
        case 4: { // dots: round, scattered, as many as `amount` says
            let c = near_points(q, 0.7);
            let on = step(hash2(c.id + 2.3), amount);
            let r = 0.22 + 0.16 * hash2(c.id + 5.9);
            k.m = on * (1.0 - smoothstep(r - s * 0.2, r + 0.02, c.d1));
            k.h = k.m * clamp(1.0 - c.d1 / r, 0.0, 1.0);
            k.own = hash2(c.id + 9.1);
        }
        case 5: { // streaks: long marks along its way
            let a = along(q, turn);
            k.m = smoothstep(1.0 - amount - s * 0.5, 1.0 - amount + s * 0.5, fbm(vec2<f32>(a.x * 0.25, a.y * 2.0)));
            k.h = k.m;
            k.own = noise(a * 2.0);
        }
        case 6: { // veins: thin wavering lines, where its noise crosses its middle
            let ridge = 1.0 - abs(fbm(q) * 2.0 - 1.0);
            let line = 0.98 - amount * 0.16;
            k.m = smoothstep(line - s * 0.2, line + 0.01, ridge);
            k.h = k.m;
            k.own = noise(q * 2.3);
        }
        case 7: { // ripples: waves across its way, wavering
            let a = along(q, turn);
            let wave = sin((a.x + fbm(q * 0.5) * 1.5) * TAU);
            let at = 1.0 - 2.0 * amount;
            k.m = smoothstep(at - s, at + s, wave);
            k.h = wave * 0.5 + 0.5;
            k.own = 0.5;
        }
        default: {}
    }
    return k;
}

// a terrain's look of its own at p (the world's grid), as its palette says
// (`world::mesh::look_rows`): its two colours in blotches, drifting along its way, grainy,
// maybe glowing; then each layer over it, its colour varied a little thing to thing, its glow
// pulsing thing by thing, its relief raising or sinking it
fn own_look(t: i32, p: vec2<f32>) -> Shade {
    var o: Shade;
    let base = pal(t, 4);
    let feel = pal(t, 5);
    let more = pal(t, 6);
    let q = (p - way_of(more.x) * feel.w * 2.0 * g.world.w) / size_of(base.x);
    let s = mix(0.35, 0.02, base.y);
    var col = mix(to_linear(pal(t, 0).rgb), to_linear(pal(t, 1).rgb), smoothstep(0.5 - s, 0.5 + s, fbm(q) + base.z - 0.5));
    col = col * (1.0 + (hash2(floor(p * 24.0)) - 0.5) * base.w * 0.6);
    o.glow = col * feel.y * 4.0 * pulsing(feel.z * 2.0, 0.0);
    o.shine = feel.x;
    let layers = i32(round(more.y * 255.0));
    for (var k = 0; k < 4; k = k + 1) {
        if (k >= layers) {
            break;
        }
        let a = pal(t, 7 + 3 * k);
        let b = pal(t, 8 + 3 * k);
        let c = pal(t, 9 + 3 * k);
        let lq = (p - way_of(c.w) * c.y * 2.0 * g.world.w) / size_of(b.y) + f32(k) * 17.31;
        let mk = layer_mark(i32(round(b.x * 255.0)), lq, b.z, b.w, c.w);
        let lc = to_linear(a.rgb) * (0.85 + 0.3 * mk.own);
        col = mix(col, lc, mk.m);
        o.glow = o.glow * (1.0 - mk.m) + lc * a.w * 4.0 * mk.m * pulsing(c.x * 2.0, mk.own * TAU);
        o.height = o.height + mk.h * (c.z * 2.0 - 1.0);
    }
    o.col = col;
    return o;
}

// a terrain at p as drawn: the engine's patterns their colour (`terrain_color`), a look of its
// own (pattern 9) with what glows of it, its relief and its shine
fn terrain_shade(t: i32, p: vec2<f32>, inside: f32) -> Shade {
    if (i32(round(pal(t, 2).r * 255.0)) == 9) {
        return own_look(t, p);
    }
    var o: Shade;
    o.col = terrain_color(t, p, inside);
    return o;
}

// a normal tilted by a height's slope across the picture (`dh`: its change a pixel right and
// a pixel down; `wx`, `wy` the world's), the surface's own way round (Mikkelsen's surface
// gradient)
fn bumped(n: vec3<f32>, wx: vec3<f32>, wy: vec3<f32>, dh: vec2<f32>) -> vec3<f32> {
    let r1 = cross(wy, n);
    let r2 = cross(n, wx);
    let det = dot(wx, r1);
    let grad = sign(det) * (dh.x * r1 + dh.y * r2);
    return normalize(abs(det) * n - grad);
}

// ---------------------------------------------------------------- water

// a terrain's water: 0 none, 1 inland, 2 oceanic; a beach (the water washes onto it)
fn water_kind(t: i32) -> i32 {
    return i32(round(pal(t, 2).b * 255.0));
}

fn is_beach(t: i32) -> bool {
    return pal(t, 2).a > 0.5;
}

// ---------------------------------------------------------------- under the sea

// The water has a surface of its own (`world::mesh::Grown::water`, drawn by `fs_water`): the
// sea's at level 0 over every cell below it (the Abyss too), a body of water cells' at its
// lowest edge's level (`world::water`). Its floor is seen through it, all of it to FLOOR_FULL
// levels down, fading to none at FLOOR_GONE (`shore::FLOOR_FULL`, `FLOOR_GONE`,
// `floor_visibility`), and the water drinks its light on the way, channel by channel, red
// first (`absorb`: ABSORB of each a level the view crosses), so a floor goes teal, then dark,
// then is the water's own colour. That colour is darker and bluer the deeper it is
// (`depth_shade`: toward DEEP_TINT of itself, each channel, all of it at DEEP_FULL levels down).
// A water cell right at its surface has its floor a hair under it, but it's seen as if
// SURFACE_DEPTH levels down, deeper toward a deeper cell beside it (`surface_depth`). Which
// water it is: a water cell's own terrain, else the shore field's fourth
// (`shore::sea_terrain`), -1 when the map has no water to take it from (then the sea's colours
// are SEA_DEEP and SEA_SHALLOW, oceanic: sRGB #1f5f9e and #7fd0c8).
const FLOOR_FULL: f32 = 3.0;
const FLOOR_GONE: f32 = 7.0;
const ABSORB: vec3<f32> = vec3<f32>(0.42, 0.2, 0.05);
const DEEP_FULL: f32 = 8.0;
const DEEP_TINT: vec3<f32> = vec3<f32>(0.35, 0.45, 0.7);
const SURFACE_DEPTH: f32 = 1.0;
const SEA_DEEP: vec3<f32> = vec3<f32>(0.0098, 0.114, 0.349);
const SEA_SHALLOW: vec3<f32> = vec3<f32>(0.216, 0.639, 0.586);
// the floor of a water cell under its surface, seen through it: sandy silt (sRGB #a89a78),
// mottled; its faces are its terrain's cliff colour, as a dry cell's are
const SEABED: vec3<f32> = vec3<f32>(0.659, 0.604, 0.471);
// The Abyss (`content::ABYSS`): no floor at all. What's drawn there (the faces going down into
// it and the top closing it far down, `mesh::hole_foot`) is all water, going to ABYSS_DARK of
// the water's deep colour by where it is on the map alone, so it looks the same from any way,
// with its waves and foam still on it. Its dark, and the floor's going, run across its edge
// with the four nearest cells (`Shore.abyss`): no line where it meets a floor.
const ABYSS_LEVEL: i32 = -128;
const ABYSS_DARK: f32 = 0.22;
// with the water thinned for an editor (`water_gone`), the Abyss drawn as a void in its place:
// this of the deep sea's colour, unlit (darker than ABYSS_DARK: no water over it to dim it more)
const ABYSS_VOID: f32 = 0.1;

// the bed under the water at `pg` (the world's grid), linear: SEABED, mottled
fn seabed(pg: vec2<f32>) -> vec3<f32> {
    return to_linear(SEABED) * (0.85 + 0.3 * fbm(pg * 0.5));
}

fn floor_seen(depth: f32) -> f32 {
    return 1.0 - smoothstep(FLOOR_FULL, FLOOR_GONE, depth);
}

// how much darker the water is `depth` levels over its floor (`shore::depth_shade`)
fn depth_shade(depth: f32) -> f32 {
    return smoothstep(0.0, DEEP_FULL, depth);
}

// The water's own colour darkens by depth in soft painted bands, not a smooth run: a depth
// counts as its band's top (the bands step at DEPTH_BANDS levels, each step BAND_SOFT levels
// wide, `wobble` moving them, `shore_wobble`, so they follow the shore as washes of ink do),
// BANDED of it, the rest the depth itself (`shore::painted_depth`; the wobble's short waver
// alone, 0.24 either way, not the shore's slower meander: the first band stays off the surface). Only the water's colour:
// the floor under it still fades by the true depth (`absorb`).
const DEPTH_BANDS: vec4<f32> = vec4<f32>(0.8, 2.2, 4.5, 7.0);
const BAND_SOFT: f32 = 0.35;
const BANDED: f32 = 0.7;

fn painted_depth(depth: f32, wobble: f32) -> f32 {
    let x = depth + clamp(wobble, -0.24, 0.24) * 1.5;
    let e = DEPTH_BANDS;
    let h = BAND_SOFT * 0.5;
    let banded = smoothstep(e.x - h, e.x + h, x) * e.x + smoothstep(e.y - h, e.y + h, x) * (e.y - e.x) + smoothstep(e.z - h, e.z + h, x) * (e.z - e.y) + smoothstep(e.w - h, e.w + h, x) * (e.w - e.z);
    return mix(depth, banded, BANDED);
}

// how much of the floor's light, each channel, comes up through the water to the eye: the
// floor `depth` levels under the surface, the view going `down` (its ray's -y): Beer-Lambert
// over the length of water crossed (at most twice the depth: a grazing view doesn't drown the
// floor at once), and none of it from FLOOR_GONE down (`shore::absorb`)
fn absorb(depth: f32, down: f32) -> vec3<f32> {
    let path = depth / max(down, 0.5);
    return exp(-ABSORB * path) * floor_seen(depth);
}

// how deep the floor of a water cell right at its surface is taken to be, `under` the
// smoothed depth there (`depth_under`): SURFACE_DEPTH at least, and twice `under`, so at its
// edge with a cell D levels deeper (where `under` is D / 2) it's D, as that cell's floor is
// (`shore::surface_depth`)
fn surface_depth(under: f32) -> f32 {
    return max(SURFACE_DEPTH, 2.0 * under);
}

// The sun's light through the waves, gathered into a moving web of bright lines on what's under
// the water (caustics): CAUSTIC_LIGHT more of the floor's own light at its brightest (warm pale,
// CAUSTIC_TINT), a web of CAUSTIC_CELL cells and one twice as wide at half of it drifting the
// other way, all of it a level down and less deeper, none from FLOOR_GONE (`caustic_fade`). The
// sun's alone: none in its shadow, none by the moon (`daylight`). (`shore::caustic_fade`,
// `shore::daylight`.)
const CAUSTIC_LIGHT: f32 = 0.35;
const CAUSTIC_CELL: f32 = 0.9;
const CAUSTIC_TINT: vec3<f32> = vec3<f32>(0.807, 1.0, 0.871);

// how much of the caustics reach a floor `depth` levels down: all of them to a level, about
// half at three, none from FLOOR_GONE (`shore::caustic_fade`)
fn caustic_fade(depth: f32) -> f32 {
    let k = 1.0 - smoothstep(1.0, FLOOR_GONE, depth);
    return k * k;
}

// how much the light from the sky is the sun's (warm: its red at least half its blue), not the
// moon's (blue): 1 by day, 0 by night (`shore::daylight`)
fn daylight() -> f32 {
    let s = g.sun_color.rgb;
    return smoothstep(0.6, 1.0, s.r / max(s.b, 0.0001));
}

// a web of caustic lines on `q` (cells of 1), its points circling at `t` (turns): how near the
// edge between the two nearest cells (1 on it)
fn caustic_web(q: vec2<f32>, t: f32) -> f32 {
    // (wavering, as light through waves is)
    let r = q + (vec2<f32>(noise(q * 0.6 + vec2<f32>(t, 0.0)), noise(q * 0.6 + vec2<f32>(4.7, -t))) - 0.5) * 0.5;
    let b = floor(r);
    let f = r - b;
    var f1 = 9.0;
    var f2 = 9.0;
    for (var j = -1; j <= 1; j = j + 1) {
        for (var i = -1; i <= 1; i = i + 1) {
            let o = vec2<f32>(f32(i), f32(j));
            let h = vec2<f32>(hash2(b + o), hash2(b + o + vec2<f32>(17.3, 5.1)));
            let d = length(o + 0.5 + 0.38 * sin(TAU * (h + t)) - f);
            if (d < f1) {
                f2 = f1;
                f1 = d;
            } else if (d < f2) {
                f2 = d;
            }
        }
    }
    return 1.0 - smoothstep(0.0, 0.14, f2 - f1);
}

// the caustics at `pg` (the world's grid) on a floor `depth` levels down, in sunlight (`sun`:
// its shadow's share, `lit_by_sun`): how much more of its own light the floor gets, each channel
fn caustics(pg: vec2<f32>, depth: f32, sun: f32) -> vec3<f32> {
    let k = CAUSTIC_LIGHT * caustic_fade(depth) * sun * daylight();
    if (k <= 0.0) {
        return vec3<f32>(0.0);
    }
    let time = g.world.w;
    let a = caustic_web(pg / CAUSTIC_CELL + vec2<f32>(0.22, 0.1) * time, time * 0.3);
    let b = caustic_web(pg / (CAUSTIC_CELL * 1.9) - vec2<f32>(0.14, 0.06) * time + 7.7, time * 0.3 + 0.5);
    return CAUSTIC_TINT * (k * min(a + 0.5 * b, 1.2));
}

// The light through the sea's waves summed (`waves:2`; `shore::caustic_det`, ...): a floor D
// cells down gets the light of the surface's points mapped onto it, x + D M (its slope) (the
// light leaning in toward the crests: M, `caustic_lean`, a quarter of the slope with the sun
// straight up, more along its way when it's lower), so it gathers where that map's
// determinant falls to nothing: thin lines (CAUSTIC_W wide, wider the deeper) and a glow
// under the crests where it narrows, CAUSTIC_LINES of the light, the web bent with the slope
// the rest; flatter as the wind roughens the water (CAUSTIC_ROUGH less at its strongest).
// WATER_ETA: 1 over the water's index of refraction (1.333)
const WATER_ETA: f32 = 0.75019;
const CAUSTIC_W: f32 = 0.2;
const CAUSTIC_LINES: f32 = 0.6;
const CAUSTIC_ROUGH: f32 = 0.5;

// how far the sun's light through the water leans (cells along the floor, a cell down) for
// the surface's slope, as a 2 x 2 (xx, xz, zx, zz): Snell's law at a flat surface, its change
// with the normal, `s` towards the sun (`shore::caustic_lean`)
fn caustic_lean(s: vec3<f32>) -> vec4<f32> {
    let c = max(s.y, 0.05);
    let ct = sqrt(1.0 - WATER_ETA * WATER_ETA * (1.0 - c * c));
    let a = (WATER_ETA * c - ct) / -ct;
    let q = WATER_ETA * (WATER_ETA - WATER_ETA * WATER_ETA * c / ct) / (ct * ct);
    return vec4<f32>(a + q * s.x * s.x, q * s.x * s.z, q * s.z * s.x, a + q * s.z * s.z);
}

// the determinant of the map of the surface onto a floor `dc` cells down (its slope leaning the
// light by `m`, `caustic_lean`) for the waves `w` (`shore::caustic_det`)
fn caustic_det(w: Waves, m: vec4<f32>, dc: f32) -> f32 {
    let jxx = 1.0 + dc * (m.x * w.hxx + m.y * w.hxz);
    let jxz = dc * (m.x * w.hxz + m.y * w.hzz);
    let jzx = dc * (m.z * w.hxx + m.w * w.hxz);
    let jzz = 1.0 + dc * (m.z * w.hxz + m.w * w.hzz);
    return jxx * jzz - jxz * jzx;
}

// the light the map's determinant `det` gathers on a floor `dc` cells down: a line where it's
// nothing, a glow where it narrows (`shore::caustic_light`)
fn caustic_light(det: f32, dc: f32) -> f32 {
    let lines = 1.0 - smoothstep(0.0, CAUSTIC_W * (1.0 + 0.15 * dc), abs(det));
    let glow = smoothstep(1.0, 0.5, det);
    return lines + 0.6 * glow;
}

// the caustics where the view meets the floor (`at`, the map's x, z), `depth` levels down, in
// sunlight `sun` (`lit_by_sun`): the light came in up the sun's refracted way from there, and
// on the sea it's the waves' there that gather it
fn caustics_at(at: vec2<f32>, depth: f32, sun: f32) -> vec3<f32> {
    let k = CAUSTIC_LIGHT * caustic_fade(depth) * sun * daylight() * (1.0 - CAUSTIC_ROUGH * g.wind.z);
    if (k <= 0.0) {
        return vec3<f32>(0.0);
    }
    let time = g.world.w;
    let dc = depth * g.world.z;
    let s = g.sun_dir.xyz;
    let cs = max(s.y, 0.05);
    let ct = sqrt(1.0 - WATER_ETA * WATER_ETA * (1.0 - cs * cs));
    let e = at + WATER_ETA * s.xz * dc / ct;
    let m = caustic_lean(s);
    let pg = e + place.grid.xy;
    let c = vec2<i32>(floor(e));
    var slope = vec2<f32>(0.0, 0.0);
    var focus = -1.0;
    if (water_kind_of(water_over(c, cell_at(c))) == 2) {
        let sh = shore_at(e);
        let d = min(sh.d + shore_wobble(pg), 0.0);
        let land = select(g.wind.xy, sh.land, dot(sh.land, sh.land) > 0.5);
        let w = waves(pg, shore_phase(pg, d), max(-d, 0.0), land, swell(land) * gust_swell(gust_at(pg)), time);
        slope = vec2<f32>(m.x * w.grad.x + m.y * w.grad.y, m.z * w.grad.x + m.w * w.grad.y);
        focus = caustic_light(caustic_det(w, m, dc), dc);
    }
    // the web, bent with the slope and sharper (the nearer of its two, not both added)
    let q = pg + dc * slope;
    let a = caustic_web(q / CAUSTIC_CELL + vec2<f32>(0.22, 0.1) * time, time * 0.3);
    let b = caustic_web(q / (CAUSTIC_CELL * 1.9) - vec2<f32>(0.14, 0.06) * time + 7.7, time * 0.3 + 0.5);
    var light = min(a, b);
    if (focus >= 0.0) {
        light = mix(light, focus, CAUSTIC_LINES);
    }
    return CAUSTIC_TINT * (k * min(light, 1.2));
}

// a water's colours, linear: row 0 the deep one, 1 the shallows' (the sea's own when `t` is
// -1)
fn water_color(t: i32, row: i32) -> vec3<f32> {
    if (t < 0) {
        return select(SEA_SHALLOW, SEA_DEEP, row == 0);
    }
    return to_linear(pal(t, row).rgb);
}

// a water's kind (the sea's, oceanic, when `t` is -1)
fn water_kind_of(t: i32) -> i32 {
    return select(water_kind(t), 2, t < 0);
}

// which water the shore field's fourth says (`shore::shore_texels`: its terrain plus one, on
// the Abyss that plus one, negated), -1 none
fn shore_water(a: f32) -> i32 {
    return i32(round(select(a, -a - 1.0, a < 0.0))) - 1;
}

// the water over the cell `c` (`cc` its `cell_at`) under level 0: its own terrain when that is
// water, else the sea's (-1: the map has none to say)
fn water_over(c: vec2<i32>, cc: vec2<i32>) -> i32 {
    if (water_kind(cc.x) > 0) {
        return cc.x;
    }
    let size = vec2<i32>(textureDimensions(shore)) - vec2<i32>(1, 1);
    return shore_water(textureLoad(shore, clamp(c + vec2<i32>(1, 1), vec2<i32>(0, 0), size), 0).a);
}

// the shore at a point of the map (its own cells): how far it is (cells; negative out on
// the water) and which way the land is (none where there's no telling), from the field at
// the four nearest cells' centres (r the distance, gb the way, smoothed: it turns gently),
// and how much of them is the Abyss (a below 0; a quarter at least anywhere on it, a half
// halfway along its edge with one cell, all of it inside)
struct Shore {
    d: f32,
    land: vec2<f32>,
    abyss: f32,
};

fn shore_at(p: vec2<f32>) -> Shore {
    let size = vec2<i32>(textureDimensions(shore)) - vec2<i32>(1, 1);
    // the field has the ring of cells round the map first: a cell's centre is a texel's
    let q = p + 0.5;
    let b = vec2<i32>(floor(q));
    let f = q - floor(q);
    let v00 = textureLoad(shore, clamp(b, vec2<i32>(0, 0), size), 0);
    let v10 = textureLoad(shore, clamp(b + vec2<i32>(1, 0), vec2<i32>(0, 0), size), 0);
    let v01 = textureLoad(shore, clamp(b + vec2<i32>(0, 1), vec2<i32>(0, 0), size), 0);
    let v11 = textureLoad(shore, clamp(b + vec2<i32>(1, 1), vec2<i32>(0, 0), size), 0);
    let v = mix(mix(v00, v10, f.x), mix(v01, v11, f.x), f.y);
    var s: Shore;
    s.d = v.r;
    s.land = select(vec2<f32>(0.0, 0.0), v.gb / max(length(v.gb), 0.0001), length(v.gb) > 0.05);
    let ab = select(vec4<f32>(0.0), vec4<f32>(1.0), vec4<f32>(v00.a, v10.a, v01.a, v11.a) < vec4<f32>(-0.5));
    s.abyss = mix(mix(ab.x, ab.y, f.x), mix(ab.z, ab.w, f.x), f.y);
    return s;
}

// where inland water meets the sea at a point of the map (its own cells): how much of the sea
// its water is (0 inland, 1 the sea's, between them across the band where the two meet,
// `shore::SHARE_BAND`, 2 cells either way; read by `water()` and, its sea half only, by the
// vertex swell, `mouth_swell`), from the four nearest cells' centres as `shore_at` reads them, so it
// has no cell's edge; and the two waters it blends, the inland one's terrain and the sea's
// (`water_color`'s), from whichever of the four says. Only the band's texels say the sea's (b
// over 0: in a band there is always a water to say, `shore::sea_share_texels`), so -1 there
// means none of the four is in a band: a share between 0 and 1 is then only the bilinear read
// across a bank (a lake a level up, or past land, beside the sea), nothing to blend (`in_mouth`)
struct Mouth {
    s: f32,
    inland: i32,
    sea: i32,
};

fn mouth_at(p: vec2<f32>) -> Mouth {
    let size = vec2<i32>(textureDimensions(share)) - vec2<i32>(1, 1);
    let q = p + 0.5;
    let b = vec2<i32>(floor(q));
    let f = q - floor(q);
    let v00 = textureLoad(share, clamp(b, vec2<i32>(0, 0), size), 0);
    let v10 = textureLoad(share, clamp(b + vec2<i32>(1, 0), vec2<i32>(0, 0), size), 0);
    let v01 = textureLoad(share, clamp(b + vec2<i32>(0, 1), vec2<i32>(0, 0), size), 0);
    let v11 = textureLoad(share, clamp(b + vec2<i32>(1, 1), vec2<i32>(0, 0), size), 0);
    var m: Mouth;
    m.s = mix(mix(v00.r, v10.r, f.x), mix(v01.r, v11.r, f.x), f.y);
    m.inland = i32(round(max(max(v00.g, v10.g), max(v01.g, v11.g)))) - 1;
    m.sea = i32(round(max(max(v00.b, v10.b), max(v01.b, v11.b)))) - 1;
    return m;
}

// whether a point is where inland water meets the sea, its two waters blended (`mouth_at`)
fn in_mouth(m: Mouth) -> bool {
    return m.s > 0.0 && m.s < 1.0 && m.inland >= 0 && m.sea >= 0;
}

// how much of the sea's swell moves the water's surface where inland water meets the sea
// (`vertex_wave`; `shore::mouth_swell`): none on the line between them (a share of a half),
// all of it `shore::SHARE_BAND` out into the sea, so the swell fades out across the band instead of
// stopping at the inland water's edge; all of it off a mouth (a bank's bilinear read too)
fn mouth_swell(m: Mouth) -> f32 {
    return select(1.0, clamp((m.s - 0.5) * 2.0, 0.0, 1.0), in_mouth(m));
}

// a water's painted colour, before its grain and what's under it: deep out there, lighter in
// the shallows (`shoal` levels), in soft painted bands, the sea's darker the deeper it is
// (`depth` levels)
fn water_paint(kind: i32, c1: vec3<f32>, c2: vec3<f32>, shoal: f32, depth: f32) -> vec3<f32> {
    var col = mix(c2 * 0.9, c1, washes(smoothstep(0.0, select(2.2, 4.5, kind == 2), shoal)));
    if (kind == 2) {
        col = mix(col, c1 * 0.9, smoothstep(5.0, 16.0, depth));
    }
    return col;
}

// how far off the field's own line the water's edge runs, wavering, so coasts come out
// organic (within half a cell: the four nearest cells always hold both); and, `waves:3`, a
// slower meander, MEANDER either way some 1 / MEANDER_CELL cells long, so a straight coast
// doesn't draw a straight line (within 0.44 together; `shore::shore_wobble`)
const MEANDER: f32 = 0.2;
const MEANDER_CELL: f32 = 0.3;

fn shore_wobble(pg: vec2<f32>) -> f32 {
    let w = (noise(pg * 1.7) - 0.5) * 0.36 + (noise(pg * 4.3 + 9.1) - 0.5) * 0.12;
    if (g.wind_c.w < 2.5) {
        return w;
    }
    return w + (noise(pg * MEANDER_CELL + 3.7) * 2.0 - 1.0) * MEANDER;
}

// how far up a beach the swash runs here along it, of its reach: further in its bays, less
// on its horns (beach cusps, CUSP either way, some 1 / CUSP_CELL cells apart; `waves:3`;
// `shore::cusps`)
const CUSP: f32 = 0.25;
const CUSP_CELL: f32 = 0.25;
// and out on the water (`waves:3`): the shallows' painted bands SHOAL_WANDER cells wider or
// narrower, some 1 / SHOAL_CELL cells long, and the sea's foam along its edge EDGE_FOAM wider
// or narrower, some 1 / EDGE_FOAM_CELL cells long (`shore::SHOAL_WANDER`, ...)
const SHOAL_WANDER: f32 = 1.0;
const SHOAL_CELL: f32 = 0.1;
const EDGE_FOAM: f32 = 0.5;
const EDGE_FOAM_CELL: f32 = 0.2;

fn edge_foam(pg: vec2<f32>) -> f32 {
    if (g.wind_c.w < 2.5) {
        return 1.0;
    }
    return 1.0 + (noise(pg * EDGE_FOAM_CELL + 8.3) * 2.0 - 1.0) * EDGE_FOAM;
}

fn cusps(pg: vec2<f32>) -> f32 {
    if (g.wind_c.w < 2.5) {
        return 1.0;
    }
    return 1.0 + (noise(pg * CUSP_CELL + 2.9) * 2.0 - 1.0) * CUSP;
}

// a point of the ground as drawn: its colour, the way it faces (the water's waves tilt it),
// how much the sun glints on it, what glows of it (a look of a terrain's own: lit by
// nothing), how much higher it stands (its layers' relief, for the light), and whether it's
// the water (1: `water`'s, see-through over a floor) or not (0: land, a swash)
struct Ground {
    col: vec3<f32>,
    n: vec3<f32>,
    shine: f32,
    glow: vec3<f32>,
    height: f32,
    wet: f32,
};

const TAU: f32 = 6.2831853;
const FOAM: vec3<f32> = vec3<f32>(0.88, 0.94, 0.97);

// The water painted: its foam flat cream-white (sRGB #f4fbf6), cut sharp; its ripples strokes
// STROKES to a cell across the way they go, of its shallows' colour STROKE_LIGHT times over,
// a dab of white DAB strong along their middles (and on the sea's crests)
const PAINT_FOAM: vec3<f32> = vec3<f32>(0.907, 0.966, 0.924);
const STROKES: f32 = 1.25;
const STROKE_LIGHT: f32 = 1.15;
const DAB: f32 = 0.12;
// how much of the water's own colour lies over its floor where all of it shows: its
// turquoise over the sand
const VEIL: f32 = 0.22;

// `t` (0 to 1, smooth) in three soft washes, as a painter lays them: mostly the bands, a
// little of the smooth run under them, so nothing steps hard
fn washes(t: f32) -> f32 {
    let bands = (smoothstep(0.24, 0.36, t) + smoothstep(0.56, 0.68, t) + smoothstep(0.88, 1.0, t)) / 3.0;
    return mix(t, bands, BANDED);
}

// The sea's waves' wavenumber (cycles a cell): SEA_K_OPEN out at sea, growing smoothly to
// SEA_K_SHORE at the shore from SEA_SHOAL cells out (shorter as they shoal; `shore::sea_k`)
const SEA_K_OPEN: f32 = 0.45;
const SEA_K_SHORE: f32 = 1.25;
const SEA_SHOAL: f32 = 9.0;

// the sea's phase `d` from its edge (cells, negative out on it): the wavenumber summed over
// the way in (its integral, so the crests never stretch where it changes: d times the
// wavenumber there had its slope fall to nothing some 6 cells out), on past the edge at
// the shore's; growing to the shore as d does. Out at sea (SEA_SHOAL out and further) the
// open sea's as it always was, d times SEA_K_OPEN: nearer, the cycles the shoaling adds
// (`more`, the smoothstep's integral t^3 (1 - t/2) in it; `shore::sea_phase`)
fn sea_phase(d: f32) -> f32 {
    let depth = max(-d, 0.0);
    let t = min(depth / SEA_SHOAL, 1.0);
    let more = SEA_SHOAL * (t - t * t * t * (1.0 - 0.5 * t) - 0.5);
    return max(d, 0.0) * SEA_K_SHORE - SEA_K_OPEN * depth - (SEA_K_SHORE - SEA_K_OPEN) * more;
}

// the sea's wavenumber `depth` cells out from its edge (`shore::sea_k`)
fn sea_k(depth: f32) -> f32 {
    return mix(SEA_K_OPEN, SEA_K_SHORE, smoothstep(SEA_SHOAL, 0.0, depth));
}

// The sea's waves summed (`waves`; `shore::Waves`): its height (cells), the height's slope
// (its normal), the horizontal displacement's derivatives a Gerstner sum would have (the
// surface's map is I - (dxx, dxz; dxz, dzz): where it folds, the foam's signal) and the
// height's second derivatives (where light gathers under the crests, the caustics'), and how
// high the waves together could be (`amp`) and the shore's wave alone (`main`). Each a wave A sin(k.p + phase), as in Tessendorf's
// sum of them (its displacement CHOP k/|k| A cos, along the way it goes)
struct Waves {
    h: f32,
    grad: vec2<f32>,
    dxx: f32,
    dxz: f32,
    dzz: f32,
    hxx: f32,
    hxz: f32,
    hzz: f32,
    amp: f32,
    main: f32,
};

// How steep the shore's wave is (its height times its wavenumber, radians: the old painted
// slope was 0.22 of the swell), each of the wind's two swells, and how far a wave's
// displacement goes along its way for its height (`shore::SHORE_STEEP`, ...)
const SHORE_STEEP: f32 = 0.14;
const SWELL_STEEP: f32 = 0.03;
const CHOP: f32 = 1.0;
// the wind's swells: x cycles a cell, y turned from the wind's way (radians), z cycles a second
const SWELL_A: vec3<f32> = vec3<f32>(0.55, 0.0, 0.42);
const SWELL_B: vec3<f32> = vec3<f32>(0.8, 0.6, 0.51);

// one wave more in the sum: its wavevector `k` (radians a cell), height `a`, phase here `th`
fn wave_add(w: ptr<function, Waves>, k: vec2<f32>, a: f32, th: f32) {
    let s = sin(th);
    let c = cos(th);
    let kl = max(length(k), 0.0001);
    let u = k / kl;
    let q = CHOP * kl * a * s;
    (*w).h = (*w).h + a * s;
    (*w).grad = (*w).grad + k * (a * c);
    (*w).dxx = (*w).dxx + q * u.x * u.x;
    (*w).dxz = (*w).dxz + q * u.x * u.y;
    (*w).dzz = (*w).dzz + q * u.y * u.y;
    (*w).hxx = (*w).hxx - a * s * k.x * k.x;
    (*w).hxz = (*w).hxz - a * s * k.x * k.y;
    (*w).hzz = (*w).hzz - a * s * k.y * k.y;
    (*w).amp = (*w).amp + a;
}

// a swell's wavevector (radians a cell): `sw` turned from the wind's way `way`
fn swell_k(way: vec2<f32>, sw: vec3<f32>) -> vec2<f32> {
    let c = cos(sw.y);
    let s = sin(sw.y);
    return vec2<f32>(way.x * c - way.y * s, way.x * s + way.y * c) * (TAU * sw.x);
}

// the sea's waves at `pg`, `depth` cells out, at `time` (seconds): the shore's wave on the
// sea's phase (`ph`, turns, at that time; its wavevector the phase's slope, along the way to
// the land `land`) and the wind's two short swells (a chop: they shade the waves more than
// they move their crests), fading out in the last cells to the shore, all as big as `size`
// (the swell here, a gust's) says; never steeper together than the old painted slope
// (`shore::sea_waves`)
fn waves(pg: vec2<f32>, ph: f32, depth: f32, land: vec2<f32>, size: f32, time: f32) -> Waves {
    var w: Waves;
    let k0 = land * (TAU * sea_k(depth));
    wave_add(&w, k0, SHORE_STEEP * size / length(k0), ph * TAU);
    w.main = w.amp;
    let way = normalize(g.wind.xy + vec2<f32>(0.0001, 0.0));
    let steep = SWELL_STEEP * size * (0.4 + 0.6 * g.wind.z) * smoothstep(1.0, 4.0, depth);
    let ka = swell_k(way, SWELL_A);
    wave_add(&w, ka, steep / length(ka), dot(ka, pg) - TAU * SWELL_A.z * time);
    let kb = swell_k(way, SWELL_B);
    wave_add(&w, kb, steep / length(kb), dot(kb, pg) - TAU * SWELL_B.z * time);
    return w;
}

// How much the waves' map (I less the displacement's derivatives) squeezes the water where
// it squeezes it most: its smaller stretch, the matrix's smaller eigenvalue (1 flat, 0 where
// a displaced surface would fold over; `shore::folding`)
fn folding(w: Waves) -> f32 {
    let half = 0.5 * (w.dxx - w.dzz);
    return 1.0 - 0.5 * (w.dxx + w.dzz) - sqrt(half * half + w.dxz * w.dxz);
}

// The open sea's foam, where the waves squeeze the water (`folding`): none at FOLD_FOAM.x and
// over, all of it at FOLD_FOAM.y and under (the waves never fold here: they squeeze to some
// 0.76 where the wind's swells cross the shore's wave on its crest, in a full wind to the
// land, a few cells in a hundred; not under 0.84 at the default breeze: none). Its trail: the
// same FOAM_TAPS - 1 more times FOAM_TAP seconds back, each FOAM_FADE less a second older, so
// a crest's foam stays on the water a moment after it has gone by
// (`shore::fold_foam`, `shore::FOLD_FOAM`, ...)
const FOLD_FOAM: vec2<f32> = vec2<f32>(0.82, 0.78);
const FOAM_TAPS: i32 = 4;
const FOAM_TAP: f32 = 0.3;
const FOAM_FADE: f32 = 0.4;

fn fold_foam(squeeze: f32, back: f32) -> f32 {
    return smoothstep(FOLD_FOAM.x, FOLD_FOAM.y, squeeze) * (1.0 - back * FOAM_FADE);
}

// The water's grain: Perlin's gradient noise, its value and its slope (`shore::perlin`), a
// lattice point's gradient from `hash2`
fn grain_way(i: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(hash2(i), hash2(i + vec2<f32>(19.19, 7.31))) * 2.0 - 1.0;
}

fn perlin(p: vec2<f32>) -> vec3<f32> {
    let i = floor(p);
    let f = p - i;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let ga = grain_way(i);
    let gb = grain_way(i + vec2<f32>(1.0, 0.0));
    let gc = grain_way(i + vec2<f32>(0.0, 1.0));
    let gd = grain_way(i + vec2<f32>(1.0, 1.0));
    let va = dot(ga, f);
    let vb = dot(gb, f - vec2<f32>(1.0, 0.0));
    let vc = dot(gc, f - vec2<f32>(0.0, 1.0));
    let vd = dot(gd, f - vec2<f32>(1.0, 1.0));
    let k = va - vb - vc + vd;
    let v = va + u.x * (vb - va) + u.y * (vc - va) + u.x * u.y * k;
    let d = ga + u.x * (gb - ga) + u.y * (gc - ga) + u.x * u.y * (ga - gb - gc + gd) + du * (vec2<f32>(vb - va, vc - va) + u.yx * k);
    return vec3<f32>(v, d);
}

// Its two octaves, GRAIN_CELL cycles a cell and twice that at half as much, drifting the
// wind's way `drift` (cells): their value and slope a cell. As much of it as GRAIN_SHORE by
// the shore, up to GRAIN_SEA from GRAIN_NEAR.y cells out (from GRAIN_NEAR.x): it tilts the
// water's normal GRAIN_TILT in a full wind (GRAIN_CALM of that in the calm: the sun's streak
// keeps its steps) and shades its colour GRAIN_TONE for each of its own
// (`shore::water_grain`, `shore::grain_amount`, ...; `waves:3`)
const GRAIN_CELL: f32 = 0.7;
const GRAIN_CALM: f32 = 0.5;
const GRAIN_SHORE: f32 = 0.1;
const GRAIN_SEA: f32 = 1.0;
const GRAIN_NEAR: vec2<f32> = vec2<f32>(2.0, 10.0);
const GRAIN_TILT: f32 = 0.06;
const GRAIN_TONE: f32 = 0.08;
const GRAIN_DRIFT: f32 = 0.15;

fn water_grain(pg: vec2<f32>, drift: vec2<f32>) -> vec3<f32> {
    let p = (pg - drift) * GRAIN_CELL;
    let a = perlin(p);
    let b = perlin(p * 2.0 + vec2<f32>(5.3, 1.7));
    return vec3<f32>(a.x + 0.5 * b.x, (a.yz + b.yz) * GRAIN_CELL);
}

fn grain_amount(depth: f32) -> f32 {
    return mix(GRAIN_SHORE, GRAIN_SEA, smoothstep(GRAIN_NEAR.x, GRAIN_NEAR.y, depth));
}

// the sea's waves here: rough by default, rougher when the wind blows to the land, calmer
// when it blows out to sea
fn swell(land: vec2<f32>) -> f32 {
    return 0.75 * (1.0 + 0.65 * g.wind.z * dot(g.wind.xy, land));
}

// how much bigger the water's waves and ripples are under a gust (`gust`, `gust_at`): some a
// quarter at a front's peak, a little smaller in a lull, never faster (exactly 1 when the
// wind's steady)
fn gust_swell(gust: f32) -> f32 {
    return 1.0 + 0.7 * (gust - 1.0);
}

// how hard the wind pushes inland water onto this shore: as much as it blows to the land
fn onshore(land: vec2<f32>) -> f32 {
    return clamp(dot(g.wind.xy, land), 0.0, 1.0) * g.wind.z;
}

// a water's waves on its painted colour `col` (`c2` its shallows'): the colour with them, the
// slope they give its surface, the foam they make, and how much their marks (crests,
// ripples, glints) hide the floor under it, as its colour does
struct WaterMarks {
    col: vec3<f32>,
    slope: vec2<f32>,
    foam: f32,
    marks: f32,
};

// the sea's waves at `pg`, `d` from its edge (`depth` out on it), the land that way, `floor`
// cells over its floor: always rolling in to the land, shorter and steeper as it shoals,
// breaking near the shore in foam
fn sea_marks(paint: vec3<f32>, c2: vec3<f32>, pg: vec2<f32>, d: f32, depth: f32, land: vec2<f32>, floor: f32, time: f32) -> WaterMarks {
    var col = paint;
    var slope = vec2<f32>(0.0, 0.0);
    var foam = 0.0;
    // (the waves' period never changes from place to place: only how big they are and how
    // far apart, `sea_phase`)
    let sea = sea_phase(d);
    let strong = swell(land);
    // bigger under a gust (its crests no faster: the phase never sees it)
    let gust = gust_swell(gust_at(pg));
    let ph = shore_phase(pg, d);
    var wave = 0.5 + 0.5 * sin(ph * TAU);
    slope = land * cos(ph * TAU) * 0.22 * strong * gust;
    // the waves summed: the paint's crests on theirs, its normal theirs (`waves:0`: the
    // shore's wave painted alone, as it was)
    if (g.wind_c.w > 0.5) {
        let w = waves(pg, ph, depth, land, strong * gust, time);
        wave = 0.5 + 0.5 * clamp(w.h / max(w.main, 0.0001), -1.0, 1.0);
        slope = w.grad;
        // foam where they squeeze the water, out on the open sea too, and its trail behind
        // them (`fold_foam`; `waves:1`: none, the shore's alone as it was), broken up
        // with the same cut edge as the shore's
        if (g.wind_c.w > 1.5) {
            var folds = fold_foam(folding(w), 0.0);
            for (var k = 1; k < FOAM_TAPS; k = k + 1) {
                let back = f32(k) * FOAM_TAP;
                let was = waves(pg, ph + back * 0.38, depth, land, strong * gust, time - back);
                folds = max(folds, fold_foam(folding(was), back));
            }
            foam = foam + folds * (0.55 + 0.45 * noise(pg * 3.1 + vec2<f32>(time * 0.3, 0.0)));
        }
    }
    let crest = smoothstep(0.8, 0.97, wave);
    col = col * (1.0 - 0.12 * strong * gust * (1.0 - wave));
    // its crest a stroke of the shallows' colour, a dab of light on its top
    let crests = smoothstep(0.84, 0.9, wave) * 0.3 * min(strong, 1.2) * gust;
    col = mix(col, c2 * STROKE_LIGHT, crests);
    let dab = smoothstep(0.95, 0.99, wave) * DAB * min(strong, 1.2) * gust;
    col = mix(col, vec3<f32>(1.0), dab);
    // breaking where the waves are as high as BREAK_INDEX of the water's depth (`waves:2`;
    // else up to 2.6 cells out, as it was)
    var breaking = smoothstep(2.6, 0.3, depth) * strong * gust;
    if (g.wind_c.w > 1.5) {
        breaking = breaking_at(depth, floor, strong) * strong * gust;
    }
    foam = foam + crest * breaking * (0.5 + 0.5 * noise(pg * 2.6 + vec2<f32>(time * 0.4, 0.0)));
    let wash = 0.5 + 0.5 * sin((time * 0.38 - sea) * TAU);
    foam = foam + smoothstep((0.22 + 0.25 * strong * wash) * edge_foam(pg), 0.0, depth) * (0.6 + 0.4 * wash);
    var m: WaterMarks;
    m.col = col;
    m.slope = slope;
    m.foam = foam;
    m.marks = 1.0 - (1.0 - crests) * (1.0 - dab);
    return m;
}

// inland water's waves at `pg`, `depth` out on it, the land that way, the wind `way` and its
// strength `s`: ripples going with the wind (barely any when it's calm), the calm water's slow
// glints, small waves landing on the shore the wind blows to, foam along it
fn inland_marks(paint: vec3<f32>, c2: vec3<f32>, pg: vec2<f32>, depth: f32, land: vec2<f32>, way: vec2<f32>, s: f32, time: f32) -> WaterMarks {
    var col = paint;
    var foam = 0.0;
    // the ripples: long soft strokes (some 3 cells long), across the way they go, with the
    // wind out on the water and, within a few cells of the shore, running along it and
    // landing on it: two sets, the one fading into the other. Each set's phase is a field
    // whose slope never hangs on where in the world it is (the wind's a plane, its way the
    // same everywhere; the shore's the distance to it, unwobbled), so the strokes keep their
    // spacing however far from the world's middle the map lies (a phase along a way that
    // turns packs them the tighter the further out)
    let near = 1.0 - smoothstep(3.0, 5.0, depth);
    let go = normalize(way + vec2<f32>(0.0001, 0.0));
    let across = vec2<f32>(-go.y, go.x);
    let u = dot(pg, go);
    let v = dot(pg, across);
    let shore_d = depth + shore_wobble(pg);
    // the ripples and the glints a cell off the shore, at least: there the shore's own
    // waves and foam have it
    let off = smoothstep(1.0, 1.6, depth);
    let ph = u * STROKES - g.wind_c.x + fbm(vec2<f32>(u * 0.3, v * 0.5)) * 1.6;
    let ph_shore = -shore_d * STROKES - g.wind_c.x + fbm(pg * 0.35 + 5.3) * 1.2;
    let wave = 0.5 + 0.5 * sin(ph * TAU);
    let wave_shore = 0.5 + 0.5 * sin(ph_shore * TAU);
    let lines = mix(smoothstep(0.8, 0.93, wave), smoothstep(0.8, 0.93, wave_shore), near);
    let broken = mix(smoothstep(0.35, 0.6, noise(vec2<f32>(u * 0.9 - time * 0.4, v * 0.35))), smoothstep(0.35, 0.6, noise(vec2<f32>(-shore_d * 0.9 - time * 0.4, 0.0) + pg * 0.35)), near);
    // faint in the calm, bold in the wind, bolder and steeper under a gust
    let gust = gust_at(pg);
    let bold = (0.25 + 0.75 * s) * gust * off;
    let ripples = lines * broken * bold * 0.5;
    col = mix(col, c2 * STROKE_LIGHT, ripples);
    // a dab of light along each stroke's middle
    let dab = mix(smoothstep(0.97, 0.995, wave), smoothstep(0.97, 0.995, wave_shore), near) * broken * bold * DAB;
    col = mix(col, vec3<f32>(1.0), dab);
    let slope = mix(go * cos(ph * TAU), land * cos(ph_shore * TAU), near) * 0.12 * (0.15 + 0.85 * s) * gust_swell(gust) * off;
    let w = noise(pg * 1.2 + vec2<f32>(time * 0.25, time * 0.1)) + noise(pg * 2.1 - vec2<f32>(time * 0.15, time * 0.3));
    let glints = smoothstep(1.3, 1.4, w) * 0.4 * (1.0 - 0.6 * s) * off;
    col = mix(col, c2, glints);
    // the shore's lines: one along its edge, and one broken (some 40% of it gone) further
    // out, both coming and going slowly with the swash (`swash_cycle`, the same time as up
    // the beach), the gaps' noise on the world's grid (no way along the shore to shear it)
    // and drifting slowly
    let on = onshore(land);
    let cycle = swash_cycle(pg, SWASH_INLAND);
    let up = swash_up(cycle);
    foam = foam + smoothstep(0.1 + 0.1 * (0.4 + on) * up, 0.0, depth) * (0.6 + 0.4 * on);
    let out_at = 0.6 + 0.12 * sin(cycle * TAU);
    let gaps = smoothstep(0.38, 0.42, noise(pg * 1.1 + vec2<f32>(time * 0.05, 0.0)));
    foam = foam + smoothstep(0.07, 0.025, abs(depth - out_at)) * gaps * (0.6 + 0.4 * on);
    var m: WaterMarks;
    m.col = col;
    m.slope = slope;
    m.foam = foam;
    m.marks = 1.0 - (1.0 - ripples) * (1.0 - dab) * (1.0 - glints);
    return m;
}

// the water of terrain `t` (its kind: 1 inland, 2 oceanic) at `pg` (the world's grid), `d`
// from its edge (cells, negative out on it), the land that way. Inland: ripples going with
// the wind (barely any when it's calm), the calm water's slow glints, small waves landing on
// the shore the wind blows to, foam along it. Oceanic: waves always rolling in to the land,
// shorter and steeper as it shoals, breaking near the shore in foam. Its own colour darker by
// how deep it is (`deep`, `depth_shade`; 0: as it always was), and the Abyss's dark as much as
// `abyss` says (0: none), `floor` cells over its floor (where the sea's waves break). (Its
// floor isn't in it: drawn as it is, under it, and the water over
// it see-through, `fs_water_absorb` and `fs_water_add`.) Where inland water meets the sea
// (`mouth`, `mouth_at`), its colour and its waves are the two waters' blended by the sea's
// share, whichever it is here.
fn water(kind: i32, t: i32, pg: vec2<f32>, d: f32, land_way: vec2<f32>, deep: f32, abyss: f32, floor: f32, mouth: Mouth) -> Ground {
    let time = g.world.w;
    var c1 = water_color(t, 0);
    var c2 = water_color(t, 1);
    let s = g.wind.z;
    let way = g.wind.xy;
    // far from any land the field has no slope: there the waves go with the wind
    let land = select(way, land_way, dot(land_way, land_way) > 0.5);
    let depth = max(-d, 0.0);
    // deep out there, lighter in the shallows: in soft painted bands (`washes`); `waves:3`, the
    // shallows wider and narrower along the shore (SHOAL_WANDER cells either way, some
    // 1 / SHOAL_CELL cells long; none at the water's edge), so a straight coast's bands don't
    // run straight with it
    var shoal = depth;
    if (g.wind_c.w > 2.5) {
        shoal = max(depth + (noise(pg * SHOAL_CELL + 6.1) * 2.0 - 1.0) * SHOAL_WANDER * smoothstep(0.0, 1.5, depth), 0.0);
    }
    var col = water_paint(kind, c1, c2, shoal, depth);
    if (in_mouth(mouth)) {
        let i1 = water_color(mouth.inland, 0);
        let i2 = water_color(mouth.inland, 1);
        let s1 = water_color(mouth.sea, 0);
        let s2 = water_color(mouth.sea, 1);
        let inland = water_paint(water_kind_of(mouth.inland), i1, i2, shoal, depth);
        let sea = water_paint(water_kind_of(mouth.sea), s1, s2, shoal, depth);
        col = mix(inland, sea, mouth.s);
        c1 = mix(i1, s1, mouth.s);
        c2 = mix(i2, s2, mouth.s);
    }
    col = col * (0.94 + 0.12 * fbm((pg - g.wind_b.xy * 0.04) * 0.18));
    // darker and bluer the deeper it goes down to its floor
    if (deep > 0.0) {
        col = col * mix(vec3<f32>(1.0), DEEP_TINT, deep);
    }
    // the Abyss under it, bottomless: dark
    if (abyss > 0.0) {
        col = mix(col, c1 * ABYSS_DARK, abyss);
    }
    // its waves, its own kind's; where inland water meets the sea (`mouth`) both kinds', the
    // sea's fading out up the river mouth and the ripples in, by the sea's share (only there:
    // anywhere else one kind's alone, as it always was)
    var m: WaterMarks;
    if (in_mouth(mouth)) {
        let sea = sea_marks(col, c2, pg, d, depth, land, floor, time);
        let inland = inland_marks(col, c2, pg, depth, land, way, s, time);
        m.col = mix(inland.col, sea.col, mouth.s);
        m.slope = mix(inland.slope, sea.slope, mouth.s);
        m.foam = mix(inland.foam, sea.foam, mouth.s);
        m.marks = mix(inland.marks, sea.marks, mouth.s);
    } else if (kind == 2) {
        m = sea_marks(col, c2, pg, d, depth, land, floor, time);
    } else {
        m = inland_marks(col, c2, pg, depth, land, way, s, time);
    }
    col = m.col;
    var slope = m.slope;
    let foam = m.foam;
    let marks = m.marks;
    // its grain: light by the shore, stronger out on the open water (`waves:3`)
    if (g.wind_c.w > 2.5) {
        let grain = water_grain(pg, way * (time * GRAIN_DRIFT)) * grain_amount(depth);
        slope = slope + grain.yz * GRAIN_TILT * mix(GRAIN_CALM, 1.0, s);
        col = col * (1.0 + grain.x * GRAIN_TONE);
    }
    // foam with a cut-paper edge: flat, no gradient
    let f = smoothstep(0.45, 0.55, foam);
    var out: Ground;
    out.col = mix(col, PAINT_FOAM, f);
    out.n = normalize(vec3<f32>(-slope.x, 1.0, -slope.y));
    out.shine = (1.0 - f) * (1.0 - marks);
    out.wet = 1.0;
    return out;
}

// how long the swash takes to come and go (seconds), and with it the inland shore's foam:
// inland water, the sea (two of its waves' periods, 1 / 0.38 s: a swash each second wave)
const SWASH_INLAND: f32 = 5.0;
const SWASH_SEA: f32 = 5.263158;
// how far (cells) the water draws back down a beach, below its line, before it comes in again
const BACKWASH: f32 = 0.4;
// Every SWASH_SETS-th swash a set's, going SET_REACH times as far up the beach; the sand it
// wet stays damp, DAMP darker than dry at first, drying over DRY_TIME seconds; behind a front
// going back down, a band GLASS_BAND cells wide still glassy, GLASSY of the sand's light
// (`shore::SWASH_SETS`, ...)
const SWASH_SETS: f32 = 3.0;
const SET_REACH: f32 = 1.4;
const DAMP: f32 = 0.4;
const DRY_TIME: f32 = 12.0;
const GLASS_BAND: f32 = 0.3;
const GLASSY: f32 = 0.62;

// how many swashes have come at `pg` (its whole part: which one; the rest: where in its
// come-and-go): each stretch of the shore in its own time, by smooth noise only, so
// neighbours move together
fn swash_turns(pg: vec2<f32>, period: f32) -> f32 {
    return g.world.w / period + noise(pg * 0.16) * 0.8 + noise(pg * 0.05 + 3.3) * 0.4;
}

// The sea's waves on the shore (`shore::SEA_H`, ...): SEA_H cells high (crest to trough) in the
// calm swell (0.75; as much more as the swell is), SEA_L cells long (a 2.63 s wave at real
// gravity, 1.56 T^2), breaking where they're BREAK_INDEX of the water's depth high, the water
// at most SURF_SLOPE of the way out deep (every beach a surf zone, whatever its floor's steps)
const SEA_H: f32 = 0.3;
const SEA_L: f32 = 10.8;
const BREAK_INDEX: f32 = 0.78;
const SURF_SLOPE: f32 = 0.13;

// the sea's shore wave's phase (turns) at `pg`, `d` from its edge: what its crests and its
// swash both run on (`shore::shore_phase`, its noise left out)
fn shore_phase(pg: vec2<f32>, d: f32) -> f32 {
    return sea_phase(d) - g.world.w * 0.38 + fbm(pg * 0.22) * 0.8;
}

// how high the sea's waves are (cells) in a swell `size` (`shore::sea_height`)
fn sea_height(size: f32) -> f32 {
    return SEA_H * size / 0.75;
}

// how far up a beach the sea's swash runs (cells) in a swell `size`: with the square root of
// the waves' height times their length (`shore::sea_reach`)
fn sea_reach(size: f32) -> f32 {
    return clamp(0.55 * sqrt(sea_height(size) * SEA_L), 0.45, 1.3);
}

// how much the sea's waves break `dist` cells out over a floor `floor` cells down in a swell
// `size`: from as high as BREAK_INDEX of the water's depth there (that depth no more than
// SURF_SLOPE of the way out) to fully at 3 times that (`shore::breaking`)
fn breaking_at(dist: f32, floor: f32, size: f32) -> f32 {
    let h = max(min(floor, SURF_SLOPE * dist), 0.001);
    return smoothstep(1.0, 3.0, sea_height(size) / (BREAK_INDEX * h));
}

// how many swashes have come at `pg` of water of `kind`: the sea's (the waves summed, `waves:2`)
// on its shore wave's phase at the water's line, a swash each second wave, starting as a crest
// reaches the line (`shore::sea_swash_turns`); else each stretch in its own time
fn swash_turns_of(kind: i32, pg: vec2<f32>) -> f32 {
    if (kind == 2 && g.wind_c.w > 1.5) {
        return (0.25 - shore_phase(pg, 0.0)) / 2.0;
    }
    return swash_turns(pg, select(SWASH_INLAND, SWASH_SEA, kind == 2));
}

// where in its come-and-go the swash is at `pg` (0 to 1)
fn swash_cycle(pg: vec2<f32>, period: f32) -> f32 {
    return fract(swash_turns(pg, period));
}

// 1 while the swash is a set's (`turns`, `swash_turns`), else 0: a swash starts and ends at
// the water's line, so a set's further reach comes and goes with no jump (`shore::swash_set`)
fn swash_set(turns: f32) -> f32 {
    let n = floor(turns);
    return select(0.0, 1.0, n - SWASH_SETS * floor(n / SWASH_SETS) < 0.5);
}

// how damp the sand the last set's swash wet still is (darker by it): DAMP from its furthest
// (0.3 of its way), drying slowly, then faster, gone by DRY_TIME seconds (`shore::set_damp`)
fn set_damp(turns: f32, period: f32) -> f32 {
    let last = SWASH_SETS * floor(turns / SWASH_SETS) + 0.3;
    let age = (turns - last + select(0.0, SWASH_SETS, turns < last)) * period;
    let t = clamp(age / DRY_TIME, 0.0, 1.0);
    return DAMP * (1.0 - t * t);
}

// up quickly, back slowly: smooth through its turn and from one wave to the next
fn swash_up(cycle: f32) -> f32 {
    return smoothstep(0.0, 0.3, cycle) * (1.0 - smoothstep(0.3, 1.0, cycle));
}

// how far up a beach the swash goes (cells): the sea's waves; inland, some way up every beach
// and further where the wind pushes onto it
fn swash_reach(kind: i32, land: vec2<f32>) -> f32 {
    if (kind == 2) {
        if (g.wind_c.w > 1.5) {
            return sea_reach(swell(land));
        }
        return 0.45 + 0.7 * swell(land);
    }
    return 0.38 + min(1.2 * onshore(land), 0.5);
}

// how far up a beach a swash goes (cells), `base` the usual reach there before its cusps:
// that times the cusps (`cusps`), and a set's SET_REACH - 1 of `base` further (`sets` 1; its
// margin never shrunk on a cusp's horn, so the damp strip it leaves keeps its width;
// `shore::cusped_reach`)
fn cusped_reach(base: f32, pg: vec2<f32>, sets: f32) -> f32 {
    return base * cusps(pg) + base * (SET_REACH - 1.0) * sets;
}

// the swash's edge (cells up the beach from the water's line): up to `reach`, then drawn back
// below the line (by `BACKWASH`) before the next wave, smooth all the way round
fn swash_front(reach: f32, cycle: f32) -> f32 {
    let back = smoothstep(0.45, 0.75, cycle) * (1.0 - smoothstep(0.8, 1.0, cycle));
    return mix(reach * swash_up(cycle), -BACKWASH, back);
}

// how far below its line the water's edge is now, drawn back down a beach (cells, 0 or less)
fn swash_edge(kind: i32, pg: vec2<f32>, land: vec2<f32>) -> f32 {
    let turns = swash_turns_of(kind, pg);
    let reach = cusped_reach(swash_reach(kind, land), pg, swash_set(turns));
    return min(swash_front(reach, fract(turns)), 0.0);
}

// the water washing up a beach and back: `sand` the beach's colour, `d` how far up it the
// point is (cells), the land that way, the water's kind and terrain. Up quickly, back slowly,
// each stretch of the beach in its own time, as far as the waves (the sea's) or the wind
// pushing onto the shore (inland water) say; the sand it reached darker, wet, and foam along
// its edge. Below the water's line (`d` negative: the water drawn back, `swash_edge`) the
// sand it left, wet. Every third swash a set's, further up the beach, the sand it wet damp
// a while after, a flat band; behind the water going back down, a glassy band.
fn swash(sand: vec3<f32>, kind: i32, wt: i32, pg: vec2<f32>, d: f32, land: vec2<f32>) -> Ground {
    let time = g.world.w;
    let period = select(SWASH_INLAND, SWASH_SEA, kind == 2);
    let base = swash_reach(kind, land);
    let reach = cusped_reach(base, pg, 0.0);
    let turns = swash_turns_of(kind, pg);
    let cycle = fract(turns);
    let front = swash_front(cusped_reach(base, pg, swash_set(turns)), cycle) + (noise(pg * 3.7 + vec2<f32>(time * 0.2, 0.0)) - 0.5) * 0.07;
    // the sand the water reaches, wet: darker the nearer the water, fading softly past the
    // furthest it goes (where it is just now doesn't move it), darkest as a wave washes it
    let wet = (1.0 - smoothstep(reach * 0.5, reach + 0.15, d)) * (0.24 + 0.08 * swash_up(cycle));
    // the last set's sand, damp up to where it went (a cut edge, wavering), drying
    let set_edge = cusped_reach(base, pg, 1.0) + (noise(pg * 2.3) - 0.5) * 0.12;
    let damp = set_damp(turns, period) * (1.0 - smoothstep(set_edge - 0.03, set_edge + 0.03, d));
    // the band the water just left going back down: still glassy
    let receding = smoothstep(0.3, 0.4, cycle) * (1.0 - smoothstep(0.85, 1.0, cycle));
    let glass_edge = front + GLASS_BAND + (noise(pg * 3.1 + 7.7) - 0.5) * 0.08;
    let glass = receding * smoothstep(front - 0.02, front + 0.02, d) * (1.0 - smoothstep(glass_edge - 0.03, glass_edge + 0.03, d));
    // the water's sheet, thinning to its edge
    let sheet = 1.0 - smoothstep(front - 0.12, front + 0.02, d);
    let thin = 1.0 - smoothstep(front - 0.3, front, d);
    var out: Ground;
    out.n = vec3<f32>(0.0, 1.0, 0.0);
    out.shine = mix(max(wet * 0.6, glass * 0.85), 0.8, sheet);
    let sand_wet = mix(sand * (1.0 - max(wet, damp)), sand * GLASSY, glass);
    let col = mix(sand_wet, water_color(wt, 1) * 0.95, (0.22 + 0.3 * thin) * sheet);
    let advancing = 1.0 - smoothstep(0.22, 0.36, cycle);
    let edge = smoothstep(0.07, 0.0, abs(d - front)) * (0.55 + 0.35 * advancing) * smoothstep(0.0, 0.05, front);
    out.col = mix(col, FOAM, edge);
    return out;
}

fn score(ts: array<i32, 4>, ws: array<f32, 4>, t: i32, p: vec2<f32>) -> f32 {
    var w = 0.0;
    if (ts[0] == t) { w = w + ws[0]; }
    if (ts[1] == t) { w = w + ws[1]; }
    if (ts[2] == t) { w = w + ws[2]; }
    if (ts[3] == t) { w = w + ws[3]; }
    let priority = pal(t, 2).g * 255.0 - 128.0;
    return w + priority * 0.035 + (noise(p * 2.2 + f32(t) * 13.7) - 0.5) * 0.42 + (noise(p * 5.5 + f32(t) * 3.1) - 0.5) * 0.12;
}

// rock, in a terrain's cliff colour `c`: slabs (a little warped, much wider than tall,
// like layers of rock) with cracks between some of them, some greyer, some warmer, in wavering layers, grainy, with
// streaks running down; `q` runs along the face and up it. Also how the block leans (for
// the light).
struct Rock {
    color: vec3<f32>,
    tilt: vec2<f32>,
};

fn rock(c: vec3<f32>, q: vec2<f32>) -> Rock {
    let w = q + vec2<f32>(fbm(q * 0.7), fbm(q * 0.7 + 5.2)) * 0.55;
    let s = w * vec2<f32>(0.75, 2.3);
    let base = floor(s);
    var d1 = 9.0;
    var d2 = 9.0;
    var id = vec2<f32>(0.0, 0.0);
    for (var j = -1; j <= 1; j = j + 1) {
        for (var i = -1; i <= 1; i = i + 1) {
            let k = base + vec2<f32>(f32(i), f32(j));
            let o = k + vec2<f32>(hash2(k + 1.7), hash2(k + 8.3)) * 0.8 + 0.1;
            let d = distance(s, o);
            if (d < d1) {
                d2 = d1;
                d1 = d;
                id = k;
            } else if (d < d2) {
                d2 = d;
            }
        }
    }
    let grey = vec3<f32>(dot(c, vec3<f32>(0.3, 0.55, 0.15)));
    var col = mix(c, grey, 0.1 + 0.35 * hash2(id + 3.3)) * (0.8 + 0.32 * hash2(id + 4.7));
    col = col * (0.9 + 0.13 * sin(q.y * 6.0 + fbm(q * vec2<f32>(0.5, 1.6)) * 5.0));
    col = col * (0.86 + 0.22 * fbm(q * 3.7 + 11.0));
    col = col * (0.9 + 0.14 * noise(vec2<f32>(q.x * 7.0, q.y * 0.35)));
    let crack = (1.0 - smoothstep(0.02, 0.07, d2 - d1)) * smoothstep(0.3, 0.6, fbm(q * 1.9 + 3.0));
    var r: Rock;
    r.color = mix(col, c * 0.4, crack * 0.7);
    r.tilt = (vec2<f32>(hash2(id + 2.9), hash2(id + 6.1)) - 0.5) * 0.45;
    return r;
}

@fragment
fn fs_ground(i: MapOut) -> Solid {
    return ground_shaded(i);
}

// what the ground cut over a walker under it writes: a solid's, and its depth
struct SolidCut {
    @location(0) color: vec4<f32>,
    @location(1) look: vec4<u32>,
    @location(2) emit: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

// the colour of the rock where the cut goes through it
const CUT_ROCK: vec3<f32> = vec3<f32>(0.075, 0.062, 0.052);

// the ground with what's over a walker under it cut away (`ceiling_cut`): drawn only while
// there's something cut, so the surface's ground keeps a shader with no discard and its own
// depth. What's cut is the solid rock's section: dark, as far back as a plane a little under
// the walker's feet, behind their room's floor and walls (nearer, so they're seen), never the
// sky through a mountain that has no faces inside
@fragment
fn fs_ground_cut(i: MapOut) -> SolidCut {
    let s = ground_shaded(i);
    var o: SolidCut;
    o.color = s.color;
    o.look = s.look;
    o.emit = s.emit;
    o.depth = i.clip.z;
    if (ceiling_cut(i.world, i.clip.xy)) {
        let eye = g.camera.xyz;
        let ray = i.world - eye;
        let t = (g.cut_b.y - 0.6 * g.world.z - eye.y) / min(ray.y, -0.0001);
        let q = eye + ray * max(t, 1.0);
        let c = g.view_proj * vec4<f32>(q, 1.0);
        o.depth = clamp(c.z / c.w, 0.0, 1.0);
        o.color = vec4<f32>(fog(CUT_ROCK, q), 1.0);
        o.emit = vec4<f32>(0.0);
    }
    return o;
}

fn ground_shaded(i: MapOut) -> Solid {
    // in the map's own cells, and on the world's grid (where the patterns are drawn, so
    // they run on from one map into the next)
    let p = i.world.xz - place.offset.xz;
    let pg = p + place.grid.xy;
    let own_cell = vec2<i32>(floor(i.uv));
    let own = cell_at(own_cell);
    let rocky = i.color.a;
    var n = normalize(i.normal);
    // the surface's own facet (a cliff face is lumpy; its vertices keep the flat normal)
    let facet = cross(dpdx(i.world), dpdy(i.world));
    var col = vec3<f32>(0.0);
    var shine = 0.0;
    var glow = vec3<f32>(0.0);
    var height = 0.0;
    var wet: Ground;
    let fc = p - vec2<f32>(own_cell);
    // (the top closing the Abyss has no ground to draw: only the water over it, below)
    if (rocky < 0.999 && own.y != ABYSS_LEVEL && water_kind(own.x) > 0) {
        // a water cell's own top: it has one only under its surface (or, dry bank, over it),
        // so it's the bed the water lies on, seen through it
        col = seabed(pg);
    } else if (rocky < 0.999 && own.y != ABYSS_LEVEL) {
        let gr = ground_color(own_cell, own, p, pg, fc, 0.0);
        if (gr.wet > 0.5 && rocky < 0.001) {
            // the water reaching onto a dry top at its level (the shore's wobble): as on the
            // water cell beside it, its floor seen through it (`water_top`)
            wet = gr;
        }
        col = gr.col;
        shine = gr.shine;
        glow = gr.glow;
        height = gr.height;
        // a top tilts as the water's waves say
        if (rocky < 0.001) {
            n = gr.n;
        }
    }
    // a look's relief tilts the light as its height runs across the picture (worked out
    // here, where every pixel of a quad takes the same way)
    let wx = dpdx(i.world);
    let wy = dpdy(i.world);
    let dh = vec2<f32>(dpdx(height), dpdy(height)) * 0.05;
    if (rocky < 0.001 && (dh.x != 0.0 || dh.y != 0.0)) {
        n = bumped(n, wx, wy, dh);
    }
    if (rocky > 0.001) {
        // along the face (across its normal, on the ground) and up it
        let level_n = vec2<f32>(n.x, n.z);
        let h = select(vec2<f32>(1.0, 0.0), normalize(level_n), length(level_n) > 0.01);
        let along = vec2<f32>(-h.y, h.x);
        let q = vec2<f32>(dot(pg, along), i.world.y);
        var face = pal(own.x, 3).rgb;
        // (the water thinned: a water cell's faces are the seabed's rock, not the sea's colour)
        if (water_thinned() && water_kind(own.x) > 0) {
            face = mix(face, SEABED, water_gone());
        }
        // (an inland water's cell down under an oceanic sea where it meets it, `mouth_at`: its
        // faces are the sea's floor, not a line of the inland water's colour through the sea;
        // a sea of the inland water's own, on a map with no ocean, keeps its rim as it is)
        if (water_kind(own.x) == 1 && i.world.y < place.offset.y - 0.001) {
            let m = mouth_at(p);
            if (m.sea >= 0 && water_kind_of(m.sea) == 2) {
                face = mix(face, SEABED, smoothstep(0.0, 0.25, m.s));
            }
        }
        let r = rock(to_linear(face), q);
        // on a bevel the rock shows through the ground raggedly, more of it further down
        let k = select(1.0, smoothstep(0.3, 0.7, rocky + (fbm(q * 2.7) - 0.5) * 0.6), rocky < 0.999);
        col = mix(col, r.color * i.color.rgb, k);
        if (rocky >= 0.999 && length(facet) > 1e-12) {
            let f = normalize(facet);
            n = select(-f, f, dot(f, n) > 0.0);
        }
        // each block leans a little its own way, and catches the light so
        let side = vec3<f32>(along.x, 0.0, along.y);
        let up = normalize(cross(side, n));
        n = normalize(n + (side * r.tilt.x + up * r.tilt.y) * k);
    }
    // (under the water, what's drawn is its floor, as it is: the water's surface over it,
    // `fs_water_absorb` and `fs_water_add`, takes its light as the water would)
    var o = ground_lit(i, col, n, shine, glow, own_cell, fc, rocky < 0.999);
    if (wet.wet > 0.5) {
        let under = depth_under(p, i.rest.y);
        o.color = vec4<f32>(layered(i, wet, vec3<f32>(0.0), bed_through(i, under), surface_depth(under), shore_at(p).abyss, own_cell, fc, vec3<f32>(p, surface_depth(under))).add, 1.0);
    }
    // the water thinned: the Abyss, its top and the faces down into it, a dark void of itself
    // (no water over it to darken it)
    if (water_thinned() && (own.y == ABYSS_LEVEL || (rocky >= 0.999 && into_abyss(own_cell, i.normal)))) {
        let hollow = fog(edited(SEA_DEEP * ABYSS_VOID, own_cell, fc, false), i.world);
        o.color = vec4<f32>(mix(o.color.rgb, hollow, water_gone()), 1.0);
        o.emit = vec4<f32>(o.emit.rgb * (1.0 - water_gone()), 1.0);
    }
    return o;
}

// does the face of `own_cell` facing `normal` (its flat one, pointing out) go down into the Abyss?
fn into_abyss(own_cell: vec2<i32>, normal: vec3<f32>) -> bool {
    let level_n = vec2<f32>(normal.x, normal.z);
    if (dot(level_n, level_n) < 0.25) {
        return false;
    }
    let across = select(vec2<i32>(0, i32(sign(level_n.y))), vec2<i32>(i32(sign(level_n.x)), 0), abs(level_n.x) > abs(level_n.y));
    return cell_at(own_cell + across).y == ABYSS_LEVEL;
}

// a colour as the editor shows it at a cell: dimmed outside its focus, its grid on it
// (`gridded`: a top's)
fn edited(c: vec3<f32>, own_cell: vec2<i32>, fc: vec2<f32>, gridded: bool) -> vec3<f32> {
    var col = c;
    if (g.editor.y > 0.5 && !focused(own_cell)) {
        col = col * 0.16;
    }
    if (g.editor.x > 0.5 && gridded) {
        let line = min(min(fc.x, 1.0 - fc.x), min(fc.y, 1.0 - fc.y));
        col = col * mix(0.72, 1.0, smoothstep(0.012, 0.035, line));
    }
    return col;
}

// the sun glinting on the water, and on wet sand, as much as `shine` says
fn glint(i: MapOut, n: vec3<f32>, shine: f32) -> vec3<f32> {
    if (shine <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = normalize(g.sun_dir.xyz + normalize(g.camera.xyz - i.world));
    return g.sun_color.rgb * pow(max(dot(n, h), 0.0), 120.0) * shine * 0.8 * lit_by_sun(i.light_pos);
}

// The sky the water mirrors, painted as a Fresnel puts it (`shore::sky_fresnel`): SKY_F0 of
// it looking straight down, more the more slanting the view, up to SKY_F0 + SKY_WASH from
// SKY_GRAZE (1 - the cosine of the view from the water's normal) on, in `washes`' soft bands;
// the sky's colour (the fog's), HORIZON_LIFT lighter where the mirrored view runs low,
// under HORIZON_BAND (its height), with a hard edge between
const SKY_F0: f32 = 0.02;
const SKY_WASH: f32 = 0.3;
const SKY_GRAZE: f32 = 0.75;
const HORIZON_LIFT: f32 = 1.3;
const HORIZON_BAND: f32 = 0.2;
// The sun's streak on the water: where the water faces half-way between the sun and the view
// within STREAK_CALM (1 - the cosine between them) in the calm, STREAK_WINDY in a full wind
// (a rougher sea spreads it), in three flat steps to STREAK_LIGHT of the sun's light at its
// middle (`shore::sun_streak`)
const STREAK_CALM: f32 = 0.002;
const STREAK_WINDY: f32 = 0.012;
const STREAK_LIGHT: f32 = 1.2;

fn sky_fresnel(c: f32) -> f32 {
    return SKY_F0 + SKY_WASH * washes(smoothstep(0.0, SKY_GRAZE, 1.0 - c));
}

// the streak's light (0 to 1, in its three steps) where the water faces `facing` (the cosine
// between its normal and half-way to the sun), the wind `wind` strong (0 to 1)
fn sun_streak(facing: f32, wind: f32) -> f32 {
    let x = (1.0 - facing) / mix(STREAK_CALM, STREAK_WINDY, wind);
    return (smoothstep(1.0, 0.92, x) + smoothstep(0.55, 0.5, x) + smoothstep(0.22, 0.19, x)) / 3.0;
}

// what the water `gr` at `i` mirrors: `f` of the sky (what it takes of the light through it),
// and the light it mirrors (`light`: the sky's, the sun's streak, in its shadow none): as much
// as `shine` says, none on its foam and marks. None with `waves` under 2 (the `waves:1` hook:
// the sun's glint alone, as it was). Where the sea's waves move it (`waves:4`), the streak
// goes with the moved surface: its normal tilted by WAVE_LIGHT of their slope `lift` over the
// painted one (the same shore wave's, already in it: together no steeper than the old painted
// 0.22 over the open sea in the calm, so it still widens with the wind); the sky's wash keeps
// the painted normal, so the streak's three steps stay flat over it
struct Mirror {
    f: f32,
    light: vec3<f32>,
};

fn mirrored(i: MapOut, gr: Ground, lift: vec2<f32>) -> Mirror {
    var m: Mirror;
    m.f = 0.0;
    m.light = vec3<f32>(0.0);
    if (g.wind_c.w < 1.5 || gr.shine <= 0.0) {
        return m;
    }
    let v = normalize(g.camera.xyz - i.world);
    let n = normalize(gr.n);
    m.f = sky_fresnel(max(dot(n, v), 0.0)) * gr.shine;
    let up = reflect(-v, n).y;
    let sky = g.fog_color.rgb * mix(HORIZON_LIFT, 1.0, smoothstep(HORIZON_BAND - 0.02, HORIZON_BAND + 0.02, up));
    var sn = n;
    if (any(lift != vec2<f32>(0.0))) {
        sn = lifted(n, lift * WAVE_LIGHT);
    }
    let streak = sun_streak(dot(sn, normalize(g.sun_dir.xyz + v)), g.wind.z);
    m.light = sky * m.f + g.sun_color.rgb * streak * STREAK_LIGHT * gr.shine * lit_by_sun(i.light_pos);
    return m;
}

// a point of the ground (or of the water's surface) lit: dimmed outside the editor's focus,
// the editor's grid on it (`gridded`: a top's), the sun, its glints, what glows of it
fn ground_lit(i: MapOut, c: vec3<f32>, n: vec3<f32>, shine: f32, glowing: vec3<f32>, own_cell: vec2<i32>, fc: vec2<f32>, gridded: bool) -> Solid {
    let col = edited(c, own_cell, fc, gridded);
    let glow = select(glowing, glowing * 0.16, g.editor.y > 0.5 && !focused(own_cell));
    let light_pos = i.light_pos;
    let bounced = 1.0 - clamp(dot(glow, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
    var lit = col * (1.0 - place.grid.z) * sunlit_with(n, light_pos, i.world, bounced);
    lit = lit + glint(i, n, shine);
    // what glows of itself, whatever the light (lava, magic: at night as by day)
    let shining = glow * (1.0 - place.grid.z);
    lit = lit + shining;
    var o: Solid;
    o.color = vec4<f32>(fog(lit, i.world), 1.0);
    o.look = look(i.world, n, 0.0);
    o.emit = vec4<f32>(shining, 1.0);
    return o;
}

// ---------------------------------------------------------------- the water's surface

// how many steps down the view the water's floor is looked for (as far as FLOOR_GONE levels
// down: no deeper floor shows)
const FLOOR_STEPS: i32 = 10;
// how far in from a side a cell's floor bevels down to lower ground beside it
// (`world::mesh::CHAMFER`, `shore::BEVEL`)
const BEVEL: f32 = 0.22;

// is `fc` (across the cell from its north-west corner, 0 to 1) over the bevel of `own_cell`'s
// floor down to lower ground: by a side that steps down, or a corner where only the cell across
// it does, as `world::mesh::Edges` bevels a top (`shore::over_bevel`)
fn over_bevel(own_cell: vec2<i32>, fc: vec2<f32>) -> bool {
    let own = cell_at(own_cell).y;
    let low = vec4<bool>(cell_at(own_cell + vec2<i32>(0, -1)).y < own, cell_at(own_cell + vec2<i32>(0, 1)).y < own, cell_at(own_cell + vec2<i32>(-1, 0)).y < own, cell_at(own_cell + vec2<i32>(1, 0)).y < own);
    let near = vec4<f32>(fc.y, 1.0 - fc.y, fc.x, 1.0 - fc.x) < vec4<f32>(BEVEL);
    if (any(low & near)) {
        return true;
    }
    let across = vec4<bool>(cell_at(own_cell + vec2<i32>(-1, -1)).y < own, cell_at(own_cell + vec2<i32>(1, -1)).y < own, cell_at(own_cell + vec2<i32>(-1, 1)).y < own, cell_at(own_cell + vec2<i32>(1, 1)).y < own);
    let cuts = across & !(low.xxyy | low.zwzw);
    let corner = vec4<f32>(fc.x + fc.y, 1.0 - fc.x + fc.y, fc.x + 1.0 - fc.y, 2.0 - fc.x - fc.y) < vec4<f32>(BEVEL);
    return any(cuts & corner);
}

// how much of the floor's light comes up through the water to `w` on its surface, each
// channel (`absorb` of how deep the floor is where the view meets it: a top, or a face of a cell
// higher than the one before it), none from the Abyss (bottomless) or past FLOOR_GONE levels.
// A water cell right at its surface (its floor a hair under it, bevelled down to deeper water,
// its faces down from the surface) is taken as deep as `water_top` takes it, `surface_depth`,
// floor, bevel and faces alike, so they meet its solid part, and the deeper floor at their foot,
// with no line, wherever the view comes from. And where the view meets the floor (`FloorHit`:
// the map's own x, z, and how deep, levels; at `w`, none deep, where it meets none), for the
// caustics there
struct FloorHit {
    through: vec3<f32>,
    xz: vec2<f32>,
    depth: f32,
};

// (`rest`: the height `w` lies at with the waves still, `vs_water`: what its tests against the
// tops and the depth under it go by)
fn floor_through(w: vec3<f32>, rest: f32) -> FloorHit {
    let lh = g.world.z;
    let ray = normalize(w - g.camera.xyz);
    let down = max(-ray.y, 0.08);
    let stride = FLOOR_GONE * lh / down / f32(FLOOR_STEPS);
    // (the cell the view comes down from: a hair back along it, so a strip of surface down a
    // bevel, on a cell's edge, starts on its own side)
    var was = vec2<i32>(floor(w.xz - ray.xz * 0.01 - place.offset.xz));
    for (var k = 1; k <= FLOOR_STEPS; k = k + 1) {
        let q = w + ray * stride * f32(k);
        let at = vec2<i32>(floor(q.xz - place.offset.xz));
        let c = cell_at(at);
        if (c.y == ABYSS_LEVEL) {
            return FloorHit(vec3<f32>(0.0), w.xz - place.offset.xz, 0.0);
        }
        let top = place.offset.y + f32(c.y) * lh;
        if (q.y <= top) {
            // where the view goes under the top: on it, or (from a lower cell) on its face
            let t = (w.y - top) / down;
            // (a top at the surface or over it is never seen from under the water: it's the
            // cell's face that's met)
            let on_top = top < rest - 0.001 * lh && (t >= stride * f32(k - 1) || all(at == was));
            var along = t;
            var shallow = false;
            if (!on_top) {
                // the face: where the view crosses into the cell from the one before; through
                // a corner, into the cell beside first if that one's top is already over it
                let tx = select(-1e9, (place.offset.x + f32(max(at.x, was.x)) - w.x) / ray.x, at.x != was.x);
                let tz = select(-1e9, (place.offset.z + f32(max(at.y, was.y)) - w.z) / ray.z, at.y != was.y);
                // (already in it, as a strip down its bevel is: there)
                along = select(max(tx, tz), stride * f32(k - 1), all(at == was));
                var face = c;
                var face_top = top;
                if (at.x != was.x && at.y != was.y) {
                    let beside = cell_at(select(vec2<i32>(was.x, at.y), vec2<i32>(at.x, was.y), tx < tz));
                    let beside_top = place.offset.y + f32(beside.y) * lh;
                    if (beside.y != ABYSS_LEVEL && beside_top >= w.y + ray.y * min(tx, tz)) {
                        along = min(tx, tz);
                        face = beside;
                        face_top = beside_top;
                    }
                }
                along = clamp(along, stride * f32(k - 1), stride * f32(k));
                // (a water cell right at its surface: its floor, a hair under it, or its face)
                shallow = water_kind(face.x) > 0 && face_top >= rest - 0.01 * lh;
            }
            let hit = w + ray * along;
            // (the hit is on the view's ray, so the water crossed is its depth over `down`)
            var depth = max(w.y - hit.y, 0.0) / lh;
            if (shallow) {
                depth = max(depth, surface_depth(depth_under(hit.xz - place.offset.xz, rest)));
            }
            return FloorHit(absorb(depth, -ray.y), hit.xz - place.offset.xz, depth);
        }
        was = at;
    }
    return FloorHit(vec3<f32>(0.0), w.xz - place.offset.xz, 0.0);
}

// how deep (levels) the floor is under `w` on the water's surface, smoothed across the four
// nearest cells as the field is (no step at a cell's edge): the Abyss as deep as the water's
// dark goes
fn depth_under(w: vec2<f32>, y: f32) -> f32 {
    let q = w - 0.5;
    let b = vec2<i32>(floor(q));
    let f = q - floor(q);
    let lh = g.world.z;
    var d = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
    let at = array<vec2<i32>, 4>(b, b + vec2<i32>(1, 0), b + vec2<i32>(0, 1), b + vec2<i32>(1, 1));
    for (var k = 0; k < 4; k = k + 1) {
        let c = cell_at(at[k]);
        d[k] = select(max((y - place.offset.y) / lh - f32(c.y), 0.0), DEEP_FULL, c.y == ABYSS_LEVEL);
    }
    return mix(mix(d[0], d[1], f.x), mix(d[2], d[3], f.x), f.y);
}

// the cell a point of the water's surface lies over (not its uv's: a strip of a deeper cell's
// surface covers the bevel of the cell beside it)
fn cell_under(i: MapOut) -> vec2<i32> {
    return vec2<i32>(floor(i.world.xz - place.offset.xz));
}

// the water's surface (`world::mesh::Grown::water`) over a water cell right at its surface (its
// floor a hair under it) where that floor is level? There it's solid (`fs_water`: the floor
// under it loses to it), its floor and the water over it worked out in one go as the
// see-through water does it (`water_top`), the land of the shore reaching into it, its swash,
// drawn as that top always was; over anything deeper, the floor's bevel down to lower ground
// too, it's see-through (`fs_water_absorb`, `fs_water_add`), the floor as it's drawn.
fn at_surface(i: MapOut) -> bool {
    let cell = cell_under(i);
    let own = cell_at(cell);
    let lh = g.world.z;
    // (the water thinned for an editor: see-through all over, its floor drawn by the ground)
    if (water_thinned()) {
        return false;
    }
    return water_kind(own.x) > 0 && place.offset.y + f32(own.y) * lh >= i.rest.y - 0.01 * lh && !over_bevel(cell, i.world.xz - place.offset.xz - vec2<f32>(cell));
}

// a water cell right at its surface: the land and swash as `ground_color` draws them; on the
// water, SEABED `surface_depth` levels down (lit and shadowed as a floor is) seen through it,
// as `fs_water_absorb` and `fs_water_add` would put it, so it meets a deeper cell's with no line
fn water_top(i: MapOut) -> Solid {
    let p = i.world.xz - place.offset.xz;
    let pg = p + place.grid.xy;
    let own_cell = cell_under(i);
    let fc = p - vec2<f32>(own_cell);
    let under = depth_under(p, i.rest.y);
    let gr = ground_color(own_cell, cell_at(own_cell), p, pg, fc, depth_shade(painted_depth(under, shore_wobble(pg))));
    var o = ground_lit(i, gr.col, gr.n, gr.shine, gr.glow, own_cell, fc, true);
    if (gr.wet > 0.5) {
        let w = layered(i, gr, vec3<f32>(0.0), bed_through(i, under), surface_depth(under), shore_at(p).abyss, own_cell, fc, vec3<f32>(p, surface_depth(under)));
        o.color = vec4<f32>(w.add, 1.0);
    }
    return o;
}

// how much of the floor of a water cell right at its surface (taken as `surface_depth` levels
// under it, `under` the smoothed depth there) comes up through the water at `i`
fn bed_through(i: MapOut, under: f32) -> vec3<f32> {
    let ray = normalize(i.world - g.camera.xyz);
    return absorb(surface_depth(under), -ray.y);
}

@fragment
fn fs_water(i: MapOut) -> Solid {
    if (!at_surface(i)) {
        discard;
    }
    return water_top(i);
}

// the water's surface with what's over a walker under the ground cut away (`ceiling_cut`;
// drawn only while there's something cut, like `fs_ground_cut`)
@fragment
fn fs_water_cut(i: MapOut) -> Solid {
    if (!at_surface(i) || ceiling_cut(i.world, i.clip.xy)) {
        discard;
    }
    return water_top(i);
}

// The see-through water, over a floor drawn as it is (lit, shadowed, what stands on it): drawn
// twice over what's already there. First what it lets through of it, each channel
// (`through`: multiplied in), then its own light (`add`: added on): together the floor times
// `through`, plus the water's colour (darker the deeper, `depth_shade`; its waves, foam and
// glints) for the rest, the fog over the two once (the floor's already fogged, so `add` puts
// only the fog's share of what it covers).
struct WaterLayer {
    through: vec3<f32>,
    add: vec3<f32>,
};

fn water_layer(i: MapOut) -> WaterLayer {
    let p = i.world.xz - place.offset.xz;
    let pg = p + place.grid.xy;
    let own_cell = vec2<i32>(floor(i.uv));
    let own = cell_at(own_cell);
    let fc = p - vec2<f32>(own_cell);
    let sea = water_over(own_cell, own);
    let sh = shore_at(p);
    let under = depth_under(p, i.rest.y);
    let gr = water(water_kind_of(sea), sea, pg, min(sh.d + shore_wobble(pg), 0.0), sh.land, depth_shade(painted_depth(under, shore_wobble(pg))), smoothstep(0.0, 1.0, sh.abyss), under * g.world.z, mouth_at(p));
    let floor = floor_through(i.world, i.rest.y);
    return thinned(layered(i, gr, floor.through, vec3<f32>(0.0), under, sh.abyss, own_cell, fc, vec3<f32>(floor.xz, select(under, floor.depth, floor.depth > 0.0))));
}

// An editor's water, to see and work on its floor (`Frame::water_opacity`, `g.editor.z`): 1
// as the game draws it; under that it's thinned, the water over a floor at its surface
// see-through too (`at_surface`) and the water no longer painted on the ground (`ground_color`);
// at 0 it isn't drawn at all (the CPU skips it)
fn water_thinned() -> bool {
    return g.editor.z < 0.999;
}

// how far the water is gone, for what's drawn in its place (the faces of its cells as the
// seabed's rock, the Abyss as a void): 0 as the game draws it, 1 from the editor's See-through
// (WATER_SEE_THROUGH) down, eased as the water is
const WATER_SEE_THROUGH: f32 = 0.2;

fn water_gone() -> f32 {
    return 1.0 - smoothstep(WATER_SEE_THROUGH, 0.999, g.editor.z);
}

// the see-through water as much as `g.editor.z` says: lets more of its floor through, puts less
// of its own light on (unchanged at 1)
fn thinned(w: WaterLayer) -> WaterLayer {
    if (!water_thinned()) {
        return w;
    }
    let shown = clamp(g.editor.z, 0.0, 1.0);
    var o: WaterLayer;
    o.through = vec3<f32>(1.0) - shown * (vec3<f32>(1.0) - w.through);
    o.add = shown * w.add;
    return o;
}

// the water's normal `n` (pointing up) on a surface tilted `lift` more (its slope: x, z;
// `shore::lifted`)
fn lifted(n: vec3<f32>, lift: vec2<f32>) -> vec3<f32> {
    return normalize(vec3<f32>(n.x / n.y - lift.x, 1.0, n.z / n.y - lift.y));
}

// the water `gr` over a floor of which `seen` comes up through it (each channel; what's drawn
// under it), and `bed` of SEABED, not drawn (`bed_through`: the floor of a water cell right at
// its surface, under its solid part), `depth` how deep that floor is (levels, for its
// caustics), `abyss` of the Abyss under it (none of either there), `hit` where the view meets
// the floor (the map's x, z, how deep, levels: the caustics there, `waves:2`)
fn layered(i: MapOut, gr: Ground, seen: vec3<f32>, bed: vec3<f32>, depth: f32, abyss: f32, own_cell: vec2<i32>, fc: vec2<f32>, hit: vec3<f32>) -> WaterLayer {
    // (its foam and marks hide the floor as its colour does: `shine` is what they leave; and
    // a VEIL of its colour lies over the floor, as a painter washes the shallows: as much as
    // the floor shows, so deeper, where its own colour covers it already, an editor's marks
    // on the floor still show)
    let veil = 1.0 - VEIL * max(seen.y, bed.y);
    let clear = (1.0 - smoothstep(0.0, 0.25, abyss)) * gr.shine * veil;
    let through = seen * clear;
    let bed_seen = bed * clear;
    let covers = vec3<f32>(1.0) - through - bed_seen;
    let body = edited(gr.col, own_cell, fc, true) * (1.0 - place.grid.z) * sunlit_with(gr.n, i.light_pos, i.world, 1.0);
    var lit_bed = vec3<f32>(0.0);
    if (any(bed_seen > vec3<f32>(0.0))) {
        // lit and shadowed as a floor is (`ground_lit`), here at the surface
        let p = i.world.xz - place.offset.xz;
        lit_bed = edited(seabed(p + place.grid.xy), own_cell, fc, true) * (1.0 - place.grid.z) * sunlit_with(vec3<f32>(0.0, 1.0, 0.0), i.light_pos, i.world, 1.0);
    }
    let k = fog_share(i.world);
    // the caustics: more of the floor's own light where they fall (so on sand, rock, a trunk
    // alike, as it's lit), through what the water lets up of it; not through the fog
    let pg = i.world.xz - place.offset.xz + place.grid.xy;
    // (`waves:2`: where the view meets the floor, the light through the waves summed; else
    // the web under the surface's point, as it was)
    var shine_in: vec3<f32>;
    if (g.wind_c.w > 1.5) {
        shine_in = caustics_at(hit.xy, hit.z, lit_by_sun(i.light_pos));
    } else {
        shine_in = caustics(pg, depth, lit_by_sun(i.light_pos));
    }
    let lift = vec3<f32>(1.0) + shine_in * (1.0 - k);
    // the sky and the sun it mirrors (`mirrored`): what comes up through it, the floor and its
    // own colour, `1 - f` of it; the sun's streak in place of its glint (the fog's share of
    // what it covers counts the floor's `f` it takes)
    let m = mirrored(i, gr, i.lift);
    let sparkle = select(glint(i, gr.n, gr.shine), m.light, g.wind_c.w > 1.5);
    var o: WaterLayer;
    o.through = through * lift * (1.0 - m.f);
    o.add = ((body * covers + lit_bed * bed_seen * lift) * (1.0 - m.f) + sparkle) * (1.0 - k) + g.fog_color.rgb * k * (covers + bed_seen + through * m.f);
    return o;
}

// its depth alone, before its see-through layers once its waves move it (`waves:4`): where
// it hides itself (a crest in front of the slope behind it, seen low) only its nearest layer
// is let through and lit, not each of them
@fragment
fn fs_water_depth(i: MapOut) -> @location(0) vec4<f32> {
    if (at_surface(i)) {
        discard;
    }
    return vec4<f32>(0.0);
}

@fragment
fn fs_water_depth_cut(i: MapOut) -> @location(0) vec4<f32> {
    if (at_surface(i) || ceiling_cut(i.world, i.clip.xy)) {
        discard;
    }
    return vec4<f32>(0.0);
}

@fragment
fn fs_water_absorb(i: MapOut) -> @location(0) vec4<f32> {
    if (at_surface(i)) {
        discard;
    }
    return vec4<f32>(water_layer(i).through, 1.0);
}

@fragment
fn fs_water_add(i: MapOut) -> @location(0) vec4<f32> {
    if (at_surface(i)) {
        discard;
    }
    return vec4<f32>(water_layer(i).add, 1.0);
}

@fragment
fn fs_water_absorb_cut(i: MapOut) -> @location(0) vec4<f32> {
    if (at_surface(i) || ceiling_cut(i.world, i.clip.xy)) {
        discard;
    }
    return vec4<f32>(water_layer(i).through, 1.0);
}

@fragment
fn fs_water_add_cut(i: MapOut) -> @location(0) vec4<f32> {
    if (at_surface(i) || ceiling_cut(i.world, i.clip.xy)) {
        discard;
    }
    return vec4<f32>(water_layer(i).add, 1.0);
}

// the four nearest cells' vote: the terrain that wins, by how much, and the runner-up
// (`dry`: water doesn't stand)
struct Vote {
    bt: i32,
    best: f32,
    st: i32,
    second: f32,
};

fn vote(ts: array<i32, 4>, f: vec2<f32>, pg: vec2<f32>, dry: bool) -> Vote {
    let ws = array<f32, 4>((1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y);
    var tv = ts;
    var v: Vote;
    v.bt = tv[0];
    v.best = -9.0;
    v.st = tv[0];
    v.second = -9.0;
    for (var k = 0; k < 4; k = k + 1) {
        let t = tv[k];
        if (dry && water_kind(t) > 0) {
            continue;
        }
        let s = score(ts, ws, t, pg);
        if (s > v.best) {
            if (t != v.bt) {
                v.second = v.best;
                v.st = v.bt;
            }
            v.best = s;
            v.bt = t;
        } else if (t != v.bt && s > v.second) {
            v.second = s;
            v.st = t;
        }
    }
    return v;
}

// the land where the vote went (its border with the runner-up drawn soft): its colour, what
// glows of it, its relief, its shine
fn voted_shade(v: Vote, pg: vec2<f32>) -> Shade {
    var s = terrain_shade(v.bt, pg, v.best - v.second);
    if (v.second > -8.0) {
        let other = terrain_shade(v.st, pg, 0.0);
        let k = 0.5 + 0.5 * smoothstep(0.0, 0.04, v.best - v.second);
        s.col = mix(other.col, s.col, k);
        s.glow = mix(other.glow, s.glow, k);
        s.height = mix(other.height, s.height, k);
        s.shine = mix(other.shine, s.shine, k);
    }
    return s;
}

// a point of the ground drawn as a terrain's shade says
fn shaded(out: Ground, s: Shade) -> Ground {
    var o = out;
    o.col = s.col;
    o.glow = s.glow;
    o.height = s.height;
    o.shine = max(o.shine, s.shine);
    return o;
}

// a cell top at p (in the map's cells; `pg`, the same point on the world's grid,
// for the patterns): its terrain, the borders with the terrains around, and the shade at
// the foot of a cliff; the water on it as dark as `deep` says (`depth_shade`)
fn ground_color(own_cell: vec2<i32>, own: vec2<i32>, p: vec2<f32>, pg: vec2<f32>, fc: vec2<f32>, deep: f32) -> Ground {
    let q = p - 0.5;
    let b = vec2<i32>(floor(q));
    let f = q - floor(q);
    // the four nearest cells; one on another level counts as this cell's terrain
    let c0 = cell_at(b);
    let c1 = cell_at(b + vec2<i32>(1, 0));
    let c2 = cell_at(b + vec2<i32>(0, 1));
    let c3 = cell_at(b + vec2<i32>(1, 1));
    let ts = array<i32, 4>(
        select(own.x, c0.x, c0.y == own.y),
        select(own.x, c1.x, c1.y == own.y),
        select(own.x, c2.x, c2.y == own.y),
        select(own.x, c3.x, c3.y == own.y),
    );
    var out: Ground;
    out.n = vec3<f32>(0.0, 1.0, 0.0);
    out.shine = 0.0;
    // water among the four nearest (on this level), and land; a top under the sea is its
    // floor, drawn dry (`fs_ground` puts the water over it)
    var tv = ts;
    let under = own.y < 0;
    var wet = false;
    var wt = -1;
    var dry = false;
    // the terrain drawn here, on the land
    var drawn = own.x;
    for (var k = 0; k < 4; k = k + 1) {
        if (!under && water_kind(tv[k]) > 0) {
            if (!wet) {
                wt = tv[k];
                wet = true;
            }
        } else {
            dry = true;
        }
    }
    // next to ground on level 0, a cell under the sea is water on its level (the sea's surface)
    var deeper = false;
    if (own.y == 0 && (c0.y < 0 || c1.y < 0 || c2.y < 0 || c3.y < 0)) {
        deeper = true;
        let cs = array<vec2<i32>, 4>(c0, c1, c2, c3);
        let at = array<vec2<i32>, 4>(b, b + vec2<i32>(1, 0), b + vec2<i32>(0, 1), b + vec2<i32>(1, 1));
        dry = false;
        for (var k = 0; k < 4; k = k + 1) {
            if (cs[k].y < 0) {
                if (!wet) {
                    wt = water_over(at[k], cs[k]);
                    wet = true;
                }
            } else if (water_kind(tv[k]) > 0) {
                if (!wet) {
                    wt = tv[k];
                    wet = true;
                }
            } else {
                dry = true;
            }
        }
    }
    // (none on the ground while an editor thins the water: the land drawn as it is)
    wet = wet && !water_thinned();
    if (wet) {
        // out on the water, or where it meets the land: the water's edge runs along the
        // shore's field, wavering; up a beach, the swash, and the water drawn back down it
        // between waves (`swash_edge`; only where the land shares the water's level: down a
        // cliff to deeper water there's no beach under it)
        let sh = shore_at(p);
        let d = sh.d + shore_wobble(pg);
        let kind = water_kind_of(wt);
        var edge = 0.0;
        var v: Vote;
        if (dry && d > -BACKWASH - 0.1) {
            v = vote(ts, f, pg, true);
            if (is_beach(v.bt) && !deeper) {
                edge = swash_edge(kind, pg, sh.land);
            }
        }
        if (!dry || d < edge) {
            // (water right at its surface: as deep as it's drawn, `surface_depth`)
            out = water(kind, wt, pg, min(d - edge, 0.0), sh.land, deep, smoothstep(0.0, 1.0, sh.abyss), SURFACE_DEPTH * g.world.z, mouth_at(p));
        } else {
            out = shaded(out, voted_shade(v, pg));
            if (is_beach(v.bt)) {
                out = swash(out.col, kind, wt, pg, d, sh.land);
            }
        }
    } else if (ts[0] == ts[1] && ts[1] == ts[2] && ts[2] == ts[3]) {
        // one terrain all around (most of the ground): no border to draw, no votes
        out = shaded(out, terrain_shade(ts[0], pg, 10.0));
        drawn = ts[0];
    } else {
        let v = vote(ts, f, pg, false);
        out = shaded(out, voted_shade(v, pg));
        drawn = v.bt;
    }
    // a beach a little further from the water (what's drawn there: a beach's sand reaches
    // into the cells round it), the swash reaching it: the water its cell is near, on its
    // own level (the field's fourth: that water's terrain, plus one; none on a floor under the
    // sea)
    if (!wet && !under && is_beach(drawn) && !water_thinned()) {
        let size = vec2<i32>(textureDimensions(shore)) - vec2<i32>(1, 1);
        let nt = i32(round(textureLoad(shore, clamp(own_cell + vec2<i32>(1, 1), vec2<i32>(0, 0), size), 0).a)) - 1;
        if (nt >= 0) {
            let sh = shore_at(p);
            out = swash(out.col, water_kind(nt), nt, pg, sh.d + shore_wobble(pg), sh.land);
        }
    }
    // shade at the foot of a cliff
    var shade = 1.0;
    if (cell_at(own_cell + vec2<i32>(0, -1)).y > own.y) { shade = shade * mix(0.62, 1.0, smoothstep(0.0, 0.7, fc.y)); }
    if (cell_at(own_cell + vec2<i32>(0, 1)).y > own.y) { shade = shade * mix(0.62, 1.0, smoothstep(0.0, 0.7, 1.0 - fc.y)); }
    if (cell_at(own_cell + vec2<i32>(-1, 0)).y > own.y) { shade = shade * mix(0.62, 1.0, smoothstep(0.0, 0.7, fc.x)); }
    if (cell_at(own_cell + vec2<i32>(1, 0)).y > own.y) { shade = shade * mix(0.62, 1.0, smoothstep(0.0, 0.7, 1.0 - fc.x)); }
    out.col = out.col * shade;
    return out;
}


@fragment
fn fs_map_shadow(i: MapOut) {
    if (textureSample(tex, samp, i.uv).a < 0.5) {
        discard;
    }
}

@vertex
fn vs_map_shadow(v: MapIn) -> MapOut {
    return shadowed(v);
}

// the indirect light's height pass (`gi.wgsl`): how high the point stands, seen from straight
// above (the depth keeps the highest), the cut-outs left out
@fragment
fn fs_height(i: MapOut) -> @location(0) vec4<f32> {
    if (textureSample(tex, samp, i.uv).a < 0.5) {
        discard;
    }
    return vec4<f32>(i.world.y, 0.0, 0.0, 1.0);
}

// a vertex of the map as the sun sees it
fn shadowed(v: MapIn) -> MapOut {
    var o: MapOut;
    let pos = swayed(v.pos + place.offset.xyz, v.wind);
    o.clip = g.light_view_proj * vec4<f32>(pos, 1.0);
    o.uv = v.uv;
    o.normal = v.normal;
    o.world = pos;
    o.light_pos = o.clip;
    o.color = v.color;
    o.toon = v.toon;
    return o;
}

// ---------------------------------------------------------------- grass copies

// a copy of a grass model (`grass.rs`), one to an instance: where its foot stands (the
// scene's space: drawn with the scene's own placement), its turn (radians about y, as
// `Mat4::from_rotation_y` turns), its size, and how dimmed its map is (0: not at all)
struct CopyIn {
    @location(6) at: vec3<f32>,
    @location(7) turn: f32,
    @location(8) scale: f32,
    @location(9) dim: f32,
};

// a vertex of the model as the copy has it: turned, sized and put down, its height above
// its foot as big as the copy (the wind bends a bigger one further), its colour dimmed with
// its map
fn copied(v: MapIn, c: CopyIn) -> MapIn {
    let s = sin(c.turn);
    let k = cos(c.turn);
    let p = v.pos * c.scale;
    var o = v;
    o.pos = c.at + vec3<f32>(k * p.x + s * p.z, p.y, k * p.z - s * p.x);
    o.normal = vec3<f32>(k * v.normal.x + s * v.normal.z, v.normal.y, k * v.normal.z - s * v.normal.x);
    o.wind = vec4<f32>(v.wind.xyz, min(v.wind.w * c.scale, 1.0));
    o.color = vec4<f32>(v.color.rgb * (1.0 - c.dim), v.color.a);
    return o;
}

@vertex
fn vs_grass(v: MapIn, c: CopyIn) -> MapOut {
    return mapped(copied(v, c));
}

@vertex
fn vs_grass_shadow(v: MapIn, c: CopyIn) -> MapOut {
    return shadowed(copied(v, c));
}

// ---------------------------------------------------------------- skinned models

struct SkinIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
    @location(4) joints: vec4<u32>,
    @location(5) weights: vec4<f32>,
    @location(6) toon: f32,
    @location(7) wind: vec4<f32>,
};

// each model's joint matrices (placed in the world already), at the draw's offset: in storage
// (WebGPU), or where a vertex shader reads none (WebGL 2) in a uniform buffer, as many as a
// uniform block holds there (16 KB: scene.rs's BONES_WINDOW), a joint past them read as the last
@group(3) @binding(0) var<storage, read> bones: array<mat4x4<f32>>;
const BONES_WINDOW: u32 = 256u;
@group(3) @binding(1) var<uniform> bones_uniform: array<mat4x4<f32>, BONES_WINDOW>;

fn skin(v: SkinIn) -> mat4x4<f32> {
    return bones[v.joints.x] * v.weights.x + bones[v.joints.y] * v.weights.y + bones[v.joints.z] * v.weights.z + bones[v.joints.w] * v.weights.w;
}

fn skin_uniform(v: SkinIn) -> mat4x4<f32> {
    let j = min(v.joints, vec4<u32>(BONES_WINDOW - 1u));
    return bones_uniform[j.x] * v.weights.x + bones_uniform[j.y] * v.weights.y + bones_uniform[j.z] * v.weights.z + bones_uniform[j.w] * v.weights.w;
}

// a vertex of a skinned model, posed by `m` (its joints' matrices, weighed)
fn posed(v: SkinIn, m: mat4x4<f32>) -> MapOut {
    let n = normalize((m * vec4<f32>(v.normal, 0.0)).xyz);
    let p = swayed((m * vec4<f32>(v.pos, 1.0)).xyz, v.wind);
    var o: MapOut;
    o.clip = g.view_proj * vec4<f32>(p, 1.0);
    o.uv = v.uv;
    o.normal = n;
    o.world = p;
    o.light_pos = g.light_view_proj * vec4<f32>(p + n * g.shadow.x, 1.0);
    o.color = v.color;
    o.toon = v.toon;
    return o;
}

// ... as the sun sees it
fn posed_shadow(v: SkinIn, m: mat4x4<f32>) -> MapOut {
    let p = swayed((m * vec4<f32>(v.pos, 1.0)).xyz, v.wind);
    var o: MapOut;
    o.clip = g.light_view_proj * vec4<f32>(p, 1.0);
    o.uv = v.uv;
    o.normal = v.normal;
    o.world = p;
    o.light_pos = o.clip;
    o.color = v.color;
    o.toon = v.toon;
    return o;
}

@vertex
fn vs_skinned(v: SkinIn) -> MapOut {
    return posed(v, skin(v));
}

@vertex
fn vs_skinned_shadow(v: SkinIn) -> MapOut {
    return posed_shadow(v, skin(v));
}

@vertex
fn vs_skinned_uniform(v: SkinIn) -> MapOut {
    return posed(v, skin_uniform(v));
}

@vertex
fn vs_skinned_uniform_shadow(v: SkinIn) -> MapOut {
    return posed_shadow(v, skin_uniform(v));
}

// ---------------------------------------------------------------- sprites and effects

struct SpriteIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) toon: f32,
};

struct SpriteOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) toon: f32,
};

@vertex
fn vs_sprite(v: SpriteIn) -> SpriteOut {
    var o: SpriteOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    o.world = v.pos;
    o.toon = v.toon;
    return o;
}

@vertex
fn vs_sprite_shadow(v: SpriteIn) -> SpriteOut {
    var o: SpriteOut;
    o.clip = g.light_view_proj * vec4<f32>(v.pos, 1.0);
    o.uv = v.uv;
    o.color = v.color;
    o.world = v.pos;
    o.toon = v.toon;
    return o;
}

// billboards: alpha-tested, tinted (a tint over 1 flashes them white), and lit by the
// lamps as if they faced them and up (they turn with the camera); a toon one gets the
// ink lines round it; a tint's alpha under 1 dithers it see-through (a creature dimmed a
// level or two from a diver)
@fragment
fn fs_sprite_cutout(i: SpriteOut) -> Solid {
    let c = textureSample(tex, samp, i.uv);
    if (c.a < 0.4 || i.color.a < dither(i.clip.xy)) {
        discard;
    }
    let n = normalize(vec3<f32>(0.0, 1.0, 0.0) + normalize(g.camera.xyz - i.world));
    var lamps = indirect(i.world, n);
    for (var k = 0; k < i32(g.light_count.x); k = k + 1) {
        lamps = lamps + lamp(k, i.world, n);
    }
    var o: Solid;
    o.color = vec4<f32>(fog(focus_dim(c.rgb * (i.color.rgb + lamps), i.world), i.world), 1.0);
    o.look = look(i.world, normalize(g.camera.xyz - i.world), i.toon);
    o.emit = vec4<f32>(0.0);
    return o;
}

@fragment
fn fs_sprite_shadow(i: SpriteOut) {
    if (textureSample(tex, samp, i.uv).a < 0.4) {
        discard;
    }
}

// discs, rings, orbs: blended (alpha or additive by the pipeline)
@fragment
fn fs_sprite_blend(i: SpriteOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv) * i.color;
    return vec4<f32>(c.rgb, c.a);
}

// ---------------------------------------------------------------- particles

// A particle (`scene::ParticleInstance`), drawn as a copy of a unit quad (`corner`: -0.5 to 0.5
// each way): turned to face as its batch says, as big as `size` (width and height, cells),
// turned in its own plane by `rotation` (radians, anticlockwise as it faces you), showing the
// part of its texture in `uv` (u0, v0, u1, v1: a flipbook's frame), tinted by `color` (linear,
// past 1 for what shines; its alpha how much of what's behind it covers). How its batch draws
// it, in `batch`: x which way it faces (0 the eye, 1 upright, 2 along its velocity, 3 flat on
// the ground), y its glow (the content's 0 to 4), z what else (`particle_flag`'s bits), w how
// soft its edges are (cells; 0: hard)
struct ParticleIn {
    @location(0) corner: vec2<f32>,
    @location(1) pos: vec3<f32>,
    @location(2) size: vec2<f32>,
    @location(3) rotation: f32,
    @location(4) velocity: vec3<f32>,
    @location(5) color: vec4<f32>,
    @location(6) uv: vec4<f32>,
    @location(7) batch: vec4<f32>,
};

// ... or as a copy of a mesh kept for particles: a vertex of the mesh (a map's: where, which way
// it faces, its uv, 0 to 1, and its colour), and the particle
struct ParticleMeshIn {
    @location(0) vertex: vec3<f32>,
    @location(8) vertex_normal: vec3<f32>,
    @location(9) vertex_uv: vec2<f32>,
    @location(10) vertex_color: vec4<f32>,
    @location(1) pos: vec3<f32>,
    @location(2) size: vec2<f32>,
    @location(3) rotation: f32,
    @location(4) velocity: vec3<f32>,
    @location(5) color: vec4<f32>,
    @location(6) uv: vec4<f32>,
    @location(7) batch: vec4<f32>,
};

// (`normal`: which way it faces for the lamps: a quad's as a billboard's, the eye's way and up;
// a mesh's its own, turned with it)
struct ParticleOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world: vec3<f32>,
    @location(3) batch: vec4<f32>,
    @location(4) normal: vec3<f32>,
};

// one of the bits of a particle's batch (`batch.z`, `scene::PARTICLE_*`): 1 added on, 2 lit, 4
// dithered while the pixelation is on
fn particle_flag(batch: vec4<f32>, bit: u32) -> bool {
    return (u32(round(batch.z)) & bit) != 0u;
}

// the way a particle's quad lies before it's turned in its own plane: along `right` and `up`
// (facing their cross), as its batch's facing says (`facing_code`, `batch.x`)
struct ParticleAxes {
    right: vec3<f32>,
    up: vec3<f32>,
};

fn particle_axes(pos: vec3<f32>, velocity: vec3<f32>, facing_code: f32) -> ParticleAxes {
    // the eye's right and up in the world (as `prepare` turns the glows to it)
    var a: ParticleAxes;
    a.right = normalize((g.inv_view_proj * vec4<f32>(1.0, 0.0, 0.0, 0.0)).xyz);
    a.up = normalize((g.inv_view_proj * vec4<f32>(0.0, 1.0, 0.0, 0.0)).xyz);
    let to_eye = g.camera.xyz - pos;
    let facing = i32(round(facing_code));
    if (facing == 1) {
        // upright: turned about the vertical alone, as the billboards are
        let level = vec3<f32>(to_eye.x, 0.0, to_eye.z);
        let toward = select(vec3<f32>(0.0, 0.0, 1.0), normalize(level), dot(level, level) > 1e-8);
        a.right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), toward));
        a.up = vec3<f32>(0.0, 1.0, 0.0);
    } else if (facing == 2) {
        // along its velocity, its top the way it goes, as wide as it's seen across it (facing
        // the eye while it's still, or coming straight at it)
        let across = cross(velocity, to_eye);
        if (dot(velocity, velocity) > 1e-8 && dot(across, across) > 1e-8) {
            a.up = normalize(velocity);
            a.right = normalize(cross(a.up, to_eye));
        }
    } else if (facing == 3) {
        // flat on the ground, its top to the north
        a.right = vec3<f32>(1.0, 0.0, 0.0);
        a.up = vec3<f32>(0.0, 0.0, -1.0);
    }
    return a;
}

// half of one of the scene's pixels as it's drawn (`retro_b.zw`: the pixelation's few big ones
// too) where a particle is, in the world: a particle is never under one across, so a spark far
// off doesn't flicker away as it moves (none behind the eye)
fn particle_least(pos: vec3<f32>) -> f32 {
    let c = g.view_proj * vec4<f32>(pos, 1.0);
    if (c.w <= 0.0001) {
        return 0.0;
    }
    let eye_right = normalize((g.inv_view_proj * vec4<f32>(1.0, 0.0, 0.0, 0.0)).xyz);
    let pixels = length((g.view_proj * vec4<f32>(eye_right, 0.0)).xy * g.retro_b.zw * 0.5) / c.w;
    return 0.5 / max(pixels, 0.000001);
}

// which way a billboard faces for the lamps (as `fs_sprite_cutout` lights one): the eye's way
// and up
fn billboard_normal(world: vec3<f32>) -> vec3<f32> {
    let n = vec3<f32>(0.0, 1.0, 0.0) + normalize(g.camera.xyz - world);
    return select(vec3<f32>(0.0, 1.0, 0.0), normalize(n), dot(n, n) > 1e-6);
}

@vertex
fn vs_particle(v: ParticleIn) -> ParticleOut {
    let axes = particle_axes(v.pos, v.velocity, v.batch.x);
    // (a particle of no size stays none)
    let extent = select(max(v.size * 0.5, vec2<f32>(particle_least(v.pos))), vec2<f32>(0.0), v.size <= vec2<f32>(0.0));
    let q = v.corner * extent * 2.0;
    let sn = sin(v.rotation);
    let cs = cos(v.rotation);
    let turned = vec2<f32>(q.x * cs - q.y * sn, q.x * sn + q.y * cs);
    let world = v.pos + axes.right * turned.x + axes.up * turned.y;
    var o: ParticleOut;
    o.clip = g.view_proj * vec4<f32>(world, 1.0);
    o.uv = vec2<f32>(mix(v.uv.x, v.uv.z, v.corner.x + 0.5), mix(v.uv.w, v.uv.y, v.corner.y + 0.5));
    o.color = v.color;
    o.world = world;
    o.batch = v.batch;
    o.normal = billboard_normal(world);
    return o;
}

// a particle as a copy of a mesh: turned as its quad would be (the mesh's x along the quad's
// right, y its up, z toward the eye, then turned in that plane by `rotation`), but on the
// ground standing as it's modelled (its y up, its z south: a ring flat, a dome on its rim),
// turned about the vertical (anticlockwise from above, as a quad flat on the ground turns); as
// big every way as the particle is wide (never under one of the scene's pixels), its uv over
// the particle's part of the texture, its colour times the particle's
@vertex
fn vs_particle_mesh(v: ParticleMeshIn) -> ParticleOut {
    let axes = particle_axes(v.pos, v.velocity, v.batch.x);
    let sn = sin(v.rotation);
    let cs = cos(v.rotation);
    let right = axes.right * cs + axes.up * sn;
    let up = axes.up * cs - axes.right * sn;
    let toward = cross(axes.right, axes.up);
    let ground = i32(round(v.batch.x)) == 3;
    let mesh_y = select(up, toward, ground);
    let mesh_z = select(toward, -up, ground);
    let scale = select(max(v.size.x, 2.0 * particle_least(v.pos)), 0.0, v.size.x <= 0.0);
    let world = v.pos + (right * v.vertex.x + mesh_y * v.vertex.y + mesh_z * v.vertex.z) * scale;
    var o: ParticleOut;
    o.clip = g.view_proj * vec4<f32>(world, 1.0);
    o.uv = mix(v.uv.xy, v.uv.zw, v.vertex_uv);
    o.color = v.color * v.vertex_color;
    o.world = world;
    o.batch = v.batch;
    o.normal = right * v.vertex_normal.x + mesh_y * v.vertex_normal.y + mesh_z * v.vertex_normal.z;
    return o;
}

// how bright a particle is drawn by its glow (the content's 0 to 4, a terrain's scale): its
// colour times the glow as it is, as a terrain's is (the palette holds a quarter of a terrain's
// glow and `own_look` draws its colour times that times 4.0), so a particle of glow 2 is as
// bright in the scene's colour as a terrain of glow 2 at night, in the same colour; under 1 an
// ordinary colour, drawn as it is
fn particle_shine(glow: f32) -> f32 {
    return max(glow, 1.0);
}

// what lights a lit particle, as a billboard is lit (`fs_sprite_cutout`): the pictures' tint
// (the time of day's, `scene::Lighting::tint`, so a white one is as bright as a billboard), the
// lamps as it faces them and the indirect light
fn particle_light(world: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var light = g.tint.rgb + indirect(world, n);
    for (var k = 0; k < i32(g.light_count.x); k = k + 1) {
        light = light + lamp(k, world, n);
    }
    return light;
}

// a particle's colour (its texture's times its own) as drawn: times its glow; lit (bit 2, never
// an added one), by `particle_light`, what glows of it shining on whatever the light (as a
// glowing terrain's does), dimmed outside an editor's focus
fn particle_lit(i: ParticleOut, c: vec3<f32>) -> vec3<f32> {
    if (particle_flag(i.batch, 2u)) {
        let n = select(vec3<f32>(0.0, 1.0, 0.0), normalize(i.normal), dot(i.normal, i.normal) > 1e-8);
        return focus_dim(c * (particle_light(i.world, n) + i.batch.y), i.world);
    }
    return c * particle_shine(i.batch.y);
}

// the looks the solid pass wrote (`look`), for the particles drawn over what's solid (their
// soft edges): a group of its own, those passes writing no looks
@group(3) @binding(3) var particle_looks: texture_2d<u32>;

// how much of a particle drawn over what's solid shows at its pixel, by its soft edges
// (`batch.w`, cells; none: all of it): fading out over that far in front of what's solid behind
// it, as far off as the looks say (read as `look_at` reads them); all of it where nothing is
fn particle_soft(i: ParticleOut) -> f32 {
    let soft = i.batch.w;
    if (soft <= 0.0) {
        return 1.0;
    }
    let size = vec2<i32>(textureDimensions(particle_looks));
    let v = textureLoad(particle_looks, clamp(vec2<i32>(i.clip.xy), vec2<i32>(0, 0), size - vec2<i32>(1, 1)), 0);
    let k = 1.0 - f32(v.y) / 65535.0;
    return clamp((k * k * LOOK_FAR - distance(i.world, g.camera.xyz)) / soft, 0.0, 1.0);
}

// whether a particle's coverage is drawn whole or not at all, by the 4 x 4 dither (as a cut-out
// one's see-through), so its edges stay crisp in the pixelation's big pixels: a dithered
// batch's (bit 4), while the pixelation is on
fn particle_dithered(i: ParticleOut) -> bool {
    return particle_flag(i.batch, 4u) && g.retro_a.x > 0.5;
}

// the blended and the added particles, in the see-through pass: the texture times the colour
// times the glow (lit as `particle_lit` says), its alpha how much of what's behind it covers
// (less by its soft edges; whole or none where it's dithered); in the fog what's added fades
// out by as much as the fog leaves of it and what's blended takes the fog's colour, so a spark
// far off doesn't stay white
@fragment
fn fs_particle(i: ParticleOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv) * i.color;
    var a = c.a * particle_soft(i);
    if (particle_dithered(i)) {
        if (a < dither(i.clip.xy)) {
            discard;
        }
        a = 1.0;
    }
    if (particle_flag(i.batch, 1u)) {
        return vec4<f32>(c.rgb * particle_shine(i.batch.y) * (1.0 - fog_share(i.world)), a);
    }
    return vec4<f32>(fog(particle_lit(i, c.rgb), i.world), a);
}

// the cut-out particles, in the solid pass after the billboards: cut out where the texture's
// alpha is under 0.4, the colour's alpha dithering them see-through (as `fs_sprite_cutout`),
// lit as `particle_lit` says and fogged; their look a billboard's (never toon), what glows of
// them shining (as `particle_glow`; its alpha 0, a blade's: the indirect light's screen term
// counts it)
@fragment
fn fs_particle_cutout(i: ParticleOut) -> Solid {
    let t = textureSample(tex, samp, i.uv);
    if (t.a < 0.4 || i.color.a < dither(i.clip.xy)) {
        discard;
    }
    let c = t.rgb * i.color.rgb;
    var o: Solid;
    o.color = vec4<f32>(fog(particle_lit(i, c), i.world), 1.0);
    o.look = look(i.world, normalize(g.camera.xyz - i.world), 0.0);
    o.emit = vec4<f32>(particle_glow(c, i.batch.y), 0.0);
    return o;
}

// what a particle adds to what shines: its colour times its glow (nothing at glow 0, as a
// terrain's), at most 4 a channel, so it blooms as a terrain of that glow does whatever the
// threshold
fn particle_glow(rgb: vec3<f32>, glow: f32) -> vec3<f32> {
    return min(rgb * glow, vec3<f32>(4.0));
}

// the glowing blended and added particles again, into what shines, added on (their own pass
// after the see-through one): their glow times their coverage, and the coverage as alpha, which
// the blend takes the ground's 1 down by (`1 - a`): the indirect light's screen term counts a
// pixel's shine times `1 - a`, so where a spark covers the ground it counts the spark's glow,
// the ground's own glow under it too (counted twice there: accepted, only under glowing
// particles), and nowhere the texture leaves see-through (a round glow's corners); its coverage
// the colour's (by its soft edges, dithered as it is)
@fragment
fn fs_particle_emit(i: ParticleOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, i.uv) * i.color;
    var cover = clamp(c.a * particle_soft(i), 0.0, 1.0);
    if (particle_dithered(i)) {
        if (cover < dither(i.clip.xy)) {
            discard;
        }
        cover = 1.0;
    }
    return vec4<f32>(particle_glow(c.rgb, i.batch.y) * cover, cover);
}

// ---------------------------------------------------------------- the blit

struct BlitOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blit(@builtin(vertex_index) i: u32) -> BlitOut {
    var o: BlitOut;
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    o.clip = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    o.uv = vec2<f32>(x, y);
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// the looks the solid things wrote (see `look`), what shines of them (`Solid::emit`), and the
// bloom: that blurred, half the picture's size, read smoothly
@group(1) @binding(4) var looks: texture_2d<u32>;
@group(1) @binding(5) var emit_tex: texture_2d<f32>;
@group(1) @binding(6) var bloom_tex: texture_2d<f32>;
@group(1) @binding(7) var bloom_samp: sampler;

// the picture's colours to the screen's range: the exposure, then a tone map. The soft one
// (0) keeps the colours as they are up to 0.8 and bends what's brighter under 1, so a glow
// and a lamp's hot spot keep their hue where a clamp would white them out; the filmic one (1,
// an ACES fit) has a film's contrast and shoulder over the whole range.
fn tone_mapped(c: vec3<f32>) -> vec3<f32> {
    let x = max(c * g.tone.x, vec3<f32>(0.0));
    if (g.tone.z > 0.5) {
        let m = x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14);
        return clamp(m, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let knee = 0.8;
    let over = max(x - knee, vec3<f32>(0.0));
    return min(x, vec3<f32>(knee)) + (1.0 - knee) * (1.0 - exp(-over / (1.0 - knee)));
}

struct Look {
    toon: bool,
    dist: f32,
    n: vec3<f32>,
};

fn look_at(p: vec2<i32>) -> Look {
    let size = vec2<i32>(textureDimensions(looks));
    let v = textureLoad(looks, clamp(p, vec2<i32>(0, 0), size - vec2<i32>(1, 1)), 0);
    var l: Look;
    l.toon = v.x == 1u;
    let k = 1.0 - f32(v.y) / 65535.0;
    l.dist = k * k * LOOK_FAR;
    l.n = unocta(vec2<f32>(f32(v.z), f32(v.w)) / 65535.0 * 2.0 - 1.0);
    return l;
}

// how much ink a pixel of the scene gets, and how far the ink's surface is: a band
// `toon_c.z` pixels wide round what's toon, outside it, where it stands in front of what's
// behind it (its outline; soft at its outer edge), and a pixel-wide line where its surface
// folds sharply (its creases)
fn ink(p: vec2<i32>) -> vec2<f32> {
    let width = max(g.toon_c.z, 0.5);
    let reach = i32(ceil(width + 0.5));
    let me = look_at(p);
    var nearest = 99.0;
    var near = me.dist;
    let dirs = array<vec2<i32>, 8>(
        vec2<i32>(1, 0), vec2<i32>(0, 1), vec2<i32>(-1, 0), vec2<i32>(0, -1),
        vec2<i32>(1, 1), vec2<i32>(-1, -1), vec2<i32>(1, -1), vec2<i32>(-1, 1),
    );
    for (var k = 0; k < 8; k = k + 1) {
        let step = select(1.0, 1.41421, k >= 4);
        for (var s = 1; s <= reach; s = s + 1) {
            let d = f32(s) * step;
            if (d >= nearest) {
                break;
            }
            let o = look_at(p + dirs[k] * s);
            // the nearer of the two owns the edge, if it's toon
            if (o.toon && o.dist < me.dist - g.toon_d.w * o.dist - 0.02) {
                nearest = d;
                near = min(near, o.dist);
                break;
            }
        }
    }
    var amount = clamp(width + 0.5 - nearest, 0.0, 1.0);
    // in the pixelation's big pixels an edge is inked whole or not at all: its softening (a
    // pixel wide) would be all there is of a line a pixel wide, grey instead of ink
    if (g.retro_a.x > 0.5) {
        amount = select(0.0, 1.0, nearest <= width + 0.01);
    }
    if (me.toon && g.toon_e.x <= 1.0) {
        for (var k = 0; k < 2; k = k + 1) {
            let o = look_at(p + dirs[k]);
            if (o.toon && abs(o.dist - me.dist) < g.toon_d.w * me.dist + 0.05 && dot(o.n, me.n) < g.toon_e.x) {
                amount = 1.0;
            }
        }
    }
    return vec2<f32>(amount, near);
}

// the light in steps (`toon_e.z` of them, even to the eye), over the whole picture: its
// brightness only, so the colours stay; each step's edge as soft as `toon_e.w` says
fn color_steps(c: vec3<f32>) -> vec3<f32> {
    let n = g.toon_e.z;
    let l = max(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.00001);
    let k = pow(l, 1.0 / 2.2) * n;
    let f = fract(k);
    let s = max(g.toon_e.w, 0.002);
    let q = clamp((floor(k) + 0.5 + smoothstep(1.0 - s, 1.0, f)) / n, 0.0, 1.0);
    return min(c * (pow(q, 2.2) / l), vec3<f32>(1.0));
}

// how much a cloud shades a point of the world: the clouds drift with the wind, and a point
// is under one where the way to the sun meets their layer. Their shadow is cast from their
// height over the ground's lowest, whatever the point's own: real clouds are so high that a
// step of the ground doesn't move them (cast from the point's own height, a level's step
// made a seam of every cliff). They morph slowly as they go: each layer of their noise
// drifts its own way through them, and a slow swirl bends them all.
fn cloud_shade(p: vec3<f32>) -> f32 {
    let sun = normalize(g.sun_dir.xyz);
    let up = g.clouds_b.z / max(sun.y, 0.2);
    let base = (p.xz + sun.xz * up - g.clouds_b.xy) * g.clouds_a.y;
    let m = g.clouds_b.w;
    let swirl = vec2<f32>(noise(base * 0.45 + vec2<f32>(m * 0.5, 1.7)), noise(base * 0.45 + vec2<f32>(5.2, 3.1 - m * 0.45))) - 0.5;
    let q = base + swirl * 1.2;
    let layers = (noise(q + vec2<f32>(m * 0.6, -m * 0.2)) * 0.5
        + noise(q * 2.03 + vec2<f32>(17.1 - m * 0.9, 4.3 + m * 0.5)) * 0.25
        + noise(q * 4.1 + vec2<f32>(31.7 + m * 1.3, 8.9 + m * 1.1)) * 0.125) / 0.875;
    // spread out (clear clouds, clear sky between), a broader one making some places cloudier
    // than others
    let n = clamp((layers - 0.5) * 2.4 + 0.5 + (noise(q * 0.31 + vec2<f32>(5.3 + m * 0.15, 5.3)) - 0.5) * 0.35, 0.0, 1.0);
    let edge = 1.0 - g.clouds_a.z;
    return smoothstep(edge - g.clouds_a.w, edge + g.clouds_a.w, n);
}

// the clouds' shadows on what a pixel shows: where it is in the world (from its distance,
// the look's), darker where a cloud is over it, the more so where it's in the light (what's
// already in shade or dark keeps its colour)
fn clouds_over(c: vec3<f32>, uv: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    let me = look_at(vec2<i32>(uv * size));
    if (me.dist >= LOOK_FAR * 0.99) {
        return c; // the sky
    }
    let far = g.inv_view_proj * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let ray = normalize(far.xyz / far.w - g.camera.xyz);
    let shade = cloud_shade(g.camera.xyz + ray * me.dist);
    let lit = smoothstep(0.02, 0.18, dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)));
    return c * (1.0 - g.clouds_a.x * shade * lit);
}

fn from_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// where a pixel of the screen looks in the scene: at itself; in the old handhelds' pixels
// (the scene drawn that small), at the middle of the big pixel it's in
fn scene_uv(uv: vec2<f32>) -> vec2<f32> {
    if (g.retro_a.x < 0.5) {
        return uv;
    }
    let cell = floor(uv * g.retro_b.xy / g.retro_a.x);
    return (cell + 0.5) / vec2<f32>(textureDimensions(tex));
}

// the handhelds' colours: 15 bits of them, 32 steps a channel as the screen shows it
fn color_depth(c: vec3<f32>) -> vec3<f32> {
    let n = g.retro_a.w;
    return from_srgb(floor(to_srgb(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0))) * n + 0.5) / n);
}

// an LCD's colours, as the user's emulator Pipit has them (its video/color.rs): the GBA's
// screen by the "gba-color" transform (Pokefan531 and hunterk: dimmed, the channels mixed in
// linear light, each row summing to 1 so white stays white), the GBC's as Gambatte mixes
// them (on the screen's values)
fn lcd_colors(c: vec3<f32>) -> vec3<f32> {
    if (g.retro_a.y < 1.5) {
        let l = c * 0.94;
        let m = vec3<f32>(dot(vec3<f32>(0.82, 0.24, -0.06), l), dot(vec3<f32>(0.125, 0.665, 0.21), l), dot(vec3<f32>(0.195, 0.075, 0.73), l));
        return clamp(m, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let s = to_srgb(clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)));
    return from_srgb(vec3<f32>(dot(vec3<f32>(13.0, 2.0, 1.0), s) / 16.0, dot(vec3<f32>(0.0, 3.0, 1.0), s) / 4.0, dot(vec3<f32>(3.0, 2.0, 11.0), s) / 16.0));
}

// the gaps between an LCD's pixels: each big pixel's edges a little darker (where they're
// big enough to show)
fn lcd_grid(uv: vec2<f32>) -> f32 {
    let k = g.retro_a.x;
    if (k < 3.5 || g.retro_a.z <= 0.0) {
        return 1.0;
    }
    let f = fract(uv * g.retro_b.xy / k);
    let d = min(f, vec2<f32>(1.0) - f) * k;
    return 1.0 - g.retro_a.z * (1.0 - smoothstep(0.0, 1.0, min(d.x, d.y)));
}

// the scene as the screen shows it at `screen_uv`: the bloom over it, exposed and tone
// mapped to the screen's range, the clouds' shadows over it, in colour steps if asked, with
// the toon look's ink lines over it (faded by the fog); in the old handhelds' pixels and
// colours if asked
fn picture(screen_uv: vec2<f32>) -> vec3<f32> {
    let uv = scene_uv(screen_uv);
    var c = textureSampleLevel(tex, samp, uv, 0.0).rgb;
    if (g.tone.y > 0.0) {
        c = c + textureSampleLevel(bloom_tex, bloom_samp, uv, 0.0).rgb * g.tone.y;
    }
    c = tone_mapped(c);
    if (g.clouds_a.x > 0.001) {
        c = clouds_over(c, uv, vec2<f32>(textureDimensions(looks)));
    }
    if (g.toon_e.z > 0.5) {
        c = color_steps(c);
    }
    if (g.toon_e.y > 0.5) {
        let size = vec2<f32>(textureDimensions(looks));
        let e = ink(vec2<i32>(uv * size));
        if (e.x > 0.0) {
            let f = smoothstep(g.fog_color.w, g.params.x, e.y);
            c = mix(c, g.toon_d.rgb, e.x * g.toon_c.w * (1.0 - f));
        }
    }
    if (g.retro_a.w > 0.5) {
        c = color_depth(c);
    }
    if (g.retro_a.y > 0.5) {
        c = lcd_colors(c);
    }
    return c;
}

// the scene to the screen, an LCD's gaps over it if asked
@fragment
fn fs_blit(i: BlitOut) -> @location(0) vec4<f32> {
    let c = picture(i.uv) * lcd_grid(i.uv);
    if (g.params.z > 0.5) {
        return vec4<f32>(to_srgb(c), 1.0);
    }
    return vec4<f32>(c, 1.0);
}

// ---------------------------------------------------------------- frosted glass

// a blurred copy of the picture, small, for the HUD's frosted buttons (egui draws it behind
// them): the picture as the screen has it, then blurred across, then down. Its values are
// the screen's (sRGB), which is what egui takes.
@fragment
fn fs_frost(i: BlitOut) -> @location(0) vec4<f32> {
    return vec4<f32>(to_srgb(clamp(picture(i.uv), vec3<f32>(0.0), vec3<f32>(1.0))), 1.0);
}

// nine texels along `step`, weighed as a bell (sigma two texels)
fn frost_blur(uv: vec2<f32>, step: vec2<f32>) -> vec4<f32> {
    let w = array<f32, 5>(0.2042, 0.1802, 0.1238, 0.0663, 0.0276);
    var c = textureSampleLevel(tex, samp, uv, 0.0).rgb * w[0];
    for (var k = 1; k < 5; k = k + 1) {
        let o = step * f32(k);
        c = c + (textureSampleLevel(tex, samp, uv + o, 0.0).rgb + textureSampleLevel(tex, samp, uv - o, 0.0).rgb) * w[k];
    }
    return vec4<f32>(c, 1.0);
}

@fragment
fn fs_frost_x(i: BlitOut) -> @location(0) vec4<f32> {
    return frost_blur(i.uv, vec2<f32>(1.0 / f32(textureDimensions(tex).x), 0.0));
}

@fragment
fn fs_frost_y(i: BlitOut) -> @location(0) vec4<f32> {
    return frost_blur(i.uv, vec2<f32>(0.0, 1.0 / f32(textureDimensions(tex).y)));
}

// ---------------------------------------------------------------- the bloom

// What shines bleeds into what's round it: what the solid things wrote as shining (the
// ground's glow, the blades', a lamp's), and whatever of the picture is brighter than
// `tone.w`, taken at half the picture's size, then blurred by a chain of halvings and
// doublings (Kawase's dual filter: each step a few smooth taps), the doublings added up on
// the way back; the blit adds the result (`picture`).

// the chain's first: what shines (at most 4 a channel: particles heaped on one spot add up
// past it, a glowing terrain never does), and what's too bright, at half size (the colour
// and what shines bound with a smooth sampler)
@fragment
fn fs_bloom_first(i: BlitOut) -> @location(0) vec4<f32> {
    let e = min(textureSampleLevel(emit_tex, samp, i.uv, 0.0).rgb, vec3<f32>(4.0));
    let c = textureSampleLevel(tex, samp, i.uv, 0.0).rgb;
    let over = max(c - vec3<f32>(g.tone.w), vec3<f32>(0.0));
    return vec4<f32>(e + over, 1.0);
}

// halved: the middle and the four corners of the texel it's over
@fragment
fn fs_bloom_down(i: BlitOut) -> @location(0) vec4<f32> {
    let o = 0.5 / vec2<f32>(textureDimensions(tex));
    var c = textureSampleLevel(tex, samp, i.uv, 0.0).rgb * 4.0;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(-o.x, -o.y), 0.0).rgb;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(o.x, -o.y), 0.0).rgb;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(-o.x, o.y), 0.0).rgb;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(o.x, o.y), 0.0).rgb;
    return vec4<f32>(c / 8.0, 1.0);
}

// doubled: eight taps round it, the diagonals twice (added onto the finer level)
@fragment
fn fs_bloom_up(i: BlitOut) -> @location(0) vec4<f32> {
    let o = 1.0 / vec2<f32>(textureDimensions(tex));
    var c = textureSampleLevel(tex, samp, i.uv + vec2<f32>(-2.0 * o.x, 0.0), 0.0).rgb;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(2.0 * o.x, 0.0), 0.0).rgb;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(0.0, -2.0 * o.y), 0.0).rgb;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(0.0, 2.0 * o.y), 0.0).rgb;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(-o.x, -o.y), 0.0).rgb * 2.0;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(o.x, -o.y), 0.0).rgb * 2.0;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(-o.x, o.y), 0.0).rgb * 2.0;
    c = c + textureSampleLevel(tex, samp, i.uv + vec2<f32>(o.x, o.y), 0.0).rgb * 2.0;
    return vec4<f32>(c / 12.0, 1.0);
}
