// One flat wall laid by the build mode reads as one tone: no quilt of plain stone pieces among
// the house's plaster ones. In the built site's map editor, on the build-mode check's made-up
// 24 x 16 map and with its gestures (tools/buildmodecheck.mjs), key 5 and Walls lay the tower
// that narrows (its set-back ring at the upper storey's foot, its top raised a slab) and the
// jetty, and the map is saved to name the piece at each node. The jetty's south face (z 12,
// flush from the ground to the eaves) is seen head-on at noon, the clouds' shadows off (they
// drift) and the pointer away, and each wall piece on it sampled in two strips down its sides:
// clear of its edges, of a window's hole, of the timber sill band low in it and of the piece
// above (the corners, the foot and the eaves left out). Each strip must be flat, two strips
// facing each other across a piece's edge within TOLERANCE in every channel, and every strip
// within TOLERANCE of the face's median. With --webgl, the page without WebGPU (WebGL 2).
// Screenshots of the face (its strips' boxes and tones beside it as JSON), the tower and the
// jetty to build/walltone-shots/ (walltone-shots-webgl/). Exits 1 when something fails.
//     node tools/walltonecheck.mjs [--webgl]
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const shots = join(root, 'build', `walltone-shots${webgl ? '-webgl' : ''}`);
const downloads = join(root, 'build', `downloads-walltone${webgl ? '-webgl' : ''}`);
rmSync(shots, { recursive: true, force: true });
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// how far two pieces of one flat wall may part, in steps of 0-255 in any channel: a plaster
// wall reads within a step of itself, a plain stone piece in it 12 to 17 steps darker
const TOLERANCE = 4;
// how far a strip's own pixels may stray (a band, a hole or an edge in it isn't flat)
const FLAT = 10;
// the two strips sampled on a piece, down its sides, round its node's middle: in cells from it,
// clear of a window's hole (0.24) and of the piece's edge (0.5); in levels from it, clear of
// its sill band (-0.46 to -0.4) and of the piece above (0.5)
const STRIP = { near: 0.3, far: 0.47, lo: -0.3, hi: 0.38 };

// the map: 24 x 16 of grass on level 0, a pond (water) cell at 8, 11
const ID = 'walltone_test';
const W = 24;
const H = 16;
const POND = [8, 11];
const terrain = Array.from({ length: H }, (_, z) => Array.from({ length: W }, (_, x) => (x === POND[0] && z === POND[1] ? 'w' : 'g')).join(''));
const map = { id: ID, name: 'Wall tone test', width: W, height: H, legend: { g: 'grass', w: 'water' }, terrain, levels: Array.from({ length: H }, () => '0'.repeat(W)) };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files[`maps/${ID}.json`] = map;
  const world = bundle.files['settings/world.json'];
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9567, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${process.env.ANGLE ?? 'd3d11'}`, '--enable-unsafe-webgpu', '--mute-audio'] });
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
const key = async (k, mods) => {
  await browser.key(k, mods);
  await sleep(600);
};
// where a point of the world is on the screen
const screen = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return at('point');
};
// the same for the strips, read once the hook has moved off the last point's place (a frame
// late, a strip would sit where the one before it was)
const project = async (x, y, z) => {
  const before = await data('point');
  await cmd(`point:${x},${y},${z}`);
  for (let k = 0; k < 40 && (await data('point')) === before; k++) await sleep(50);
  return at('point');
};
// the mouse, its button held or not
const mouse = (type, [x, y], { buttons = 0 } = {}) =>
  browser.send('Input.dispatchMouseEvent', { type, x, y, buttons, button: type === 'mouseMoved' && buttons === 0 ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1 });
// the pointer over a point of the world (a stroke's button held or not)
const hover = async (x, y, z, opts = {}) => {
  const p = await screen(x, y, z);
  browser.mouse = { x: p[0], y: p[1] };
  await mouse('mouseMoved', p, opts);
  await sleep(350);
  return p;
};
// over a cell's top, `level` levels up
const top = (x, z, level, opts = {}) => hover(x + 0.5, level * levelHeight, z + 0.5, opts);
// a footprint: pressed over one corner cell's top on `level`, dragged to the other, let go
const footprint = async ([x0, z0], [x1, z1], level) => {
  const p = await top(x0, z0, level);
  await mouse('mousePressed', p, { buttons: 1 });
  await sleep(300);
  const steps = Math.max(Math.abs(x1 - x0), Math.abs(z1 - z0), 1);
  for (let k = 1; k <= steps; k++) await top(Math.round(x0 + ((x1 - x0) * k) / steps), Math.round(z0 + ((z1 - z0) * k) / steps), level, { buttons: 1 });
  const q = await top(x1, z1, level, { buttons: 1 });
  await mouse('mouseReleased', q);
  await sleep(900);
};
const away = async () => {
  await browser.move(1300, 450);
  await sleep(600);
};
const blocks = async () => new Set((await data('blocks')).split(';').filter(Boolean));
const same = (a, b) => a.size === b.size && [...a].every((v) => b.has(v));
const rect = ([x0, z0], [x1, z1], slabs) => {
  const out = [];
  for (const s of slabs) for (let z = z0; z <= z1; z++) for (let x = x0; x <= x1; x++) out.push(`${x},${z},${s}`);
  return out;
};
// saved: the map's file as downloaded
const save = async () => {
  const file = join(downloads, `${ID}.json`);
  rmSync(file, { force: true });
  await press('uiSave');
  for (let k = 0; k < 40 && !existsSync(file); k++) await sleep(250);
  await sleep(300);
  return JSON.parse(readFileSync(file, 'utf8'));
};
const openMap = async () => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  await cmd(`map:${ID}`);
  await browser.waitFor(`document.body.dataset.state === "maps" && document.body.dataset.map === ${JSON.stringify(ID)}`, { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
};
const pieceAt = (m, x, z, s) => (m.modules ?? []).find((p) => p.layer === 'volume' && p.at[0] === x && p.at[1] === z && p.slab === s)?.module ?? '(none)';
// a box of the screenshot: its mean colour and how far its pixels' greys range
const sample = ({ width, rgba }, [x0, y0, x1, y1]) => {
  const sum = [0, 0, 0];
  let n = 0;
  let lo = 255;
  let hi = 0;
  for (let y = y0; y <= y1; y++) {
    for (let x = x0; x <= x1; x++) {
      const i = (y * width + x) * 4;
      for (let k = 0; k < 3; k++) sum[k] += rgba[i + k];
      const grey = (rgba[i] + rgba[i + 1] + rgba[i + 2]) / 3;
      lo = Math.min(lo, grey);
      hi = Math.max(hi, grey);
      n++;
    }
  }
  return { tone: sum.map((v) => v / n), range: hi - lo };
};
const apart = (a, b) => Math.max(...a.map((v, k) => Math.abs(v - b[k])));
const rgb = (t) => t.map((v) => Math.round(v)).join(',');

// the tower: 5 cells square (2..6) two slabs high, over it 3 square (3..5) two slabs high
const TOWER_LOW = rect([2, 2], [6, 6], [0, 1]);
const TOWER_HIGH = rect([3, 3], [5, 5], [2, 3]);
// the jetty: a storey of 6 by 3 (x 12..17, z 9..11), over it 6 by 4 (z 8..11), a cell out north
const JETTY_LOW = rect([12, 9], [17, 11], [0, 1]);
const JETTY_HIGH = rect([12, 8], [17, 11], [2, 3]);
// the jetty's south face: flush from slab 0 to 3, its corners at nodes 12 and 18; its wall
// pieces at nodes 13..17 on slabs 0..2 (slab -1 is its foot, slab 3 its eaves)
const FACE = { z: 12, xs: [13, 17], slabs: [0, 2] };

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await openMap();
  const backend = await data('backend');
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl ? !/webgpu/i.test(backend) : /webgpu/i.test(backend), backend);

  // 1. the tower and the jetty, laid as the build-mode check lays them
  await key('5');
  await key('w');
  check('key 5: Build, Walls', (await data('tool')) === 'build' && (await data('buildplace')) === 'walls', `${await data('tool')} · ${await data('buildplace')}`);
  await cmd('view:6,8,20,0,55');
  await sleep(800);
  await footprint([2, 2], [6, 6], 0);
  await key('PageUp');
  await footprint([2, 2], [6, 6], 1);
  await key('PageUp');
  await footprint([3, 3], [5, 5], 2);
  // the top raised a slab: pressed on its top (level 3, off the working plane), dragged up a level
  const p0 = await top(4, 4, 3);
  await mouse('mousePressed', p0, { buttons: 1 });
  await sleep(300);
  for (const k of [0.25, 0.5, 0.75, 1, 1.2]) await hover(4.5, (3 + k) * levelHeight, 4.5, { buttons: 1 });
  await mouse('mouseReleased', await screen(4.5, 4.2 * levelHeight, 4.5));
  await sleep(1200);
  check('the tower: 5 square, over it 3 square, its top raised a slab', same(await blocks(), new Set([...TOWER_LOW, ...TOWER_HIGH])), `${(await blocks()).size} blocks`);
  await press('uiBuildLevel');
  await cmd('view:15,10,20,0,55');
  await sleep(800);
  await footprint([12, 11], [17, 9], 0);
  await key('PageUp');
  await footprint([12, 11], [17, 9], 1);
  await key('PageUp');
  await footprint([12, 11], [17, 8], 2);
  await key('PageUp');
  await footprint([12, 11], [17, 8], 3);
  for (let k = 0; k < 3; k++) await key('PageDown');
  const all = new Set([...TOWER_LOW, ...TOWER_HIGH, ...JETTY_LOW, ...JETTY_HIGH]);
  check('the jetty: 6 by 3, over it 6 by 4 a cell out', same(await blocks(), all), `${(await blocks()).size} of ${all.size}`);
  check('  every gesture laid its pieces', Number(await data('volume')) > 0 && (await data('blockunsolved')) === '', `${await data('volume')} pieces · ${await data('blockunsolved')}`);
  const saved = await save();

  // 2. the jetty's south face, head-on at noon, the pointer and the tools away: the two strips
  // of each wall piece on it. The clouds' shadows off first: they drift with the wind, and one
  // over the face would part its pieces' tones (the Post-processing panel's slider at its left
  // end, after the save: the look stays unsaved)
  await press('uiPost');
  const [cx, cy, , ch] = (await data('uiPostCloudsRect')).split(',').map(Number);
  await browser.click(cx + 2, cy + ch / 2);
  await sleep(250);
  check("the clouds' shadows off", Number(await data('clouds')) === 0, await data('clouds'));
  await press('uiPost');
  await browser.click(700, 889); // the keys back to the canvas
  await away();
  await key('1');
  await cmd('period:day');
  await cmd(`view:15,${FACE.z},18,0,15`);
  await sleep(1800);
  const shot = await browser.pixels(join(shots, 'jetty-south.png'));
  const strips = [];
  for (let s = FACE.slabs[0]; s <= FACE.slabs[1]; s++) {
    const middle = (s + 1) * levelHeight;
    for (let x = FACE.xs[0]; x <= FACE.xs[1]; x++) {
      const module = pieceAt(saved, x, FACE.z, s);
      for (const side of [-1, 1]) {
        const [ax, ay] = await project(x + side * STRIP.near, middle + STRIP.hi * levelHeight, FACE.z);
        const [bx, by] = await project(x + side * STRIP.far, middle + STRIP.lo * levelHeight, FACE.z);
        const box = [Math.min(ax, bx) + 1, Math.min(ay, by) + 1, Math.max(ax, bx) - 1, Math.max(ay, by) - 1];
        const inside = box[0] >= 0 && box[1] >= 0 && box[2] < shot.width && box[3] < shot.height && box[2] - box[0] >= 4 && box[3] - box[1] >= 4;
        strips.push({ x, s, side, module, box, inside, ...(inside ? sample(shot, box) : { tone: [0, 0, 0], range: 255 }) });
      }
    }
  }
  writeFileSync(join(shots, 'jetty-south-strips.json'), JSON.stringify(strips.map(({ x, s, side, module, box, tone }) => ({ x, s, side, module, box, tone: tone.map((v) => Math.round(v)) }))));
  const strip = (x, s, side) => strips.find((q) => q.x === x && q.s === s && q.side === side);
  const said = (p) => `${p.x},${p.s}${p.side < 0 ? 'w' : 'e'} ${p.module} (${rgb(p.tone)})`;
  for (let s = FACE.slabs[1]; s >= FACE.slabs[0]; s--) {
    const row = [];
    for (let x = FACE.xs[0]; x <= FACE.xs[1]; x++) row.push(`${x} ${strip(x, s, -1).module} ${rgb(strip(x, s, -1).tone)} | ${rgb(strip(x, s, 1).tone)}`);
    console.log(`     slab ${s}: ${row.join(' · ')}`);
  }
  const out = strips.filter((p) => !p.inside);
  check('the jetty\'s south face: a strip down each side of its wall pieces, in view', out.length === 0, `${strips.length} strips on ${strips.length / 2} pieces${out.length ? `, out of view: ${out.map(said).join(' ')}` : ''}`);
  const rough = strips.filter((p) => p.range > FLAT);
  check(`  each strip flat (its greys within ${FLAT})`, rough.length === 0, rough.map((p) => `${said(p)} ${Math.round(p.range)}`).join(' · ') || `the most ${Math.round(Math.max(...strips.map((p) => p.range)))}`);
  // across a piece's edge: its east strip and the next piece's west one, a strip and the one above
  const edges = [];
  for (const a of strips) {
    for (const b of [a.side > 0 ? strip(a.x + 1, a.s, -1) : null, strip(a.x, a.s + 1, a.side)]) if (b) edges.push({ a, b, by: apart(a.tone, b.tone) });
  }
  edges.sort((p, q) => q.by - p.by);
  const torn = edges.filter((t) => t.by > TOLERANCE);
  check(`  neighbours across each piece's edge within ${TOLERANCE}`, edges.length > 0 && torn.length === 0, torn.length ? `${torn.length} of ${edges.length}: ${torn.slice(0, 4).map((t) => `${said(t.a)} | ${said(t.b)}: ${Math.round(t.by)} apart`).join(' · ')}` : `${edges.length} edges, the most ${Math.round(edges[0].by)} apart`);
  const median = [0, 1, 2].map((k) => {
    const v = strips.map((p) => p.tone[k]).sort((a, b) => a - b);
    return v.length % 2 ? v[(v.length - 1) / 2] : (v[v.length / 2 - 1] + v[v.length / 2]) / 2;
  });
  const off = strips.filter((p) => apart(p.tone, median) > TOLERANCE);
  check(`  every strip within ${TOLERANCE} of the face's tone (${rgb(median)})`, off.length === 0, off.length ? `${off.length} of ${strips.length}: ${off.slice(0, 4).map((p) => `${said(p)}: ${Math.round(apart(p.tone, median))} off`).join(' · ')}` : `the most ${Math.round(Math.max(...strips.map((p) => apart(p.tone, median))))} off`);

  // 3. the tower with its set-back and the jetty, for the eye
  await cmd('view:4.5,4.5,13,30,40');
  await sleep(1500);
  await browser.screenshot(join(shots, 'tower.png'));
  await cmd('view:15,9,16,160,25');
  await sleep(1500);
  await browser.screenshot(join(shots, 'jetty.png'));
  if (browser.errors.length) {
    failed++;
    console.log('PAGE ERRORS:\n' + browser.errors.join('\n'));
  }
} catch (e) {
  check('the run', false, e.message);
} finally {
  await browser.close();
  server.close();
  rmSync(downloads, { recursive: true, force: true });
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
