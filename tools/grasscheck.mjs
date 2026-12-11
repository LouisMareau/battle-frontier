// Grass grown through tall ground drawn as copies of its model, in the built site's map editor:
// a made-up map (64 x 64 of tall grass on level 0, a plateau a level up in its middle, a strip
// of short grass along its west edge) whose tall grass grows a made-up model of 2,000 blades a
// cell (16,000 vertices, painted for the wind, each blade a piece of its own: thinned further
// off), tiled. Looked at from three distances: copies drawn (some out of sight), culled on the
// GPU; what they cost in vertices within what the picture can show (DENSITY vertices a pixel:
// far fewer than every copy as made), the finest levels up close and none of them far off; the
// frame rate
// (and the engine's own blades' on the same map, for the record); no error. Screenshots to
// screenshots/grass-*.png. Exits 1 when something fails.
// With --wind, the engine's own blades in the wind instead: a field of dark blades of one
// height on pale ground, seen from straight above, calm and then in a gale with its strongest
// gusts. From above a blade shows as long as it lies over, never longer than it is: each
// blade's outline (its box's diagonal) against its length in pixels (a cell's pixels measured
// on the editor's grid), so a blade stretched by the wind shows. Then every kind of plant as the
// author grows it (their Meadow grass, Tall grass and poppy, and a tuft painted for the wind)
// calm and in the wind, side-on and from the game's camera: never taller on screen than calm
// (how far across they reach printed only: one lying over sideways may look longer). With --webgl, the page without WebGPU (WebGL 2). Screenshots to
// screenshots/grass-wind-*.png and grass-plants-*.png (grass-wind-webgl-*.png, ...).
//     node tools/grasscheck.mjs [--wind [--webgl]]
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
mkdirSync(shots, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const windy = process.argv.includes('--wind');
const webgl = process.argv.includes('--webgl');
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// a made-up grass model: `blades` blades over a cell, each its own piece (a strip of three
// segments, 8 vertices, narrowing to its tip, leaning a little its own way, darker at its foot),
// painted for the wind (swaying from its foot, a phase a blade), as a .glb
const BLADES = 2000;
function grassGlb(blades, { spread = 0.94, tall: [short, high] = [0.45, 0.8] } = {}) {
  const pos = [];
  const nor = [];
  const col = [];
  const wind = [];
  const idx = [];
  let seed = 7;
  const rnd = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  const linear = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  for (let b = 0; b < blades; b++) {
    const [x, z] = [(rnd() - 0.5) * spread, (rnd() - 0.5) * spread];
    const [tall, wide, way, lean] = [short + (high - short) * rnd(), 0.012 + 0.008 * rnd(), rnd() * Math.PI * 2, 0.03 * rnd()];
    const [cx, cz] = [Math.cos(way), Math.sin(way)];
    const base = pos.length / 3;
    for (let r = 0; r <= 3; r++) {
      const t = r / 3;
      const half = wide * (1 - 0.85 * t);
      const [px, pz] = [x + cx * lean * t * t, z + cz * lean * t * t];
      for (const side of [-1, 1]) {
        pos.push(px - side * half * cz, tall * t, pz + side * half * cx);
        const n = Math.hypot(cx, 0.3, cz);
        nor.push(cx / n, 0.3 / n, cz / n);
        col.push(0.05 + 0.12 * t, 0.16 + 0.36 * t, 0.04 + 0.05 * t, 1);
        wind.push(linear(t), linear(0.4 * t), linear((b % 7) / 7), 1);
      }
    }
    for (let r = 0; r < 3; r++) {
      const k = base + r * 2;
      idx.push(k, k + 1, k + 3, k, k + 3, k + 2);
    }
  }
  const n = pos.length / 3;
  const parts = [new Float32Array(pos), new Float32Array(nor), new Float32Array(col), new Float32Array(wind), new Uint32Array(idx)].map((a) => Buffer.from(a.buffer));
  let offset = 0;
  const bufferViews = parts.map((p, k) => {
    const v = { buffer: 0, byteOffset: offset, byteLength: p.length, target: k === 4 ? 34963 : 34962 };
    offset += p.length;
    return v;
  });
  const lo = [0, 1, 2].map((a) => Math.min(...pos.filter((_, i) => i % 3 === a)));
  const hi = [0, 1, 2].map((a) => Math.max(...pos.filter((_, i) => i % 3 === a)));
  const gltf = {
    asset: { version: '2.0', generator: 'grasscheck' },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0, name: 'grass' }],
    materials: [{ name: 'grass', pbrMetallicRoughness: { baseColorFactor: [1, 1, 1, 1], metallicFactor: 0, roughnessFactor: 1 } }],
    meshes: [{ name: 'grass', extras: { bf_wind: 1 }, primitives: [{ attributes: { POSITION: 0, NORMAL: 1, COLOR_0: 2, COLOR_1: 3 }, indices: 4, material: 0 }] }],
    buffers: [{ byteLength: offset }],
    bufferViews,
    accessors: [
      { bufferView: 0, componentType: 5126, count: n, type: 'VEC3', min: lo, max: hi },
      { bufferView: 1, componentType: 5126, count: n, type: 'VEC3' },
      { bufferView: 2, componentType: 5126, count: n, type: 'VEC4' },
      { bufferView: 3, componentType: 5126, count: n, type: 'VEC4' },
      { bufferView: 4, componentType: 5125, count: idx.length, type: 'SCALAR' },
    ],
  };
  const pad = (b, fill) => Buffer.concat([b, Buffer.alloc((4 - (b.length % 4)) % 4, fill)]);
  const json = pad(Buffer.from(JSON.stringify(gltf)), 0x20);
  const bin = pad(Buffer.concat(parts), 0);
  const chunk = (type, data) => {
    const head = Buffer.alloc(8);
    head.writeUInt32LE(data.length, 0);
    head.writeUInt32LE(type, 4);
    return Buffer.concat([head, data]);
  };
  const body = Buffer.concat([chunk(0x4e4f534a, json), chunk(0x004e4942, bin)]);
  const head = Buffer.alloc(12);
  head.writeUInt32LE(0x46546c67, 0);
  head.writeUInt32LE(2, 4);
  head.writeUInt32LE(12 + body.length, 8);
  return { glb: Buffer.concat([head, body]), vertices: n };
}
const model = grassGlb(BLADES);
// --wind: a tuft painted for the wind (a few blades close together, as tall as each other)
const tuft = grassGlb(5, { spread: 0.12, tall: [0.8, 0.8] });

// the maps: 64 x 64, tall grass but a strip of short grass along x 0 to 2, a plateau a level
// up from 24 to 40 each way; the second the same of tall ground growing nothing (the engine's
// own blades)
const S = 64;
const field = (id, tall) => {
  const terrain = [];
  const levels = [];
  for (let z = 0; z < S; z++) {
    let t = '';
    let l = '';
    for (let x = 0; x < S; x++) {
      t += x < 3 ? 'g' : 't';
      l += x >= 24 && x < 40 && z >= 24 && z < 40 ? '1' : '0';
    }
    terrain.push(t);
    levels.push(l);
  }
  return { id, name: id, width: S, height: S, legend: { g: 'grass', t: tall }, terrain, levels };
};
// --wind: the field (all of it the blades' ground), its blades (one height, BLADE cells, dark
// on pale ground, a couple a cell) and the wind as the page is opened
const BLADE = 0.5;
let wind = { direction: 90, strength: 0, gusts: 0 };
const windField = (bundle) => {
  bundle.files['maps/grass_wind.json'] = { id: 'grass_wind', name: 'grass_wind', width: S, height: S, legend: { w: 'wind_check' }, terrain: Array(S).fill('w'.repeat(S)), levels: Array(S).fill('0'.repeat(S)) };
  const plants = [{ name: 'Check blade', shape: 'blade', weight: 1, height: [BLADE, BLADE], width: 0.03, lean: 0.25, bend: 0.4, color: '#145214', tip: '#145214' }];
  bundle.files['terrains/wind_check.json'] = { ...bundle.files['terrains/tall_grass.json'], id: 'wind_check', name: 'Wind check', color: '#ecd9a1', color2: '#ecd9a1', pattern: 'sand', rigidity: 0, growth: { meadow: { plants, density: 2, patchy: 0, clump: 0, clumping: 0 } } };
  bundle.files['settings/world.json'].wind = wind;
  plantsField(bundle);
};
// --wind: every kind of plant as the author grows it (their Meadow grass on their meadow's
// rigidity, their Tall grass, their tallest flower, the poppy, and a tuft painted for the
// wind), a field of each, dark on pale ground and far enough apart to tell each from the
// others, a quarter of a map each round a bare middle
const AUTHOR_WIND = { direction: 120, strength: 0.48, gusts: 0.41 };
const dark = { color: '#145214', tip: '#145214' };
const PLANTS = [
  { id: 'meadow', name: 'Meadow grass', at: [12, 12], rigidity: 0.48, plant: { shape: 'blade', height: [0.1, 0.15], width: 0.032, lean: 0.41, bend: 0.42 }, density: 1.5, side: '12,12,2.2,0,15', game: '12,12,3,0,58' },
  { id: 'tall', name: 'Tall grass', at: [52, 12], rigidity: 0, plant: { shape: 'blade', height: [0.55, 0.95], width: 0.04, lean: 0.3, bend: 0.55 }, density: 0.35, side: '52,12,9,0,15', game: '52,12,12,0,58' },
  { id: 'flower', name: 'Poppy', at: [12, 52], rigidity: 0.48, plant: { shape: 'flower', height: [0.3, 0.5], width: 0.012, lean: 0.1, bend: 0.15, petals: 4, petal: '#145214', heart: '#145214', bloom: 0.12 }, density: 0.5, side: '12,52,4,0,15', game: '12,52,6,0,58' },
  { id: 'tuft', name: 'Painted tuft', at: [52, 52], rigidity: 0, props: true, side: '52,52,7,0,15', game: '52,52,10,0,58' },
];
const PS = 64;
const plantsField = (bundle) => {
  const base = bundle.files['terrains/tall_grass.json'];
  const ground = { color: '#ecd9a1', color2: '#ecd9a1', pattern: 'sand' };
  bundle.files['terrains/plants_bare.json'] = { ...base, ...ground, id: 'plants_bare', name: 'Plants bare', growth: undefined };
  const legend = { '.': 'plants_bare' };
  for (const [k, p] of PLANTS.entries()) {
    const id = `plants_${p.id}`;
    legend[String(k)] = id;
    const growth = p.props ? undefined : { meadow: { plants: [{ name: p.name, weight: 1, ...p.plant, ...dark }], density: p.density, patchy: 0, clump: 0, clumping: 0 } };
    bundle.files[`terrains/${id}.json`] = { ...base, ...ground, id, name: p.name, rigidity: p.rigidity, growth };
  }
  bundle.files['props/wind_tuft.json'] = { id: 'wind_tuft', name: 'Wind tuft', category: 'grass', footprint: [1, 1], height: 0.8, parts: [], model: 'models/wind_tuft.glb', toon: true };
  // the tufts placed (not grown: grown grass props draw from a base vertex, which WebGL 2
  // hasn't, and the page stops), one every three cells or so, each a little off and turned
  const placed = [];
  let seed = 11;
  const rnd = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  for (const p of PLANTS.filter((q) => q.props)) {
    for (let z = p.at[1] - 11; z < p.at[1] + 11; z += 3) {
      for (let x = p.at[0] - 11; x < p.at[0] + 11; x += 3) placed.push({ prop: 'wind_tuft', at: [x + 0.5, z + 0.5], level: 0, turn: Math.round(rnd() * 360), offset: [0.6 * rnd() - 0.3, 0.6 * rnd() - 0.3] });
    }
  }
  const terrain = [];
  for (let z = 0; z < PS; z++) {
    let t = '';
    for (let x = 0; x < PS; x++) {
      const k = PLANTS.findIndex((p) => Math.abs(x + 0.5 - p.at[0]) < 12 && Math.abs(z + 0.5 - p.at[1]) < 12);
      t += k < 0 ? '.' : String(k);
    }
    terrain.push(t);
  }
  bundle.files['maps/plants_wind.json'] = { id: 'plants_wind', name: 'plants_wind', width: PS, height: PS, legend, terrain, levels: Array(PS).fill('0'.repeat(PS)), props: placed };
};
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  if (windy) windField(bundle);
  bundle.files['maps/grass_check.json'] = field('grass_check', 'tall_grass');
  bundle.files['maps/grass_plain.json'] = field('grass_plain', 'tall_plain');
  bundle.files['props/grass_check.json'] = { id: 'grass_check', name: 'Check grass', category: 'grass', footprint: [1, 1], height: 0.8, parts: [], model: 'models/grass_check.glb', toon: true };
  const tall = bundle.files['terrains/tall_grass.json'];
  // (growing nothing: neither the props nor the meadow tall grass grows in the game)
  bundle.files['terrains/tall_plain.json'] = { ...tall, id: 'tall_plain', name: 'Tall plain', growth: undefined };
  // (the props alone: not the meadow tall grass grows in the game)
  tall.growth = { props: [{ prop: 'grass_check', weight: 1 }], density: 4, scale: [0.8, 1.25], patchy: 0.35, turn: true, tiled: true };
  // the colours as they are: no cloud shadows drifting over, no colour steps
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  return Buffer.from(JSON.stringify(bundle));
};
const handle = (req, res, path) => {
  const glb = { 'content/assets/models/grass_check.glb': model, 'content/assets/models/wind_tuft.glb': tuft }[path];
  if (!glb) return false;
  res.writeHead(200, { 'content-type': 'model/gltf-binary', 'cache-control': 'no-store' });
  res.end(glb.glb);
  return true;
};

const server = await serve(0, { rewrite, handle });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9519, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const num = async (key) => Number(await data(key));
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(250);
};
const press = async (name, wait = 400) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(wait);
};
const shot = (name) => browser.screenshot(join(shots, `grass-${name}.png`));
// a look from `view` (x, z, distance, yaw, pitch): once the squares are in and a second's
// stats are, what the grass costs, its copies, the frame rate
const look = async (view, name) => {
  await cmd(`view:${view}`);
  await sleep(3500);
  const out = { copies: await num('grass'), vertices: await num('grassverts'), fps: await num('fps'), levels: (await data('grasslevels')).split(',').map(Number) };
  await shot(name);
  console.log(`  ${name} (${view}): ${out.copies} copies, ${out.vertices} vertices, ${out.fps} fps; by level ${out.levels.join(' ')}`);
  return out;
};

// --wind: from a picture of the view's middle (`rect`, clear of its edges), a cell's pixels: how
// far apart the editor's grid lines are (the dips of the pale ground's brightness down its
// columns, the gap they repeat at best), and each blade's outline (its green pixels, its thin
// tip's faint ones too, side by side, as a box: its diagonal in pixels; those cut by the edge
// left out). The ground, lit or shaded, is as yellow as it is pale (its green under its red)
const blade = (img, i) => {
  const [r, g, b] = [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]];
  return g > r * 0.97 && b < g * 0.9;
};
const cellPixels = (img, [l, t, r, b]) => {
  const cols = [];
  for (let x = l; x < r; x++) {
    let sum = 0;
    let n = 0;
    for (let y = t; y < b; y += 2) {
      const i = (y * img.width + x) * 4;
      if (blade(img, i)) continue;
      sum += img.rgba[i] + img.rgba[i + 1] + img.rgba[i + 2];
      n++;
    }
    cols.push(n ? sum / n : 0);
  }
  const mean = cols.reduce((a, v) => a + v, 0) / cols.length;
  let best = [0, -Infinity];
  for (let lag = 60; lag < cols.length / 2; lag++) {
    let c = 0;
    for (let x = 0; x + lag < cols.length; x++) c += (cols[x] - mean) * (cols[x + lag] - mean);
    c /= cols.length - lag;
    if (c > best[1]) best = [lag, c];
  }
  return best[0];
};
const outlines = (img, rect, least = 60) => boxes(img, rect, least).map((x) => x.d);
// each blade's box (its width, its height and its diagonal, in pixels)
const boxes = (img, [l, t, r, b], least) => {
  const w = r - l;
  const h = b - t;
  const on = new Uint8Array(w * h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) on[y * w + x] = blade(img, ((t + y) * img.width + l + x) * 4) ? 1 : 0;
  const out = [];
  for (let k = 0; k < w * h; k++) {
    if (on[k] !== 1) continue;
    let [x0, y0, x1, y1, n, cut] = [w, h, 0, 0, 0, false];
    const stack = [k];
    on[k] = 2;
    while (stack.length) {
      const p = stack.pop();
      const [x, y] = [p % w, Math.floor(p / w)];
      [x0, y0, x1, y1, n] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y), n + 1];
      if (x === 0 || y === 0 || x === w - 1 || y === h - 1) cut = true;
      for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1], [1, 1], [-1, -1], [1, -1], [-1, 1]]) {
        const [nx, ny] = [x + dx, y + dy];
        if (nx >= 0 && ny >= 0 && nx < w && ny < h && on[ny * w + nx] === 1) {
          on[ny * w + nx] = 2;
          stack.push(ny * w + nx);
        }
      }
    }
    if (!cut && n >= least) out.push({ w: x1 - x0 + 1, h: y1 - y0 + 1, d: Math.hypot(x1 - x0 + 1, y1 - y0 + 1) });
  }
  return out;
};
const share = (all, q) => {
  const s = [...all].sort((a, b) => a - b);
  return s.length ? s[Math.min(s.length - 1, Math.floor(q * s.length))] : 0;
};
const windCheck = async () => {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  const seen = {};
  for (const [name, w] of [['calm', { direction: 90, strength: 0, gusts: 0 }], ['gale', { direction: 90, strength: 1, gusts: 1 }]]) {
    wind = w;
    await browser.goto(url);
    await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
    await cmd('map:grass_wind');
    await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "grass_wind"', { timeout: 60000, what: 'the wind map' });
    await sleep(1500);
    if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
    await cmd('view:32,32,24,0,50');
    await browser.waitFor('Number(document.body.dataset.blades ?? 0) > 0', { timeout: 60000, what: 'blades drawn' });
    if (name === 'calm') check(webgl ? 'culled on the CPU (WebGL 2)' : 'culled on the GPU (WebGPU)', (await data('bladesgpu')) === (webgl ? '0' : '1'), await data('bladesgpu'));
    // from straight above, as close as the editor comes
    await cmd('view:32.5,32.5,5,0,89');
    await sleep(3500);
    const [l, t, r, b] = (await data('viewrect')).split(',').map(Number);
    const rect = [Math.round(l + 30), Math.round(t + 30), Math.round(r - 30), Math.round(b - 30)];
    const lengths = [];
    const cells = [];
    // a few moments apart: the gusts come and go
    for (let k = 0; k < 4; k++) {
      const img = await browser.pixels(join(shots, `grass-wind-${webgl ? 'webgl-' : ''}${name}-${k}.png`));
      lengths.push(...outlines(img, rect));
      cells.push(cellPixels(img, rect));
      await sleep(700);
    }
    seen[name] = { lengths, cell: share(cells, 0.5) };
  }
  // a blade's length in pixels: a cell's (the grid's, as the calm field has it), its tip a
  // tenth nearer the eye (it stands up to BLADE of the 5 cells the eye is off), and its width
  const cell = seen.calm.cell;
  const most = BLADE * cell * 5 / (5 - BLADE) + 0.03 * cell;
  const [calm, gale] = [share(seen.calm.lengths, 0.95), share(seen.gale.lengths, 0.95)];
  console.log(`  a cell ${cell} px (${seen.gale.cell} in the gale); a blade at most ${most.toFixed(0)} px long; outlines (95%): calm ${calm.toFixed(0)} px of ${seen.calm.lengths.length}, gale ${gale.toFixed(0)} px of ${seen.gale.lengths.length} (longest ${Math.max(...seen.gale.lengths).toFixed(0)})`);
  check('the grid measured (a cell 150 to 400 px from 5 cells off)', cell >= 150 && cell <= 400 && Math.abs(seen.gale.cell - cell) <= 3, `${cell} and ${seen.gale.cell} px`);
  check('  blades seen, calm and in the gale', seen.calm.lengths.length >= 20 && seen.gale.lengths.length >= 20, `${seen.calm.lengths.length} and ${seen.gale.lengths.length}`);
  check('  the gale lays them over (longer from above than calm)', gale > calm * 1.3, `${gale.toFixed(0)} px against ${calm.toFixed(0)}`);
  // (a cell 307 px here, a blade at most 180: the gale's 95% about 140 px, the longest about
  // 146; before blades kept their length, 198 and 223, past a blade's own length)
  const longest = Math.max(...seen.gale.lengths);
  check('  never longer than they are, however hard the wind', gale <= most && longest <= most * 1.05, `95% within ${gale.toFixed(0)} px, the longest ${longest.toFixed(0)}, a blade ${most.toFixed(0)} px long`);
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
};

// --wind: every kind of plant (`PLANTS`) calm, in the author's wind and in a gale with its
// strongest gusts (blowing their way, across the view and towards the eye), seen side-on (15
// degrees down) and from the game's camera (58): each plant's outlines (a few moments apart,
// as the gusts come and go): their height on screen, which bending over may only shrink,
// never grow past calm's biggest (95% of them within it and a few pixels, the biggest within a
// tenth more: blades touching, the nearest a little nearer the eye as they lean towards it;
// calm's own 95% shifts with how many near and far are seen). Their box's diagonal is printed,
// not checked: from the game's camera, looking down, a plant lying over sideways shows more
// of its length than standing (which the eye sees foreshortened), so it looks longer at its
// own length, and that's as it should be (its true length is the top-down check's)
const plantsCheck = async () => {
  const WINDS = [['calm', { direction: 90, strength: 0, gusts: 0 }], ['author', AUTHOR_WIND], ['gale', { ...AUTHOR_WIND, strength: 1, gusts: 1 }], ['gale-across', { direction: 90, strength: 1, gusts: 1 }], ['gale-towards', { direction: 180, strength: 1, gusts: 1 }]];
  const seen = {};
  for (const [name, w] of WINDS) {
    wind = w;
    await browser.goto(url);
    await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
    await cmd('map:plants_wind');
    await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "plants_wind"', { timeout: 60000, what: 'the plants map' });
    await sleep(1500);
    if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
    for (const p of PLANTS) {
      for (const look of ['side', 'game']) {
        await cmd(`view:${p[look]}`);
        await sleep(3000);
        // (side-on, the picture's lower part alone: the nearer plants, not the far ones by the
        // horizon, standing in front of each other)
        const [l, t, r, b] = (await data('viewrect')).split(',').map(Number);
        const rect = [Math.round(l + 30), Math.round(look === 'side' ? t + 0.12 * (b - t) : t + 30), Math.round(r - 30), Math.round(b - 30)];
        const all = [];
        for (let k = 0; k < 4; k++) {
          const img = await browser.pixels(join(shots, `grass-plants-${webgl ? 'webgl-' : ''}${p.id}-${look}-${name}-${k}.png`));
          all.push(...boxes(img, rect, 25));
          await sleep(600);
        }
        const key = `${p.id} ${look}`;
        seen[key] ??= {};
        const hs = all.map((x) => x.h);
        const ds = all.map((x) => x.d);
        seen[key][name] = { n: all.length, h: share(hs, 0.95), hmax: Math.max(0, ...hs), d: share(ds, 0.95), dmax: Math.max(0, ...ds) };
      }
    }
  }
  for (const p of PLANTS) {
    for (const look of ['side', 'game']) {
      const at = seen[`${p.id} ${look}`];
      const calm = at.calm;
      const row = WINDS.map(([name]) => `${name} ${at[name].h.toFixed(0)}/${at[name].hmax.toFixed(0)} high, ${at[name].d.toFixed(0)}/${at[name].dmax.toFixed(0)} across (${at[name].n})`).join('; ');
      console.log(`  ${p.name}, ${look === 'side' ? 'side-on' : "the game's camera"} (95%/most px): ${row}`);
      check(`${p.name}, ${look === 'side' ? 'side-on' : "from the game's camera"}: seen calm`, calm.n >= 10, `${calm.n} outlines`);
      const past = (key) => WINDS.slice(1).filter(([name]) => at[name].n < 5 || at[name][key] > calm[`${key}max`] * 1.03 + 2 || at[name][`${key}max`] > calm[`${key}max`] * 1.1 + 3).map(([name]) => `${name} ${at[name][key].toFixed(0)}/${at[name][`${key}max`].toFixed(0)}`);
      const taller = past('h');
      check('  never taller on screen in the wind than calm', taller.length === 0, taller.length ? `${taller.join(', ')} px against ${calm.h.toFixed(0)}/${calm.hmax.toFixed(0)} calm` : 'within calm\'s in every wind');
      const across = past('d');
      console.log(`  (across, for the record: ${across.length ? `${across.join(', ')} px past calm's ${calm.d.toFixed(0)}/${calm.dmax.toFixed(0)}, lying over sideways` : 'within calm\'s in every wind'})`);
    }
  }
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
};

if (windy) {
  try {
    await windCheck();
    await plantsCheck();
  } catch (e) {
    check('ran to its end', false, e.message);
  } finally {
    await browser.close();
    server.close();
  }
  console.log(failed ? `${failed} failed` : 'all good');
  process.exit(failed ? 1 : 0);
}

try {
  await browser.viewport(1400, 900);
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:grass_check');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "grass_check"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd('view:32,32,24,0,50');
  await browser.waitFor('Number(document.body.dataset.grass ?? 0) > 0', { timeout: 60000, what: 'grass copies drawn' });
  check('culled on the GPU (WebGPU)', (await data('grassgpu')) === '1', await data('grassgpu'));
  const mid = await look('32,32,24,0,50', 'mid');
  const near = await look('20,52,8,0,40', 'near');
  const far = await look('32,32,70,0,55', 'far');
  // the made-up model as made, a copy a cell: 4,096 copies of 16,000 vertices
  const each = model.vertices;
  check('copies drawn, some out of sight', mid.copies > 500 && mid.copies < S * (S - 3), `${mid.copies} of ${S * (S - 3)}`);
  // (about DENSITY 1.5 vertices a pixel of the picture: 1.9 million at most, give or take)
  for (const [name, at] of [['mid', mid], ['near', near], ['far', far]]) {
    check(`  ${name}: within what the picture shows, far fewer vertices than every copy as made`, at.vertices > 0 && at.vertices < 1400 * 900 * 2.5 && at.vertices < at.copies * each / 3,
      `${at.vertices} drawn against ${at.copies * each} as made`);
  }
  // the finest level drawn (0 as made); of the copies in sight (those just outside it, casting
  // their shadows in, are at the thinnest: the last level drawn), the share as made
  const finest = (at) => at.levels.findIndex((n) => n > 0);
  const made = (at) => at.levels[0] / Math.max(1, at.copies - at.levels[at.levels.findLastIndex((n) => n > 0)]);
  check('  up close fewer copies, nearly all in sight as made', near.copies < mid.copies && made(near) >= 0.8 && made(near) > made(mid),
    `${near.copies} copies, ${(made(near) * 100).toFixed(0)}% of those in sight as made (${(made(mid) * 100).toFixed(0)}% further off)`);
  check('  far off more copies, none at the finest levels', far.copies > mid.copies && finest(far) > finest(mid),
    `${far.copies} copies, the finest at level ${finest(far)}`);
  check('  the frame keeps up', mid.fps >= 20 && far.fps >= 20, `${mid.fps} and ${far.fps} fps`);
  // the engine's own blades on the same map, for the record (from the menu again)
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu again' });
  await cmd('map:grass_plain');
  await browser.waitFor('document.body.dataset.map === "grass_plain"', { timeout: 60000, what: 'the plain map' });
  await sleep(1500);
  const plain = await look('32,32,24,0,50', 'blades');
  check('  the engine\'s own blades where nothing grows: no copies', plain.copies === 0, `${plain.copies} copies, ${plain.fps} fps (copies: ${mid.fps} fps)`);
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
} catch (e) {
  check('ran to its end', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
