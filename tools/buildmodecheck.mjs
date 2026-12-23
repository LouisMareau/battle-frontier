// The one build mode, the whole path, in the built site's map editor, on a made-up 24 x 16 map
// served in the bundle (grass with a cell of water), seen from the south. Key 5 enters Build with
// the toolbar (`tool`, `buildbar`), W F D R X pick its places (`buildplace`). A tower that
// narrows: footprints dragged with Walls on levels 0 to 2 (5 cells square, then 3 square, one
// undo step each), its top raised a slab by a drag up (the Raise gesture); the set-back ring at
// the upper storey's foot is laid at once (ledge or skirt pieces, corners at its corners). A
// jetty: a storey of 6 by 3 and over it one of 6 by 4, a cell out north; the jetty's back and
// rim pieces laid along the front. Each ghost through the `ghost` hook (four `|` fields): Walls
// over the ground, red over the pond with the status line's reason (a click there no block and
// no undo step), Floor, Roof over a set-back piece, Erase over a block, Doors and windows over a
// wall. Pixels at the Roof and Erase ghosts' points, against the same view with the pointer away:
// the Roof ghost bluer (ghost blue over the laid piece), the Erase ghost moved and amber (red and
// green leading blue); a headless frame that comes out blank (as WebGL 2 can on some machines)
// skips those, saying so. A glass door and a small window clicked off the grid on the jetty's
// ground storey, a window put with Shift (snapped: a quarter cell along, up to the kind's sill
// or the window beside it). Saved as format 6 with the blocks, the pieces and the openings; the
// content check passes it. A block erased, undone (the file the same bytes), redone and undone
// again. Opened again: the same blocks, pieces and openings, the same bytes saved. Esc goes back to
// Select. With --webgl, the page without WebGPU (WebGL 2). Screenshots of the toolbar, each ghost
// (the Roof and Erase ones with their views bare), the refused ghost, the set-back, the jetty and
// the openings to build/buildmode-shots/ (buildmode-shots-webgl/), scratch for picking the docs'
// pictures. Exits 1 when something fails.
//     node tools/buildmodecheck.mjs [--webgl]
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const shots = join(root, 'build', `buildmode-shots${webgl ? '-webgl' : ''}`);
const downloads = join(root, 'build', 'downloads-buildmode');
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

// the map: 24 x 16 of grass on level 0, a pond (water) cell at 8, 11
const ID = 'buildmode_test';
const W = 24;
const H = 16;
const POND = [8, 11];
const terrain = Array.from({ length: H }, (_, z) => Array.from({ length: W }, (_, x) => (x === POND[0] && z === POND[1] ? 'w' : 'g')).join(''));
let map = { id: ID, name: 'Build mode test', width: W, height: H, legend: { g: 'grass', w: 'water' }, terrain, levels: Array.from({ length: H }, () => '0'.repeat(W)) };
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
const browser = await Browser.launch({ width: 1400, height: 900, port: 9561, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${process.env.ANGLE ?? 'd3d11'}`, '--enable-unsafe-webgpu', '--mute-audio'] });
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
// the mouse with Shift held or not (egui reads the modifiers off the mouse events too)
const mouse = (type, [x, y], { buttons = 0, shift = false } = {}) =>
  browser.send('Input.dispatchMouseEvent', { type, x, y, buttons, button: type === 'mouseMoved' && buttons === 0 ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1, modifiers: shift ? 8 : 0 });
const shiftKey = (down) => browser.send('Input.dispatchKeyEvent', { type: down ? 'rawKeyDown' : 'keyUp', key: 'Shift', code: 'ShiftLeft', windowsVirtualKeyCode: 16, modifiers: down ? 8 : 0 });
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
const clickAt = async (p, { shift = false } = {}) => {
  if (shift) await shiftKey(true);
  await mouse('mouseMoved', p, { shift });
  await sleep(200);
  await mouse('mousePressed', p, { buttons: 1, shift });
  await sleep(80);
  await mouse('mouseReleased', p, { shift });
  await sleep(700);
  if (shift) await shiftKey(false);
  return data('status');
};
// a footprint: pressed over one corner cell's top on `level`, dragged to the other, let go
const footprint = async ([x0, z0], [x1, z1], level) => {
  const p = await top(x0, z0, level);
  await mouse('mousePressed', p, { buttons: 1 });
  await sleep(300);
  const steps = Math.max(Math.abs(x1 - x0), Math.abs(z1 - z0), 1);
  for (let k = 1; k <= steps; k++) await top(Math.round(x0 + ((x1 - x0) * k) / steps), Math.round(z0 + ((z1 - z0) * k) / steps), level, { buttons: 1 });
  const held = await data('blockgesture');
  const q = await top(x1, z1, level, { buttons: 1 });
  await mouse('mouseReleased', q);
  await sleep(900);
  return held;
};
const away = async () => {
  await browser.move(1300, 450);
  await sleep(600);
};
const shot = (name) => browser.screenshot(join(shots, `${name}.png`));
// the page as pixels, saved as a shot too
const frame = (name) => browser.pixels(join(shots, `${name}.png`));
// a box of pixels round a point: its mean colour, how far its blue leads the others, how far its
// red and green both lead its blue
const patch = (img, [cx, cy], r = 4) => {
  const sum = [0, 0, 0];
  let n = 0;
  for (let y = Math.round(cy) - r; y <= Math.round(cy) + r; y++) {
    for (let x = Math.round(cx) - r; x <= Math.round(cx) + r; x++) {
      const i = (y * img.width + x) * 4;
      for (let k = 0; k < 3; k++) sum[k] += img.rgba[i + k];
      n++;
    }
  }
  const [red, g, b] = sum.map((s) => s / n);
  return { rgb: [red, g, b], blue: b - (red + g) / 2, amber: Math.min(red, g) - b };
};
// how far a patch moved from another: its channels' differences summed
const moved = (a, b) => b.rgb.reduce((s, v, k) => s + Math.abs(v - a.rgb[k]), 0);
const colour = (p) => `rgb ${p.rgb.map((v) => v.toFixed(0)).join(',')}`;
// a frame with nothing in it: every pixel of the view the same
const blank = (img) => {
  const first = img.rgba.readUInt32LE(0);
  for (let i = 0; i < img.rgba.length; i += 4 * 97) if (img.rgba.readUInt32LE(i) !== first) return false;
  return true;
};
const skip = (what, why) => console.log(`skip ${what}: ${why}`);
const noPicture = 'the frame with the pointer away came out blank (one colour): this backend gives no headless picture here';
const blocks = async () => new Set((await data('blocks')).split(';').filter(Boolean));
const same = (a, b) => a.size === b.size && [...a].every((v) => b.has(v));
const show = (s) => [...s].sort().join(' ');
const rect = ([x0, z0], [x1, z1], slabs) => {
  const out = [];
  for (const s of slabs) for (let z = z0; z <= z1; z++) for (let x = x0; x <= x1; x++) out.push(`${x},${z},${s}`);
  return out;
};
// the ghost hook in its four fields
const ghost = async () => {
  const raw = await data('ghost');
  const [kind = '', cells = '', refused = '', amber = ''] = raw.split('|');
  const list = (s) => s.split(';').filter(Boolean);
  return { kind, cells: list(cells), refused: list(refused), amber: list(amber), raw };
};
const openings = async () => (await data('wallopenings')).split(';').filter(Boolean);
const parse = (t) => {
  const [kind, x, z, slab, side, u, v, w, h] = t.split(',');
  return { kind, at: [+x, +z], slab: +slab, side, u: +u, v: +v, w: +w, h: +h };
};
// a south face's point along x (sixteenths): its centre
const centre = (o) => 16 * o.at[0] + o.u;
const pick = async (kind) => {
  const [x, y] = await at(`uiOpeningKind_${kind}`);
  if (!(x > 0 && y > 0)) return false;
  await press(`uiOpeningKind_${kind}`);
  return (await data('openingkind')) === kind;
};
// saved: the map's file as downloaded (its text and its record)
const save = async () => {
  rmSync(join(downloads, `${ID}.json`), { force: true });
  await press('uiSave');
  await sleep(1500);
  const text = readFileSync(join(downloads, `${ID}.json`), 'utf8');
  return { text, map: JSON.parse(text) };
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
const pieces = (m) => (m.modules ?? []).filter((p) => p.layer === 'volume');
const pieceAt = (m, x, z, s) => pieces(m).find((p) => p.at[0] === x && p.at[1] === z && p.slab === s)?.module ?? '(none)';

// the tower: 5 cells square (2..6) two slabs high, over it 3 square (3..5) two slabs high
const TOWER_LOW = rect([2, 2], [6, 6], [0, 1]);
const TOWER_HIGH = rect([3, 3], [5, 5], [2, 3]);
// the jetty: a storey of 6 by 3 (x 12..17, z 9..11), over it 6 by 4 (z 8..11), a cell out north
const JETTY_LOW = rect([12, 9], [17, 11], [0, 1]);
const JETTY_HIGH = rect([12, 8], [17, 11], [2, 3]);
// the set-back ring at the upper storey's foot: its nodes 3..6 on slab 1
const ring = [];
for (let z = 3; z <= 6; z++) for (let x = 3; x <= 6; x++) if (x === 3 || x === 6 || z === 3 || z === 6) ring.push([x, z, (x === 3 || x === 6) && (z === 3 || z === 6) ? 'corner' : 'run']);

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await openMap();
  const backend = await data('backend');
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl ? !/webgpu/i.test(backend) : /webgpu/i.test(backend), backend);

  // 1. entering: key 5, the toolbar in, its places by their letters
  await key('5');
  await sleep(400);
  check('key 5: Build, the toolbar in', (await data('tool')) === 'build' && (await data('buildbar')) === 'open', `${await data('tool')} · ${await data('buildbar')}`);
  for (const [k, want] of [['f', 'floor'], ['d', 'openings'], ['r', 'roof'], ['x', 'erase'], ['w', 'walls']]) {
    await key(k);
    check(`  key ${k.toUpperCase()}: ${want}`, (await data('buildplace')) === want, await data('buildplace'));
  }
  await cmd('view:6,8,20,0,55');
  await sleep(800);

  // 2. the Walls ghost over the ground, and red over the pond
  await top(7, 11, 0);
  let g = await ghost();
  check('Walls over the ground: its cell, nothing refused', g.kind === 'walls' && g.cells[0] === '7,11,0' && g.refused.length === 0, g.raw);
  await shot('01-toolbar-walls-ghost');
  await top(POND[0], POND[1], 0);
  g = await ghost();
  const pond = `${POND[0]},${POND[1]},0`;
  check('Walls over the pond: red', g.kind === 'walls' && g.cells[0] === pond && g.refused.includes(pond), g.raw);
  check('  the status line says why', (await data('status')).includes('no blocks on water'), await data('status'));
  await shot('02-refused-red-ghost');
  const said = await clickAt(await screen(POND[0] + 0.5, 0, POND[1] + 0.5));
  check('  a click there puts no block', (await blocks()).size === 0, `${show(await blocks())} (${said})`);

  // 3. the tower: footprints on levels 0 and 1 (5 square), 2 (3 square), one undo step each
  let held = await footprint([2, 2], [6, 6], 0);
  check('a footprint held: planned, nothing put yet', held.startsWith('footprint|') && held.split(';').length === 25, held.slice(0, 60));
  check('  let go: 25 blocks', same(await blocks(), new Set(rect([2, 2], [6, 6], [0]))), show(await blocks()));
  await key('z', { ctrl: true });
  check('  one undo step: none left (the refused click made none)', (await blocks()).size === 0, show(await blocks()));
  await key('y', { ctrl: true });
  check('  redo: back', (await blocks()).size === 25, String((await blocks()).size));
  await key('PageUp');
  await footprint([2, 2], [6, 6], 1);
  await key('PageUp');
  check('PageUp twice: the working level 2', (await data('level')) === '2', await data('level'));
  await footprint([3, 3], [5, 5], 2);
  check('the tower\'s storeys: 5 square, then 3 square', same(await blocks(), new Set([...TOWER_LOW, ...rect([3, 3], [5, 5], [2])])), show(await blocks()));
  // the top raised a slab: pressed on its top (level 3, off the working plane), dragged up a level
  const p0 = await top(4, 4, 3);
  check('  over its top, off the working level: a block\'s top face', (await data('blockhit')) === '4,4,2;0,1,0', await data('blockhit'));
  await mouse('mousePressed', p0, { buttons: 1 });
  await sleep(300);
  for (const k of [0.25, 0.5, 0.75, 1, 1.2]) await hover(4.5, (3 + k) * levelHeight, 4.5, { buttons: 1 });
  held = await data('blockgesture');
  await mouse('mouseReleased', await screen(4.5, 4.2 * levelHeight, 4.5));
  await sleep(1200);
  check('  a drag up raises the joined tops a slab', held.startsWith('raise') && same(await blocks(), new Set([...TOWER_LOW, ...TOWER_HIGH])), `${held.slice(0, 40)} · ${(await blocks()).size} blocks`);
  check('  the working level follows to the new top', (await data('level')) === '4', await data('level'));
  check('  nothing marked unsolved', (await data('blockunsolved')) === '', await data('blockunsolved'));

  // 4. the jetty: the ground storey on levels 0 and 1, the upper on 2 and 3 a cell out north
  await press('uiBuildLevel');
  check('the toolbar\'s level button: back to level 0', (await data('level')) === '0', await data('level'));
  await cmd('view:15,10,20,0,55');
  await sleep(800);
  await footprint([12, 11], [17, 9], 0);
  await key('PageUp');
  await footprint([12, 11], [17, 9], 1);
  await key('PageUp');
  await footprint([12, 11], [17, 8], 2);
  await key('PageUp');
  await footprint([12, 11], [17, 8], 3);
  await key('PageDown');
  await key('PageDown');
  await key('PageDown');
  const all = new Set([...TOWER_LOW, ...TOWER_HIGH, ...JETTY_LOW, ...JETTY_HIGH]);
  check('the jetty: 6 by 3, over it 6 by 4 a cell out', same(await blocks(), all), `${(await blocks()).size} of ${all.size}`);
  check('  every gesture laid its pieces', Number(await data('volume')) > 0 && (await data('blockunsolved')) === '', `${await data('volume')} pieces · ${await data('blockunsolved')}`);
  await away();
  await cmd('view:4.5,4.5,13,30,40');
  await sleep(1500);
  await shot('03-setback');
  await cmd('view:15,9,16,160,25');
  await sleep(1500);
  await shot('04-jetty');

  // 5. the other ghosts: Floor, Roof over a set-back piece, Erase over a block
  await key('f');
  await cmd('view:6,8,20,0,55');
  await sleep(600);
  await top(9, 4, 0);
  g = await ghost();
  check('Floor over the ground: a floor ghost', g.kind === 'floor' && g.refused.length === 0 && (g.cells.length === 0 || g.cells[0] === '9,4,0'), g.raw);
  await shot('05-floor-ghost');
  await key('r');
  await cmd('view:6,8,20,0,55');
  await sleep(600);
  // the lower storey's top in front of the upper storey's foot: the set-back node 4, 6 on slab 1
  const roofAt = await hover(4.3, 2 * levelHeight, 6.2);
  g = await ghost();
  check('Roof over a set-back piece: the roof ghost at its node', g.kind === 'roof' && g.cells[0] === '4,6,1', g.raw);
  const roofFrame = await frame('06-roof-ghost');
  // the same view with the pointer away, to sample against: ghost blue over the laid piece
  await away();
  const roofBare = await frame('06-roof-bare');
  if (blank(roofBare)) skip('the Roof ghost\'s pixels', noPicture);
  else {
    const [a, b] = [patch(roofBare, roofAt), patch(roofFrame, roofAt)];
    check('  the pixel at the ghost is bluer than without it, and moved', b.blue > a.blue + 8 && moved(a, b) >= 20, `${colour(b)} with, ${colour(a)} without: blue ${(b.blue - a.blue).toFixed(1)} (over 8), moved ${moved(a, b).toFixed(0)} (20 at least)`);
  }
  await key('x');
  await cmd('view:4.5,6,20,0,55');
  await sleep(600);
  const eraseAt = await top(4, 4, 4);
  g = await ghost();
  check('Erase over the tower\'s top: erase|4,4,3', g.raw.startsWith('erase|4,4,3||'), g.raw);
  const eraseFrame = await frame('07-erase-ghost');
  // the same view with the pointer away: the amber box over the block's top (the faint box of
  // before, at 0.45 with no frame, moved these roof tiles' patch by about 50)
  await away();
  const eraseBare = await frame('07-erase-bare');
  if (blank(eraseBare)) skip('the Erase ghost\'s pixels', noPicture);
  else {
    const [a, b] = [patch(eraseBare, eraseAt), patch(eraseFrame, eraseAt)];
    check('  the pixel at the ghost moved, and is amber: red and green lead blue', moved(a, b) >= 60 && b.amber >= 20, `${colour(b)} with, ${colour(a)} without: moved ${moved(a, b).toFixed(0)} (60 at least), red and green over blue ${b.amber.toFixed(0)} (20 at least)`);
  }

  // 6. doors and windows on the jetty's ground storey's south face (z 12), off the grid
  await key('d');
  check('Doors and windows: the glass door picked', await pick('glass_door'), await data('openingkind'));
  await cmd('view:15,12,12,0,18');
  await sleep(900);
  const face = (x, y) => screen(x, y * levelHeight, 12.0);
  await hover(13.3, 0.9 * levelHeight, 12.0);
  const aimed = await data('openingaim');
  g = await ghost();
  check('  over the wall: the openings ghost, allowed', g.kind === 'openings' && aimed.endsWith('|ok'), `${g.raw} · ${aimed}`);
  await shot('08-openings-ghost');
  await clickAt(await face(13.3, 0.9));
  let now = await openings();
  const door = parse(now[0] ?? 'x,0,0,0,s,0,0,0,0');
  check('a click puts the door off the grid', now.length === 1 && door.kind === 'glass_door' && door.side === 's' && door.at[0] === 13 && door.u % 4 !== 0, now.join(';'));
  check('  the small window picked', await pick('small_window'), await data('openingkind'));
  await cmd('view:15,12,12,0,18');
  await sleep(900);
  await clickAt(await face(15.6, 1.2));
  now = await openings();
  const win = parse(now.find((t) => t.startsWith('small_window')) ?? 'x,0,0,0,s,0,0,0,0');
  check('a click puts the window off the grid', now.length === 2 && win.at[0] === 15 && win.u % 4 !== 0, now.join(';'));
  const before = now;
  await clickAt(await face(16.55, 1.3), { shift: true });
  now = await openings();
  const snapped = parse(now.find((t) => !before.includes(t)) ?? 'x,0,0,0,s,0,0,0,0');
  check('Shift snaps a window: a quarter cell along, its sill (11) or the window beside it up', now.length === 3 && centre(snapped) % 4 === 0 && [11, win.v].includes(snapped.v), now.join(';'));
  await key('z', { ctrl: true });
  check('  one undo step', (await openings()).join(';') === before.join(';'), (await openings()).join(';'));
  await key('y', { ctrl: true });
  await away();
  await key('1');
  await cmd('view:15,12,13,0,15');
  await sleep(1800);
  await shot('09-openings');
  await key('5');

  // 7. saved: format 6, the blocks, the pieces and the openings; the content check passes it
  const built = await save();
  check('saved as format 6', built.map.format === 6, String(built.map.format));
  const savedBlocks = new Set((built.map.blocks ?? []).map((b) => `${b.at[0]},${b.at[1]},${b.slab}`));
  check('  with the blocks', same(savedBlocks, all), `${savedBlocks.size} of ${all.size}`);
  const laid = Number(await data('volume'));
  check('  and the pieces', pieces(built.map).length === laid && laid > 0, `${pieces(built.map).length} saved, ${laid} laid`);
  check('  and the doors and windows', (built.map.wall_openings ?? []).length === 3, JSON.stringify(built.map.wall_openings));
  const badRing = ring.filter(([x, z, shape]) => !new RegExp(`^(ledge|skirt)_${shape}$`).test(pieceAt(built.map, x, z, 1)));
  check('  the set-back ring round the upper storey\'s foot: ledges or skirts, corners at its corners', badRing.length === 0, badRing.map(([x, z]) => `${x},${z}: ${pieceAt(built.map, x, z, 1)}`).join(' ') || `${ring.length} nodes`);
  const badJetty = [];
  for (let x = 13; x <= 17; x++) {
    if (!/^jetty_back_/.test(pieceAt(built.map, x, 9, 1))) badJetty.push(`${x},9: ${pieceAt(built.map, x, 9, 1)}`);
    if (!/^jetty_under_/.test(pieceAt(built.map, x, 8, 1))) badJetty.push(`${x},8: ${pieceAt(built.map, x, 8, 1)}`);
  }
  check('  the jetty\'s back and rim along the front', badJetty.length === 0, badJetty.join(' ') || '10 nodes');
  const checkRoot = join(root, 'build', 'buildmodecheck-root');
  rmSync(checkRoot, { recursive: true, force: true });
  cpSync(join(root, 'content'), join(checkRoot, 'content'), { recursive: true });
  writeFileSync(join(checkRoot, 'content', 'data', 'maps', `${ID}.json`), built.text);
  const run = spawnSync('cargo', ['run', '-q', '-p', 'engine-content', '--bin', 'content', '--', 'check'], { cwd: root, env: { ...process.env, GAME_ROOT: checkRoot }, encoding: 'utf8' });
  const told = `${run.stdout ?? ''}${run.stderr ?? ''}`;
  const problems = told.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('problem'));
  const ours = problems.filter((l) => l.includes(ID));
  check('  the saved map passes the content check', ours.length === 0 && (run.status === 0 || problems.length > 0), ours.join('; ') || `exit ${run.status}, ${problems.length} problems elsewhere`);
  rmSync(checkRoot, { recursive: true, force: true });

  // 8. erase, undo, redo: a block of the tower's top out, back byte for byte, out again, back
  await key('x');
  await cmd('view:4.5,6,20,0,55');
  await sleep(600);
  await clickAt(await top(4, 4, 4));
  check('Erase: the tower\'s top block out', !(await blocks()).has('4,4,3') && (await blocks()).size === all.size - 1, String((await blocks()).size));
  await key('z', { ctrl: true });
  check('  undo: back', same(await blocks(), all), String((await blocks()).size));
  const undone = await save();
  check('  saved, the same bytes as before the erase', undone.text === built.text, `${undone.text.length} bytes, ${built.text.length} before`);
  await key('y', { ctrl: true });
  check('  redo: out again', !(await blocks()).has('4,4,3'), String((await blocks()).size));
  await key('z', { ctrl: true });
  check('  undo again: back', same(await blocks(), all), String((await blocks()).size));

  // 9. opened again: the same blocks, pieces and openings, the same bytes saved
  map = built.map;
  await openMap();
  check('opened again: the same blocks', same(await blocks(), all), `${(await blocks()).size} of ${all.size}`);
  check('  the same pieces', Number(await data('volume')) === laid, `${await data('volume')} of ${laid}`);
  check('  the same doors and windows', (await openings()).length === 3, (await openings()).join(';'));
  check('  drawn', Number(await data('moduleverts')) > 0, await data('moduleverts'));
  const again = await save();
  check('  saved again, the same bytes', again.text === built.text, `${again.text.length} bytes, ${built.text.length} before`);

  // 10. Esc: back to Select
  await key('5');
  await key('Escape');
  check('Esc: Select, the toolbar away', (await data('tool')) === 'select', `${await data('tool')} · ${await data('buildbar')}`);
  await cmd('view:10,8,22,25,40');
  await sleep(1500);
  await shot('10-reopened');
  if (browser.errors.length) {
    failed++;
    console.log('PAGE ERRORS:\n' + browser.errors.join('\n'));
  }
} catch (e) {
  check('the run', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
