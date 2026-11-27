// Creatures dimmed by their level off a diver, in the built site's map editor, on a made-up
// map served in the bundle (a shore of grass on level 0 west of x 3, a sea column on x 3 and 4
// with its floor at -5, and east of it dry ground below the sea in bands: -1 on z 0-1, -2 on
// z 2-3, -3 on z 4-5, -4 from z 6, each band a zone of a creature with a model): with the
// diver at -1 the creatures 0, 1, 2 and 3 levels off are drawn at 1, 0.55, 0.25 and hidden
// (the `roamlook` hook: id:level:offset:shown); a level down they ease to their new look in
// about 0.3 s, nobody respawned; back at the surface everyone is drawn as always.
// Screenshots to screenshots/dim-*.png. Exits 1 when something fails.
//     node tools/dimcheck.mjs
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

// the map: 16 x 9 (levels' characters below 0: -1 "!", -2 "#", -3 "$", -4 "%", -5 "&")
const W = 16;
const H = 9;
const band = (z) => (z <= 1 ? 0 : z <= 3 ? 1 : z <= 5 ? 2 : 3);
const terrain = [];
const levels = [];
const zoneCells = [];
for (let z = 0; z < H; z++) {
  let t = '';
  let l = '';
  let c = '';
  for (let x = 0; x < W; x++) {
    t += x === 3 || x === 4 ? 'w' : 'g';
    l += x < 3 ? '0' : x <= 4 ? '&' : '!#$%'[band(z)];
    c += x >= 6 && x <= 14 ? 'abcd'[band(z)] : '.';
  }
  terrain.push(t);
  levels.push(l);
  zoneCells.push(c);
}
const marks = ['a', 'b', 'c', 'd'];
const map = {
  id: 'dim_test', name: 'Dim test', width: W, height: H, legend: { g: 'grass', w: 'water' }, terrain, levels,
  zone_cells: zoneCells,
  zones: marks.map((mark) => ({ mark, name: mark, count: 2, appear_inside: true, stay: [300, 300] })),
};
const all = (who) => ({ morning: [[who, 5]], day: [[who, 5]], night: [[who, 5]] });
const spawns = { id: 'dim_test', zones: Object.fromEntries(marks.map((m, k) => [m, all(`dimfish${k}`)])) };
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/dim_test.json'] = map;
  bundle.files['spawns/dim_test.json'] = spawns;
  for (let k = 0; k < 4; k++) bundle.files[`creatures/dimfish${k}.json`] = { id: `dimfish${k}`, name: `Dimfish ${k}`, prop: 'barrel' };
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9523, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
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
const shot = (name) => browser.screenshot(join(shots, `dim-${name}.png`));
// the creatures: { id, level, offset (null: not diving), shown }
const looks = async () =>
  (await data('roamlook'))
    .split(';')
    .filter(Boolean)
    .map((s) => {
      const [id, level, offset, shown] = s.split(':');
      return { id: Number(id), level: Number(level), offset: offset === '-' ? null : Number(offset), shown: Number(shown) };
    });
const key = async (k) => {
  await browser.key(k);
  await sleep(600);
};
const near = (a, b) => Math.abs(a - b) < 0.011;
const DIM = [1, 0.55, 0.25, 0];
// every creature drawn as its offset from a diver at `depth` says
const allAsDim = (list, depth) => list.length > 0 && list.every((r) => r.offset === Math.abs(r.level - depth) && near(r.shown, DIM[Math.min(r.offset, 3)]));
const brief = (list) => list.map((r) => `${r.level}/${r.offset}/${r.shown}`).join(' ');

try {
  await browser.viewport(1400, 900);
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:dim_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "dim_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd('view:8,-2,4.5,30,40');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  await press('uiWalk');
  await cmd('walkto:2,4');
  await sleep(500);
  await cmd('diver:on');
  await key('ArrowRight');
  check('out on the water', (await data('walker')) === '3,4' && Number(await data('depth')) === 0, await data('walker'));

  // 1. at the surface: everyone as always
  await sleep(6000);
  let list = await looks();
  check('creatures about, drawn as always at the surface', list.length >= 4 && list.every((r) => r.offset === null && r.shown === 1), brief(list));
  await shot('1-surface');

  // 2. a level down: 0, 1, 2 and 3 levels off at 1, 0.55, 0.25 and hidden
  await key('e');
  await sleep(400);
  list = await looks();
  check('diving at -1', Number(await data('depth')) === -1, await data('depth'));
  check('  dimmed by their level off the diver', allAsDim(list, -1), brief(list));
  for (let o = 0; o <= 3; o++) check(`  someone ${o} levels off`, list.some((r) => r.offset === o), brief(list));
  await shot('2-depth-1');
  const ids = list.map((r) => r.id).sort((a, b) => a - b);

  // 3. another level down: they ease to their new look, nobody respawned
  // sampled in the page each frame (a round trip from here takes longer than the fade)
  const hidden = list.find((r) => r.offset === 3);
  await browser.evaluate(`(() => {
    window.__dim = [];
    const t0 = performance.now();
    const id = ${JSON.stringify(String(hidden?.id))};
    const tick = () => {
      const r = (document.body.dataset.roamlook ?? '').split(';').find((s) => s.split(':')[0] === id);
      if (r) window.__dim.push([Math.round(performance.now() - t0), Number(r.split(':')[3])]);
      if (performance.now() - t0 < 1500) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    return true;
  })()`);
  await browser.key('e');
  await sleep(1600);
  // from the first frame it starts changing
  const all = await browser.evaluate('window.__dim');
  const start = all.findIndex(([, s]) => s > 0.001);
  const seen = start < 0 ? all : all.slice(start).map(([t, s]) => [t - all[start][0], s]);
  check('  the hidden one fades in, through between', seen.some(([, s]) => s > 0.01 && s < 0.24) && near(seen[seen.length - 1][1], 0.25), seen.map(([t, s]) => `${t}:${s}`).join(' '));
  const done = seen.find(([, s]) => near(s, 0.25));
  check('  in about the dive\'s time', done && done[0] < 700, done ? `${done[0]} ms` : 'never');
  list = await looks();
  check('at -2: dimmed by their new offsets', Number(await data('depth')) === -2 && allAsDim(list, -2), brief(list));
  check('  nobody respawned', JSON.stringify(list.map((r) => r.id).sort((a, b) => a - b)) === JSON.stringify(ids), `${ids} then ${list.map((r) => r.id)}`);
  await shot('3-depth-2');

  // 4. back at the surface: everyone as always
  await key('q');
  await key('q');
  await sleep(300);
  list = await looks();
  check('back at the surface: everyone as always', Number(await data('depth')) === 0 && list.every((r) => r.offset === null && r.shown === 1), brief(list));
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
