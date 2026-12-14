// Painting levels in the built site's map editor, on a made-up map served in the bundle (a
// lowland, a hill two levels up in its north), seen from the south: the elevation field on one
// row with the Abyss, its arrows stepping a level, its level clicked going back to 0; with level 2 picked, the
// Ground brush aims at the cell under the pointer on its own ground (not where the pointer
// meets level 2), and a click raises that cell; a 3 x 3 stroke held still raises its nine
// cells and no more (the cells it's raised don't pull it towards the camera); with level 0
// picked, a cell of the hill's top sinks, the one under the pointer; ground raised to meet the
// hill's top joins it with no seam (the ground shader told the cells' new levels: it shaded the
// old cliff's foot along the join); below 0: PageDown past 0 picks -1 and a 3 x 3 dab sinks
// lowland to it (the pointer finds the pit's floor), the Abyss (the Ground brush's reserved
// option) makes a hole of its middle; the map saved, its levels changed there and nowhere
// else ('!' for -1, '~' for the Abyss). Screenshots to screenshots/level-*.png. Exits 1 when
// something fails.
//     node tools/levelcheck.mjs
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-levels');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: 20 x 16 of grass on level 0, the hill (level 2) from x 12 to 16 and z 2 to 5
const W = 20;
const H = 16;
const hill = (x, z) => x >= 12 && x <= 16 && z >= 2 && z <= 5;
const base = [];
for (let z = 0; z < H; z++) {
  let l = '';
  for (let x = 0; x < W; x++) l += hill(x, z) ? '2' : '0';
  base.push(l);
}
const map = { id: 'level_test', name: 'Level test', width: W, height: H, legend: { g: 'grass' }, terrain: base.map(() => 'g'.repeat(W)), levels: base };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/level_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  // a level of ground: half a floor (a character and room above it)
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9513, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
// saving downloads each file here, as this check reads them (the browser keeps them otherwise)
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
// the pointer over a cell's centre at a level's height: the cell the editor says is under it
const hover = async (x, z, level) => {
  const p = await screen(x + 0.5, level * levelHeight, z + 0.5);
  await browser.move(...p);
  await sleep(300);
  return { p, under: await data('groundcell') };
};
const shot = (name) => browser.screenshot(join(shots, `level-${name}.png`));

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:level_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "level_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  // the asset browser closed (it comes open, along the bottom): more of the view
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  await browser.key('2');
  check('the Ground tool, painting', (await data('tool')) === 'ground' && (await data('groundmode')) === 'paint', `${await data('tool')} ${await data('groundmode')}`);
  // the elevation field, on one line with the Abyss: its arrows step, its level goes back to 0
  const field = ['uiLevelNeg', 'uiLevelDown', 'uiLevel', 'uiLevelUp', 'uiLevelPos', 'uiAbyssLevel'];
  const spots = await Promise.all(field.map(at));
  const ys = spots.map(([, y]) => y);
  check('the elevation field and the Abyss on one row, left to right', spots.every(([x, y]) => x > 0 && y > 0) && Math.max(...ys) - Math.min(...ys) <= 4 && spots.every(([x], i) => i === 0 || x > spots[i - 1][0]), JSON.stringify(spots));
  await press('uiLevelUp');
  await press('uiLevelUp');
  check('the up arrow twice: level 2', (await data('level')) === '2', await data('level'));
  await press('uiLevel');
  check('the level clicked: back to 0', (await data('level')) === '0', await data('level'));
  await press('uiLevelDown');
  check('the down arrow: level -1', (await data('level')) === '-1', await data('level'));
  await shot('field');
  await press('uiLevel');
  await browser.click(700, 889); // the canvas gets the keys again
  await browser.key('PageUp');
  await browser.key('PageUp');
  check('level 2 picked', (await data('level')) === '2', await data('level'));
  await cmd('view:9,9,26,0,52');
  await sleep(600);

  // 1. a cell of the lowland: aimed at on its own ground, raised by a click
  const aim = await hover(6, 10, 0);
  check('level 2 picked, the brush aims at the cell under the pointer, on level 0', aim.under === '6,10,0', aim.under);
  await shot('1-aim');
  await browser.click(...aim.p);
  await sleep(500);
  const raised = await hover(6, 10, 2);
  check('  a click raises that cell', raised.under === '6,10,2', raised.under);

  // 2. a 3 x 3 stroke held still: its nine cells and no more
  await cmd('brush:1');
  const held = await hover(3, 9, 0);
  check('a 3 x 3 brush on the lowland, aimed at its own ground', held.under === '3,9,0', held.under);
  await browser.press();
  await sleep(900);
  await browser.release();
  await sleep(500);
  await shot('2-held');

  // 3. level 0 picked: a cell of the hill's top sinks, the one under the pointer
  await browser.key('PageDown');
  await browser.key('PageDown');
  check('level 0 picked', (await data('level')) === '0', await data('level'));
  await cmd('brush:0');
  await cmd('view:12,8,26,0,52');
  await sleep(600);
  const top = await hover(14, 5, 2);
  check('level 0 picked, the brush aims at the hill top under the pointer, on level 2', top.under === '14,5,2', top.under);
  await shot('3-sink-aim');
  await browser.click(...top.p);
  await sleep(500);
  const sunk = await hover(14, 5, 0);
  check('  a click sinks that cell', sunk.under === '14,5,0', sunk.under);
  await shot('4-sunk');

  // 3b. raised to the hill's level against its edge: the ground runs on, no seam where they join
  await browser.key('PageUp');
  await browser.key('PageUp');
  check('level 2 picked again', (await data('level')) === '2', await data('level'));
  await cmd('view:12,8,20,0,52');
  await sleep(600);
  for (const x of [12, 13]) {
    const { p } = await hover(x, 6, 0);
    await browser.click(...p);
    await sleep(300);
  }
  // (the brush's square off the ground being measured)
  await browser.move(1300, 450);
  await sleep(1200);
  const joined = await browser.pixels(join(shots, 'level-5-joined.png'));
  const light = ([x, y]) => {
    const i = (Math.round(y) * joined.width + Math.round(x)) * 4;
    return joined.rgba[i] * 0.3 + joined.rgba[i + 1] * 0.59 + joined.rgba[i + 2] * 0.11;
  };
  const byJoin = [];
  const onHill = [];
  for (const x of [12.3, 12.7, 13.3, 13.7]) {
    byJoin.push(light(await screen(x, 2 * levelHeight, 6.12)));
    onHill.push(light(await screen(x, 2 * levelHeight, 5.5)));
  }
  const mean = (a) => a.reduce((t, v) => t + v, 0) / a.length;
  check('  raised to meet the hill: no seam where they join, the ground as light on both sides', mean(byJoin) > mean(onHill) * 0.93,
    `${mean(byJoin).toFixed(0)} by the join, ${mean(onHill).toFixed(0)} on the hill`);

  // 3c. below 0: level -1 picked, a 3 x 3 pit of the lowland sunk to it; the Abyss in its
  // middle (a pit one cell wide hides its floor behind the cell in front, seen from the south)
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  for (let i = 0; i < 3; i++) await browser.key('PageDown');
  check('level -1 picked, below 0', (await data('level')) === '-1', await data('level'));
  await cmd('view:9,11,20,0,52');
  await cmd('brush:1');
  await sleep(600);
  const low = await hover(8, 12, 0);
  check('level -1 picked, the brush aims at the lowland cell under the pointer', low.under === '8,12,0', low.under);
  await browser.click(...low.p);
  await sleep(500);
  await cmd('brush:0');
  const below = await hover(8, 12, -1);
  check('  a click sinks a pit below 0, and the pointer finds its floor', below.under === '8,12,-1', below.under);
  await press('uiAbyss');
  await browser.click(...(await hover(8, 12, -1)).p);
  await sleep(500);
  const abyss = await hover(8, 12, -1);
  check('  the Abyss painted in its middle, found where the lowest ground is', abyss.under === '8,12,-128', abyss.under);
  await shot('6-below-and-abyss');
  await press('uiAbyss');

  // 4. saved: the levels changed there, and nowhere else
  await press('uiSave');
  await sleep(1500);
  const saved = JSON.parse(readFileSync(join(downloads, 'level_test.json'), 'utf8'));
  const want = base.map((row, z) => [...row].map((c, x) => (x === 6 && z === 10) || (x >= 2 && x <= 4 && z >= 8 && z <= 10) || (z === 6 && (x === 12 || x === 13)) ? '2' : x === 14 && z === 5 ? '0' : x === 8 && z === 12 ? '~' : x >= 7 && x <= 9 && z >= 11 && z <= 13 ? '!' : c).join(''));
  const off = [];
  for (let z = 0; z < H; z++) {
    for (let x = 0; x < W; x++) {
      const got = saved.levels?.[z]?.[x] ?? '0';
      if (got !== want[z][x]) off.push(`${x},${z} is ${got} (wanted ${want[z][x]})`);
    }
  }
  check('saved: raised and sunk where the pointer was, nowhere else', off.length === 0, off.join('; ') || `${saved.levels?.length} rows`);
  // the Toolbox asked for 200, its least: the elevation field shrinks its sliders to fit, on one
  // row, and never widens the panel past what the tools' grid above it takes (three buttons 72
  // wide and their spaces, 249 with the panel's margins)
  const layoutBefore = await browser.evaluate(`localStorage.getItem('editor_layout')`);
  await browser.evaluate(`(localStorage.setItem('editor_layout', JSON.stringify({ panes: { ...(JSON.parse(localStorage.getItem('editor_layout') ?? '{}').panes ?? {}), toolbox: { open: true, docked: true, side: 'left', size: 200 } } })), true)`);
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu again' });
  await cmd('map:level_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "level_test"', { timeout: 60000, what: 'the test map again' });
  await sleep(2500);
  const narrow = await Promise.all(field.map(at));
  const kept = JSON.parse(await browser.evaluate(`localStorage.getItem('editor_layout') ?? '{}'`)).panes?.toolbox?.size;
  const nys = narrow.map(([, y]) => y);
  check('the Toolbox asked for 200: no wider than the grid of tools makes it', kept <= 250, `kept ${kept}`);
  check('  the elevation field and the Abyss inside it, on one row', narrow.every(([x, y]) => x > 0 && x < kept - 8 && y > 0) && Math.max(...nys) - Math.min(...nys) <= 4 && narrow.every(([x], i) => i === 0 || x > narrow[i - 1][0]), JSON.stringify(narrow));
  await shot('field-narrow');
  // the layout as it was, for the next run
  await browser.evaluate(`(${layoutBefore === null ? `localStorage.removeItem('editor_layout')` : `localStorage.setItem('editor_layout', ${JSON.stringify(layoutBefore)})`}, true)`);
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
