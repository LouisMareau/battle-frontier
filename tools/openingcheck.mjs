// The Build tool's Doors and windows in the built site's map editor, on a made-up flat map served in the bundle,
// seen from the south. A wall two blocks high is built with Walls (x 3 to 10 on row 5), then a
// glass door and a small window are clicked on its south face at points off the grid (neither on
// a cell's middle nor on a quarter cell), a window is put with Shift held (snapped: a quarter cell
// along, the kind's sill up), the door is dragged along the wall, the snapped window erased, and
// the block behind the other window taken out with Erase (its window goes with it). Each gesture
// is one undo step: undo gives the list as it was before it, redo as after (the `wallopenings`
// hook). The ghost is red over a door already put; a click's answer stays in the status line while
// the pointer stays on its point, and with the pointer off the view the ghost, what it aimed at
// (`openingaim`) and the reason it gave are gone. Saved as format 6 with the list, the file
// passes the content check; opened again it reads back the same list and saves the same bytes.
// Then two maps saved before the openings card, a block house and a map of the old Build tool's
// buildings with their doors and windows, are opened and saved: the same bytes as committed.
// With --webgl, the page without WebGPU (WebGL 2).
// Screenshots to screenshots/openings-*.png (openings-webgl-*.png). Exits 1 when something fails.
//     node tools/openingcheck.mjs [--webgl]
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-openings');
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
const ID = 'opening_test';
const W = 16;
const H = 12;
let map = { id: ID, name: 'Opening test', width: W, height: H, legend: { g: 'grass' }, terrain: Array.from({ length: H }, () => 'g'.repeat(W)), levels: Array.from({ length: H }, () => '0'.repeat(W)) };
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
const browser = await Browser.launch({ width: 1400, height: 900, port: 9547, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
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
const onScreen = async (name) => {
  const [x, y] = await at(name);
  return x > 0 && y > 0;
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
// the pointer over a point of the south face (z 6) of the wall, `y` up from level 0
const FACE = 6.0;
const hover = async (x, y, opts = {}) => {
  const p = await screen(x, y * levelHeight, FACE);
  browser.mouse = { x: p[0], y: p[1] };
  await mouse('mouseMoved', p, opts);
  await sleep(350);
  return p;
};
const click = async (x, y, { shift = false } = {}) => {
  if (shift) await shiftKey(true);
  const p = await hover(x, y, { shift });
  await mouse('mousePressed', p, { buttons: 1, shift });
  await sleep(80);
  await mouse('mouseReleased', p, { shift });
  await sleep(700);
  if (shift) await shiftKey(false);
  return data('status');
};
const drag = async ([x0, y0], [x1, y1], steps = 6) => {
  const p = await hover(x0, y0);
  await mouse('mousePressed', p, { buttons: 1 });
  await sleep(200);
  for (let k = 1; k <= steps; k++) await hover(x0 + ((x1 - x0) * k) / steps, y0 + ((y1 - y0) * k) / steps, { buttons: 1 });
  const held = await data('wallopenings');
  const q = await hover(x1, y1, { buttons: 1 });
  await mouse('mouseReleased', q);
  await sleep(700);
  return held;
};
const key = async (k, mods) => {
  await browser.key(k, mods);
  await sleep(600);
};
const shot = (name) => browser.screenshot(join(shots, `openings-${webgl ? 'webgl-' : ''}${name}.png`));
// the doors and windows as the hook has them: "kind,x,z,slab,side,u,v,w,h" each
const openings = async () => (await data('wallopenings')).split(';').filter(Boolean);
const parse = (t) => {
  const [kind, x, z, slab, side, u, v, w, h] = t.split(',');
  return { kind, at: [+x, +z], slab: +slab, side, u: +u, v: +v, w: +w, h: +h };
};
// a south face's point along x (sixteenths): its centre
const centre = (o) => 16 * o.at[0] + o.u;
const blocks = async () => new Set((await data('blocks')).split(';').filter(Boolean));
// one gesture, one undo step: undo gives `before`, redo `after`
const oneStep = async (what, before, after) => {
  await key('z', { ctrl: true });
  const undone = await openings();
  await key('y', { ctrl: true });
  const redone = await openings();
  check(`  ${what}: one undo step`, undone.join(';') === before.join(';') && redone.join(';') === after.join(';'), `undo ${undone.join(';')} | redo ${redone.join(';')}`);
};
// saved: the map's file as downloaded (its text and its record)
const save = async (id = ID) => {
  rmSync(join(downloads, `${id}.json`), { force: true });
  await press('uiSave');
  await sleep(1500);
  const text = readFileSync(join(downloads, `${id}.json`), 'utf8');
  return { text, map: JSON.parse(text) };
};
const openMap = async (id = ID) => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
  await cmd(`map:${id}`);
  await browser.waitFor(`document.body.dataset.state === "maps" && document.body.dataset.map === ${JSON.stringify(id)}`, { timeout: 60000, what: id });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
};
const pick = async (kind) => {
  if (!(await onScreen(`uiOpeningKind_${kind}`))) return false;
  await press(`uiOpeningKind_${kind}`);
  return (await data('openingkind')) === kind;
};
const view = async () => {
  await cmd('view:6.5,6,12,0,18');
  await sleep(900);
};

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await openMap();
  const backend = await data('backend');
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl ? !/webgpu/i.test(backend) : /webgpu/i.test(backend), backend);
  await key('9');
  check('key 9: the Build tool', (await data('tool')) === 'build', await data('tool'));

  // 1. the wall: x 3 to 10 on row 5, two courses, dragged with Walls
  await press('uiBuildWalls');
  await cmd('view:6.5,6,22,0,55');
  await sleep(600);
  const course = async (level) => {
    const p = await screen(3.5, level * levelHeight, 5.5);
    await browser.move(...p);
    await sleep(300);
    await browser.press();
    await sleep(300);
    for (let x = 4; x <= 10; x++) {
      await browser.move(...(await screen(x + 0.5, level * levelHeight, 5.5)), 1);
      await sleep(200);
    }
    await browser.release();
    await sleep(800);
  };
  await course(0);
  await key('PageUp');
  await course(1);
  await key('PageDown');
  const wall = new Set([3, 4, 5, 6, 7, 8, 9, 10].flatMap((x) => [`${x},5,0`, `${x},5,1`]));
  const built = await blocks();
  check('the wall: 8 blocks long, 2 high', built.size === wall.size && [...wall].every((b) => built.has(b)), [...built].sort().join(' '));
  check('  its pieces laid', Number(await data('volume')) > 0, await data('volume'));

  // 2. Doors and windows: a glass door clicked off the grid
  await press('uiBuildOpenings');
  check('Doors and windows picked', (await data('tool')) === 'build');
  await view();
  check('  the glass door picked in the Build panel', await pick('glass_door'), await data('openingkind'));
  let before = await openings();
  check('  no door or window yet', before.length === 0, before.join(';'));
  await hover(4.3, 0.9);
  const aimed = await data('openingaim');
  check('  hovering the wall: what a click puts, allowed', aimed.startsWith('glass_door,4,5,0,s,') && aimed.endsWith('|ok'), aimed);
  check('  the ghost shows it', (await data('ghost')).startsWith('openings'), await data('ghost'));
  let said = await click(4.3, 0.9);
  let now = await openings();
  check('a click puts the door where the ghost showed it', now.length === 1 && now[0] === aimed.split('|')[0], `${now.join(';')} (${said})`);
  check('  the status says it was put', /put, u/.test(said), said);
  // the pointer moved again on the same point (a frame of its own): the click's answer stays,
  // though the ghost there is now red over the door just put
  await hover(4.3, 0.9);
  check('  the pointer still on the point: the status still says put', /put, u/.test(await data('status')), await data('status'));
  const door = parse(now[0] ?? 'x,0,0,0,s,0,0,0,0');
  check('  off the grid: neither a cell\'s middle nor a quarter cell', door.u % 4 !== 0 && door.side === 's' && door.slab === 0, now[0]);
  await oneStep('the door', before, now);

  // 3. a small window clicked off the grid, higher up
  check('the small window picked', await pick('small_window'), await data('openingkind'));
  await view();
  before = now;
  said = await click(7.6, 1.2);
  now = await openings();
  const win = parse(now.find((t) => t.startsWith('small_window')) ?? 'x,0,0,0,s,0,0,0,0');
  check('a click puts the window beside it', now.length === 2 && win.at[0] === 7 && win.u % 4 !== 0, `${now.join(';')} (${said})`);
  await oneStep('the window', before, now);

  // 4. the ghost red over the door already put: overlapping, said why, nothing put
  await hover(4.3, 1.0);
  const over = await data('openingaim');
  check('over the door: the ghost refused', !over.endsWith('|ok') && /overlap/i.test(over), over);
  check('  the status says why', /not put/.test(await data('status')), await data('status'));
  said = await click(4.3, 1.0);
  check('  a click there puts nothing', (await openings()).join(';') === now.join(';'), said);
  await browser.move(1300, 450);
  await sleep(600);
  check('  the pointer off the view: the status takes back why', !/not put/.test(await data('status')), await data('status'));

  // 5. a window put with Shift: a quarter cell along, the kind's sill up
  await hover(9.55, 1.3);
  const free = parse((await data('openingaim')).split('|')[0]);
  before = now;
  said = await click(9.55, 1.3, { shift: true });
  now = await openings();
  const added = now.filter((t) => !before.includes(t));
  const snapped = parse(added[0] ?? 'x,0,0,0,s,0,0,0,0');
  check('Shift snaps the window: a quarter cell along, its sill (11) up', added.length === 1 && centre(snapped) % 4 === 0 && snapped.slab === 0 && snapped.v === 11, `${added.join(';')} (${said})`);
  check('  where the free point was not', centre(free) % 4 !== 0 || free.v !== 11, `free ${centre(free)}, v ${free.v}`);
  await oneStep('the snapped window', before, now);

  // 6. the door dragged along the wall: moved, not copied; held, the map keeps it where it was
  check('the glass door picked again', await pick('glass_door'), await data('openingkind'));
  await view();
  before = now;
  const held = await drag([4.3, 0.9], [5.6, 0.9]);
  now = await openings();
  const moved = parse(now.find((t) => t.startsWith('glass_door')) ?? 'x,0,0,0,s,0,0,0,0');
  check('  held, the door not moved yet', held === before.join(';'), held);
  check('a drag moves the door along the wall', now.length === before.length && Math.abs(centre(moved) - centre(door) - 21) <= 3 && moved.v === door.v, `${now.join(';')} (from ${centre(door)} to ${centre(moved)})`);
  await oneStep('the drag', before, now);
  await browser.move(1300, 450);
  await sleep(600);
  check('the pointer off the view: no ghost left', (await data('ghost')) === '', await data('ghost'));
  check('  nothing aimed at', (await data('openingaim')) === '', await data('openingaim'));
  // (the shots in Select, so no ghost is drawn over them)
  await key('1');
  await cmd('view:6.5,6,9,0,15');
  await sleep(1800);
  await shot('1-door-and-windows');
  await cmd('view:5.6,6,6,-20,15');
  await sleep(1500);
  await shot('2-door');
  await cmd('view:7.6,6,6,20,15');
  await sleep(1500);
  await shot('3-window');

  // 7. Erase over the snapped window: it goes, the block behind it stays
  await key('9');
  await press('uiBuildErase');
  await view();
  before = now;
  const wallBefore = await blocks();
  said = await click(centre(snapped) / 16, (snapped.v + 6) / 16);
  now = await openings();
  check('Erase over a window takes it out, not the block', now.length === before.length - 1 && !now.some((t) => t.startsWith('small_window') && parse(t).at[0] === snapped.at[0]) && (await blocks()).size === wallBefore.size, `${now.join(';')} (${said})`);
  await oneStep('the erase', before, now);

  // 8. the block behind the other window taken out: the window goes with it, one step
  before = now;
  const topP = await screen(7.5, 2 * levelHeight, 5.5);
  await browser.click(...topP);
  await sleep(800);
  now = await openings();
  const left = await blocks();
  check('a block taken out under the window takes the window with it', !left.has('7,5,1') && left.size === wallBefore.size - 1 && now.length === before.length - 1 && !now.some((t) => t.startsWith('small_window')), `${now.join(';')} | ${[...left].sort().join(' ')}`);
  await key('z', { ctrl: true });
  check('  undo brings both back in one step', (await blocks()).has('7,5,1') && (await openings()).join(';') === before.join(';'), (await openings()).join(';'));
  now = before;

  // 9. saved: format 6, the list as the hook has it; the content check passes it
  const saved = await save();
  check('saved as format 6', saved.map.format === 6, String(saved.map.format));
  const text = (o) => `${o.kind},${o.at[0]},${o.at[1]},${o.slab},${o.side},${o.u},${o.v},${o.w ?? 0},${o.h ?? 0}`;
  check('  with the doors and windows', (saved.map.wall_openings ?? []).map(text).join(';') === now.join(';'), JSON.stringify(saved.map.wall_openings));
  const checkRoot = join(root, 'build', 'openingcheck-root');
  rmSync(checkRoot, { recursive: true, force: true });
  cpSync(join(root, 'content'), join(checkRoot, 'content'), { recursive: true });
  writeFileSync(join(checkRoot, 'content', 'data', 'maps', `${ID}.json`), saved.text);
  const run = spawnSync('cargo', ['run', '-q', '-p', 'engine-content', '--bin', 'content', '--', 'check'], { cwd: root, env: { ...process.env, GAME_ROOT: checkRoot }, encoding: 'utf8' });
  const told = `${run.stdout ?? ''}${run.stderr ?? ''}`;
  const problems = told.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('problem'));
  const ours = problems.filter((l) => l.includes(ID));
  check('  the saved map passes the content check', ours.length === 0 && (run.status === 0 || problems.length > 0), ours.join('; ') || `exit ${run.status}, ${problems.length} problems elsewhere${problems.length ? `: ${problems.join('; ')}` : ''}`);
  rmSync(checkRoot, { recursive: true, force: true });

  // 10. opened again: the same list, the same bytes saved
  map = saved.map;
  await openMap();
  check('opened again: the same doors and windows', (await openings()).join(';') === now.join(';'), (await openings()).join(';'));
  check('  drawn: the wall\'s pieces', Number(await data('moduleverts')) > 0, await data('moduleverts'));
  const again = await save();
  check('  saved again, the same bytes', again.text === saved.text, `${again.text.length} bytes, ${saved.text.length} before`);
  await key('1');
  await cmd('view:6.5,6,9,0,15');
  await sleep(1800);
  await shot('4-reopened');

  // 11. maps saved before the card: opened and saved, the same bytes as committed
  for (const [id, what] of [['block_house', 'a block house'], ['tower_hill', 'the old Build tool\'s buildings, doors and windows']]) {
    const committed = readFileSync(join(root, 'content', 'data', 'maps', `${id}.json`), 'utf8');
    await openMap(id);
    check(`${id} (${what}): no door or window on wall faces`, (await openings()).length === 0, (await openings()).join(';'));
    if (id === 'tower_hill') {
      const record = JSON.parse(committed);
      const old = (record.buildings ?? []).flatMap((b) => (b.floors ?? []).flatMap((f) => f.openings ?? []));
      check('  its old buildings, with doors and windows', Number(await data('buildings')) === (record.buildings ?? []).length && old.length > 0, `${await data('buildings')} buildings, ${old.length} old openings`);
      await sleep(1500);
      await shot('5-old-build-map');
    }
    const out = await save(id);
    check('  saved, the same bytes as committed', out.text === committed.replace(/\r\n/g, '\n') || out.text === committed, `${out.text.length} bytes, ${committed.length} committed`);
  }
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
