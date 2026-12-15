// Under hidden and see-through water in the built site's map editor, on a made-up map served in
// the bundle (the sea over a shelf at -2, a cliff of the sea's own terrain down to a floor at -6,
// the Abyss cut in that floor, a strip of sand to the west): with the editor's Water on Hidden,
// and again on See-through, the Abyss reads as a dark void (its closing top and its walls each
// at most ABYSS_MAX median luminance) and the cliff under the sea as ground, not as the sea (its
// blue leading red and green by at most BLUE_MAX); the same pixels with the
// Water on Normal are printed as the baseline. The Water choice the profile had is put back.
// Screenshots to screenshots/abyss-*.png. Exits 1 when something fails.
//     node tools/abysscheck.mjs [--webgl]
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
mkdirSync(shots, { recursive: true });
const webgl = process.argv.includes('--webgl');
const tag = webgl ? 'webgl-' : '';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the bars: the design's dark void, and a cliff that doesn't read as the sea
const ABYSS_MAX = 30;
const BLUE_MAX = 15;

// the map: 16 x 14; sand on 0 at x 0-2; the sea from x 3: its floor on -2 at z 0-4 (the shelf),
// on -6 from z 5 (the cliff between them faces south, along z 5), the Abyss at x 9-12, z 8-11
const W = 16;
const H = 14;
const SHELF = -2;
const DEEP = -6;
const abyss = (x, z) => x >= 9 && x <= 12 && z >= 8 && z <= 11;
const terrain = [];
const levels = [];
for (let z = 0; z < H; z++) {
  let t = '';
  let l = '';
  for (let x = 0; x < W; x++) {
    t += x < 3 ? 's' : 'o';
    l += x < 3 ? '0' : abyss(x, z) ? '~' : z < 5 ? '#' : '(';
  }
  terrain.push(t);
  levels.push(l);
}
const map = { id: 'abyss_test', name: 'Abyss test', width: W, height: H, legend: { s: 'sand', o: 'ocean' }, terrain, levels };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/abyss_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  // the colours as they are: no cloud shadows drifting over, no colour steps
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9527, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${process.env.ANGLE ?? 'd3d11'}`, '--enable-unsafe-webgpu', '--mute-audio'] });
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
  await sleep(400);
};
const screen = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return at('point');
};
// a box of pixels round a point (rx either way across, ry up and down): its mean colour, its
// luminance (the median pixel's: the see-through water's light streaks, moving with its waves,
// cover a part of it now and then) and how far its blue leads its red and green
const patch = (img, [cx, cy], rx, ry = rx) => {
  const sum = [0, 0, 0];
  const lums = [];
  for (let y = Math.round(cy) - ry; y <= Math.round(cy) + ry; y++) {
    for (let x = Math.round(cx) - rx; x <= Math.round(cx) + rx; x++) {
      const i = (y * img.width + x) * 4;
      for (let k = 0; k < 3; k++) sum[k] += img.rgba[i + k];
      lums.push(0.3 * img.rgba[i] + 0.59 * img.rgba[i + 1] + 0.11 * img.rgba[i + 2]);
    }
  }
  lums.sort((a, b) => a - b);
  const [r_, g, b] = sum.map((s) => s / lums.length);
  return { rgb: [r_, g, b], lum: lums[lums.length >> 1], blue: b - (r_ + g) / 2 };
};
const show = (p) => `rgb ${p.rgb.map((v) => v.toFixed(0)).join(',')}, luminance ${p.lum.toFixed(0)}, blue lead ${p.blue.toFixed(0)}`;
// the Water as the top bar sets it, settled (its fade is about a third of a second)
const setWater = async (label, name) => {
  await press('uiWater');
  await press(`uiWater${label}`);
  await browser.waitFor(`(document.body.dataset.water ?? '').startsWith(${JSON.stringify(name + ':')})`, { timeout: 5000, what: `the Water on ${label}` });
  await sleep(1200);
  return data('water');
};
// the Abyss's middle, and its closing top (four levels under the deepest ground), seen from
// high up; the cliff's face half way down it, seen from the south, away from the Abyss
const look = async (mode) => {
  await cmd('view:11,10,18,0,80');
  await sleep(1200);
  const hole = await screen(11, (DEEP - 4) * levelHeight, 10);
  const top = await browser.pixels(join(shots, `abyss-${tag}hole-${mode}.png`));
  const a = patch(top, hole, 60);
  // its north wall (the floor's face going down into it, facing the eye), a level down it
  const wall = await screen(11, (DEEP - 1) * levelHeight, 8.02);
  const w = patch(top, wall, 80, 3);
  await cmd('view:6,9,12,0,30');
  await sleep(1200);
  const face = await screen(6, ((SHELF + DEEP) / 2) * levelHeight, 5.02);
  const side = await browser.pixels(join(shots, `abyss-${tag}cliff-${mode}.png`));
  const c = patch(side, face, 4);
  return { a, w, c, hole, wall, face };
};

let before = null;
try {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
  before = await browser.evaluate("localStorage.getItem('editor-water')");
  await cmd('map:abyss_test');
  await browser.waitFor('document.body.dataset.map === "abyss_test" && document.body.dataset.loading === "0"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 450);
  await browser.key('g');
  console.log(`on ${webgl ? 'WebGL 2' : 'WebGPU'}`);

  const normal = await setWater('Normal', 'normal');
  const n = await look('normal');
  console.log(`baseline, the Water ${normal}: the Abyss's top ${show(n.a)} at ${n.hole}; its wall ${show(n.w)} at ${n.wall}; the cliff ${show(n.c)} at ${n.face}`);

  // hidden, then see-through (the water a light tint over the same)
  for (const [label, name, shown] of [['Hidden', 'hidden', '0.00'], ['Seethrough', 'clear', '0.20']]) {
    const got = await setWater(label, name);
    check(`the Water ${label}`, got === `${name}:${shown}`, got);
    const h = await look(name);
    check('  the Abyss a dark void: its top', h.a.lum <= ABYSS_MAX, `${show(h.a)} (at most ${ABYSS_MAX})`);
    check('  the Abyss a dark void: its walls', h.w.lum <= ABYSS_MAX, `${show(h.w)} (at most ${ABYSS_MAX})`);
    check('  the cliff under the sea not sea-blue', h.c.blue <= BLUE_MAX, `${show(h.c)} (blue lead at most ${BLUE_MAX})`);
  }
  if (browser.errors.length) {
    failed++;
    console.log('PAGE ERRORS:\n' + browser.errors.join('\n'));
  }
} finally {
  // the profile's Water as it was
  await browser.evaluate(before == null ? "localStorage.removeItem('editor-water')" : `localStorage.setItem('editor-water', ${JSON.stringify(before)})`).catch(() => {});
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
