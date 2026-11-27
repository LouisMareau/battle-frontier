// The Dig tool in the built site's map editor, on a made-up map served in the bundle (a
// lowland at level 0, a mountain six levels up in its middle), seen from the south: a hole two
// levels deep dug in the lowland (a click takes the top tile and picks its floor's level, -1;
// PageDown and a second click take the next); a tunnel into the mountain's south face (the
// face's tile picked, the drag over the mountain's top digs under it at that level), made two
// levels high; a cavern of 3 x 3 cells three levels high at the tunnel's end; undo takes the
// last stroke back and redo brings it again; the tunnel's mouth is dark against the lit rock
// beside it; the map saved as format 2 with its hollows and the hole's levels, nothing else
// changed; the saved file opened again, the same hollows; a cell over the cavern sunk with the
// Ground tool, its hollow cut under the new top, saved (passing `content check`) and opened
// again with the top it was given. Screenshots to screenshots/dig-*.png. Exits 1 when
// something fails.
//     node tools/digcheck.mjs
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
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

// the map: 20 x 16 of grass on level 0, the mountain (level 6) from x 8 to 13 and z 2 to 8
const W = 20;
const H = 16;
const TOP = 6;
const mountain = (x, z) => x >= 8 && x <= 13 && z >= 2 && z <= 8;
const base = [];
for (let z = 0; z < H; z++) {
  let l = '';
  for (let x = 0; x < W; x++) l += mountain(x, z) ? String(TOP) : '0';
  base.push(l);
}
let map = { id: 'dig_test', name: 'Dig test', width: W, height: H, legend: { g: 'grass' }, terrain: base.map(() => 'g'.repeat(W)), levels: base };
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
// a stroke: pressed over the first cell's top, dragged over the others, let go
const stroke = async (cells, level) => {
  await top(cells[0][0], cells[0][1], level);
  await browser.press();
  await sleep(300);
  for (const [x, z] of cells.slice(1)) await top(x, z, level, 1);
  await browser.release();
  await sleep(400);
};
const shot = (name) => browser.screenshot(join(shots, `dig-${name}.png`));
// the hollows the editor holds, as a set of "x,z,from,to"
const voids = async () => new Set((await data('voids')).split(';').filter(Boolean));
const same = (a, b) => a.size === b.size && [...a].every((v) => b.has(v));
const show = (s) => [...s].sort().join(' ');

// what the map should hold in the end: the tunnel's two cells two levels high, the cavern
// three (the tunnel's last two cells are in it)
const tunnel = [[10, 8], [10, 7], [10, 6], [10, 5]];
const cavern = [[10, 4], [11, 4], [12, 4], [12, 5], [11, 5], [10, 5], [10, 6], [11, 6], [12, 6]];
const inCavern = (x, z) => x >= 10 && x <= 12 && z >= 4 && z <= 6;
const want = (cavernTo) => {
  const s = new Set();
  for (const [x, z] of tunnel) if (!inCavern(x, z)) s.add(`${x},${z},0,2`);
  for (const [x, z] of cavern) s.add(`${x},${z},0,${cavernTo}`);
  return s;
};
const openMap = async () => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:dig_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "dig_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
};

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  await openMap();
  await browser.key('8');
  check('the Dig tool, no level picked yet', (await data('tool')) === 'dig' && (await data('diglevel')) === '', `${await data('tool')} level "${await data('diglevel')}"`);
  await cmd('view:6,10,24,0,52');
  await sleep(600);

  // 1. a hole: the lowland's top tile taken (its floor, -1, is the level), then the next
  const aim = await top(4, 12, 0);
  check('over the lowland: its top tile, on the slab under level 0', aim.hit === '4,12,-1', aim.hit);
  await browser.click(...aim.p);
  await sleep(500);
  check('  a click lowers it and picks level -1', (await data('diglevel')) === '-1' && (await data('dirty')) === '1', `level ${await data('diglevel')}`);
  await cmd('view:4,12,16,0,89');
  await sleep(600);
  await browser.key('PageDown');
  check('  PageDown: level -2', (await data('diglevel')) === '-2', await data('diglevel'));
  const deeper = await top(4, 12, -1);
  check('  the pointer finds the hole\'s floor', deeper.hit === '4,12,-2', deeper.hit);
  await browser.click(...deeper.p);
  await sleep(500);
  const floor = await top(4, 12, -2);
  check('  a second click: the hole two levels deep', floor.hit === '4,12,-3', floor.hit);
  check('  no hollow: a hole only lowers the top', (await data('voids')) === '', await data('voids'));
  await shot('1-hole');

  // 2. a tunnel: Escape forgets the level; the mountain's south face picked at slab 0, then
  // the drag over its top digs at that level
  await browser.key('Escape');
  check('Escape forgets the level', (await data('diglevel')) === '', await data('diglevel'));
  await cmd('view:10,8,30,0,50');
  await sleep(600);
  const face = await hover(10.5, 0.5 * levelHeight, 9.05);
  check('over the mountain\'s south face: its bottom tile', face.hit === '10,8,0', face.hit);
  await browser.press();
  await sleep(300);
  for (const [x, z] of tunnel.slice(1)) await top(x, z, TOP, 1);
  await shot('2-tunnel-drag');
  await browser.release();
  await sleep(400);
  check('  level 0 picked from the face', (await data('diglevel')) === '0', await data('diglevel'));
  const low = new Set(tunnel.map(([x, z]) => `${x},${z},0,1`));
  check('  a hollow a level high under each cell crossed, the top kept', same(await voids(), low), show(await voids()));
  await browser.key('PageUp');
  await stroke(tunnel, TOP);
  const tall = new Set(tunnel.map(([x, z]) => `${x},${z},0,2`));
  check('  PageUp and the same stroke: two levels high (merged)', same(await voids(), tall), show(await voids()));

  // 3. a cavern: 3 x 3 cells at levels 0, 1 and 2 at the tunnel's end
  await browser.key('PageDown');
  for (const l of [0, 1, 2]) {
    if (l > 0) await browser.key('PageUp');
    check(`  cavern, level ${l}`, (await data('diglevel')) === String(l), await data('diglevel'));
    await stroke(cavern, TOP);
  }
  check('a cavern three levels high at the tunnel\'s end', same(await voids(), want(3)), show(await voids()));

  // 4. undo and redo: a stroke at a time
  await browser.key('z', { ctrl: true });
  await sleep(400);
  check('undo takes the last stroke back (the cavern two levels high)', same(await voids(), want(2)), show(await voids()));
  await browser.key('y', { ctrl: true });
  await sleep(400);
  check('redo brings it again', same(await voids(), want(3)), show(await voids()));

  // 5. drawn: the tunnel's mouth dark against the rock face beside it
  await browser.move(1300, 450);
  await cmd('view:10,10,14,0,25');
  await sleep(1500);
  const seen = await browser.pixels(join(shots, 'dig-2-tunnel.png'));
  const light = ([x, y]) => {
    const i = (Math.round(y) * seen.width + Math.round(x)) * 4;
    return seen.rgba[i] * 0.3 + seen.rgba[i + 1] * 0.59 + seen.rgba[i + 2] * 0.11;
  };
  const mouth = light(await screen(10.5, 1.0 * levelHeight, 9.0));
  const rock = light(await screen(12.5, 1.0 * levelHeight, 9.0));
  check('the tunnel\'s mouth is dark against the rock beside it', mouth < rock * 0.8, `${mouth.toFixed(0)} in the mouth, ${rock.toFixed(0)} on the rock`);

  // 6. saved: format 2, the hollows, the hole's levels, nothing else changed
  await press('uiSave');
  await sleep(1500);
  const saved = JSON.parse(readFileSync(join(downloads, 'dig_test.json'), 'utf8'));
  check('saved as format 2', saved.format === 2, String(saved.format));
  const savedVoids = new Set((saved.voids ?? []).map((v) => `${v.at[0]},${v.at[1]},${v.from},${v.to}`));
  check('  with the hollows dug', same(savedVoids, want(3)), JSON.stringify(saved.voids));
  const off = [];
  for (let z = 0; z < H; z++) {
    for (let x = 0; x < W; x++) {
      const got = saved.levels?.[z]?.[x] ?? '0';
      const w = x === 4 && z === 12 ? '#' : base[z][x];
      if (got !== w) off.push(`${x},${z} is ${got} (wanted ${w})`);
    }
  }
  check('  the hole two levels deep, the tops elsewhere as they were', off.length === 0, off.join('; ') || `${saved.levels?.length} rows`);
  check('  not dirty once saved', (await data('dirty')) === '0', await data('dirty'));

  // 7. the saved file opened again: the same hollows, drawn the same
  map = saved;
  await openMap();
  check('opened again: the same hollows', same(await voids(), want(3)), show(await voids()));
  await cmd('view:10,10,14,0,25');
  await browser.move(1300, 450);
  await sleep(1500);
  await shot('3-reopened');

  // 8. a dug cell sunk with the Ground tool (level 2 over the cavern's 0 to 3, seen straight
  // down): its hollow cut to 0 to 1 under the new top; saved, the file passes the content
  // check; opened again, the top still 2 and the same hollows
  await browser.key('2');
  for (let i = 0; i < 40 && (await data('level')) !== '2'; i++) await browser.key(Number(await data('level')) < 2 ? 'PageUp' : 'PageDown');
  await cmd('brush:0');
  check('the Ground tool, level 2 picked', (await data('tool')) === 'ground' && (await data('level')) === '2', `${await data('tool')} level ${await data('level')}`);
  await cmd('view:11,5,16,0,89');
  await sleep(600);
  const groundcell = async (x, z, level) => {
    const p = await screen(x + 0.5, level * levelHeight, z + 0.5);
    await browser.move(...p);
    await sleep(300);
    return { p, under: await data('groundcell') };
  };
  const dug = await groundcell(11, 5, TOP);
  check('  aimed at a cell over the cavern, on its top', dug.under === `11,5,${TOP}`, dug.under);
  await browser.click(...dug.p);
  await sleep(500);
  const sunkVoids = new Set([...want(3)].map((v) => (v === '11,5,0,3' ? '11,5,0,1' : v)));
  check('  sunk to 2: its hollow cut under the top, the others kept', same(await voids(), sunkVoids), show(await voids()));
  check('  the top at 2', (await groundcell(11, 5, 2)).under === '11,5,2', await data('groundcell'));
  rmSync(join(downloads, 'dig_test.json'), { force: true });
  await press('uiSave');
  await sleep(1500);
  const sunkSaved = JSON.parse(readFileSync(join(downloads, 'dig_test.json'), 'utf8'));
  check('  saved with the top at 2', sunkSaved.levels?.[5]?.[11] === '2', sunkSaved.levels?.[5]);
  // the content check (Content::validate and the rest) over a copy of content/ holding the saved map
  const checkRoot = join(root, 'build', 'digcheck-root');
  rmSync(checkRoot, { recursive: true, force: true });
  cpSync(join(root, 'content'), join(checkRoot, 'content'), { recursive: true });
  writeFileSync(join(checkRoot, 'content', 'data', 'maps', 'dig_test.json'), JSON.stringify(sunkSaved, null, 2));
  const run = spawnSync('cargo', ['run', '-q', '-p', 'engine-content', '--bin', 'content', '--', 'check'], { cwd: root, env: { ...process.env, GAME_ROOT: checkRoot }, encoding: 'utf8' });
  const said = `${run.stdout ?? ''}${run.stderr ?? ''}`;
  check('  the saved map passes the content check', run.status === 0 && said.includes('no problems'), said.split('\n').filter((l) => l.startsWith('problem')).join('; ') || `exit ${run.status}`);
  rmSync(checkRoot, { recursive: true, force: true });
  map = sunkSaved;
  await openMap();
  await browser.key('2');
  await cmd('view:11,5,16,0,89');
  await sleep(600);
  check('opened again: the top still 2', (await groundcell(11, 5, 2)).under === '11,5,2', await data('groundcell'));
  check('  and the same hollows', same(await voids(), sunkVoids), show(await voids()));
  await shot('4-sunk-reopened');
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
