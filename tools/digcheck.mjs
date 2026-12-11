// The Dig tool in the built site's map editor, on a made-up map served in the bundle (a
// lowland at level 0 with a barrel on one cell, a mountain six levels up in its middle), seen
// from the south. Each click takes out the block under the pointer, nothing is remembered: a
// click on the lowland lowers that cell a level, a second click on the new top lowers it again
// (a hole two levels deep, no hollow); a click on the mountain's south face opens a hollow a
// level high in that face's cell, a click into the hole on the wall behind it carries the
// tunnel a cell on; a drag along the lowland lowers each cell crossed a level, in one undo
// step; undo takes that stroke back and redo brings it again; a click on the barrel's cell is
// refused, the status saying why, and makes no undo step; the tunnel's mouth is dark against
// the lit rock beside it; the map saved as format 2 with its hollows and the dug levels,
// nothing else changed; the saved file opened again, the same hollows; a tunnel cell sunk with
// the Ground tool, its hollow kept under the new top, saved (passing `content check`) and
// opened again with the top it was given. With --webgl, the page without WebGPU (WebGL 2).
// Screenshots to screenshots/dig-*.png (dig-webgl-*.png). Exits 1 when something fails.
//     node tools/digcheck.mjs [--webgl]
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-dig');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: 20 x 16 of grass on level 0, the mountain (level 6) from x 8 to 13 and z 2 to 8, a
// barrel on the lowland at 2, 13
const W = 20;
const H = 16;
const TOP = 6;
const BARREL = [2, 13];
const mountain = (x, z) => x >= 8 && x <= 13 && z >= 2 && z <= 8;
const base = [];
for (let z = 0; z < H; z++) {
  let l = '';
  for (let x = 0; x < W; x++) l += mountain(x, z) ? String(TOP) : '0';
  base.push(l);
}
let map = { id: 'dig_test', name: 'Dig test', width: W, height: H, legend: { g: 'grass' }, terrain: base.map(() => 'g'.repeat(W)), levels: base, props: [{ prop: 'barrel', at: [BARREL[0] + 0.5, BARREL[1] + 0.5], level: 0 }] };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/dig_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9517, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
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
// the pointer over a point of the world (a stroke's button held or not): the tile the Dig tool is on
const hover = async (x, y, z, buttons = 0) => {
  const p = await screen(x, y, z);
  await browser.move(...p, buttons);
  await sleep(300);
  return { p, hit: await data('dighit') };
};
// over a cell's top
const top = (x, z, level, buttons = 0) => hover(x + 0.5, level * levelHeight, z + 0.5, buttons);
// a click where the pointer is aimed, and the status it leaves
const click = async (aim) => {
  await browser.click(...aim.p);
  await sleep(500);
  return data('status');
};
// a stroke: pressed over the first cell's top, dragged over the others, let go
const stroke = async (cells, level) => {
  await top(cells[0][0], cells[0][1], level);
  await browser.press();
  await sleep(300);
  for (const [x, z] of cells.slice(1)) await top(x, z, level, 1);
  await browser.release();
  await sleep(400);
};
// the slab each cell's top is on, as the pointer finds it straight from above (seen slanting,
// a trench a cell wide hides its floor behind its wall)
const tops = async (cells, level) => {
  await cmd(`view:${cells[0][0] + 2},${cells[0][1]},16,0,89`);
  await sleep(600);
  const got = [];
  for (const [x, z] of cells) got.push((await top(x, z, level)).hit);
  return got;
};
const shot = (name) => browser.screenshot(join(shots, `dig-${webgl ? 'webgl-' : ''}${name}.png`));
// the hollows the editor holds, as a set of "x,z,from,to"
const voids = async () => new Set((await data('voids')).split(';').filter(Boolean));
const same = (a, b) => a.size === b.size && [...a].every((v) => b.has(v));
const show = (s) => [...s].sort().join(' ');

// what the map should hold in the end: a tunnel two cells long, a level high; a strip of the
// lowland a level down; the hole two levels down
const tunnel = new Set(['10,8,0,1', '10,7,0,1']);
const strip = [[2, 4], [3, 4], [4, 4], [5, 4], [6, 4]];
const HOLE = [4, 12];
const openMap = async () => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
  await cmd('map:dig_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "dig_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
};

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await openMap();
  await browser.key('8');
  const backend = await data('backend');
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl ? !/webgpu/i.test(backend) : /webgpu/i.test(backend), backend);
  check('the Dig tool', (await data('tool')) === 'dig', await data('tool'));
  await cmd('view:6,10,24,0,52');
  await sleep(600);

  // 1. a hole: the lowland's top block taken, then the new top's
  const aim = await top(...HOLE, 0);
  check('over the lowland: its top block, the slab under level 0', aim.hit === '4,12,-1', aim.hit);
  let said = await click(aim);
  check('  a click lowers it a level', said.endsWith('4, 12 lowered a level') && (await data('dirty')) === '1', said);
  await cmd('view:4,12,16,0,89');
  await sleep(600);
  const deeper = await top(...HOLE, -1);
  check('  the pointer finds the new top', deeper.hit === '4,12,-2', deeper.hit);
  said = await click(deeper);
  check('  a second click lowers it again', said.endsWith('4, 12 lowered a level'), said);
  const floor = await top(...HOLE, -2);
  check('  the hole two levels deep', floor.hit === '4,12,-3', floor.hit);
  check('  no hollow: a hole only lowers the top', (await data('voids')) === '', await data('voids'));
  await shot('1-hole');

  // 2. a tunnel: the mountain's south face clicked at its bottom block, then the wall at the
  // back of the hole it made, seen low from the south
  await cmd('view:10,8,30,0,50');
  await sleep(600);
  const face = await hover(10.5, 0.5 * levelHeight, 9.05);
  check('over the mountain\'s south face: its bottom block', face.hit === '10,8,0', face.hit);
  said = await click(face);
  check('  a click opens a hollow a level high in that cell, the top kept', same(await voids(), new Set(['10,8,0,1'])) && said.endsWith('10, 8 hollowed at level 0'), `${show(await voids())} (${said})`);
  await cmd('view:10.5,12,8,0,15');
  await sleep(600);
  const back = await hover(10.5, 0.3 * levelHeight, 8.0);
  check('  into the hole: the wall at its back', back.hit === '10,7,0', back.hit);
  said = await click(back);
  check('  a click there carries the tunnel a cell on', same(await voids(), tunnel), `${show(await voids())} (${said})`);
  await shot('2-tunnel');

  // 3. a drag along the lowland: each cell crossed a level lower, one undo step
  await cmd('view:4,6,24,0,60');
  await sleep(600);
  await stroke(strip, 0);
  const lowered = strip.map(([x, z]) => `${x},${z},-2`);
  const flat = strip.map(([x, z]) => `${x},${z},-1`);
  let got = await tops(strip, -1);
  check('a drag lowers each cell crossed a level', got.join(' ') === lowered.join(' '), got.join(' '));
  check('  no hollow made', same(await voids(), tunnel), show(await voids()));

  // 4. undo and redo: a stroke at a time
  await browser.key('z', { ctrl: true });
  await sleep(400);
  got = await tops(strip, 0);
  check('undo takes the whole drag back', got.join(' ') === flat.join(' '), got.join(' '));
  check('  and only it: the tunnel kept', same(await voids(), tunnel), show(await voids()));
  await browser.key('y', { ctrl: true });
  await sleep(400);
  got = await tops(strip, -1);
  check('redo brings it again', got.join(' ') === lowered.join(' '), got.join(' '));

  // 5. refused: the barrel's cell isn't lowered from under it, the status says why, no undo
  // step is made (undo after it takes the drag back)
  await cmd('view:3,12,16,0,70');
  await sleep(600);
  const barrel = await top(...BARREL, 0);
  check('over the barrel\'s cell: its top block', barrel.hit === '2,13,-1', barrel.hit);
  said = await click(barrel);
  check('  a click is refused, saying why', said.endsWith('2, 13 not dug, something stands on it'), said);
  check('  the top kept', (await top(...BARREL, 0)).hit === '2,13,-1', await data('dighit'));
  await cmd('view:4,6,24,0,60');
  await sleep(600);
  await browser.key('z', { ctrl: true });
  await sleep(400);
  got = await tops(strip, 0);
  check('  no undo step: undo after it takes the drag back', got.join(' ') === flat.join(' '), got.join(' '));
  await browser.key('y', { ctrl: true });
  await sleep(400);
  got = await tops(strip, -1);
  check('  redo brings the drag again', got.join(' ') === lowered.join(' '), got.join(' '));

  // 6. drawn: the tunnel's mouth dark against the rock face beside it
  await browser.move(1300, 450);
  await cmd('view:10,10,14,0,25');
  await sleep(1500);
  const seen = await browser.pixels(join(shots, `dig-${webgl ? 'webgl-' : ''}3-mouth.png`));
  const light = ([x, y]) => {
    const i = (Math.round(y) * seen.width + Math.round(x)) * 4;
    return seen.rgba[i] * 0.3 + seen.rgba[i + 1] * 0.59 + seen.rgba[i + 2] * 0.11;
  };
  const mouth = light(await screen(10.5, 0.5 * levelHeight, 9.0));
  const rock = light(await screen(12.5, 0.5 * levelHeight, 9.0));
  check('the tunnel\'s mouth is dark against the rock beside it', mouth < rock * 0.8, `${mouth.toFixed(0)} in the mouth, ${rock.toFixed(0)} on the rock`);

  // 7. saved: format 2, the hollows, the dug levels, nothing else changed
  await press('uiSave');
  await sleep(1500);
  const saved = JSON.parse(readFileSync(join(downloads, 'dig_test.json'), 'utf8'));
  check('saved as format 2', saved.format === 2, String(saved.format));
  const savedVoids = new Set((saved.voids ?? []).map((v) => `${v.at[0]},${v.at[1]},${v.from},${v.to}`));
  check('  with the hollows dug', same(savedVoids, tunnel), JSON.stringify(saved.voids));
  const off = [];
  for (let z = 0; z < H; z++) {
    for (let x = 0; x < W; x++) {
      const got = saved.levels?.[z]?.[x] ?? '0';
      const w = x === HOLE[0] && z === HOLE[1] ? '#' : strip.some(([sx, sz]) => sx === x && sz === z) ? '!' : base[z][x];
      if (got !== w) off.push(`${x},${z} is ${got} (wanted ${w})`);
    }
  }
  check('  the hole two levels deep, the strip one, the tops elsewhere as they were', off.length === 0, off.join('; ') || `${saved.levels?.length} rows`);
  check('  the barrel kept', saved.props?.length === 1 && saved.props[0].prop === 'barrel', JSON.stringify(saved.props));
  check('  not dirty once saved', (await data('dirty')) === '0', await data('dirty'));

  // 8. the saved file opened again: the same hollows and tops, drawn the same
  map = saved;
  await openMap();
  check('opened again: the same hollows', same(await voids(), tunnel), show(await voids()));
  await browser.key('8');
  await cmd('view:4,12,16,0,89');
  await sleep(600);
  check('  the hole still two levels deep', (await top(...HOLE, -2)).hit === '4,12,-3', await data('dighit'));
  await cmd('view:10,10,14,0,25');
  await browser.move(1300, 450);
  await sleep(1500);
  await shot('4-reopened');

  // 9. a tunnel cell sunk with the Ground tool (level 2 over its hollow 0 to 1, seen straight
  // down): the hollow kept under the new top; saved, the file passes the content check; opened
  // again, the top still 2 and the same hollows
  await browser.key('2');
  for (let i = 0; i < 40 && (await data('level')) !== '2'; i++) await browser.key(Number(await data('level')) < 2 ? 'PageUp' : 'PageDown');
  await cmd('brush:0');
  check('the Ground tool, level 2 picked', (await data('tool')) === 'ground' && (await data('level')) === '2', `${await data('tool')} level ${await data('level')}`);
  await cmd('view:10,7,16,0,89');
  await sleep(600);
  const groundcell = async (x, z, level) => {
    const p = await screen(x + 0.5, level * levelHeight, z + 0.5);
    await browser.move(...p);
    await sleep(300);
    return { p, under: await data('groundcell') };
  };
  const dug = await groundcell(10, 7, TOP);
  check('  aimed at a tunnel cell, on its top', dug.under === `10,7,${TOP}`, dug.under);
  await browser.click(...dug.p);
  await sleep(500);
  check('  sunk to 2: its hollow kept under the top, the other kept', same(await voids(), tunnel), show(await voids()));
  check('  the top at 2', (await groundcell(10, 7, 2)).under === '10,7,2', await data('groundcell'));
  rmSync(join(downloads, 'dig_test.json'), { force: true });
  await press('uiSave');
  await sleep(1500);
  const sunkSaved = JSON.parse(readFileSync(join(downloads, 'dig_test.json'), 'utf8'));
  check('  saved with the top at 2', sunkSaved.levels?.[7]?.[10] === '2', sunkSaved.levels?.[7]);
  // the content check (Content::validate and the rest) over a copy of content/ holding the saved map
  const checkRoot = join(root, 'build', 'digcheck-root');
  rmSync(checkRoot, { recursive: true, force: true });
  cpSync(join(root, 'content'), join(checkRoot, 'content'), { recursive: true });
  writeFileSync(join(checkRoot, 'content', 'data', 'maps', 'dig_test.json'), JSON.stringify(sunkSaved, null, 2));
  const run = spawnSync('cargo', ['run', '-q', '-p', 'engine-content', '--bin', 'content', '--', 'check'], { cwd: root, env: { ...process.env, GAME_ROOT: checkRoot }, encoding: 'utf8' });
  const told = `${run.stdout ?? ''}${run.stderr ?? ''}`;
  check('  the saved map passes the content check', run.status === 0 && told.includes('no problems'), told.split('\n').filter((l) => l.startsWith('problem')).join('; ') || `exit ${run.status}`);
  rmSync(checkRoot, { recursive: true, force: true });
  map = sunkSaved;
  await openMap();
  await browser.key('2');
  await cmd('view:10,7,16,0,89');
  await sleep(600);
  check('opened again: the top still 2', (await groundcell(10, 7, 2)).under === '10,7,2', await data('groundcell'));
  check('  and the same hollows', same(await voids(), tunnel), show(await voids()));
  await shot('5-sunk-reopened');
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
