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
// cells off, barely changing with no gusts, the waves no faster for it (water-gusts-*.png); water at its surface: its sand bevelled down to deeper water, its edge seen once (no light band across its face), and on the map's edge bevelled down as the land beside it, with no step at their seam (water-shore-bevel.png, water-shore-face.png, water-shore-seam.png). With --webgl, the page without WebGPU (WebGL 2; the menu waited for
// longer). Screenshots to screenshots/water-*.png (the pick's water-pick-*.png,
// water-webgl-pick-*.png). Exits 1 when something fails.
//     node tools/watercheck.mjs [--webgl]
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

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
// for the water over its floor: columns going down from a sandy beach (x 0-3, level 0) through
// water right at its surface (x 4-7, level 0), two columns each at -1 ... -7 (x 8-21), then -8;
// the sea (oceanic) in rows 0-11, then a sea of -8 with an Abyss in it (x 14-23, z 13-18), grass
// (z 20-23), a lake (inland) at the same levels in rows 24-37 (x 4-27), grass round it
const NEGATIVE = '!#$%&()*+,-/:;<=>?@[';
const floorLevel = (x) => (x < 8 ? 0 : x < 22 ? -(Math.floor((x - 8) / 2) + 1) : -8);
const floorMap = { id: 'floor_test', name: 'Floor test', width: 32, height: 40, legend: { g: 'grass', s: 'sand', o: 'ocean', w: 'water' }, terrain: [], levels: [] };
for (let z = 0; z < floorMap.height; z++) {
  let t = '';
  let l = '';
  for (let x = 0; x < floorMap.width; x++) {
    let [c, lv] = ['g', '0'];
    const sunk = (v) => (v < 0 ? NEGATIVE[-v - 1] : '0');
    if (x < 4 && (z < 20 || z >= 22)) c = 's';
    else if (z < 12) [c, lv] = ['o', sunk(floorLevel(x))];
    else if (z < 20) [c, lv] = ['o', x >= 14 && x <= 23 && z >= 13 && z <= 18 ? '~' : sunk(-8)];
    else if (z >= 24 && z <= 37 && x <= 27) [c, lv] = ['w', sunk(floorLevel(x))];
    t += c;
    l += lv;
  }
  floorMap.terrain.push(t);
  floorMap.levels.push(l);
}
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
  bundle.files['props/leaf_sheet.json'] = leafSheet;
  const world = bundle.files['settings/world.json'];
  // a level of ground: half a floor (a character and room above it)
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  world.wind = wind;
  world.toon = Object.assign(world.toon ?? {}, { color_steps: 0 }, clouds);
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9503, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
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
    const img = await browser.pixels(pitch === 25 ? join(shots, `water-${webgl ? 'webgl-' : ''}shore-face.png`) : undefined);
    // (down the face's middle, a tenth in from the bevel's foot and from the -1 floor)
    const [sx, top] = await screen(8, 6, -0.22);
    const [, foot] = await screen(8, 6, -levelHeight);
    const span = foot - top;
    const down = [];
    for (let y = Math.round(top + span * 0.1); y <= foot - span * 0.1; y++) {
      let s = 0;
      for (let dx = -40; dx <= 40; dx += 4) s += lumAt(img, sx + dx, y) / 21;
      down.push(s);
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
