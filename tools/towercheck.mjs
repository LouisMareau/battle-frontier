// The world's top, end to end, in the built site, on the committed map tower_hill: a stepped
// hill whose top is level 46 (K in its rows: levels above 35 are A-Z) and on it a tower house
// of seven floors, its top floor on level 58 and its roof near the world's top (its
// max_level, 60). In the map editor: the level stepped up with PageUp, then +, to the world's
// top and no higher (nor with the up arrow); a cell of the hill's top raised to the top with
// the Ground brush and the map saved: the committed file written back byte for byte but that
// cell (Y, level 60); seen from above at 08:00 and at 16:00, the tower's shadow on the hill's
// top, moving with the sun. In the game: the walker on the hill's top in front of the tower,
// in the morning and the afternoon light. Screenshots to screenshots/tower-*.png
// (tower-webgl-*.png with --webgl: WebGL 2, the page seeing no WebGPU; its shaders are
// compiled on the page's thread, which can take minutes before the menu). Exits 1 when
// something fails.
//     node tools/towercheck.mjs [--webgl]
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const tag = webgl ? 'webgl-' : '';
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', `downloads-tower${webgl ? '-webgl' : ''}`);
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map as committed, and the world's measures
const ID = 'tower_hill';
const committed = readFileSync(join(root, 'content', 'data', 'maps', `${ID}.json`), 'utf8').replace(/\r\n/g, '\n');
const map = JSON.parse(committed);
const world = JSON.parse(readFileSync(join(root, 'content', 'data', 'settings', 'world.json'), 'utf8'));
const TOP = world.max_level;
const levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
const LEVELS = '0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ';
const tower = map.buildings.find((b) => b.id === 'tower');
const hill = tower.level;
const [cx, cz] = [tower.at[0] + tower.cells[0].length / 2, tower.at[1] + tower.cells.length / 2];
// the cell raised to the top: on the hill's top, away from the tower
const RAISED = [16, 24];

const server = await serve(0);
const browser = await Browser.launch({ width: 1400, height: 900, port: webgl ? 9572 : 9571, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
// saving downloads each file here, as this check reads them (the browser keeps them otherwise)
const url = `http://127.0.0.1:${server.address().port}/index.html?saves=downloads`;
// the page's answer, waiting out a page busy compiling shaders (WebGL 2)
const ask = async (expression) => {
  for (let i = 0; ; i++) {
    try {
      return await browser.evaluate(expression);
    } catch (e) {
      if (i >= 4 || !/didn't answer/.test(e.message)) throw e;
    }
  }
};
// how much longer the waits are on WebGL 2
const slow = webgl ? 10 : 1;
const data = (key) => ask(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await ask(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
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
const shot = (name) => browser.screenshot(join(shots, `tower-${tag}${name}.png`));
// the mean light of a square of pixels round a point
const lum = (img, [x, y], r = 6) => {
  let t = 0;
  let n = 0;
  for (let dy = -r; dy <= r; dy++) {
    for (let dx = -r; dx <= r; dx++) {
      const i = ((Math.round(y) + dy) * img.width + Math.round(x) + dx) * 4;
      t += img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
      n++;
    }
  }
  return t / n;
};
const level = async () => Number(await data('level'));

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000 * slow, what: 'the menu' });
  console.log(`the world's top: level ${TOP}; the hill's top: level ${hill}`);
  const backend = await data('backend');
  check(`drawn with ${webgl ? 'WebGL 2' : 'WebGPU'}`, webgl ? backend.startsWith('Gl') : backend.startsWith('BrowserWebGpu'), backend);
  check('the map writes levels above 35 with A-Z in its rows', map.levels.some((r) => /[A-Z]/.test(r)), [...new Set(map.levels.join(''))].sort().join(''));
  await cmd(`map:${ID}`);
  await browser.waitFor(`document.body.dataset.map === "${ID}" && document.body.dataset.loading === "0"`, { timeout: 60000 * slow, what: 'the tower map' });
  await sleep(1500);
  // the asset browser closed (it comes open, along the bottom): more of the view
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  await browser.key('2');
  check('the Ground tool, painting', (await data('tool')) === 'ground' && (await data('groundmode')) === 'paint', `${await data('tool')} ${await data('groundmode')}`);

  // 1. the level up to the world's top: PageUp, then +, and no higher
  const byPage = TOP - 10;
  for (let i = 0; i < byPage; i++) await browser.key('PageUp');
  check(`PageUp ${byPage} times: level ${byPage}`, (await level()) === byPage, await data('level'));
  for (let i = 0; i < 10; i++) await browser.key('+');
  check(`  then + 10 times: level ${TOP}, the world's top`, (await level()) === TOP, await data('level'));
  await browser.key('PageUp');
  await browser.key('+');
  check('  and no higher with PageUp or +', (await level()) === TOP, await data('level'));
  await press('uiLevelUp');
  check('  nor with the up arrow', (await level()) === TOP, await data('level'));
  await shot('top');

  // 2. a cell of the hill's top raised to the world's top, and the map saved: the committed
  // file but that cell
  await cmd('brush:0');
  await cmd(`view:${RAISED[0] + 0.5},${RAISED[1] + 0.5},30,0,60`);
  await sleep(800);
  const aim = await screen(RAISED[0] + 0.5, hill * levelHeight, RAISED[1] + 0.5);
  await browser.move(...aim);
  await sleep(300);
  check(`the brush aims at the hill's top under the pointer, on level ${hill}`, (await data('groundcell')) === `${RAISED[0]},${RAISED[1]},${hill}`, await data('groundcell'));
  await browser.click(...aim);
  await sleep(600);
  await browser.move(...(await screen(RAISED[0] + 0.5, TOP * levelHeight, RAISED[1] + 0.5)));
  await sleep(300);
  check(`  a click raises it to level ${TOP}`, (await data('groundcell')) === `${RAISED[0]},${RAISED[1]},${TOP}`, await data('groundcell'));
  await shot('raised');
  await press('uiSave');
  await sleep(1500);
  const saved = readFileSync(join(downloads, `${ID}.json`), 'utf8').replace(/\r\n/g, '\n');
  // (the hill's rows repeat: the raised cell's own line of the file changed, no other)
  const row = [...map.levels[RAISED[1]]];
  row[RAISED[0]] = LEVELS[TOP];
  const lines = committed.split('\n');
  const line = lines.findIndex((l) => l.trim() === '"levels": [') + 1 + RAISED[1];
  lines[line] = lines[line].replace(JSON.stringify(map.levels[RAISED[1]]), JSON.stringify(row.join('')));
  const wanted = lines.join('\n');
  const firstOff = [...saved].findIndex((c, i) => c !== wanted[i]);
  check(`saved by the editor: the committed file but that cell, ${LEVELS[TOP]} (level ${TOP})`, saved === wanted, saved === wanted ? '' : `first difference at character ${firstOff}: ${JSON.stringify(saved.slice(Math.max(0, firstOff - 40), firstOff + 40))}`);
  await browser.key('z', { ctrl: true });
  await sleep(500);

  // 3. from above, at 08:00 and at 16:00: the tower's shadow on the hill's top, on the side
  // away from the sun (the ground round it, 5 and 6 cells from its middle, darker there)
  for (let i = 0; i < TOP - hill; i++) await browser.key('PageDown');
  check(`level ${hill}, the hill's top, picked`, (await level()) === hill, await data('level'));
  await cmd(`view:${cx},${cz},60,0,89`);
  await sleep(800);
  const ring = [];
  for (const r of [5, 6]) for (let k = 0; k < 16; k++) ring.push([cx + r * Math.cos((k * Math.PI) / 8), cz + r * Math.sin((k * Math.PI) / 8)]);
  const spots = [];
  for (const [x, z] of ring) spots.push(await screen(x, hill * levelHeight, z));
  const lit = async (time, name) => {
    await cmd(`period:${time}`);
    await sleep(2500);
    const img = await browser.pixels(join(shots, `tower-${tag}${name}.png`));
    const v = spots.map((p) => lum(img, p));
    const mid = [...v].sort((a, b) => a - b)[v.length >> 1];
    return v.map((x) => x / mid);
  };
  const morning = await lit('08:00', 'above-morning');
  const afternoon = await lit('16:00', 'above-afternoon');
  const darkest = (v) => v.indexOf(Math.min(...v));
  const [m, a] = [darkest(morning), darkest(afternoon)];
  check("the tower shades the hill's top in the morning", morning[m] < 0.75, `the darkest spot ${morning[m].toFixed(2)} of the middle`);
  check('  and in the afternoon', afternoon[a] < 0.75, `the darkest spot ${afternoon[a].toFixed(2)} of the middle`);
  // (north of it, it may lie at both times: the sun goes round the south)
  const onlyMorning = ring.filter((_, i) => morning[i] < 0.8 && afternoon[i] > 0.9).length;
  const onlyAfternoon = ring.filter((_, i) => afternoon[i] < 0.8 && morning[i] > 0.9).length;
  check('  its shadow moves with the sun: ground shaded in the morning lit in the afternoon, and the other way round', onlyMorning > 0 && onlyAfternoon > 0, `${onlyMorning} and ${onlyAfternoon} of ${ring.length} spots`);

  // 4. in the game: the walker on the hill's top, in front of the tower, in the light
  await cmd('back');
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 30000 * slow, what: 'the menu again' });
  await cmd(`explore:${ID}`);
  await browser.waitFor('document.body.dataset.state === "explore"', { timeout: 60000 * slow, what: 'the overworld' });
  await sleep(2000);
  await cmd(`walkto:${Math.floor(cx)},${tower.at[1] + tower.cells.length + 6}`);
  for (const [time, name] of [['08:00', 'game-morning'], ['16:00', 'game-afternoon']]) {
    // the game's clock (its Options' time), not the real one
    await cmd(`time:${time}`);
    await sleep(2500);
    const img = await browser.pixels(join(shots, `tower-${tag}${name}.png`));
    // its front a level up (the follow camera shows the walker and the tower's lower floors)
    const face = await screen(cx, (hill + 1) * levelHeight, tower.at[1] + tower.cells.length);
    const onScreen = face[0] > 0 && face[0] < img.width && face[1] > 0 && face[1] < img.height;
    check(`in the game at ${time}: the tower's front in view, and lit`, onScreen && lum(img, face, 10) > 25, `at ${face.map((v) => v.toFixed(0))}, light ${onScreen ? lum(img, face, 10).toFixed(0) : '-'}`);
  }
  await cmd('time:'); // the real clock again
  check('still in the game', (await data('state')) === 'explore', await data('state'));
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
