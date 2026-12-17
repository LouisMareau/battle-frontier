// The wind and the water in the built site, on a made-up map served in the bundle (the sea on
// a sandy coast to the west, a lake with a beach, tall grass, trees): inland water lands its
// small waves (their foam) on the shore the wind blows to, not the other; the sea's waves are
// rougher when the wind blows to the land than out to sea, and roll in either way; the tall
// grass and the trees sway in the wind and stand still when it's calm; a sheet made two-sided
// (a leaf with its back a hair under it) flutters as one, its back never coming through on top;
// the clouds' shadows drift
// the way the wind blows, morph as they go, and run on across a cliff; the Post-processing
// window's Wind section sets it (the way, the strength, the gusts), back to the defaults too;
// the Ground tool under the water (deep sea, shallow sea, a sunken lake, the shore): the pointer
// picks the floor cell it's over, never the water's surface, and the brush's mark shows on that
// floor through the water; the water over its floor: no line where water right at its surface
// meets deeper water, the floor bluer the deeper, the caustics moving on it, the Abyss dark
// (water-floor-*.png); the inland ripples round a lake's island as fine 180 cells from the
// world's middle as near it (water-ripples-*.png); at a beach in the default breeze, the
// shore's broken foam line going out and back slowly (never jittering), the water's edge drawn
// back down the beach and coming up it, wetting the sand well up it (water-shore-swash-*.png); the
// sea's waves and the inland ripples bigger where a gust goes by, near the world's middle and 180
// cells off, barely changing with no gusts, the waves no faster for it (water-gusts-*.png); water at its surface: its sand bevelled down to deeper water, its edge seen once (no light band across its face), and on the map's edge bevelled down as the land beside it, with no step at their seam (water-shore-bevel.png, water-shore-face.png, water-shore-seam.png); the sea's crests no further apart 5 to 8 cells from the shore than out at sea (water-sea-crests.png); the sea mirroring the sky with no line where water at its surface meets deeper water seen slanting (water-floor-sea-slant.png), the sun's streak on it in steps and wider in the wind (water-sun-streak-*.png, the old glint's water-sun-glint.png), no sky on its foam (water-mirror-foam*.png); foam on the open sea where its waves squeeze the water, staying a moment after a crest has gone by (water-open-foam*.png); the sea's surface moved by its waves, no sky showing through it on the stair of shallows seen low, rising and falling against a cliff (water-waves-sky*.png, water-waves-cliff*.png); at a river's mouth, the river's water turning into the sea's with no line where they meet, its colour seen from above across the 2-cell band either way (water-mouth.png; the sea's swell fading out across the band is pinned by shore.rs's own test, not here). With --webgl, the page without WebGPU (WebGL 2; the menu waited for
// longer). Screenshots to screenshots/water-*.png (the pick's water-pick-*.png,
// water-webgl-pick-*.png). Exits 1 when something fails. ANGLE=vulkan in the environment runs
// WebGL 2 on ANGLE's Vulkan (on a machine where its D3D11 hangs the page before the menu).
//     node tools/watercheck.mjs [--webgl]
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';
import { floorMap } from './watermaps.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
mkdirSync(shots, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const webgl = process.argv.includes('--webgl');
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: the sea (oceanic) west of a wavy coast of sand, a lake (inland) with sand on its
// east side, tall grass, trees
const W = 40;
const H = 30;
const terrain = [];
for (let z = 0; z < H; z++) {
  let row = '';
  for (let x = 0; x < W; x++) {
    const coast = 9 + Math.round(2.2 * Math.sin(z * 0.45) + 1.2 * Math.sin(z * 1.3 + 1));
    const lake = Math.hypot((x - 26) / 1.2, z - 11);
    let c = 'g';
    if (x < coast) c = 'o';
    else if (x < coast + 3) c = 's';
    else if (lake < 5) c = 'w';
    else if (lake < 7 && x > 25) c = 's';
    else if (x >= 30 && z >= 20 && z < 28) c = 't';
    row += c;
  }
  terrain.push(row);
}
const props = [[18, 4, 'round_tree'], [20, 6, 'pine_tree'], [16, 7, 'round_tree'], [21, 20, 'bush'], [23, 21, 'flowers'], [34, 6, 'leaf_sheet']].map(([x, z, prop]) => ({ prop, at: [x + 0.5, z + 0.5], level: 0 }));
// a leaf made two-sided, as models' leaves are: a sheet, its back a hair under it (a sphere
// squashed 0.012 thick: its upper half facing up, its lower half down), fluttering all it can,
// on a stem
const leafSheet = {
  id: 'leaf_sheet', name: 'Leaf sheet', category: 'flora', footprint: [3, 3], height: 3.0, blocks: false,
  parts: [{ shape: 'cylinder', size: [0.1, 2.99, 0.1], at: [0, 0, 0], color: '#7a5434' }, { shape: 'sphere', size: [3.0, 0.012, 3.0], at: [0, 2.985, 0], color: '#5aab48' }],
  wind: { sway: 0, flutter: 1.0 },
};
const map = { id: 'water_test', name: 'Water test', width: W, height: H, legend: { g: 'grass', s: 'sand', w: 'water', o: 'ocean', t: 'tall_grass' }, terrain, props };
let wind = { direction: 90, strength: 0.7, gusts: 0.3 };
// no clouds' shadows unless a part asks for them (they'd darken what's measured); never colour
// steps (they'd band it)
let clouds = { cloud_shadow: 0 };
// for the clouds: a grass map, lowland west, a plateau east (a level up), and the same all
// lowland
const cliffMap = {
  id: 'cloud_test', name: 'Cloud test', width: 40, height: 30, legend: { g: 'grass' },
  terrain: Array.from({ length: 30 }, () => 'g'.repeat(40)), levels: Array.from({ length: 30 }, () => '0'.repeat(20) + '1'.repeat(20)),
};
const flatMap = { ...cliffMap, id: 'cloud_flat', name: 'Cloud flat', levels: Array.from({ length: 30 }, () => '0'.repeat(40)) };
// for the Ground tool's pick: deep sea (-4, '%') x 0-5, shallow sea (-1, '!') x 6-8, a sandy
// shore (0) x 9-10, grass beyond, a sunken lake (water at -2, '#') x 16-19 z 6-10
const pickMap = { id: 'pick_test', name: 'Pick test', width: 30, height: 20, legend: { g: 'grass', n: 'sand', o: 'ocean', w: 'water' }, terrain: [], levels: [] };
for (let z = 0; z < pickMap.height; z++) {
  const cells = Array.from({ length: pickMap.width }, (_, x) => (x <= 5 ? 'o%' : x <= 8 ? 'o!' : x <= 10 ? 'n0' : x >= 16 && x <= 19 && z >= 6 && z <= 10 ? 'w#' : 'g0'));
  pickMap.terrain.push(cells.map((c) => c[0]).join(''));
  pickMap.levels.push(cells.map((c) => c[1]).join(''));
}
// for the water over its floor: `floorMap` (watermaps.mjs, which perf.mjs times too)
// for the inland ripples by a turning shore: the same round lake (water at -2, a sand ring, an
// island of sand in its middle) twice, near the world's middle (z 12) and 180 cells further
// (z 192), grass round them
const RIPPLE_LAKES = [12, 192];
const rippleMap = { id: 'ripple_test', name: 'Ripple test', width: 30, height: 206, legend: { g: 'grass', s: 'sand', w: 'water' }, terrain: [], levels: [] };
for (let z = 0; z < rippleMap.height; z++) {
  let t = '';
  let l = '';
  for (let x = 0; x < rippleMap.width; x++) {
    const r = Math.min(...RIPPLE_LAKES.map((cz) => Math.hypot(x + 0.5 - 15, z + 0.5 - cz)));
    const wet = r >= 2.5 && r < 9;
    t += wet ? 'w' : r < 10.5 ? 's' : 'g';
    l += wet ? '#' : '0';
  }
  rippleMap.terrain.push(t);
  rippleMap.levels.push(l);
}
// for the water under the gusts: the sea (oceanic, 8 down: no floor showing) to a straight
// beach at z 40, grass, a lake (inland, 8 down) at z 48-67 and the same lake 180 cells further
// (z 228-247), 110 cells wide (a few gust fronts across it)
const GUST_LAKES = [48, 228];
const gustMap = { id: 'gust_test', name: 'Gust test', width: 110, height: 252, legend: { g: 'grass', s: 'sand', o: 'ocean', w: 'water' }, terrain: [], levels: [] };
for (let z = 0; z < gustMap.height; z++) {
  const [c, l] = z < 40 ? ['o', '*'] : z < 43 ? ['s', '0'] : GUST_LAKES.some((z0) => z >= z0 && z < z0 + 20) ? ['w', '*'] : ['g', '0'];
  gustMap.terrain.push(c.repeat(gustMap.width));
  gustMap.levels.push(l.repeat(gustMap.width));
}
// for the sea's surface moved by its waves against a cliff: the sea 6 down (x 0-39), a cliff
// of grass 3 up east of it
const waveMap = { id: 'wave_test', name: 'Wave test', width: 60, height: 40, legend: { g: 'grass', o: 'ocean' }, terrain: [], levels: [] };
for (let z = 0; z < waveMap.height; z++) {
  waveMap.terrain.push('o'.repeat(40) + 'g'.repeat(20));
  waveMap.levels.push('('.repeat(40) + '3'.repeat(20));
}
// for a river's mouth (5k): sand x 0-1, the river (inland, at level 0) north of a staircase
// (z < 26 + x / 3, a step every 3 cells, as rivers are painted), the sea (oceanic, 2 down) south
// of it; down x 12.5 the river is z 0-29, the sea from z 30 (the map's middle, where opening it
// clicks, 10 cells up the river: out of the blend's reach)
const MOUTH_X = 12.5;
const MOUTH_Z = 30;
const mouthMap = { id: 'mouth_test', name: 'Mouth test', width: 24, height: 40, legend: { s: 'sand', w: 'water', o: 'ocean' }, terrain: [], levels: [] };
for (let z = 0; z < mouthMap.height; z++) {
  const cells = Array.from({ length: mouthMap.width }, (_, x) => (x < 2 ? 's0' : z < 26 + Math.floor(x / 3) ? 'w0' : 'o#'));
  mouthMap.terrain.push(cells.map((c) => c[0]).join(''));
  mouthMap.levels.push(cells.map((c) => c[1]).join(''));
}
// the views of the waves' part (5j): the stair of shallows slanting low, the cliff from the sea
const STAIR_VIEW = 'view:12,6,14,90,15';
const CLIFF_VIEW = 'view:38,20,4,270,15';
// a level's height, as the world says
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/water_test.json'] = map;
  bundle.files['maps/cloud_test.json'] = cliffMap;
  bundle.files['maps/cloud_flat.json'] = flatMap;
  bundle.files['maps/pick_test.json'] = pickMap;
  bundle.files['maps/floor_test.json'] = floorMap;
  bundle.files['maps/ripple_test.json'] = rippleMap;
  bundle.files['maps/gust_test.json'] = gustMap;
  bundle.files['maps/wave_test.json'] = waveMap;
  bundle.files['maps/mouth_test.json'] = mouthMap;
  bundle.files['props/leaf_sheet.json'] = leafSheet;
  const world = bundle.files['settings/world.json'];
  // a level of ground: half a floor (a character and room above it)
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  world.wind = wind;
  world.toon = Object.assign(world.toon ?? {}, { color_steps: 0 }, clouds);
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9503, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${process.env.ANGLE ?? 'd3d11'}`, '--enable-unsafe-webgpu'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(250);
};
const at = async (name) => (await data(name)).split(',').map(Number);
const press = async (name) => {
  const [x, y] = await at(name);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(300);
};
// where a point of the world is on the screen
const screen = async (x, z, y = 0) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
// the map open in the editor, the wind (and the clouds) as given, the grid off
const open = async (w, c = { cloud_shadow: 0 }, id = 'water_test') => {
  wind = w;
  clouds = c;
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
  await cmd(`map:${id}`);
  await browser.waitFor(`document.body.dataset.map === ${JSON.stringify(id)} && document.body.dataset.loading === "0"`, { timeout: 30000, what: 'the test map' });
  await sleep(1500);
  // the asset browser closed (it comes open, along the bottom): the view as these steps knew it
  if ((await data('layout')).includes('assets=bottom')) {
    await press('uiAssets');
    await sleep(400);
  }
  const [x0, y0, x1, y1] = (await data('viewrect')).split(',').map(Number);
  view = { x0: x0 + 20, y0: y0 + 20, x1: x1 - 20, y1: y1 - 20 };
  await browser.click(700, 450);
  await browser.key('g');
};
// how much of a box round a point of the screen is foam (near white), and how much changed
// between two pictures
const foam = (img, [cx, cy], r) => {
  let n = 0;
  let all = 0;
  for (let y = Math.round(cy - r); y < cy + r; y++) {
    for (let x = Math.round(cx - r); x < cx + r; x++) {
      const i = (y * img.width + x) * 4;
      const [R, G, B] = [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]];
      all++;
      // (the sand's B and the water's R stay under it)
      if (Math.min(R, G, B) > 185) n++;
    }
  }
  return n / all;
};
const changed = (a, b, [cx, cy], r) => {
  let n = 0;
  let all = 0;
  for (let y = Math.round(cy - r); y < cy + r; y++) {
    for (let x = Math.round(cx - r); x < cx + r; x++) {
      const i = (y * a.width + x) * 4;
      all++;
      if (Math.abs(a.rgba[i] - b.rgba[i]) + Math.abs(a.rgba[i + 1] - b.rgba[i + 1]) + Math.abs(a.rgba[i + 2] - b.rgba[i + 2]) > 30) n++;
    }
  }
  return n / all;
};
// a picture's light in blocks of 8 by 8 pixels, over the 3D view
const BLOCK = 8;
// (the editor's: its `viewrect`, less a margin, as each map opens)
let view = { x0: 270, y0: 70, x1: 1150, y1: 850 };
const blocks = (img) => {
  const w = Math.floor((view.x1 - view.x0) / BLOCK);
  const h = Math.floor((view.y1 - view.y0) / BLOCK);
  const out = new Float32Array(w * h);
  for (let by = 0; by < h; by++) {
    for (let bx = 0; bx < w; bx++) {
      let sum = 0;
      for (let y = 0; y < BLOCK; y++) {
        for (let x = 0; x < BLOCK; x++) {
          const i = ((view.y0 + by * BLOCK + y) * img.width + view.x0 + bx * BLOCK + x) * 4;
          sum += img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
        }
      }
      out[by * w + bx] = sum / (BLOCK * BLOCK);
    }
  }
  return { w, h, l: out };
};
// how far (in pixels) the second picture's light is moved from the first's: the shift that
// matches them best
const shift = (a, b, reach = 14) => {
  let best = [0, 0, Infinity];
  for (let dy = -reach; dy <= reach; dy++) {
    for (let dx = -reach; dx <= reach; dx++) {
      let sum = 0;
      let n = 0;
      for (let y = reach; y < a.h - reach; y++) {
        for (let x = reach; x < a.w - reach; x++) {
          sum += Math.abs(a.l[y * a.w + x] - b.l[(y + dy) * a.w + x + dx]);
          n++;
        }
      }
      if (sum / n < best[2]) best = [dx * BLOCK, dy * BLOCK, sum / n];
    }
  }
  return best;
};

// foam round a point, summed over a few moments (the waves come and go)
const foamOver = async (point, r, name) => {
  let sum = 0;
  for (let k = 0; k < 4; k++) {
    const img = await browser.pixels(k === 0 && name ? join(shots, `water-${name}.png`) : undefined);
    sum += foam(img, point, r);
    await sleep(700);
  }
  return sum / 4;
};

try {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });

  // 1. inland: the wind blows east; its small waves land on the lake's east shore
  await open({ direction: 90, strength: 0.7, gusts: 0.3 });
  check('the wind as the world says', (await data('wind')) === '90 0.70 0.30', await data('wind'));
  await cmd('view:26,11,30,0,89');
  await sleep(1500);
  const east = await screen(31.6, 11);
  const west = await screen(20.4, 11);
  const inView = ([x, y]) => x > 270 && x < 1150 && y > 60 && y < 860;
  check('  both shores in the view', inView(east) && inView(west), `${east} ${west}`);
  // a cell on the screen
  const r = Math.abs(east[0] - west[0]) / 11.2;
  const downwind = await foamOver(east, r, 'lake');
  const upwind = await foamOver(west, r);
  check('inland: foam where the wind lands its waves (east), little where it leaves (west)', downwind > upwind * 1.5 && downwind > 0.02, `${(downwind * 100).toFixed(1)}% vs ${(upwind * 100).toFixed(1)}%`);
  // the lake ripples
  const a = await browser.pixels();
  await sleep(1000);
  const b = await browser.pixels();
  check('  its water moves', changed(a, b, await screen(26, 11), r * 2) > 0.05);

  // 2. the sea: its waves rougher when the wind blows to the land (east) than out to sea
  await cmd('view:10,15,22,0,89');
  await sleep(1500);
  const coast = await screen(8.5, 15);
  check('  the coast in the view', inView(coast), `${coast}`);
  const onshore = await foamOver(coast, r * 1.5, 'sea-onshore');
  const c1 = await browser.pixels();
  await sleep(1000);
  const c2 = await browser.pixels();
  check('the sea rolls in', changed(c1, c2, coast, r * 1.5) > 0.05);
  await open({ direction: 270, strength: 0.7, gusts: 0.3 });
  await cmd('view:10,15,22,0,89');
  await sleep(1500);
  const offshore = await foamOver(coast, r * 1.5, 'sea-offshore');
  check('  rougher with the wind blowing to the land than out to sea', onshore > offshore * 1.2, `${(onshore * 100).toFixed(1)}% vs ${(offshore * 100).toFixed(1)}%`);
  const d1 = await browser.pixels();
  await sleep(1000);
  const d2 = await browser.pixels();
  check('  and it rolls in still, the wind against it', changed(d1, d2, coast, r * 1.5) > 0.03);

  // 3. the tall grass and the trees sway in the wind, and stand still in the calm
  const sway = async () => {
    await cmd('view:33,24,10,0,40');
    await sleep(1500);
    const g = await screen(33.5, 24);
    const p = await browser.pixels();
    await sleep(900);
    const q = await browser.pixels();
    // (the round tree, real size: its crown, 7 cells up, the camera back far enough to see it)
    await cmd('view:18,6,26,0,40');
    await sleep(1500);
    const t = await screen(18.5, 4.5, 7);
    const s = await browser.pixels();
    await sleep(900);
    const u = await browser.pixels();
    return [changed(p, q, g, 120), changed(s, u, t, 120)];
  };
  await open({ direction: 90, strength: 0.7, gusts: 0.3 });
  const [grass, trees] = await sway();
  await open({ direction: 90, strength: 0, gusts: 0 });
  const [calmGrass, calmTrees] = await sway();
  check('the tall grass sways in the wind', grass > 0.06 && grass > calmGrass * 3, `${(grass * 100).toFixed(1)}% vs ${(calmGrass * 100).toFixed(1)}% calm`);
  check('  the trees too', trees > 0.01 && trees > calmTrees * 3, `${(trees * 100).toFixed(1)}% vs ${(calmTrees * 100).toFixed(1)}% calm`);

  // 3b. a sheet made two-sided flutters as one: seen from above in a strong wind, its top stays
  // on top (its faces moved apart along their facings, the back came up through it in bands,
  // in the shade: the dark patches models' leaves had)
  await open({ direction: 90, strength: 1, gusts: 0 });
  await cmd('view:34.5,6.5,12,0,89');
  await sleep(1500);
  const [lx0] = await screen(33, 6.5, 3);
  const [lx1] = await screen(36, 6.5, 3);
  const sheet = await screen(34.5, 6.5, 3);
  // (its middle: towards its rim its two halves meet, too close for the depth to part them)
  const half = Math.abs(lx1 - lx0) * 0.2;
  const dims = [];
  for (let k = 0; k < 8; k++) {
    const img = await browser.pixels(k === 0 ? join(shots, 'water-leaf.png') : undefined);
    const lights = [];
    for (let y = Math.round(sheet[1] - half); y < sheet[1] + half; y++) {
      for (let x = Math.round(sheet[0] - half); x < sheet[0] + half; x++) {
        const i = (y * img.width + x) * 4;
        lights.push(img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11);
      }
    }
    // in the shade, against its top in the sun (the brightest tenth of it)
    const lit = [...lights].sort((a, b) => a - b)[Math.floor(lights.length * 0.9)];
    dims.push(lights.filter((l) => l < lit * 0.8).length / lights.length);
    await sleep(200);
  }
  check("a sheet made two-sided (a leaf's back a hair under it) flutters as one, its back never coming through", Math.max(...dims) < 0.03,
    `dark ${dims.map((d) => `${(d * 100).toFixed(0)}%`).join(' ')} of its top, frame by frame`);

  // 4. the clouds' shadows drift the way the wind blows (east, then south), and morph as they
  // go (with no drift at all, they still change); cast from their own height, they run on
  // across a cliff (cast from the ground's, a level's step shifted them, a seam along it)
  const heavy = { cloud_shadow: 0.8, cloud_cover: 0.5, cloud_size: 9.5, cloud_speed: 1.5 };
  const drift = async (direction) => {
    await open({ direction, strength: 0, gusts: 0 }, heavy, 'cloud_test');
    await cmd('view:10,15,24,0,89');
    await sleep(1200);
    const [ox, oy] = await screen(10, 15);
    const [ex, ey] = await screen(11, 15);
    const [sx, sy] = await screen(10, 16);
    const a = blocks(await browser.pixels(join(shots, `water-clouds-${direction}.png`)));
    await sleep(1000);
    const b = blocks(await browser.pixels());
    const [dx, dy] = shift(a, b, 24);
    // the way the wind blows, on the screen
    const way = direction === 90 ? [ex - ox, ey - oy] : [sx - ox, sy - oy];
    const len = Math.hypot(...way) * Math.hypot(dx, dy);
    return [dx, dy, len > 0 ? (dx * way[0] + dy * way[1]) / len : 0];
  };
  const [cx, cy, eastward] = await drift(90);
  check("the clouds' shadows drift the way the wind blows: east", eastward > 0.9 && Math.hypot(cx, cy) > 24, `moved ${cx},${cy} px, ${eastward.toFixed(2)} along the wind`);
  const [qx, qy, southward] = await drift(180);
  check('  and south', southward > 0.9 && Math.hypot(qx, qy) > 24, `moved ${qx},${qy} px, ${southward.toFixed(2)} along the wind`);
  await open({ direction: 90, strength: 0, gusts: 0 }, { ...heavy, cloud_speed: 0 }, 'cloud_test');
  await cmd('view:10,15,24,0,89');
  await sleep(1200);
  const still0 = await browser.pixels();
  await sleep(300);
  const still1 = await browser.pixels();
  await sleep(14000);
  const later = await browser.pixels();
  const centre = await screen(10, 15);
  const moment = changed(still0, still1, centre, 300);
  const morphed = changed(still0, later, centre, 300);
  check('  with no drift, they morph (slowly)', morphed > 0.02 && morphed > moment * 5, `${(morphed * 100).toFixed(1)}% changed in 14 s, ${(moment * 100).toFixed(1)}% in 0.3 s`);
  // a plateau a level up has the shadows the same ground has with no cliff at all (a flat
  // copy of the map, at the same moment: no drift, the morph slow); cast from the ground's
  // own height, a level's step moved them along the sun's way, a seam along it (some three
  // cells at 17:30)
  const still = { ...heavy, cloud_speed: 0 };
  const picture = async (id) => {
    await open({ direction: 90, strength: 0, gusts: 0 }, still, id);
    await cmd('period:17:30');
    await cmd('view:20,15,24,0,89');
    await sleep(1500);
    return browser.pixels(join(shots, `water-${id}.png`));
  };
  const flat = await picture('cloud_flat');
  const stepped = await picture('cloud_test');
  // where the ground (or the plateau's top) is on the screen: seen near enough straight down,
  // a level plane's points are where three of them say
  const plane = async (y) => {
    const [o, ex, ez] = [await screen(20, 15, y), await screen(24, 15, y), await screen(20, 19, y)];
    return (x, z) => [0, 1].map((k) => o[k] + ((ex[k] - o[k]) * (x - 20) + (ez[k] - o[k]) * (z - 15)) / 4);
  };
  const [ground, top] = [await plane(0), await plane(levelHeight)];
  const inside = ([px, py]) => px > view.x0 + 2 && px < view.x1 - 2 && py > view.y0 + 2 && py < view.y1 - 2;
  // the light round a point, 3 by 3 pixels
  const lum = (img, [px, py]) => {
    let sum = 0;
    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) {
        const i = ((Math.round(py) + dy) * img.width + Math.round(px) + dx) * 4;
        sum += img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
      }
    }
    return sum / 9;
  };
  let apart = 0;
  const lights = [];
  for (let z = 9.5; z <= 20.5; z += 0.5) {
    for (let x = 21; x <= 25.5; x += 0.5) {
      const [a, b] = [ground(x, z), top(x, z)];
      if (!inside(a) || !inside(b)) continue;
      const l = lum(flat, a);
      apart += Math.abs(lum(stepped, b) - l);
      lights.push(l);
    }
  }
  const n = Math.max(lights.length, 1);
  const mean = lights.reduce((sum, l) => sum + l, 0) / n;
  const spread = lights.reduce((sum, l) => sum + Math.abs(l - mean), 0) / n;
  check('  cast from their own height: a plateau has the shadows its ground would have with no cliff', lights.length > 100 && spread > 6 && apart / n < spread * 0.3, `${(apart / n).toFixed(1)} apart, the shadows' own spread ${spread.toFixed(1)} (${lights.length} points)`);

  // 5. the Ground tool under the water: the pointer on a floor cell's middle (seen through the
  // water) picks that cell and its level, a right-click picks its terrain and level, and the
  // brush's mark shows there (the light round it, 8 moments with the pointer on it against 8
  // with it on a cell far off: the waves come and go; on the deep sea the water's tint leaves
  // the mark some +20, and the bare sea's light wanders by up to 8 between 4 moments)
  await open({ direction: 90, strength: 0.7, gusts: 0.3 }, { cloud_shadow: 0 }, 'pick_test');
  await browser.key('2');
  check('the Ground tool, painting', (await data('tool')) === 'ground' && (await data('groundmode')) === 'paint', `${await data('tool')} ${await data('groundmode')}`);
  await cmd('view:13,11,36,0,55');
  await sleep(1200);
  const glow = (img, [px, py], r = 5) => {
    let sum = 0;
    for (let dy = -r; dy <= r; dy++) {
      for (let dx = -r; dx <= r; dx++) {
        const i = ((Math.round(py) + dy) * img.width + Math.round(px) + dx) * 4;
        sum += img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
      }
    }
    return sum / (2 * r + 1) ** 2;
  };
  const glowOver = async (point, name) => {
    let sum = 0;
    for (let k = 0; k < 8; k++) {
      sum += glow(await browser.pixels(k === 0 && name ? join(shots, `water-${webgl ? 'webgl-' : ''}pick-${name}.png`) : undefined), point);
      await sleep(300);
    }
    return sum / 8;
  };
  const away = await screen(24.5, 16.5);
  for (const [name, x, z, level, terrain] of [['deep', 3, 9, -4, 'ocean'], ['shallow', 7, 9, -1, 'ocean'], ['lake', 17, 8, -2, 'water'], ['shore', 9, 9, 0, 'sand']]) {
    const p = await screen(x + 0.5, z + 0.5, level * levelHeight);
    await browser.move(...p);
    await sleep(350);
    const under = await data('groundcell');
    check(`${name} (${x}, ${z} at ${level}): the pointer on its floor picks it`, under === `${x},${z},${level}`, under);
    // (its own level picked: no outline of a level to rise or sink to, over the mark)
    await browser.click(...p, 'right');
    await sleep(400);
    check(`  a right-click picks its terrain and level`, (await data('terrain')) === terrain && (await data('level')) === String(level), `${await data('terrain')} ${await data('level')}`);
    // (after a right-click the pointer's next moves aren't hovering: a click on the status bar
    // first, then back on the cell)
    await browser.click(700, 889);
    await browser.move(...p);
    await sleep(400);
    const on = await glowOver(p, `${name}-mark`);
    await browser.move(...away);
    await sleep(400);
    const off = await glowOver(p, name === 'deep' ? 'no-mark' : undefined);
    check(`  the brush's mark shows on it${level < 0 ? ', through the water' : ''}`, on - off > 12, `light ${on.toFixed(1)} with the pointer on it, ${off.toFixed(1)} off (+${(on - off).toFixed(1)})`);
  }

  // 5b. the water over its floor (seen from straight above, at noon, in the calm): no line where
  // water right at its surface (level 0) meets a deeper cell (within FLOOR_STEP each channel,
  // a fifth of a cell either side, the waves' and caustics' coming and going averaged out over
  // 4 moments); the floor bluer the deeper it is (blue over red rising from 1 to 3 to 5 levels
  // down); the caustics moving on a floor a level down (more of it changing between two
  // moments than where the floor is gone, 8 down, under the same water: its own waves alone),
  // and nothing on the dry grass; the Abyss dark (darker than the water 5 down, and dim)
  await open({ direction: 90, strength: 0, gusts: 0 }, { cloud_shadow: 0 }, 'floor_test');
  await cmd('period:12:00');
  await browser.move(1200, 650);
  const FLOOR_STEP = 20;
  const box = (imgs, [cx, cy], r) => {
    const s = [0, 0, 0];
    let n = 0;
    for (const img of imgs) {
      for (let y = Math.round(cy) - r; y <= Math.round(cy) + r; y++) {
        for (let x = Math.round(cx) - r; x <= Math.round(cx) + r; x++) {
          const i = (y * img.width + x) * 4;
          s[0] += img.rgba[i];
          s[1] += img.rgba[i + 1];
          s[2] += img.rgba[i + 2];
          n++;
        }
      }
    }
    return s.map((v) => Math.round(v / n));
  };
  const light = ([r, g, b]) => r * 0.3 + g * 0.59 + b * 0.11;
  const moments = async (name) => {
    const imgs = [];
    for (let k = 0; k < 4; k++) {
      imgs.push(await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}floor-${name}.png`) : undefined));
      await sleep(250);
    }
    return imgs;
  };
  for (const [name, z] of [['sea', 6], ['lake', 30]]) {
    await cmd(`view:14,${z},30,0,89`);
    await sleep(2500);
    const imgs = await moments(name);
    const at = async (x) => box(imgs, await screen(x, z + 0.5, 0), x === 7.8 || x === 8.5 ? 3 : 6);
    const [shallow, deeper] = [await at(7.8), await at(8.5)];
    const step = Math.max(...shallow.map((v, k) => Math.abs(v - deeper[k])));
    check(`the ${name}: no line where water at its surface meets a deeper cell`, step <= FLOOR_STEP, `${shallow} at its surface, ${deeper} a level down (${step} apart, at most ${FLOOR_STEP})`);
    const bands = [await at(9.5), await at(12.5), await at(16.5)];
    const blue = bands.map(([r, , b]) => b / Math.max(r, 1));
    check(`  bluer the deeper (1, 3, 5 levels down)`, blue[0] < blue[1] && blue[1] < blue[2], `${bands.map((c) => `(${c})`).join(' ')}: blue/red ${blue.map((v) => v.toFixed(2)).join(', ')}`);
    if (name === 'lake') {
      // (two moments 0.4 s apart, 4 times: how much of a box changed, on the floor a level down,
      // where the floor is gone, and on the grass)
      const spots = [await screen(9, z + 0.5, -levelHeight), await screen(24.5, z + 0.5, 0), await screen(14, 22, 0)];
      const moved = [0, 0, 0];
      for (let k = 0; k < 4; k++) {
        const a = await browser.pixels();
        await sleep(400);
        const b = await browser.pixels();
        spots.forEach((p, j) => (moved[j] += changed(a, b, p, 14) / 4));
      }
      const [floor, gone, grass] = moved;
      check('  the caustics move on the floor under it', floor > 0.05 && floor > gone * 2, `${(floor * 100).toFixed(1)}% of the floor a level down changed, ${(gone * 100).toFixed(1)}% where it's gone`);
      check('  and not on the dry grass', grass < 0.01, `${(grass * 100).toFixed(1)}%`);
    }
    if (name === 'sea') {
      await cmd('view:18,16,30,0,89');
      await sleep(2500);
      const deep = await moments('abyss');
      // (its middle, against the sea 8 down west of it, its floor gone, under the same waves)
      const abyss = box(deep, await screen(19, 16, 0), 8);
      const open8 = box(deep, await screen(11.5, 16, 0), 8);
      const five = bands[2];
      check('  the Abyss stays dark', light(abyss) < light(five) * 0.75 && light(abyss) < light(open8), `(${abyss}), light ${light(abyss).toFixed(1)}; the sea 8 down beside it ${light(open8).toFixed(1)}, 5 down ${light(five).toFixed(1)}`);
    }
  }
  // (and seen slanting, pitch 40, where the water mirrors more of the sky: both sides mirror
  // it alike, `mirrored` in `layered`, so it adds no line: the step from water at its surface
  // to the deeper cell (that one darker, the slanting view crossing more water to its floor)
  // no more than MIRROR_STEP a channel over the same step with the sky not mirrored, `waves:1`
  // (the sky's wash over both makes it smaller, if anything)
  {
    const MIRROR_STEP = 6;
    await cmd('view:14,6,24,0,40');
    await sleep(2500);
    const steps = [];
    for (const waves of [2, 1]) {
      await cmd(`waves:${waves}`);
      await sleep(1000);
      const imgs = await moments(waves === 2 ? 'sea-slant' : 'sea-slant-alone');
      const [shallow, deeper] = [box(imgs, await screen(7.8, 6.5, 0), 3), box(imgs, await screen(8.5, 6.5, 0), 3)];
      steps.push({ shallow, deeper, step: shallow.map((v, k) => v - deeper[k]) });
    }
    await cmd('waves:4');
    const [mirror, alone] = steps;
    const over = Math.max(...mirror.step.map((v, k) => Math.abs(v) - Math.abs(alone.step[k])));
    check('  seen slanting, the sky it mirrors adds no line there', over <= MIRROR_STEP, `${mirror.shallow} at its surface, ${mirror.deeper} a level down mirroring the sky (${mirror.step}), ${alone.shallow} and ${alone.deeper} not (${alone.step}): ${over} more at most, at most ${MIRROR_STEP}`);
  }

  // 5c. the inland ripples by a turning shore keep their spacing anywhere in the world: the
  // same lake (seen from straight above, the wind strong, no gusts) near the world's middle
  // and 180 cells off has as many light/dark steps between neighbouring pixels over it, within
  // a quarter (a stroke phase along a way that turned packed its strokes into hairlines far
  // out: many times more)
  await open({ direction: 90, strength: 0.7, gusts: 0 }, { cloud_shadow: 0 }, 'ripple_test');
  const steps = (img, [x0, y0], [x1, y1]) => {
    let n = 0;
    let all = 0;
    const lum = (x, y) => {
      const i = (y * img.width + x) * 4;
      return img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
    };
    for (let y = Math.round(Math.min(y0, y1)); y < Math.max(y0, y1) - 1; y++) {
      for (let x = Math.round(Math.min(x0, x1)); x < Math.max(x0, x1) - 1; x++) {
        const l = lum(x, y);
        if (Math.abs(l - lum(x + 1, y)) > 8) n++;
        if (Math.abs(l - lum(x, y + 1)) > 8) n++;
        all += 2;
      }
    }
    return n / all;
  };
  const rippleSteps = [];
  for (const cz of RIPPLE_LAKES) {
    await cmd(`view:15,${cz},34,0,89`);
    await sleep(2500);
    const [a, b] = [await screen(8, cz - 7), await screen(22, cz + 7)];
    let sum = 0;
    for (let k = 0; k < 4; k++) {
      sum += steps(await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}ripples-${cz}.png`) : undefined), a, b) / 4;
      await sleep(300);
    }
    rippleSteps.push(sum);
  }
  const [nearSteps, farSteps] = rippleSteps;
  const ratio = farSteps / Math.max(nearSteps, 1e-6);
  check('the inland ripples by a turning shore keep their spacing far from the world\'s middle', nearSteps > 0.005 && ratio > 0.75 && ratio < 1.33, `${(nearSteps * 100).toFixed(1)}% of neighbouring pixels a step apart at z ${RIPPLE_LAKES[0]}, ${(farSteps * 100).toFixed(1)}% at z ${RIPPLE_LAKES[1]} (${ratio.toFixed(2)}x, within a quarter)`);

  // 5d. the shore at the default breeze (0.2, blowing east onto the lake's sandy east shore),
  // along lines across it over some 7 s: the broken foam line out on the water goes out and
  // back slowly, turning no more than about twice a wave (some 5 s; on the wind's quick laps it
  // jittered to and fro, more than twice a second), and the water's edge draws back down the
  // beach and comes up it, wetting the sand well up it (how far the waterline moves, how far up
  // from its lowest the water and the wet sand reach)
  await open({ direction: 90, strength: 0.2, gusts: 0 });
  await cmd('view:32,11.5,9,0,89');
  // (the pointer off the view: the cell it's over is marked)
  await browser.move(1250, 700);
  await sleep(2500);
  const ROWS = [10.5, 11, 11.5, 12, 12.5];
  const rows = [];
  for (const z of ROWS) rows.push([await screen(30.0, z), await screen(34.8, z)]);
  // along the line across the shore: where the water ends (its foam, its sheet over the sand
  // and the shallows over their floor: grey to blue, never as warm as the sand), and how far
  // past it the sand isn't dry (darker or less warm than the dry sand at the line's end)
  const SAMPLES = 240;
  const line = (img, [[sx0, sy0], [sx1, sy1]]) => {
    const px = (k) => {
      const t = k / SAMPLES;
      const x = Math.round(sx0 + (sx1 - sx0) * t);
      const y = Math.round(sy0 + (sy1 - sy0) * t);
      let [r, g, b] = [0, 0, 0];
      for (let dy = -2; dy <= 2; dy++) {
        const i = ((y + dy) * img.width + x) * 4;
        r += img.rgba[i] / 5;
        g += img.rgba[i + 1] / 5;
        b += img.rgba[i + 2] / 5;
      }
      return [r, g, b];
    };
    const at = Array.from({ length: SAMPLES + 1 }, (_, k) => px(k));
    const dry = at.slice(Math.round(SAMPLES * 0.92)).reduce((s, c) => s.map((v, j) => v + c[j] / (at.length - Math.round(SAMPLES * 0.92))), [0, 0, 0]);
    const lum = ([r, g, b]) => r * 0.3 + g * 0.59 + b * 0.11;
    const cellOf = (k) => 30.0 + (4.8 * k) / SAMPLES;
    let k = 0;
    while (k < SAMPLES && at[k][0] - at[k][2] < 40) k++;
    const waterline = cellOf(k);
    // the outermost foam (near white) on the water
    const out = at.slice(0, k).findIndex((c) => Math.min(...c) > 215);
    while (k < SAMPLES && (lum(at[k]) < lum(dry) * 0.94 || at[k][0] - at[k][2] < dry[0] - dry[2] - 12)) k++;
    return [waterline, cellOf(k), out >= 0 ? cellOf(out) : null];
  };
  const lines = [];
  const start = Date.now();
  let shot = 0;
  while (Date.now() - start < 7000) {
    const img = await browser.pixels(Date.now() - start > shot * 1750 && shot < 4 ? join(shots, `water-${webgl ? 'webgl-' : ''}shore-swash-${shot++}.png`) : undefined);
    lines.push(rows.map((row) => line(img, row)));
    await sleep(150);
  }
  const seconds = (Date.now() - start) / 1000;
  // the foam line's turns, row by row where it shows all along (no gap on the row): each time
  // it heads the other way by more than a twentieth of a cell; the middle row's count (a gap
  // drifting onto a row puts its outermost foam on the shore's line for a moment)
  const rates = [];
  for (let r = 0; r < ROWS.length; r++) {
    const at = lines.map((l) => l[r][2]);
    if (at.some((x) => x === null)) continue;
    let turns = 0;
    let heading = 0;
    let mark = at[0];
    for (const x of at) {
      if (Math.abs(x - mark) < 0.05) continue;
      const way = Math.sign(x - mark);
      if (heading && way !== heading) turns++;
      heading = way;
      mark = x;
    }
    rates.push(turns / seconds);
  }
  const rate = rates.length ? [...rates].sort((a, b) => a - b)[Math.floor(rates.length / 2)] : Infinity;
  check('the shore\'s foam goes out and back slowly, never jittering', lines.length >= 12 && rate <= 0.8, `its broken line turning ${rate.toFixed(2)} times a second on the middle row (${rates.map((x) => x.toFixed(2)).join(', ')}; ${rates.length} rows of ${ROWS.length} with it all along)`);
  const waterlines = lines.map((l) => l[2][0]);
  const lowest = Math.min(...waterlines);
  const travel = Math.max(...waterlines) - lowest;
  const reachUp = Math.max(...lines.map((l) => l[2][1])) - lowest;
  check('the water\'s edge draws back down the beach and comes up it', lines.length >= 12 && travel >= 0.5, `the waterline moved ${travel.toFixed(2)} cells over ${lines.length} frames`);
  check('  wetting the sand well up the beach', reachUp >= 0.6, `water and wet sand ${reachUp.toFixed(2)} cells up from the lowest waterline`);

  // 5d2. the sets' damp sand (the same beach and lines, over 24 s: more than a set's 15): every
  // third swash goes further, and the sand it wet stays darker than dry a while after. Row by
  // row: how far the water's edge comes up each swash (its peaks: the usual reach their
  // middle, the sets' their highest, at least a tenth of a cell further), and the sand between
  // the two darker than the dry sand further up (x 33.3 to 33.6, past every swash) by 3% and
  // more where the water isn't on it (the strip over the water's edge, at least half of it
  // bare: a usual swash peaking a little over the middle one never cuts the damp spell in
  // two), for at least 5 s on most rows (the lines' own dry sand, at their end, lies off the
  // view: `line` sees no wet sand past the water's edge)
  {
    const lumOf = (img, [[sx0, sy0], [sx1, sy1]], x) => {
      const t = (x - 30.0) / 4.8;
      const [px, py] = [Math.round(sx0 + (sx1 - sx0) * t), Math.round(sy0 + (sy1 - sy0) * t)];
      let s = 0;
      for (let dy = -2; dy <= 2; dy++) {
        const i = ((py + dy) * img.width + px) * 4;
        s += (img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11) / 5;
      }
      return s;
    };
    const XS = Array.from({ length: 81 }, (_, k) => 32.0 + k * 0.02);
    const frames = [];
    const start2 = Date.now();
    let shot2 = 0;
    while (Date.now() - start2 < 24000) {
      const img = await browser.pixels(Date.now() - start2 > shot2 * 4000 && shot2 < 6 ? join(shots, `water-${webgl ? 'webgl-' : ''}shore-damp-${shot2++}.png`) : undefined);
      frames.push({ t: (Date.now() - start2) / 1000, rows: rows.map((row) => ({ edge: line(img, row)[0], sand: XS.map((x) => lumOf(img, row, x)), dry: [33.3, 33.4, 33.5, 33.6].reduce((s, x) => s + lumOf(img, row, x) / 4, 0) })) });
      await sleep(250);
    }
    const per = rows.map((_, r) => {
      const edges = frames.map((f) => f.rows[r].edge);
      const low = Math.min(...edges);
      const peaks = edges.filter((e, k) => k > 0 && k + 1 < edges.length && e >= edges[k - 1] && e >= edges[k + 1] && e > low + 0.5);
      const usual = [...peaks].sort((a, b) => a - b)[Math.floor(peaks.length / 2)] ?? low;
      const set = Math.max(...edges);
      const strip = XS.map((x, k) => [x, k]).filter(([x]) => x > usual + 0.03 && x < set - 0.03).map(([, k]) => k);
      let [longest, from] = [0, null];
      for (const f of frames) {
        const fr = f.rows[r];
        const bare = strip.filter((k) => XS[k] > fr.edge + 0.05);
        const dark = bare.length ? bare.reduce((s, k) => s + fr.sand[k], 0) / bare.length / fr.dry : 1;
        if (dark <= 0.97 && strip.length && bare.length * 2 >= strip.length) {
          from ??= f.t;
          longest = Math.max(longest, f.t - from);
        } else from = null;
      }
      return { usual, set, longest };
    });
    const further = per.filter((p) => p.set - p.usual >= 0.1).length;
    const damp = [...per.map((p) => p.longest)].sort((a, b) => a - b)[Math.floor(per.length / 2)];
    check('  a set\'s swash goes further and leaves the sand damp past the usual reach for 5 s and more', frames.length >= 40 && further >= 3 && damp >= 5, `damp ${damp.toFixed(1)} s on the middle row (${per.map((p) => `${p.longest.toFixed(1)} s, reach ${p.usual.toFixed(2)} to ${p.set.toFixed(2)}`).join('; ')}; ${frames.length} frames over 24 s)`);
  }

  // 5e. the water under the gusts (the wind east, strong; seen from straight above): with gusts
  // its waves and ripples bigger where a front goes by, so a column's contrast (32-px blocks'
  // light's spread, averaged across the wind, where a front is long) comes and goes over 12
  // moments 0.6 s apart (the fronts go by at some 11 cells a second) at least a quarter more
  // than with none, on the sea, on a lake and on the same lake 180 cells further; with none
  // it barely comes and goes; and the sea's waves roll in as fast either way (how far they
  // went down the picture between moments 0.2 s apart, each less the moments' mean: what
  // stays, the bands, never matched)
  const GB = 32;
  const columns = (img, [x0, y0, x1, y1]) => {
    const w = Math.floor((x1 - x0) / GB);
    const h = Math.floor((y1 - y0) / GB);
    const cols = new Float64Array(w);
    for (let bx = 0; bx < w; bx++) {
      for (let by = 0; by < h; by++) {
        let s = 0;
        let s2 = 0;
        for (let y = 0; y < GB; y++) {
          for (let x = 0; x < GB; x++) {
            const i = ((y0 + by * GB + y) * img.width + x0 + bx * GB + x) * 4;
            const v = img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
            s += v;
            s2 += v * v;
          }
        }
        const m = s / (GB * GB);
        cols[bx] += Math.sqrt(Math.max(s2 / (GB * GB) - m * m, 0)) / h;
      }
    }
    return cols;
  };
  const comesAndGoes = (series) => {
    let sum = 0;
    for (let x = 0; x < series[0].length; x++) {
      const v = series.map((c) => c[x]);
      const m = v.reduce((s, a) => s + a, 0) / v.length;
      sum += Math.sqrt(v.reduce((s, a) => s + (a - m) ** 2, 0) / v.length) / m;
    }
    return sum / series[0].length;
  };
  // how far (pixels, down) the light moved down columns of pixels between two moments
  const downBy = (a, b, xs, y0, y1, reach = 40) => {
    const col = (img, x) => {
      const v = [];
      for (let y = y0 - reach; y < y1 + reach; y++) {
        const i = (y * img.width + x) * 4;
        v.push(img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11);
      }
      const m = v.reduce((s, q) => s + q, 0) / v.length;
      const sd = Math.sqrt(v.reduce((s, q) => s + (q - m) ** 2, 0) / v.length) || 1;
      return v.map((q) => (q - m) / sd);
    };
    const pairs = xs.map((x) => [col(a, x), col(b, x)]);
    let best = [0, Infinity];
    for (let d = -reach; d <= reach; d++) {
      let s = 0;
      let n = 0;
      for (const [p, q] of pairs) {
        for (let y = reach; y < p.length - reach; y++) {
          s += (p[y] - q[y + d]) ** 2;
          n++;
        }
      }
      if (s / n < best[1]) best = [d, s / n];
    }
    return best[0];
  };
  const median = (v) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)];
  const gusty = {};
  for (const gusts of [0, 1]) {
    await open({ direction: 90, strength: 0.7, gusts }, { cloud_shadow: 0 }, 'gust_test');
    await browser.move(1250, 700);
    for (const [name, cz, z0, z1] of [['sea', 30, 24, 37], ['lake', GUST_LAKES[0] + 10, GUST_LAKES[0] + 3, GUST_LAKES[0] + 17], ['far lake', GUST_LAKES[1] + 10, GUST_LAKES[1] + 3, GUST_LAKES[1] + 17]]) {
      await cmd(`view:55,${cz},110,0,89`);
      await sleep(2500);
      const [ax, ay] = await screen(0, z0);
      const [bx, by] = await screen(gustMap.width, z1);
      const rect = [Math.round(Math.max(ax, view.x0)), Math.round(Math.min(ay, by)), Math.round(Math.min(bx, view.x1)), Math.round(Math.max(ay, by))];
      const series = [];
      for (let k = 0; k < 12; k++) {
        series.push(columns(await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}gusts-${gusts}-${name.replace(' ', '-')}.png`) : undefined), rect));
        await sleep(600);
      }
      gusty[`${name} ${gusts}`] = comesAndGoes(series);
    }
    await cmd('view:55,32,16,0,89');
    await sleep(2000);
    const [, ya] = await screen(55, 28);
    const [, yb] = await screen(55, 36);
    const moments = [];
    for (let k = 0; k < 6; k++) {
      moments.push(await browser.pixels());
      await sleep(200);
    }
    const mean = new Float64Array(moments[0].rgba.length);
    for (const m of moments) for (let i = 0; i < mean.length; i++) mean[i] += m.rgba[i] / moments.length;
    const moving = moments.map((m) => ({ width: m.width, rgba: Float64Array.from(m.rgba, (v, i) => v - mean[i]) }));
    const xs = [];
    for (let x = view.x0 + 40; x < view.x1 - 40; x += 13) xs.push(x);
    const went = [];
    for (let k = 0; k + 1 < moving.length; k++) went.push(downBy(moving[k], moving[k + 1], xs, Math.round(Math.min(ya, yb)), Math.round(Math.max(ya, yb))));
    gusty[`speed ${gusts}`] = went;
  }
  for (const name of ['sea', 'lake', 'far lake']) {
    const [calm, gust] = [gusty[`${name} 0`], gusty[`${name} 1`]];
    check(`the ${name}'s waves bigger where a gust goes by`, gust >= calm * 1.25 && calm <= 0.15, `a column's contrast coming and going ${(gust * 100).toFixed(1)}% with gusts 1, ${(calm * 100).toFixed(1)}% with none (${(gust / calm).toFixed(2)}x, at least 1.25x; with none at most 15%)`);
  }
  const [calmSpeed, gustSpeed] = [median(gusty['speed 0']), median(gusty['speed 1'])];
  check('  the sea\'s waves no faster under the gusts', calmSpeed > 0 && Math.abs(gustSpeed - calmSpeed) <= 4, `${gustSpeed} px down between moments with gusts 1, ${calmSpeed} px with none (${gusty['speed 1'].join(' ')} / ${gusty['speed 0'].join(' ')})`);

  // 5f. the shore of water right at its surface (the sea at 0, x 4-7 of floor_test, down to -1
  // at x 8; at noon, in the calm). Its sand is bevelled down to the deeper water as an
  // underwater tile's is: seen from straight above, the bevel's strip (the last CHAMFER of the
  // cell) is darker than its level part, going down (it was the level part's flat paint, to the
  // edge: under BEVEL_DARK of it now). Its edge shows once: seen from the deep side from two
  // pitches, no light band crosses the face down to the -1 floor (a band of painted sand
  // across it, its foot moving with the view, doubled the edge: at most FACE_BAND lighter than
  // the face over and under it)
  await open({ direction: 90, strength: 0, gusts: 0 }, { cloud_shadow: 0 }, 'floor_test');
  await cmd('period:12:00');
  await browser.move(1390, 890);
  const BEVEL_DARK = 0.9;
  const FACE_BAND = 15;
  const lumAt = (img, x, y) => {
    const i = (Math.round(y) * img.width + Math.round(x)) * 4;
    return img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
  };
  await cmd('view:8,6,6,0,89');
  await sleep(2500);
  {
    const [lx0, y] = await screen(7.3, 6);
    const [lx1] = await screen(7.7, 6);
    const [bx0] = await screen(7.8, 6);
    const [bx1] = await screen(7.98, 6);
    let [level, bevel, nl, nb] = [0, 0, 0, 0];
    for (let k = 0; k < 3; k++) {
      const img = await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}shore-bevel.png`) : undefined);
      for (let dy = -10; dy <= 10; dy += 2) {
        for (let x = Math.round(lx0); x <= lx1; x++, nl++) level += lumAt(img, x, y + dy);
        for (let x = Math.round(bx0); x <= bx1; x++, nb++) bevel += lumAt(img, x, y + dy);
      }
      await sleep(300);
    }
    const ratio = bevel / nb / (level / nl);
    check('the shore of water at its surface: its sand bevelled down to the deeper water', ratio < BEVEL_DARK, `the bevel's strip ${(bevel / nb).toFixed(1)} against the level part ${(level / nl).toFixed(1)} (${ratio.toFixed(2)}, under ${BEVEL_DARK})`);
  }
  for (const pitch of [25, 40]) {
    await cmd(`view:8,6,7,90,${pitch}`);
    await sleep(2500);
    // (down the face's middle, a tenth in from the bevel's foot and from the -1 floor; each
    // row its darkest over 6 moments across a wave's cycle, 2.6 s: the sea's crests painted on
    // the surface go by, a band painted across the face stays)
    const [sx, top] = await screen(8, 6, -0.22);
    const [, foot] = await screen(8, 6, -levelHeight);
    const span = foot - top;
    const down = [];
    for (let k = 0; k < 6; k++) {
      const img = await browser.pixels(pitch === 25 && k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}shore-face.png`) : undefined);
      let row = 0;
      for (let y = Math.round(top + span * 0.1); y <= foot - span * 0.1; y++, row++) {
        let s = 0;
        for (let dx = -40; dx <= 40; dx += 4) s += lumAt(img, sx + dx, y) / 21;
        down[row] = Math.min(down[row] ?? Infinity, s);
      }
      await sleep(450);
    }
    // (a band: lighter than the face both over it and under it; the water's own soft shading,
    // lighter or darker all the way down, isn't one)
    let band = 0;
    for (let k = 0; k < down.length; k++) band = Math.max(band, down[k] - Math.max(Math.min(...down.slice(0, k + 1)), Math.min(...down.slice(k))));
    check(`  its edge shows once: no light band across the face down to -1 (pitch ${pitch})`, down.length > 4 && band <= FACE_BAND, `a band ${band.toFixed(1)} lighter than the face over and under it (at most ${FACE_BAND}; light ${Math.min(...down).toFixed(1)} to ${Math.max(...down).toFixed(1)} down it)`);
  }

  // and on the map's edge where it meets the land on its level (the sand, x 0-3, on the north
  // edge), seen from outside the map: its surface is bevelled down to the edge as the land is,
  // so the faces down the edge start at the same height either side of the seam, at the
  // bevel's foot (the surface stayed flat to the edge: its face started a bevel higher than the
  // sand's, a step and a gap at the seam). Where a face starts: down a column of the picture,
  // the first pixel darker than FACE_DARK (the faces at noon, against the surface and the
  // bevels over them)
  await cmd('view:4,0,6,180,20');
  await sleep(2500);
  const FACE_DARK = 100;
  const SEAM_STEP = 4;
  const edge = await browser.pixels(join(shots, `water-${webgl ? 'webgl-' : ''}shore-seam.png`));
  const faceTop = async (x) => {
    const [sx, y0] = await screen(x, 0, 0.3);
    const [, y1] = await screen(x, 0, -0.6);
    for (let y = Math.round(y0); y <= Math.round(y1); y++) {
      const i = (y * edge.width + Math.round(sx)) * 4;
      if (edge.rgba[i] * 0.3 + edge.rgba[i + 1] * 0.59 + edge.rgba[i + 2] * 0.11 < FACE_DARK) return y;
    }
    return NaN;
  };
  const waterTops = [await faceTop(4.3), await faceTop(4.6)];
  const sandTops = [await faceTop(3.4), await faceTop(3.7)];
  const [, foot] = await screen(4, 0, -0.22);
  const seamStep = Math.max(...waterTops.map((w) => Math.max(...sandTops.map((s) => Math.abs(w - s)))));
  check('the map\'s edge: the water at its surface bevelled down as the land beside it, no step at the seam', seamStep <= SEAM_STEP, `faces start at y ${waterTops.join(', ')} under the water, ${sandTops.join(', ')} under the sand (${seamStep} px apart, at most ${SEAM_STEP}; the bevel's foot at ${Math.round(foot)})`);

  // 5g. the sea's crests keep their spacing as it shoals (the wind onto gust_test's straight
  // beach at z 40, no gusts; seen from straight above): down columns of the picture across the
  // sea, its light's crests (each a run over its column's mean plus a third of its spread, under
  // it less a third between) counted 5 to 8 cells from the shore and 8 to 11, over 6 moments.
  // Its phase the integral of the wavenumber over the distance out, the crests 5 to 8 cells out
  // are no further apart than out at sea (the wavenumber only grows to the shore); its phase
  // the distance times the wavenumber there, they stretched into one wide swath there
  // (the phase's slope fell to nothing some 6 cells out)
  await open({ direction: 180, strength: 0.7, gusts: 0 }, { cloud_shadow: 0 }, 'gust_test');
  await browser.move(1390, 890);
  await cmd('view:55,32,60,0,89');
  await sleep(2500);
  {
    const SHORE = 40;
    const [Z0, Z1, STEP] = [SHORE - 14, SHORE - 3.5, 1 / 8];
    const ys = [];
    for (let z = Z0; z <= Math.ceil(Z1); z++) ys.push((await screen(55, z))[1]);
    const yAt = (z) => {
      const k = Math.min(Math.floor(z - Z0), ys.length - 2);
      return ys[k] + (ys[k + 1] - ys[k]) * (z - Z0 - k);
    };
    const xs = [];
    for (let x = 30; x <= 80; x += 0.5) xs.push((await screen(x, 32))[0]);
    const bands = { near: [SHORE - 8, SHORE - 5], out: [SHORE - 11, SHORE - 8] };
    const counts = { near: 0, out: 0 };
    let columns = 0;
    for (let k = 0; k < 6; k++) {
      const img = await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}sea-crests.png`) : undefined);
      for (const sx of xs) {
        const zs = [];
        const raw = [];
        for (let z = Z0; z <= Z1; z += STEP) {
          zs.push(z);
          raw.push(lumAt(img, sx, yAt(z)));
        }
        const v = raw.map((_, i) => (raw[Math.max(i - 1, 0)] + raw[i] + raw[Math.min(i + 1, raw.length - 1)]) / 3);
        const m = v.reduce((s, q) => s + q, 0) / v.length;
        const sd = Math.sqrt(v.reduce((s, q) => s + (q - m) ** 2, 0) / v.length);
        // each run of light: where its brightest is
        let high = false;
        let top = [-Infinity, 0];
        for (let i = 0; i < v.length; i++) {
          if (!high && v[i] > m + sd / 3) [high, top] = [true, [v[i], zs[i]]];
          else if (high && v[i] < m - sd / 3) {
            high = false;
            for (const b in bands) if (top[1] >= bands[b][0] && top[1] < bands[b][1]) counts[b]++;
          }
          if (high && v[i] > top[0]) top = [v[i], zs[i]];
        }
        columns++;
      }
      await sleep(800);
    }
    const spacing = (b) => (counts[b] ? (3 * columns) / counts[b] : Infinity);
    const [near, out] = [spacing('near'), spacing('out')];
    check('the sea\'s crests keep their spacing 5 to 8 cells from the shore, no wider than out at sea', ys.length > 4 && Number.isFinite(out) && near <= out * 1.25, `crests ${near.toFixed(2)} cells apart 5 to 8 cells out, ${out.toFixed(2)} 8 to 11 cells out (${(near / out).toFixed(2)}x, at most 1.25x; ${columns} columns over 6 moments)`);
  }

  // 5h. the sky and the sun the sea mirrors (gust_test's open sea, 8 down: no floor showing;
  // no gusts). At dusk, looking toward the sun low over the sea (its mirror in the middle of
  // the view), its streak: the warm pixels (red over blue by 40) brighter than most of the
  // water by 25, over the lower part of the view, 4 moments. Its light in steps: of those
  // pixels, the three fullest of their brightness's bins (4 wide, at the best of the bins' four
  // alignments: a step's light sits where the sea's colour under it puts it, and one on a bin's
  // edge would count as two) hold at least STEPS of them (`waves:1`, the old smooth glint: some
  // a quarter, whatever the alignment); wider in a full wind than in the calm, by WIDER. Then
  // at noon, the beach seen slanting: its foam (near white) the same colour
  // with the sky mirrored and without (`waves:1`) within FOAM_SAME a channel, the water
  // round it not (both flat: `waves:3`, the surface where it is)
  const STEPS = 0.4;
  const WIDER = 1.2;
  const FOAM_SAME = 8;
  const lumOf = (img, i) => img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
  const streak = async (name) => {
    const hists = [0, 1, 2, 3].map(() => new Array(65).fill(0));
    let warm = 0;
    let all = 0;
    for (let k = 0; k < 4; k++) {
      const img = await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}${name}.png`) : undefined);
      const lums = [];
      for (let y = 400; y < view.y1; y += 2) for (let x = view.x0; x < view.x1; x += 2) lums.push(lumOf(img, (y * img.width + x) * 4));
      const median = [...lums].sort((a, b) => a - b)[lums.length >> 1];
      let j = 0;
      for (let y = 400; y < view.y1; y += 2) {
        for (let x = view.x0; x < view.x1; x += 2) {
          const i = (y * img.width + x) * 4;
          if (lums[j] > median + 25 && img.rgba[i] - img.rgba[i + 2] > 40) {
            warm++;
            for (let off = 0; off < 4; off++) hists[off][Math.min(Math.floor((lums[j] + off) / 4), 64)]++;
          }
          all++;
          j++;
        }
      }
      await sleep(300);
    }
    const top = Math.max(...hists.map((hist) => [...hist].sort((a, b) => b - a).slice(0, 3).reduce((s, v) => s + v, 0)));
    return { share: warm / all, steps: warm ? top / warm : 0 };
  };
  const sunward = 'view:55,15,30,241,15';
  const streaks = {};
  for (const [name, strength] of [['calm', 0.1], ['windy', 1]]) {
    await open({ direction: 180, strength, gusts: 0 }, { cloud_shadow: 0 }, 'gust_test');
    await browser.move(1390, 890);
    await cmd('period:18:30');
    await cmd(sunward);
    await sleep(2500);
    streaks[name] = await streak(`sun-streak-${name}`);
    if (name === 'calm') {
      await cmd('waves:1');
      await sleep(1000);
      streaks.glint = await streak('sun-glint');
      await cmd('waves:4');
    }
  }
  const pct = (v) => `${(v * 100).toFixed(1)}%`;
  check('the sun\'s streak on the sea is in steps', streaks.calm.steps >= STEPS && streaks.windy.steps >= STEPS && streaks.calm.share > 0.01, `the three fullest bins hold ${pct(streaks.calm.steps)} of it in the calm, ${pct(streaks.windy.steps)} in a full wind (at least ${pct(STEPS)}; the old glint's ${pct(streaks.glint.steps)})`);
  check('  wider in the wind', streaks.windy.share >= streaks.calm.share * WIDER, `${pct(streaks.windy.share)} of the water in a full wind, ${pct(streaks.calm.share)} in the calm (at least ${WIDER}x)`);
  {
    await cmd('period:12:00');
    await cmd('view:55,37,18,0,30');
    await sleep(2500);
    const colours = async (name) => {
      const foamy = [0, 0, 0, 0];
      const water = [0, 0, 0, 0];
      for (let k = 0; k < 4; k++) {
        const img = await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}${name}.png`) : undefined);
        for (let y = view.y0; y < view.y1; y += 2) {
          for (let x = view.x0; x < view.x1; x += 2) {
            const i = (y * img.width + x) * 4;
            const [R, G, B] = [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]];
            // (the sea's blue: its blue well over its red; the sand's isn't)
            const into = Math.min(R, G, B) > 185 ? foamy : B > R + 40 ? water : null;
            if (into) [into[0], into[1], into[2], into[3]] = [into[0] + R, into[1] + G, into[2] + B, into[3] + 1];
          }
        }
        await sleep(300);
      }
      return [foamy, water].map(([r, g, b, n]) => [r, g, b].map((v) => Math.round(v / Math.max(n, 1))).concat(n));
    };
    // (flat, `waves:3`: the sky mirrored or not, the surface where it is)
    await cmd('waves:3');
    await sleep(1000);
    const [foamMirror, waterMirror] = await colours('mirror-foam');
    await cmd('waves:1');
    await sleep(1000);
    const [foamAlone, waterAlone] = await colours('mirror-foam-alone');
    await cmd('waves:4');
    const apart = (a, b) => Math.max(...[0, 1, 2].map((k) => Math.abs(a[k] - b[k])));
    check('  no sky mirrored on the foam', foamMirror[3] > 200 && foamAlone[3] > 200 && apart(foamMirror, foamAlone) <= FOAM_SAME, `foam (${foamMirror.slice(0, 3)}) mirroring, (${foamAlone.slice(0, 3)}) not (${apart(foamMirror, foamAlone)} apart, at most ${FOAM_SAME}); the water round it (${waterMirror.slice(0, 3)}) and (${waterAlone.slice(0, 3)})`);
    check('  the water round it mirrors it', apart(waterMirror, waterAlone) >= 4, `${apart(waterMirror, waterAlone)} apart`);
  }

  // 5i. the open sea's foam where the waves squeeze the water, and its trail (gust_test's sea, a
  // full wind to the land, no gusts, at noon, seen from the land looking out to sea with the sun
  // behind (no glint of it near white), 10 cells out and further: past the shore's own foam): there's foam out there, OPEN_FOAM of it at least over 4 moments (none
  // with `waves:1`, as before); and a crest's foam stays: of the foam in one picture, at least
  // TRAIL still foam in one half a second later (a quarter's wait: taking the picture takes the
  // rest; the crests have gone on some 0.4 cells; the first pair water-open-foam.png and
  // water-open-foam-later.png)
  const OPEN_FOAM = 0.005;
  const TRAIL = 0.2;
  {
    await open({ direction: 180, strength: 1, gusts: 0 }, { cloud_shadow: 0 }, 'gust_test');
    await browser.move(1390, 890);
    await cmd('period:12:00');
    await cmd('view:55,20,40,333,60');
    await sleep(2500);
    const whites = (img) => {
      const out = new Uint8Array(img.width * img.height);
      for (let y = view.y0; y < view.y1; y++) {
        for (let x = view.x0; x < view.x1; x++) {
          const i = y * img.width + x;
          out[i] = Math.min(img.rgba[i * 4], img.rgba[i * 4 + 1], img.rgba[i * 4 + 2]) > 185 ? 1 : 0;
        }
      }
      return out;
    };
    const area = (view.x1 - view.x0) * (view.y1 - view.y0);
    let share = 0;
    let kept = 0;
    let had = 0;
    let gap = 0;
    for (let k = 0; k < 4; k++) {
      const a = whites(await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}open-foam.png`) : undefined));
      const t0 = Date.now();
      await sleep(250);
      const b = whites(await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}open-foam-later.png`) : undefined));
      gap += (Date.now() - t0) / 4000;
      for (let i = 0; i < a.length; i++) {
        share += a[i];
        had += a[i];
        kept += a[i] & b[i];
      }
      await sleep(400);
    }
    share /= 4 * area;
    await cmd('waves:1');
    await sleep(1000);
    let before = 0;
    for (let k = 0; k < 2; k++) {
      const w = whites(await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}open-foam-alone.png`) : undefined));
      for (const v of w) before += v;
      await sleep(400);
    }
    before /= 2 * area;
    await cmd('waves:4');
    check('foam on the open sea where its waves squeeze the water', share >= OPEN_FOAM && before < OPEN_FOAM / 5, `${pct(share)} of it (at least ${pct(OPEN_FOAM)}); ${pct(before)} with the waves alone`);
    check('  a crest\'s foam stays a moment after it has gone by', had > 0 && kept / had >= TRAIL, `${pct(had ? kept / had : 0)} of the foam still there ${gap.toFixed(2)} s later (at least ${pct(TRAIL)})`);
  }

  // 5j. the sea's surface moved by its waves (`waves:4`; `waves:3` the same flat). The stair of
  // shallows (floor_test's sea, x 4-21) seen slanting low, the horizon in the view: the pixels
  // under the horizon the sky's colour (within SKY_NEAR a channel of what the rows over it
  // range over), over 4 moments, no more than SKY_FEW more than flat (a slit through the
  // water, a crack at a seam). Then the sea against a cliff (wave_test: the sea 6 down, a cliff
  // 3 up east of it) seen low from the sea: the water's top over the cliff's foot, down each
  // column, moves up and down by RISES px at least over 8 moments, about still flat
  const SKY_NEAR = 6;
  const SKY_FEW = 5;
  const RISES = 1.5;
  {
    await open({ direction: 90, strength: 0.7, gusts: 0 }, { cloud_shadow: 0 }, 'floor_test');
    await browser.move(1390, 890);
    await cmd('period:12:00');
    await cmd(STAIR_VIEW);
    await sleep(2500);
    const skyCount = async (name) => {
      let n = 0;
      let horizon = 0;
      for (let k = 0; k < 4; k++) {
        const img = await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}${name}.png`) : undefined);
        const px = (x, y) => [0, 1, 2].map((c) => img.rgba[(y * img.width + x) * 4 + c]);
        // the sky: the first rows of the view, as far down as they stay within 24 of the first
        const top = px((view.x0 + view.x1) >> 1, view.y0);
        let y = view.y0;
        const lo = [255, 255, 255];
        const hi = [0, 0, 0];
        for (; y < view.y1; y++) {
          const row = [];
          for (let x = view.x0; x < view.x1; x += 4) row.push(px(x, y));
          if (row.some((p) => Math.max(...p.map((v, c) => Math.abs(v - top[c]))) > 24)) break;
          for (const p of row) for (let c = 0; c < 3; c++) [lo[c], hi[c]] = [Math.min(lo[c], p[c]), Math.max(hi[c], p[c])];
        }
        horizon = y;
        for (y = horizon + 8; y < view.y1; y++) {
          for (let x = view.x0; x < view.x1; x++) {
            const p = px(x, y);
            if (p.every((v, c) => v >= lo[c] - SKY_NEAR && v <= hi[c] + SKY_NEAR)) n++;
          }
        }
        await sleep(300);
      }
      return { n, horizon };
    };
    const moving = await skyCount('waves-sky');
    await cmd('waves:3');
    await sleep(1000);
    const flat = await skyCount('waves-sky-flat');
    await cmd('waves:4');
    check('the sea\'s surface moved by its waves: no sky under the horizon through it', moving.n <= flat.n + SKY_FEW && moving.horizon > view.y0 + 10, `${moving.n} sky-coloured pixels under the horizon (row ${moving.horizon}) over 4 moments, ${flat.n} flat (at most ${SKY_FEW} more)`);
  }
  {
    await open({ direction: 90, strength: 0.7, gusts: 0 }, { cloud_shadow: 0 }, 'wave_test');
    await browser.move(1390, 890);
    await cmd('period:12:00');
    await cmd(CLIFF_VIEW);
    await sleep(2500);
    // up each column of the middle of the view, from its foot: where the cliff's rock (red over
    // blue) starts over the water (its foam or its blue)
    const tops = async (name) => {
      const cols = [];
      for (let x = view.x0 + 100; x < view.x1 - 100; x += 8) cols.push([]);
      for (let k = 0; k < 8; k++) {
        const img = await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}${name}.png`) : undefined);
        let j = 0;
        for (let x = view.x0 + 100; x < view.x1 - 100; x += 8) {
          let y = view.y1 - 1;
          for (; y > view.y0; y--) {
            const i = (y * img.width + x) * 4;
            if (img.rgba[i] > img.rgba[i + 2] + 15) break;
          }
          cols[j++].push(y);
        }
        await sleep(350);
      }
      const ranges = cols.map((c) => Math.max(...c) - Math.min(...c));
      return ranges.reduce((s, v) => s + v, 0) / ranges.length;
    };
    const moving = await tops('waves-cliff');
    await cmd('waves:3');
    await sleep(1000);
    const flat = await tops('waves-cliff-flat');
    await cmd('waves:4');
    check('  the sea against a cliff rises and falls', moving >= RISES && moving > flat + 1, `its top moves ${moving.toFixed(1)} px up and down a column over 8 moments (at least ${RISES}), ${flat.toFixed(1)} flat`);
  }

  // 5k. a river's mouth (mouth_test, seen from straight above, at noon, in the calm): the river's
  // water turns into the sea's gradually (`shore::sea_share_texels`, `mouth_at`), no line where
  // they meet: down x 12.5 from 3 cells up the river to 3 out to sea, a sample every quarter
  // of a cell (a box round it, over 4 moments), no step between two neighbours over MOUTH_STEP
  // a channel (the cells' edge across the river's staircase used to step half the way from
  // its colour to the dark of its cells' sides seen through the sea)
  {
    const MOUTH_STEP = 45;
    await open({ direction: 90, strength: 0, gusts: 0 }, { cloud_shadow: 0 }, 'mouth_test');
    await cmd('period:12:00');
    await browser.move(1200, 650);
    await cmd(`view:${MOUTH_X},${MOUTH_Z},16,0,89`);
    await sleep(2500);
    const imgs = [];
    for (let k = 0; k < 4; k++) {
      imgs.push(await browser.pixels(k === 0 ? join(shots, `water-${webgl ? 'webgl-' : ''}mouth.png`) : undefined));
      await sleep(250);
    }
    const samples = [];
    for (let z = MOUTH_Z - 3; z <= MOUTH_Z + 3; z += 0.25) samples.push({ z, rgb: box(imgs, await screen(MOUTH_X, z, 0), 3) });
    let worst = { step: -1 };
    for (let k = 1; k < samples.length; k++) {
      const step = Math.max(...samples[k].rgb.map((v, j) => Math.abs(v - samples[k - 1].rgb[j])));
      if (step > worst.step) worst = { step, from: samples[k - 1], to: samples[k] };
    }
    // (both the river and the sea drawn: a view left dark steps nowhere)
    const drawn = [samples[0], samples[samples.length - 1]].every((s) => light(s.rgb) > 60);
    check('a river\'s mouth: no line where the river meets the sea', drawn && worst.step <= MOUTH_STEP, `${drawn ? '' : 'not drawn (dark), '}the biggest step ${worst.step} (at most ${MOUTH_STEP}), (${worst.from.rgb}) at z ${worst.from.z} to (${worst.to.rgb}) at ${worst.to.z}; up the river (${samples[0].rgb}), out at sea (${samples[samples.length - 1].rgb})`);
  }

  // 6. the Post-processing window's Wind: its way, strength and gusts; calm at the strength's
  // left end; back to the defaults
  await open({ direction: 90, strength: 0.7, gusts: 0.3 });
  await press('uiPost');
  for (const m of ['uiPostWindWay', 'uiPostWindStrength', 'uiPostWindGusts']) check(`  ${m} there`, (await at(m))[0] > 0, await data(m));
  const [lx, ly, , lh] = (await data('uiPostWindStrengthRect')).split(',').map(Number);
  await browser.click(lx + 2, ly + lh / 2);
  await sleep(300);
  check('the strength at its left end: calm, not saved yet', (await data('wind')).split(' ')[1] === '0.00' && (await data('postdirty')) === '1', `${await data('wind')} ${await data('postdirty')}`);
  await browser.screenshot(join(shots, 'water-post.png'));
  await press('uiPostDefaults');
  check('  Defaults: the breeze it comes with', (await data('wind')) === '112 0.35 0.50', await data('wind'));
  if (browser.errors.length) check('no errors on the page', false, browser.errors.join(' | ').slice(0, 300));
} catch (e) {
  console.log(`FAIL ${e.message}`);
  failed++;
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
