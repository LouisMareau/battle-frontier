// The walker's clips in the built site's map editor, walking a made-up map served in the
// bundle (a field on level 1 with a ditch a level down along x 6, a jump over it at z 2, a
// shore on level 0 at x 12 and 13, the sea east of it, its floor at -1 then -2): the clip it
// plays for what it does, as the `clip` hook names it (every change caught in the page):
// standing (`idle`); walking, then standing again; running (Shift held); a jump over the ditch
// (`jump_forward`, `land`, then `idle`), and none of the landing when it walks straight on; down
// the ditch's edge (`drop`, `land_hard`); a clip played once (`act:pickup`) holding it still
// till it's over (the arrows wait), one nobody knows refused; out on the sea at the surface
// (`swim`), under it (`swim_under`) and back, nothing played once while swimming, ashore. All
// that with the hero's record left out of the bundle (the stand-in walks in its place: its
// shapes, nothing posed, `animated` 0); then with the hero's record given a rigged model (the
// flag pole's, served in the bundle): the walker posed every frame (`animated` 1) and its
// skinned part (the flag's red cloth) drawn where it stands, wherever it goes; then the hero
// as committed: posed, its own clips, drawn where it stands (the picture there changes when it
// walks off) and about 1.5 cells tall on the screen. Screenshots to screenshots/clip-*.png. Exits 1 when something fails.
//     node tools/clipcheck.mjs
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

// the map: 20 x 12; grass on level 1 west of x 12 but the ditch (0) along x 6, the shore (0)
// at x 12 and 13, the sea from x 14 (levels' characters below 0: -1 "!", -2 "#")
const W = 20;
const H = 12;
const level = (x) => (x === 6 || x === 12 || x === 13 ? '0' : x < 12 ? '1' : x < 16 ? '!' : '#');
const terrain = [];
const levels = [];
for (let z = 0; z < H; z++) {
  let t = '';
  let l = '';
  for (let x = 0; x < W; x++) {
    t += x < 14 ? 'g' : 'w';
    l += level(x);
  }
  terrain.push(t);
  levels.push(l);
}
const map = { id: 'clip_test', name: 'Clip test', width: W, height: H, legend: { g: 'grass', w: 'ocean' }, terrain, levels, jumps: [{ from: [5, 2], to: [7, 2] }] };
// the walker: 'stand-in' (the hero's record left out), 'flag' (the hero's record given the
// flag pole's rigged model) or 'hero' (as committed)
let walker = 'stand-in';
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/clip_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  if (walker === 'stand-in') delete bundle.files['props/hero.json'];
  if (walker === 'flag') bundle.files['props/hero.json'] = { ...bundle.files['props/hero.json'], model: 'models/flag_pole.glb' };
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9547, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(250);
};
const press = async (name) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(400);
};
// where a point of the world is on the screen
const screen = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
const shot = (name) => browser.screenshot(join(shots, `clip-${name}.png`));
// the clips played from now on, in order, each change of the hook caught in the page (it
// changes between two of our looks: a landing lasts a quarter of a second)
const watch = () =>
  browser.evaluate(`(() => {
    window.clips = [document.body.dataset.clip ?? ''];
    if (!window.clipWatch) {
      window.clipWatch = new MutationObserver(() => {
        const c = document.body.dataset.clip ?? '';
        if (window.clips[window.clips.length - 1] !== c) window.clips.push(c);
      });
      window.clipWatch.observe(document.body, { attributes: true, attributeFilter: ['data-clip'] });
    }
    return true;
  })()`);
const seen = () => browser.evaluate('window.clips');
// whether `want` comes in `got`, each straight after the one before
const inOrder = (got, want) => got.some((_, i) => want.every((w, k) => got[i + k] === w));
// a walk to a cell, standing there a moment
const to = async (x, z) => {
  await cmd(`walkto:${x},${z}`);
  await sleep(400);
};
// the editor on the test map at noon, walking
const open = async () => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:clip_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "clip_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd('period:12:00');
  await cmd('view:3.5,3.5,16,0,35');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  await press('uiWalk');
};
// how much of a box round a point of the screen is the flag's red
const red = (img, [cx, cy], r) => {
  let n = 0;
  let all = 0;
  for (let y = Math.round(cy - r); y <= cy + r; y++) {
    for (let x = Math.round(cx - r); x <= cx + r; x++) {
      const i = (y * img.width + x) * 4;
      const [R, G, B] = [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]];
      all++;
      if (R > 70 && R > 2 * G && R > 2 * B) n++;
    }
  }
  return n / all;
};
const pct = (v) => `${(v * 100).toFixed(1)}%`;
// the flag's cloth (2.45 to 2.95 over the walker's feet, from its pole's side to half a cell
// past its middle): the red over a box round it, and over the same box three cells east,
// where nothing stands
const cloth = async (name) => {
  const [x, z] = (await data('walker')).split(',').map(Number);
  const y = Number(await data('walkery'));
  const here = await screen(x + 0.5, y + 2.7, z + 0.5);
  const side = await screen(x + 1.1, y + 2.7, z + 0.5);
  const off = await screen(x + 3.5, y + 2.7, z + 0.5);
  const r = Math.max(4, Math.abs(side[0] - here[0]));
  const img = await browser.pixels(join(shots, `clip-${name}.png`));
  return { here: red(img, here, r), off: red(img, off, r), at: here };
};

try {
  await browser.viewport(1400, 900);
  await open();
  await to(3, 3);
  await watch();

  // 1. the stand-in: standing, nothing posed
  check('standing: idle', (await data('clip')) === 'idle', await data('clip'));
  check('  the stand-in: nothing posed', (await data('animated')) === '0', `animated ${await data('animated')}`);
  await shot('1-stand-in');

  // 2. walking, then standing again: one walk, unbroken between the steps
  await watch();
  await browser.key('ArrowDown', { hold: 500 });
  await sleep(500);
  let got = await seen();
  check('walking: walk, then idle once it stands', inOrder(got, ['idle', 'walk', 'idle']) && got.every((c) => c === 'idle' || c === 'walk') && got.filter((c) => c === 'walk').length === 1, `${got.join(' > ')}, walker at ${await data('walker')}`);

  // 3. running (Shift held)
  await to(3, 2);
  await watch();
  await browser.key('ArrowDown', { shift: true, hold: 400 });
  await sleep(500);
  got = await seen();
  check('running: run, then idle', inOrder(got, ['idle', 'run', 'idle']) && !got.includes('walk'), `${got.join(' > ')}, walker at ${await data('walker')}`);

  // 4. over the ditch: the jump's clip, its landing, standing
  await to(5, 2);
  await watch();
  await browser.key('ArrowRight');
  await sleep(900);
  got = await seen();
  check('a jump: jump_forward, land, idle', (await data('walker')) === '7,2' && inOrder(got, ['idle', 'jump_forward', 'land', 'idle']), `${got.join(' > ')}, walker at ${await data('walker')}`);
  // back over and walking straight on: no landing
  await watch();
  await browser.key('ArrowLeft', { hold: 600 });
  await sleep(500);
  got = await seen();
  check('  jumped back walking on: no landing', inOrder(got, ['jump_forward', 'walk']) && !got.includes('land'), `${got.join(' > ')}, walker at ${await data('walker')}`);

  // 5. down the ditch's edge (facing it, its arrow again with Shift): the drop, the heavier
  // landing, standing
  await to(5, 6);
  await browser.key('ArrowRight');
  await sleep(300);
  await watch();
  await browser.key('ArrowRight', { shift: true });
  await sleep(900);
  got = await seen();
  check('a ledge: drop, land_hard, idle', (await data('walker')) === '6,6' && inOrder(got, ['idle', 'drop', 'land_hard', 'idle']), `${got.join(' > ')}, walker at ${await data('walker')}`);

  // 6. a clip played once: held still till it's over
  await to(9, 8);
  await watch();
  await cmd('act:pickup');
  check('act:pickup: pickup', (await data('clip')) === 'pickup', await data('clip'));
  await browser.key('ArrowDown');
  check('  the arrows wait', (await data('walker')) === '9,8', await data('walker'));
  await sleep(800);
  got = await seen();
  check('  idle once over', (await data('clip')) === 'idle' && inOrder(got, ['idle', 'pickup', 'idle']), got.join(' > '));
  await browser.key('ArrowDown');
  await sleep(300);
  check('  then on its way', (await data('walker')) === '9,9', await data('walker'));
  await cmd('act:wave');
  check('a clip nobody knows: refused', (await data('clip')) === 'idle', await data('clip'));

  // 7. the sea: at the surface, under it, back up, ashore
  await cmd('diver:on');
  await to(13, 5);
  await browser.key('ArrowRight');
  await sleep(500);
  check('out on the sea: swim', (await data('walker')) === '14,5' && (await data('clip')) === 'swim', `${await data('clip')} at ${await data('walker')}`);
  await shot('2-swim');
  await cmd('act:throw');
  check('  nothing played once while swimming', (await data('clip')) === 'swim', await data('clip'));
  await browser.key('e');
  await sleep(600);
  check('  under the surface: swim_under', (await data('clip')) === 'swim_under', `${await data('clip')} at depth ${await data('depth')}`);
  await browser.key('q');
  await sleep(600);
  check('  back at the surface: swim', (await data('clip')) === 'swim', `${await data('clip')} at depth ${await data('depth')}`);
  await browser.key('ArrowLeft');
  await sleep(500);
  check('  ashore: idle', (await data('walker')) === '13,5' && (await data('clip')) === 'idle', `${await data('clip')} at ${await data('walker')}`);
  check('  the stand-in still: nothing posed', (await data('animated')) === '0', `animated ${await data('animated')}`);

  // 8. the hero's record given a rigged model: posed every frame, its skinned part where it
  // stands
  walker = 'flag';
  await open();
  await to(3, 3);
  await browser.waitFor('document.body.dataset.animated === "1"', { timeout: 30000, what: "the walker's rigged model posed" });
  await sleep(500);
  check('rigged: posed (animated 1), idle', (await data('clip')) === 'idle', await data('clip'));
  let c = await cloth('3-rigged');
  check("  its flag's cloth drawn where it stands", c.here > 0.03 && c.off < 0.005, `${pct(c.here)} red there (at ${c.at}), ${pct(c.off)} three cells east`);
  await watch();
  await browser.key('ArrowDown', { hold: 400 });
  await sleep(500);
  got = await seen();
  check('  walking: walk, then idle, posed all the way', inOrder(got, ['idle', 'walk', 'idle']) && (await data('animated')) === '1', `${got.join(' > ')}, animated ${await data('animated')}`);
  await to(9, 8);
  c = await cloth('4-rigged-moved');
  check("  its cloth with it elsewhere", c.here > 0.03 && c.off < 0.005, `${pct(c.here)} red there (at ${c.at}), ${pct(c.off)} three cells east`);

  // 9. the hero as committed: posed, its clips; drawn where it stands (a column over its feet
  // shows its rust, amber and skin, redder than green, where the grass two cells west shows
  // none), its top about 1.5 cells up
  walker = 'hero';
  await open();
  await to(3, 7);
  await browser.waitFor('document.body.dataset.animated === "1"', { timeout: 30000, what: "the hero's model posed" });
  await sleep(500);
  check('the hero: posed (animated 1), idle', (await data('clip')) === 'idle', await data('clip'));
  const [hx, hz] = (await data('walker')).split(',').map(Number);
  const hy = Number(await data('walkery'));
  const feet = await screen(hx + 0.5, hy, hz + 0.5);
  const cell = Math.abs(feet[1] - (await screen(hx + 0.5, hy + 1.5, hz + 0.5))[1]) / 1.5;
  const [west] = await screen(hx - 1.5, hy, hz + 0.5);
  await shot('5-hero');
  const img = await browser.pixels(join(shots, 'clip-5-hero.png'));
  // the rows, from 2.2 cells over the feet down to them, where a column half a cell wide round
  // `cx` has pixels redder than green
  const redRows = (cx) => {
    const rows = [];
    for (let y = Math.round(feet[1] - 2.2 * cell); y <= Math.round(feet[1]); y++) {
      let n = 0;
      for (let d = -cell / 4; d <= cell / 4; d++) {
        const i = (y * img.width + Math.round(cx + d)) * 4;
        if (img.rgba[i] > img.rgba[i + 1] + 10) n++;
      }
      if (n > cell / 16) rows.push(y);
    }
    return rows;
  };
  const rows = redRows(feet[0]);
  const top = rows.length ? (feet[1] - Math.min(...rows)) / cell : 0;
  check('  drawn where it stands', rows.length > cell && redRows(west).length === 0, `${rows.length} rows of it there, ${redRows(west).length} on the grass west (a cell ${cell.toFixed(1)} px)`);
  check('  about 1.5 cells tall', top > 1.3 && top < 1.8, `its top ${top.toFixed(2)} cells over its feet`);
  await watch();
  await browser.key('ArrowUp', { hold: 400 });
  await sleep(500);
  got = await seen();
  check('  walking: walk, then idle, posed all the way', inOrder(got, ['idle', 'walk', 'idle']) && (await data('animated')) === '1', `${got.join(' > ')}, animated ${await data('animated')}`);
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
