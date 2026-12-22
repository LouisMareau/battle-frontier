// The Build tool's toolbar in the built site's map editor, on blockcheck's made-up flat map served
// in the bundle. Keys 5 and 9 both open Build; the toolbar slides in (`buildbar`: sliding, then
// open within 300 ms) at the foot of the view with its eight marks left to right; W F R X pick
// their place (`buildplace`), D (Doors and windows, arriving with its own card) leaves it as it was
// and says so; Up, Down, PageUp and PageDown step the working level, a click on the level goes back
// to 0. One gesture, one undo step: a Walls click on the ground puts a block, a Walls drag on the
// ground a footprint of six, an Erase drag takes three out, an Erase click on the ground is refused
// and makes no step; undo takes them back one gesture at a time, a fourth undo changes nothing,
// redo brings all three again. Esc goes to Select and the toolbar slides away within 300 ms. Then
// the committed `test_meadow`, whose cottage the old Build tool made: it loads and draws, saves as
// it was, is picked through Select and edited (its roof made flat) with the toolbar away while it's
// open, and saved so. With --webgl, the page without WebGPU (WebGL 2).
// Screenshots to screenshots/toolbar-*.png (toolbar-webgl-*.png). Exits 1 when something fails.
//     node tools/toolbarcheck.mjs [--webgl]
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-toolbar');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: 16 x 12 of grass on level 0
const W = 16;
const H = 12;
const map = { id: 'toolbar_test', name: 'Toolbar test', width: W, height: H, legend: { g: 'grass' }, terrain: Array.from({ length: H }, () => 'g'.repeat(W)), levels: Array.from({ length: H }, () => '0'.repeat(W)) };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/toolbar_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9563, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html?saves=downloads`;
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
// over a cell's top, `level` levels up (a stroke's button held or not)
const top = async (x, z, level, buttons = 0) => {
  const p = await screen(x + 0.5, level * levelHeight, z + 0.5);
  await browser.move(...p, buttons);
  await sleep(300);
  return p;
};
// a gesture: pressed over the first cell's top, dragged over the others, let go
const stroke = async (cells, level) => {
  await top(cells[0][0], cells[0][1], level);
  await browser.press();
  await sleep(300);
  for (const [x, z] of cells.slice(1)) await top(x, z, level, 1);
  await browser.release();
  await sleep(700);
};
const shot = (name) => browser.screenshot(join(shots, `toolbar-${webgl ? 'webgl-' : ''}${name}.png`));
const blocks = async () => new Set((await data('blocks')).split(';').filter(Boolean));
const same = (a, b) => a.size === b.size && [...a].every((v) => b.has(v));
const show = (s) => [...s].sort().join(' ') || '(none)';
const key = async (k, mods) => {
  await browser.key(k, mods);
  await sleep(500);
};
// a key let go, then `buildbar` read every 50 ms for 300 ms: what it went through
const slide = async (k) => {
  const params = { key: k, code: k.length === 1 ? `Digit${k}` : k, windowsVirtualKeyCode: k.length === 1 ? k.charCodeAt(0) : k === 'Escape' ? 27 : 0, modifiers: 0 };
  await browser.send('Input.dispatchKeyEvent', { type: 'keyDown', ...params });
  await browser.send('Input.dispatchKeyEvent', { type: 'keyUp', ...params });
  const seen = [];
  for (let t = 0; t <= 300; t += 50) {
    seen.push((await data('buildbar')) || '-');
    await sleep(50);
  }
  return seen;
};
const openMap = async (id) => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
  await cmd(`map:${id}`);
  await browser.waitFor(`document.body.dataset.state === "maps" && document.body.dataset.map === ${JSON.stringify(id)}`, { timeout: 60000, what: id });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
};
const MARKS = ['uiBuildWalls', 'uiBuildFloor', 'uiBuildOpenings', 'uiBuildRoof', 'uiBuildErase', 'uiBuildUp', 'uiBuildLevel', 'uiBuildDown'];
const cellsOf = (cells, s) => cells.map(([x, z]) => `${x},${z},${s}`);

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await openMap('toolbar_test');
  const backend = await data('backend');
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl ? !/webgpu/i.test(backend) : /webgpu/i.test(backend), backend);

  // 1. keys 5 and 9 open Build; the toolbar slides in, and away with another tool (the editor
  // opens on the tool it last had: Select first)
  await key('1');
  check('Select first: no toolbar', (await data('tool')) === 'select' && (await data('buildbar')) === '', `${await data('tool')} · ${await data('buildbar')}`);
  let seen = await slide('5');
  check('key 5: the Build tool', (await data('tool')) === 'build', await data('tool'));
  check('  the toolbar slides in, open within 300 ms', seen.includes('sliding') && seen.at(-1) === 'open', seen.join(' '));
  await key('1');
  await sleep(300);
  check('key 1: Select, the toolbar away', (await data('tool')) === 'select' && (await data('buildbar')) === '', `${await data('tool')} · ${await data('buildbar')}`);
  seen = await slide('9');
  check('key 9: the Build tool too', (await data('tool')) === 'build' && seen.at(-1) === 'open', `${await data('tool')} · ${seen.join(' ')}`);

  // 2. its eight marks, left to right at the foot of the view
  const pos = [];
  for (const m of MARKS) pos.push(await at(m));
  check('the eight marks on screen', pos.every(([x, y]) => x > 0 && y > 0), MARKS.map((m, i) => `${m}=${pos[i].join(',')}`).join(' '));
  check('  left to right in one row', pos.every((p, i) => i === 0 || p[0] > pos[i - 1][0]) && pos.every((p) => Math.abs(p[1] - pos[0][1]) < 2), pos.map((p) => p.join(',')).join(' '));
  check('  at the foot of the view', pos[0][1] > 600, `y ${pos[0][1]} of 900`);
  check('  Walls picked first', (await data('buildplace')) === 'walls', await data('buildplace'));
  await browser.move(...pos[4]);
  await sleep(1200);
  await shot('1-toolbar');

  // 3. each key its place; D (arriving) leaves it as it was
  for (const [k, want] of [['f', 'floor'], ['r', 'roof'], ['x', 'erase']]) {
    await key(k);
    check(`key ${k.toUpperCase()}: ${want}`, (await data('buildplace')) === want, await data('buildplace'));
  }
  await key('d');
  check('key D: Erase kept, Doors and windows arriving', (await data('buildplace')) === 'erase' && /Doors and windows: arriving/.test(await data('status')), `${await data('buildplace')} · ${await data('status')}`);
  await key('w');
  check('key W: walls', (await data('buildplace')) === 'walls', await data('buildplace'));
  await press('uiBuildErase');
  check('the Erase button: erase', (await data('buildplace')) === 'erase', await data('buildplace'));
  await press('uiBuildOpenings');
  check('the dimmed Doors and windows button: Erase kept', (await data('buildplace')) === 'erase', await data('buildplace'));
  await press('uiBuildWalls');
  check('the Walls button: walls', (await data('buildplace')) === 'walls', await data('buildplace'));

  // 4. the working level
  const level = () => data('level');
  check('level 0 to start', (await level()) === '0', await level());
  await press('uiBuildUp');
  check('Up: level 1', (await level()) === '1', await level());
  await press('uiBuildUp');
  check('Up again: level 2', (await level()) === '2', await level());
  await press('uiBuildDown');
  check('Down: level 1', (await level()) === '1', await level());
  await press('uiBuildLevel');
  check('a click on the level: back to 0', (await level()) === '0', await level());
  await key('PageUp');
  check('PageUp: level 1', (await level()) === '1', await level());
  await key('PageDown');
  check('PageDown: level 0', (await level()) === '0', await level());

  // 5. one gesture, one undo step
  await browser.move(1300, 450);
  await cmd('view:6,6,22,0,55');
  await sleep(800);
  const s0 = await blocks();
  check('no blocks to start', s0.size === 0, show(s0));
  await stroke([[3, 3]], 0);
  const s1 = await blocks();
  check('Walls: a click on the ground puts one block', same(s1, new Set(['3,3,0'])), show(s1));
  const foot = [];
  for (const z of [3, 4]) for (const x of [6, 7, 8]) foot.push([x, z]);
  await stroke([[6, 3], [7, 3], [8, 4]], 0);
  const s2 = await blocks();
  check('Walls: a drag on the ground lays a footprint of six', same(s2, new Set([...s1, ...cellsOf(foot, 0)])), show(s2));
  await press('uiBuildErase');
  await stroke([[6, 3], [7, 3], [8, 3]], 1);
  const s3 = await blocks();
  check('Erase: a drag takes out the three crossed', same(s3, new Set([...s1, ...cellsOf([[6, 4], [7, 4], [8, 4]], 0)])), show(s3));
  await browser.click(...(await top(12, 2, 0)));
  await sleep(600);
  check('Erase on the ground: refused, saying why', (await data('status')) === 'Blocks: that\'s the ground, not a block' && same(await blocks(), s3), `${await data('status')} · ${show(await blocks())}`);
  await key('z', { ctrl: true });
  check('undo: the Erase drag back whole (the refused click made no step)', same(await blocks(), s2), show(await blocks()));
  await key('z', { ctrl: true });
  check('undo: the footprint gone whole', same(await blocks(), s1), show(await blocks()));
  await key('z', { ctrl: true });
  check('undo: the click\'s block gone', same(await blocks(), s0), show(await blocks()));
  await key('z', { ctrl: true });
  check('a fourth undo changes nothing', same(await blocks(), s0), show(await blocks()));
  for (let i = 0; i < 3; i++) await key('y', { ctrl: true });
  check('redo three times brings all three gestures again', same(await blocks(), s3), show(await blocks()));

  // 6. Esc: Select, the toolbar slides away
  await browser.move(1300, 450);
  await sleep(300);
  seen = await slide('Escape');
  check('Esc: Select', (await data('tool')) === 'select', await data('tool'));
  check('  the toolbar slides away within 300 ms', seen.includes('sliding') && seen.at(-1) === '-', seen.join(' '));
  await shot('2-away');

  // 7. a map the old Build tool made: test_meadow's cottage
  const committed = JSON.parse(readFileSync(join(root, 'content', 'data', 'maps', 'test_meadow.json'), 'utf8'));
  const save = async () => {
    rmSync(join(downloads, 'test_meadow.json'), { force: true });
    await press('uiSave');
    await sleep(1500);
    return JSON.parse(readFileSync(join(downloads, 'test_meadow.json'), 'utf8'));
  };
  await openMap('test_meadow');
  check('test_meadow loads with its buildings', Number(await data('buildings')) === committed.buildings.length && committed.buildings.length > 0, `${await data('buildings')} of ${committed.buildings.length}`);
  await cmd('view:11,10.5,14,0,58');
  await sleep(1500);
  // drawn: its south wall's pixels aren't the grass's in front of it
  const wall = await screen(11, 1.0, 12.0);
  const grass = await screen(14.5, 0, 11.5);
  const img = await browser.pixels(join(shots, `toolbar-${webgl ? 'webgl-' : ''}3-cottage.png`));
  const rgb = ([x, y]) => {
    const i = (Math.round(y) * img.width + Math.round(x)) * 4;
    return [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]];
  };
  const [a, b] = [rgb(wall), rgb(grass)];
  const apart = a.reduce((n, v, i) => n + Math.abs(v - b[i]), 0);
  check('  the cottage drawn: its wall unlike the grass beside it', apart > 60, `wall ${a} · grass ${b} · ${apart} apart`);
  const loaded = await save();
  check('  saved untouched: the cottage as committed', JSON.stringify(loaded.buildings) === JSON.stringify(committed.buildings), `${JSON.stringify(loaded.buildings).length} chars, ${JSON.stringify(committed.buildings).length} committed`);
  await key('1');
  await browser.click(...(await screen(11.0, 1.0, 10.5)));
  await sleep(500);
  check('  picked through Select', (await data('selection')) === 'building:0', await data('selection'));
  await press('uiEditBuilding');
  check('  Edit: the old-style building open in Build', (await data('build')) === 'design' && (await data('tool')) === 'build', `${await data('build')} · ${await data('tool')}`);
  await sleep(300);
  check('  no toolbar while it\'s open', (await data('buildbar')) === '', `buildbar ${(await data('buildbar')) || '(none)'}`);
  await press('uiStructure');
  await press('uiFlatRoof');
  await press('uiConfirm');
  await sleep(500);
  check('  confirmed', (await data('build')) === '', await data('build'));
  const edited = await save();
  const cottage = edited.buildings.find((x) => x.id === 'cottage');
  check('  saved with its roof made flat, nothing else of it changed', cottage?.flat_roof === true && JSON.stringify({ ...cottage, flat_roof: undefined }) === JSON.stringify({ ...committed.buildings.find((x) => x.id === 'cottage'), flat_roof: undefined }), JSON.stringify(cottage?.flat_roof));
  if (browser.errors.length) {
    failed++;
    console.log('PAGE ERRORS:\n' + browser.errors.join('\n'));
  }
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
