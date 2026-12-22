// The ghost of the build tools in the built site's map editor, on a made-up 16 x 12 map served
// in the bundle with a water cell, an Abyss cell, a barrel and a cell raised to the world's top
// level (the world's max_level lowered to 2), seen from the south. Through the `ghost` and
// `ghostalpha` hooks and the status line: the Blocks tool (9) over the ground shows a Walls
// ghost of the cell beside the face, nothing refused; over the water, the Abyss, the barrel's
// cell and the raised cell's top (past the levels) the cell is refused, the status line saying
// why in the editor's words; a click there changes no block and makes no undo step (Ctrl+Z
// afterwards takes back the step before it); a drag held over a row shows the whole run before
// it's let go and the same cells are blocks after; Remove shows an Erase ghost of the block; the
// pointer off the view fades the ghost out within 300 ms. Pixels at the ghost's point, against
// the same view with the pointer away: bluer over the ground, redder over a refused cell, and no
// light-blue square on an Erase ghost's face. The Ground tool's Floors brush shows a Floor ghost
// of its cells, refused only off the map. A headless frame that comes out blank (as WebGL 2 can
// on some machines) skips the pixel checks, saying so; the hook checks still run. The Roof
// ghost has no entry point in the editor yet (the toolbar's Roof place calls it): skipped,
// saying so. With --webgl, the page without WebGPU (WebGL 2; set ANGLE=vulkan where D3D11 sits
// at the menu). Screenshots to screenshots/ghost-*.png (ghost-webgl-*.png). Exits 1 when
// something fails.
//     node tools/ghostcheck.mjs [--webgl]
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const shots = join(root, 'screenshots');
mkdirSync(shots, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};
const skip = (what, why) => console.log(`skip ${what}: ${why}`);

// the map: 16 x 12 of grass on level 0; water at 9, 5, the Abyss at 3, 5, a barrel on 11, 5,
// the ground at 7, 3 on level 2 (the world's top)
const W = 16;
const H = 12;
const WATER = [9, 5];
const ABYSS = [3, 5];
const BARREL = [11, 5];
const HIGH = [7, 3];
const MAX_LEVEL = 2;
const terrain = Array.from({ length: H }, (_, z) => Array.from({ length: W }, (_, x) => (x === WATER[0] && z === WATER[1] ? 'w' : 'g')).join(''));
const levels = Array.from({ length: H }, (_, z) => Array.from({ length: W }, (_, x) => (x === ABYSS[0] && z === ABYSS[1] ? '~' : x === HIGH[0] && z === HIGH[1] ? String(MAX_LEVEL) : '0')).join(''));
const map = { id: 'ghost_test', name: 'Ghost test', width: W, height: H, legend: { g: 'grass', w: 'pond' }, terrain, levels, props: [{ prop: 'barrel', at: [BARREL[0] + 0.5, BARREL[1] + 0.5], level: 0 }] };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/ghost_test.json'] = map;
  bundle.files['terrains/pond.json'] ??= { id: 'pond', name: 'Pond', pattern: 'pond', walk: 'water' };
  const world = bundle.files['settings/world.json'];
  world.max_level = MAX_LEVEL;
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9557, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${process.env.ANGLE ?? 'd3d11'}`, '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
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
const screen = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return at('point');
};
const hover = async (x, y, z, buttons = 0) => {
  const p = await screen(x, y, z);
  await browser.move(...p, buttons);
  await sleep(350);
  return p;
};
// over a cell's top, `level` levels up
const top = (x, z, level, buttons = 0) => hover(x + 0.5, level * levelHeight, z + 0.5, buttons);
// the pointer off the view (over the panel at the left)
const away = () => browser.move(5, 450, 0);
const blocks = async () => (await data('blocks')).split(';').filter(Boolean).sort().join(' ');
// the ghost hook in its four fields
const ghost = async () => {
  const [kind = '', cells = '', refused = '', amber = ''] = (await data('ghost')).split('|');
  const list = (s) => s.split(';').filter(Boolean);
  return { kind, cells: list(cells), refused: list(refused), amber: list(amber), raw: await data('ghost') };
};
const shot = (name) => browser.screenshot(join(shots, `ghost-${webgl ? 'webgl-' : ''}${name}.png`));
const frame = (name) => browser.pixels(join(shots, `ghost-${webgl ? 'webgl-' : ''}${name}.png`));
// a box of pixels round a point: its mean colour, how far its blue and its red lead the others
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
  return { rgb: [red, g, b], blue: b - (red + g) / 2, red: red - (g + b) / 2 };
};
const show = (p) => `rgb ${p.rgb.map((v) => v.toFixed(0)).join(',')}`;
// a frame with nothing in it: every pixel of the view the same
const blank = (img) => {
  const first = img.rgba.readUInt32LE(0);
  for (let i = 0; i < img.rgba.length; i += 4 * 97) if (img.rgba.readUInt32LE(i) !== first) return false;
  return true;
};
// the ghost's alpha with the pointer away, polled every 50 ms: the time it took to reach 0
const fadeOut = async () => {
  const t0 = Date.now();
  const seen = [];
  while (Date.now() - t0 < 1000) {
    const a = await data('ghostalpha');
    seen.push(a);
    if (a === '0.00') return { ms: Date.now() - t0, seen };
    await sleep(50);
  }
  return { ms: Infinity, seen };
};

try {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  await cmd('map:ghost_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "ghost_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  await key('9');
  const backend = await data('backend');
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl ? !/webgpu/i.test(backend) : /webgpu/i.test(backend), backend);
  // the Blocks tool (key 9), or the build mode's Walls once the toolbar has folded it in
  if ((await data('tool')) !== 'blocks' && (await data('uiBuildWalls'))) await press('uiBuildWalls');
  check('the Blocks tool', ['blocks', 'build'].includes(await data('tool')), await data('tool'));
  if (await data('uiBlocksAdd')) await press('uiBlocksAdd');
  await cmd('view:8,6,16,0,50');
  await sleep(800);

  // the view with no ghost, to sample against
  await away();
  await sleep(600);
  const bare = await frame('0-bare');
  const pixels = !blank(bare);
  if (!pixels) skip('every pixel check', 'the frame with the pointer away came out blank (one colour): this backend gives no headless picture here');

  // 1. over the ground: a Walls ghost of the cell on it, nothing refused, at full alpha
  const ground = await top(7, 7, 0);
  let g = await ghost();
  check('over the ground: walls|7,7,0||', g.raw.startsWith('walls|7,7,0||'), g.raw);
  check('  shown at once, alpha 1', (await data('ghostalpha')) === '1.00', await data('ghostalpha'));
  const blueAt = await screen(7.5, 0.5 * levelHeight, 7.5);
  const withGhost = await frame('1-walls');
  if (pixels) {
    const [a, b] = [patch(bare, blueAt), patch(withGhost, blueAt)];
    check('  the pixel at the ghost is bluer than without it', b.blue > a.blue + 8, `${show(b)} with, ${show(a)} without`);
  }
  void ground;

  // 2. refused: the water, the Abyss, the barrel's cell, the top past the levels
  const refusals = [
    ['the water', WATER, 0, `${WATER[0]},${WATER[1]},0`, 'no blocks on water'],
    ['the Abyss', ABYSS, 0, null, 'the Abyss holds nothing'],
    ['the barrel\'s cell', BARREL, 0, `${BARREL[0]},${BARREL[1]},0`, 'something is in the way'],
    ['the top past the levels', HIGH, MAX_LEVEL, `${HIGH[0]},${HIGH[1]},${MAX_LEVEL}`, 'outside the world\'s levels'],
  ];
  for (const [what, [x, z], level, cell, why] of refusals) {
    await top(x, z, level);
    g = await ghost();
    const status = await data('status');
    // the Abyss's top is far below: the face hit is whatever the ray meets, its cell the Abyss's
    const ok = cell ? g.refused.includes(cell) && g.cells[0] === cell : g.refused.some((c) => c.startsWith(`${x},${z},`));
    check(`over ${what}: refused`, ok && g.kind === 'walls', g.raw);
    check(`  the status line says why (${why})`, status.includes(why), status);
  }
  await top(WATER[0], WATER[1], 0);
  const redAt = await screen(WATER[0] + 0.5, 0.5 * levelHeight, WATER[1] + 0.5);
  const refusedFrame = await frame('2-refused');
  if (pixels) {
    const [a, b] = [patch(bare, redAt), patch(refusedFrame, redAt)];
    check('  the pixel at the refused cell is redder than without the ghost', b.red > a.red + 8, `${show(b)} with, ${show(a)} without`);
  }

  // 3. a drag held over a row shows its whole run, laid the same once let go
  const before = await blocks();
  const row = [4, 5, 6, 7, 8].map((x) => `${x},9,0`);
  await top(4, 9, 0);
  await browser.press();
  await sleep(300);
  for (const x of [5, 6, 7, 8]) await top(x, 9, 0, 1);
  g = await ghost();
  check('a drag held: the ghost holds the whole run', row.every((c) => g.cells.includes(c)) && g.refused.length === 0, g.raw);
  await shot('3-drag');
  await browser.release();
  await sleep(800);
  const afterDrag = await blocks();
  check('  let go: the same cells are blocks', afterDrag === [...row].sort().join(' '), afterDrag);

  // 4. a click on a refused cell: no block, no undo step
  await top(WATER[0], WATER[1], 0);
  await browser.click(...(await screen(WATER[0] + 0.5, 0, WATER[1] + 0.5)));
  await sleep(600);
  check('a click on the water changes no block', (await blocks()) === afterDrag, await blocks());
  await browser.click(700, 889);
  await key('z', { ctrl: true });
  check('  and makes no undo step: Ctrl+Z takes back the drag', (await blocks()) === before, `${await blocks()} (before the drag: ${before || 'none'})`);
  await key('y', { ctrl: true });
  if ((await blocks()) !== afterDrag) await key('z', { ctrl: true, shift: true });
  check('  redo brings the row back', (await blocks()) === afterDrag, await blocks());

  // 5. Erase: the block under the pointer, amber, no light-blue square on its face
  await press(await data('uiBuildErase') ? 'uiBuildErase' : 'uiBlocksRemove');
  await top(6, 9, 1);
  g = await ghost();
  check('Remove: erase|6,9,0||', g.raw.startsWith('erase|6,9,0||'), g.raw);
  const faceAt = await screen(6.5, levelHeight, 9.5);
  const eraseFrame = await frame('5-erase');
  await away();
  await sleep(600);
  const blockBare = await frame('5-erase-bare');
  if (pixels) {
    const [a, b] = [patch(blockBare, faceAt), patch(eraseFrame, faceAt)];
    check('  no light-blue square on the face: it isn\'t bluer than without the ghost', b.blue <= a.blue + 4, `${show(b)} with, ${show(a)} without`);
  }

  // 6. the pointer off the view: gone within 300 ms
  if (await data('uiBlocksAdd')) await press('uiBlocksAdd');
  await top(7, 7, 0);
  check('hovering: alpha 1', (await data('ghostalpha')) === '1.00', await data('ghostalpha'));
  await away();
  const fade = await fadeOut();
  check('off the view: alpha 0 within 300 ms', fade.ms <= 300, `${fade.ms} ms: ${fade.seen.join(' ')}`);
  check('  and no ghost', (await data('ghost')) === '', await data('ghost'));

  // 7. the Floors brush: a Floor ghost of its cells, refused only off the map
  await browser.click(700, 889);
  await key('2');
  await press('uiGroundFloors');
  await top(7, 7, 0);
  g = await ghost();
  check('the Floors brush over the ground: floor|7,7,0, nothing refused', g.kind === 'floor' && g.cells[0] === '7,7,0' && g.refused.length === 0, g.raw);
  const tileAt = await screen(7.5, 0.05, 7.5);
  const floorFrame = await frame('7-floor');
  if (pixels) {
    const a = patch(bare, tileAt);
    const b = patch(floorFrame, tileAt);
    const moved = b.rgb.reduce((s, v, k) => s + Math.abs(v - a.rgb[k]), 0);
    check('  the tile drawn at the pointer', moved > 12, `${show(b)} with, ${show(a)} without`);
  }
  // a 3 x 3 brush on the map's south edge: its row beyond the edge refused, nothing else
  await cmd('brush:1');
  await cmd(`view:7,${H - 3},16,0,50`);
  await sleep(800);
  await top(7, H - 1, 0);
  g = await ghost();
  const off = g.cells.filter((c) => Number(c.split(',')[1]) >= H);
  check('  a 3 x 3 brush on the edge: nine cells, the three off the map refused', g.cells[0] === `7,${H - 1},0` && g.cells.length === 9 && off.length === 3 && g.refused.length === 3 && off.every((c) => g.refused.includes(c)), g.raw);
  await shot('7-floor-edge');

  // 8. the Roof ghost: no place in the editor asks for it yet
  skip('roof|... over a laid piece', 'no tool calls the Roof ghost until the toolbar\'s Roof place (F-302); its unit test covers it');
} catch (e) {
  check('the run', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
