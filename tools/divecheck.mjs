// Diving in the built site's map editor, walking a made-up map served in the bundle (a shore
// of grass on level 0 west of x 6, the sea east of it: its floor at -1 on x 6, -2 on x 7 and 8,
// -3 from x 9, and the Abyss on x 12; the Sea, oceanic): without a diver the water stops the walker; with one
// (the check's `diver:on`, the party's ally in the story) it swims out at the surface, dives a
// level at a time with R (E) to the floor, sinking softly with the camera following and the
// depth beside the map's name, is refused below the floor, can't step ashore under water, is
// walled by a shallower floor, never enters the Abyss, rises a level at a time with L (Q) to
// the surface (and no higher), bobs there with the sea's waves drawn, and comes ashore. Screenshots to screenshots/dive-*.png. Exits
// 1 when something fails.
//     node tools/divecheck.mjs
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
mkdirSync(shots, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: 16 x 9; grass on 0 west of x 6, the sea from x 6 (levels' characters below 0: -1
// "!", -2 "#", -3 "$", the Abyss "~")
const W = 16;
const H = 9;
const floor = (x) => (x < 6 ? '0' : x === 6 ? '!' : x <= 8 ? '#' : x === 12 ? '~' : '$');
const terrain = [];
const levels = [];
for (let z = 0; z < H; z++) {
  let t = '';
  let l = '';
  for (let x = 0; x < W; x++) {
    t += x < 6 ? 'g' : 'w';
    l += floor(x);
  }
  terrain.push(t);
  levels.push(l);
}
const map = { id: 'dive_test', name: 'Dive test', width: W, height: H, legend: { g: 'grass', w: 'ocean' }, terrain, levels };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/dive_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  // a level of ground: half a floor (a character and room above it)
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9519, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(250);
};
const at = async (name) => (await data(name)).split(',').map(Number);
const press = async (name, wait = 400) => {
  const [x, y] = await at(name);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(wait);
};
// where a point of the world is on the screen
const screen = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return at('point');
};
const shot = (name) => browser.screenshot(join(shots, `dive-${name}.png`));
const state = async () => ({ walker: await data('walker'), depth: Number(await data('depth')), y: Number(await data('walkery')), label: await data('depthlabel'), dive: await data('dive') });
// a key, then a while for the step or the dive to finish: where the walker is after
const key = async (k) => {
  await browser.key(k);
  await sleep(600);
  return state();
};
const near = (a, b) => Math.abs(a - b) < 0.05;

try {
  await browser.viewport(1400, 900);
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:dive_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "dive_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd('view:7.5,0,4.5,30,30');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  await press('uiWalk');
  await cmd('walkto:5,4');
  await sleep(500);

  // 1. no diver: the water stops the walker, and R does nothing on land
  await cmd('diver:off');
  let s = await key('e');
  check('on land R does nothing', s.walker === '5,4' && s.depth === 0 && s.label === '', JSON.stringify(s));
  s = await key('ArrowRight');
  check('without a diver the water stops the walker', s.walker === '5,4', JSON.stringify(s));

  // 2. a diver: out onto the water, at the surface
  await cmd('diver:on');
  s = await key('ArrowRight');
  check('with a diver: out onto the water', s.walker === '6,4' && s.depth === 0 && near(s.y, 0), JSON.stringify(s));
  check('  the HUD says at the surface', s.label === 'At the surface', s.label);
  await shot('1-surface');

  // 3. down a level, softly, the camera following
  const before = await screen(6.5, 0, 4.5);
  await browser.key('e');
  const ys = [];
  for (let k = 0; k < 8; k++) {
    ys.push(Number(await data('walkery')));
    await sleep(40);
  }
  await sleep(400);
  s = await state();
  check('R: down a level', s.depth === -1 && near(s.y, -levelHeight) && s.label === 'Depth 1', JSON.stringify(s));
  check('  sinking all the way, never back up', ys.every((y, i) => i === 0 || y <= ys[i - 1] + 1e-3) && ys.some((y) => y < -0.01 && y > -levelHeight + 0.01), ys.map((y) => y.toFixed(2)).join(' '));
  const after = await screen(6.5, -levelHeight, 4.5);
  check('  the camera follows it down', Math.hypot(after[0] - before[0], after[1] - before[1]) < 6, `on screen at ${before} then ${after}`);
  await shot('2-depth-1');

  // 4. the floor: no deeper; no stepping ashore under water
  s = await key('e');
  check('the floor at -1: no deeper', s.depth === -1 && s.dive === 'floor', JSON.stringify(s));
  s = await key('ArrowLeft');
  check('no stepping ashore under water', s.walker === '6,4' && s.depth === -1, JSON.stringify(s));

  // 5. on over deeper water, down to -3, walled by the floor at -2, the Abyss never entered
  s = await key('ArrowRight');
  check('on over deeper water', s.walker === '7,4' && s.depth === -1, JSON.stringify(s));
  s = await key('e');
  check('  down to -2', s.depth === -2 && near(s.y, -2 * levelHeight) && s.label === 'Depth 2', JSON.stringify(s));
  await key('ArrowRight');
  s = await key('ArrowRight');
  check('  on at -2 over the floor at -3', s.walker === '9,4', JSON.stringify(s));
  s = await key('e');
  check('  down to -3', s.depth === -3 && s.label === 'Depth 3', JSON.stringify(s));
  s = await key('ArrowLeft');
  check('the floor at -2 walls the way at -3', s.walker === '9,4', JSON.stringify(s));
  await shot('3-depth-3');
  await key('ArrowRight');
  await key('ArrowRight');
  s = await key('ArrowRight');
  check('never into the Abyss', s.walker === '11,4', JSON.stringify(s));

  // 6. up a level at a time to the surface, no higher; the Abyss from the surface too
  for (const want of [-2, -1, 0]) {
    s = await key('q');
    check(`L: up to ${want}`, s.depth === want && near(s.y, want * levelHeight), JSON.stringify(s));
  }
  check('  at the surface', s.label === 'At the surface', s.label);
  s = await key('q');
  check('  no higher', s.depth === 0 && s.dive === 'surface', JSON.stringify(s));
  s = await key('ArrowRight');
  check('the Abyss, from the surface too', s.walker === '11,4', JSON.stringify(s));
  // out there at the surface it bobs with the sea's waves drawn (`walkerbob`: how far they
  // lift it as drawn; its level stays the surface's): up and down over 3 s, a wave's period
  const bobs = [];
  for (let k = 0; k < 30; k++) {
    bobs.push(Number(await data('walkerbob')));
    await sleep(100);
  }
  const [low, high] = [Math.min(...bobs), Math.max(...bobs)];
  check('  bobbing with the sea\'s waves at the surface', high - low > 0.1 && high <= 0.5 && low >= -0.5 && near(s.y, 0), `${low.toFixed(3)} to ${high.toFixed(3)}, at ${s.y}`);

  // 7. ashore along the surface
  for (let k = 0; k < 6; k++) s = await key('ArrowLeft');
  check('ashore', s.walker === '5,4' && s.depth === 0 && s.label === '', JSON.stringify(s));
  check('  no bobbing ashore', Number(await data('walkerbob')) === 0, await data('walkerbob'));
  await shot('4-ashore');
  if (browser.errors.length) check('no page errors', false, browser.errors.join(' | '));
} catch (e) {
  console.log(`FAIL ${e.message}`);
  failed++;
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
