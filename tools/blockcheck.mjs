// The Build tool's blocks (Walls, Erase) in the built site's map editor, on a made-up flat map served in the bundle,
// seen from the south. A house is built: two drags along the ground (the working level's plane)
// lay two rows of five blocks as footprints (one undo step each), put only when let go (held, the
// plan is in the `blockgesture` hook and no block is put yet); a level up, a drag over the first
// row's tops lays a second course on them (a footprint on that level, not a stack), a click on
// the second row's south face puts a step out in front; the pieces round each change are laid
// at once (the `modules` of the volume layer), none marked unsolved. Saved as format 4 with the blocks, the
// pieces and the `wfc` header, the file passes the content check. A block taken out with Erase
// changes only the pieces in its window in the saved file; Erase on the ground is refused,
// saying why, and makes no undo step; undo puts the block back and the saved file is the house's
// byte for byte; undo again takes back the step (a click) and then the whole second course (a
// drag), redo brings both again. The saved house opened again shows the same blocks and pieces
// and saves the same bytes. The committed set-backs and jetties map opens with every piece it
// lays shown and drawn, with the toon look: from the look's defaults with the clouds' shadows
// off, the lines on put ink round its tower and round its jetty (seen from the other side) that
// the lines off take away, the look left unsaved. With --webgl, the page without WebGPU (WebGL 2).
// Screenshots to screenshots/blocks-*.png (blocks-webgl-*.png). Exits 1 when something fails.
//     node tools/blockcheck.mjs [--webgl]
import { spawnSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const webgl = process.argv.includes('--webgl');
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-blocks');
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
let map = { id: 'block_test', name: 'Block test', width: W, height: H, legend: { g: 'grass' }, terrain: Array.from({ length: H }, () => 'g'.repeat(W)), levels: Array.from({ length: H }, () => '0'.repeat(W)) };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/block_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9539, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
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
// the pointer over a point of the world (a stroke's button held or not): the face the tool is on
const hover = async (x, y, z, buttons = 0) => {
  const p = await screen(x, y, z);
  await browser.move(...p, buttons);
  await sleep(300);
  return { p, hit: await data('blockhit') };
};
// over a cell's top, `level` levels up
const top = (x, z, level, buttons = 0) => hover(x + 0.5, level * levelHeight, z + 0.5, buttons);
const click = async (aim) => {
  await browser.click(...aim.p);
  await sleep(600);
  return data('status');
};
// a stroke: pressed over the first cell's top, dragged over the others, let go; what was held
// just before it was let go (the gesture and its plan, and the blocks)
const stroke = async (cells, level) => {
  await top(cells[0][0], cells[0][1], level);
  await browser.press();
  await sleep(300);
  for (const [x, z] of cells.slice(1)) await top(x, z, level, 1);
  const held = { gesture: await data('blockgesture'), blocks: await blocks() };
  await browser.release();
  await sleep(600);
  return held;
};
const shotFile = (name) => join(shots, `blocks-${webgl ? 'webgl-' : ''}${name}.png`);
const shot = (name) => browser.screenshot(shotFile(name));
// the screenshot's pixels too: { width, height, rgba }
const pixels = async (name) => {
  await sleep(700);
  return browser.pixels(shotFile(name));
};
// every pixel of a screenshot inside boxes (cx, cy, r), once each where boxes overlap: `f` gets
// its offset in the rgba bytes (as tools/postcheck.mjs counts them)
const inBoxes = (pic, boxes, f) => {
  const counted = new Uint8Array(pic.width * pic.height);
  for (const [cx, cy, r] of boxes) {
    for (let y = Math.max(0, cy - r); y < Math.min(pic.height, cy + r); y++) {
      for (let x = Math.max(0, cx - r); x < Math.min(pic.width, cx + r); x++) {
        const i = y * pic.width + x;
        if (counted[i]) continue;
        counted[i] = 1;
        f(i * 4);
      }
    }
  }
};
// ink: pixels of about the toon look's ink colour from its defaults (#2b2633) in a box
const INK = [0x2b, 0x26, 0x33];
const inkIn = (pic, box) => {
  let n = 0;
  inBoxes(pic, [box], (i) => {
    if (INK.every((v, k) => Math.abs(pic.rgba[i + k] - v) < 22)) n++;
  });
  return n;
};
// how many more ink pixels the lines on put in the tower's and the jetty's box than off, at
// least: about midway from none, as before the laid pieces were toon (0 either way in both), to
// the tower's 413 when this was set (the jetty's 650; the same on WebGPU and WebGL 2)
const INKED = 200;
// whether a box of a screenshot shows anything: inside the picture, and its pixels' brightness
// spread (their standard deviation) past a few levels, as tools/postcheck.mjs's `seen`
const seen = (pic, [cx, cy, r]) => {
  if (cx - r < 0 || cy - r < 0 || cx + r > pic.width || cy + r > pic.height) return { ok: false, detail: `off the picture at ${cx},${cy}` };
  let n = 0, sum = 0, squares = 0;
  inBoxes(pic, [[cx, cy, r]], (i) => {
    const l = 0.299 * pic.rgba[i] + 0.587 * pic.rgba[i + 1] + 0.114 * pic.rgba[i + 2];
    n++;
    sum += l;
    squares += l * l;
  });
  const mean = sum / n;
  const spread = Math.sqrt(Math.max(0, squares / n - mean * mean));
  return { ok: spread >= 4, detail: spread >= 4 ? `spread ${spread.toFixed(1)}` : `one flat colour (spread ${spread.toFixed(1)})` };
};
const blocks = async () => new Set((await data('blocks')).split(';').filter(Boolean));
const same = (a, b) => a.size === b.size && [...a].every((v) => b.has(v));
const show = (s) => [...s].sort().join(' ');
const key = async (k, mods) => {
  await browser.key(k, mods);
  await sleep(600);
};
// saved: the map's file as downloaded (its text and its record)
const save = async () => {
  rmSync(join(downloads, 'block_test.json'), { force: true });
  await press('uiSave');
  await sleep(1500);
  const text = readFileSync(join(downloads, 'block_test.json'), 'utf8');
  return { text, map: JSON.parse(text) };
};
const openMap = async () => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  await cmd('map:block_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "block_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
  await key('9');
};

// the house: rows z 5 and 6 from x 4 to 8, a second course on row 5, a step south of 6, 6
const row = (z) => [4, 5, 6, 7, 8].map((x) => [x, z]);
const cellsOf = (cells, s) => cells.map(([x, z]) => `${x},${z},${s}`);
const house = new Set([...cellsOf(row(5), 0), ...cellsOf(row(6), 0), ...cellsOf(row(5), 1), '6,7,0']);
const GONE = '6,5,1';

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await openMap();
  const backend = await data('backend');
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl ? !/webgpu/i.test(backend) : /webgpu/i.test(backend), backend);
  check('key 9: the Build tool', (await data('tool')) === 'build', await data('tool'));
  await press('uiBuildWalls');
  await cmd('view:6,6,22,0,55');
  await sleep(600);

  // 1. the house built: two rows dragged on the ground, a course on the first, a step
  const aim = await top(4, 5, 0);
  check('over the ground: its top face', aim.hit === '4,5,-1;0,1,0', aim.hit);
  const held = await stroke(row(5), 0);
  check('  held: a footprint planned, no block put yet', held.gesture === `footprint|${cellsOf(row(5), 0).join(';')}` && held.blocks.size === 0, `${held.gesture} (${show(held.blocks)})`);
  check('a drag lays a row of five', same(await blocks(), new Set(cellsOf(row(5), 0))), show(await blocks()));
  check('  the pieces round it laid at once', Number(await data('volume')) > 0, await data('volume'));
  await sleep(900);
  const drawn = Number(await data('moduleverts'));
  check('  and drawn at once', drawn > 0, await data('moduleverts'));
  await stroke(row(6), 0);
  const onTop = await top(5, 5, 1);
  check('over the first row: a block\'s top face', onTop.hit === '5,5,0;0,1,0', onTop.hit);
  // the second course: on the level above, whose plane the first row's tops lie on
  await key('PageUp');
  check('PageUp: the working level 1', (await data('level')) === '1', await data('level'));
  await stroke(row(5), 1);
  await key('PageDown');
  check('a drag over its tops lays a second course, not a stack', same(await blocks(), new Set([...cellsOf(row(5), 0), ...cellsOf(row(6), 0), ...cellsOf(row(5), 1)])), show(await blocks()));
  const face = await hover(6.5, 0.5 * levelHeight, 7.0);
  check('over the second row\'s south face', face.hit === '6,6,0;0,0,1', face.hit);
  let said = await click(face);
  check('  a click puts a step out in front', same(await blocks(), house), `${show(await blocks())} (${said})`);
  check('  its pieces laid round it', /^Blocks: 6, 7 level 0 added, \d+ pieces round it laid$/.test(said), said);
  check('  nothing marked unsolved', (await data('blockunsolved')) === '', await data('blockunsolved'));
  await sleep(900);
  check('  the house drawn: more of the pieces than the first row', Number(await data('moduleverts')) > drawn, `${await data('moduleverts')} vertices, ${drawn} after the first row`);
  const laid = Number(await data('volume'));
  await browser.move(1300, 450);
  await cmd('view:6,6,16,25,40');
  await sleep(1500);
  await shot('1-house');

  // 2. saved: format 4, the blocks, the pieces, the header; the content check passes it
  const built = await save();
  check('saved as format 4', built.map.format === 4, String(built.map.format));
  const savedBlocks = new Set((built.map.blocks ?? []).map((b) => `${b.at[0]},${b.at[1]},${b.slab}`));
  check('  with the house\'s blocks', same(savedBlocks, house), show(savedBlocks));
  const pieces = (m) => (m.modules ?? []).filter((p) => p.layer === 'volume');
  check('  and its pieces', pieces(built.map).length === laid && laid > 0, `${pieces(built.map).length} saved, ${laid} laid`);
  check('  the volume header', built.map.wfc?.volume?.seed === 1, JSON.stringify(built.map.wfc));
  const checkRoot = join(root, 'build', 'blockcheck-root');
  rmSync(checkRoot, { recursive: true, force: true });
  cpSync(join(root, 'content'), join(checkRoot, 'content'), { recursive: true });
  writeFileSync(join(checkRoot, 'content', 'data', 'maps', 'block_test.json'), built.text);
  const run = spawnSync('cargo', ['run', '-q', '-p', 'engine-content', '--bin', 'content', '--', 'check'], { cwd: root, env: { ...process.env, GAME_ROOT: checkRoot }, encoding: 'utf8' });
  const told = `${run.stdout ?? ''}${run.stderr ?? ''}`;
  // the content's own problems the check knows of today (not the saved map's): any other line,
  // or an exit that doesn't match the lines, fails
  const known = ['problem: maps/route_1: building "building_1": floor 2: its holes\' railings aren\'t put together yet: open it in the editor (or `bake-maps`)'];
  const problems = told.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('problem'));
  const unknown = problems.filter((l) => !known.includes(l));
  check('  the saved map passes the content check', unknown.length === 0 && run.status === (problems.length ? 1 : 0), unknown.join('; ') || `exit ${run.status}, ${problems.length} known problems`);
  rmSync(checkRoot, { recursive: true, force: true });

  // 3. a block taken out: only the pieces in its window change in the saved file
  await press('uiBuildErase');
  await cmd('view:6,6,22,0,55');
  await sleep(600);
  const gone = await top(6, 5, 2);
  check('Erase: over the course\'s top', gone.hit === '6,5,1;0,1,0', gone.hit);
  said = await click(gone);
  check('  a click takes it out', !(await blocks()).has(GONE) && (await blocks()).size === house.size - 1, `${show(await blocks())} (${said})`);
  const removed = await save();
  // the saved diff, line by line (a record a line; a comma gained or lost isn't a change)
  const count = new Map();
  for (const [t, k] of [[built.text, 1], [removed.text, -1]]) {
    for (const l of t.split('\n').map((l) => l.trim().replace(/,$/, ''))) count.set(l, (count.get(l) ?? 0) + k);
  }
  const changed = [...count].filter(([, n]) => n !== 0).map(([l]) => l);
  // the window: the block's eight nodes (corners 6..7 by 5..6, slabs 0 and 1), 2 cells and a
  // slab round them
  const inWindow = (p) => p.at[0] >= 4 && p.at[0] <= 9 && p.at[1] >= 3 && p.at[1] <= 8 && p.slab >= -1 && p.slab <= 2;
  const stray = changed.filter((l) => {
    try {
      const r = JSON.parse(l);
      return r.layer === 'volume' ? !inWindow(r) : `${r.at?.[0]},${r.at?.[1]},${r.slab}` !== GONE;
    } catch {
      return true;
    }
  });
  check('  the saved diff: the block\'s line and pieces in its window, nothing else', changed.some((l) => l.includes('"layer"')) && stray.length === 0, `${changed.length} lines changed; stray: ${stray.join(' | ')}`);

  // 4. Erase on the ground: refused, saying why, no undo step
  const ground = await top(12, 2, 0);
  said = await click(ground);
  check('Erase on the ground is refused, saying why', said === 'Blocks: that\'s the ground, not a block', said);

  // 5. undo: the block back (the refused click made no step), the file the house's byte for byte
  await key('z', { ctrl: true });
  check('undo puts the block back', same(await blocks(), house), show(await blocks()));
  const undone = await save();
  check('  saved, the house\'s file byte for byte', undone.text === built.text, `${undone.text.length} bytes, ${built.text.length} before`);
  await key('z', { ctrl: true });
  check('undo again takes back the step (a click)', !(await blocks()).has('6,7,0') && (await blocks()).size === house.size - 1, show(await blocks()));
  await key('z', { ctrl: true });
  check('  and again the whole second course (a drag)', same(await blocks(), new Set([...cellsOf(row(5), 0), ...cellsOf(row(6), 0)])), show(await blocks()));
  await key('y', { ctrl: true });
  await key('y', { ctrl: true });
  check('redo brings both again', same(await blocks(), house), show(await blocks()));
  await browser.move(1300, 450);
  await cmd('view:6,6,16,25,40');
  await sleep(1500);
  await shot('2-undone');

  // 6. opened again: the same blocks and pieces, the same bytes saved
  map = built.map;
  await openMap();
  check('opened again: the same blocks', same(await blocks(), house), show(await blocks()));
  check('  the same pieces', Number(await data('volume')) === laid, await data('volume'));
  check('  and drawn', Number(await data('moduleverts')) > 0, await data('moduleverts'));
  const again = await save();
  check('  saved again, the same bytes', again.text === built.text);
  await browser.move(1300, 450);
  await cmd('view:6,6,16,25,40');
  await sleep(1500);
  await shot('3-reopened');

  // 7. the sample map of storeys whose footprint changes, as committed: a tower narrowing over
  // three storeys (set-back rings), a jetty along a front, round a corner and in an L's notch,
  // every piece the file lays shown and drawn
  const sample = JSON.parse(readFileSync(join(root, 'content', 'data', 'maps', 'setbacks_jetties.json'), 'utf8'));
  const named = (re) => pieces(sample).filter((p) => re.test(p.module)).length;
  check('the set-backs and jetties map: set-back rings round the tower', named(/^(ledge|skirt)_corner$/) === 8 && named(/^(ledge|skirt)_run$/) === 24, `${named(/^(ledge|skirt)_/)} set-back pieces`);
  check('  a jetty along a front, round a corner, into a notch', named(/^jetty_back_corner$/) === 1 && named(/^jetty_under_corner$/) === 1 && named(/^jetty_back_inner$/) === 1 && named(/^jetty_under_inner$/) === 1 && named(/^jetty_/) === 46, `${named(/^jetty_/)} jetty pieces`);
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  await cmd('map:setbacks_jetties');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "setbacks_jetties"', { timeout: 60000, what: 'the set-backs and jetties map' });
  await sleep(1500);
  check('  every piece of the file shown', Number(await data('volume')) === pieces(sample).length, `${await data('volume')} of ${pieces(sample).length}`);
  check('  and drawn', Number(await data('moduleverts')) > 0, await data('moduleverts'));
  await cmd('view:12,12,30,25,50');
  await sleep(1500);
  await shot('4-setbacks-jetties');
  // its pieces drawn with the toon look: from the look's defaults with the clouds' shadows off
  // (they drift: the pixels counted would move with them), the lines on put ink round the tower
  // (from this view) and round the jetty in the L's notch (from the other side: the jetties
  // stand out north and west, their backs to this view) that the lines off take away. The look
  // is left unsaved.
  await press('uiPost');
  await press('uiPostDefaults');
  const [cx, cy, , ch] = (await data('uiPostCloudsRect')).split(',').map(Number);
  await browser.click(cx + 2, cy + ch / 2);
  await sleep(250);
  check("  the clouds' shadows off for the ink", Number(await data('clouds')) === 0, await data('clouds'));
  await press('uiPost');
  const tower = [...(await screen(8, 1.5, 6.5)), 100];
  const towerOn = await pixels('5-lines-tower');
  await cmd('view:12,12,30,205,50');
  await sleep(1500);
  const jetty = [...(await screen(16, 2, 16)), 100];
  const jettyOn = await pixels('6-lines-jetty');
  // a box of one flat colour counts no ink whatever the look: the counts below would say nothing
  const sight = [['the tower', towerOn, tower], ['the jetty', jettyOn, jetty]].map(([name, pic, box]) => ({ name, ...seen(pic, box) }));
  check("  the tower and the jetty in the camera's sight", sight.every((s) => s.ok), sight.map((s) => `${s.name}: ${s.detail}`).join(', '));
  await press('uiPost');
  await press('uiPostInk');
  await press('uiPost');
  const jettyOff = await pixels('7-lines-off-jetty');
  await cmd('view:12,12,30,25,50');
  await sleep(1500);
  const towerOff = await pixels('8-lines-off-tower');
  const inked = [['the tower', inkIn(towerOff, tower), inkIn(towerOn, tower)], ['the jetty', inkIn(jettyOff, jetty), inkIn(jettyOn, jetty)]];
  check('  ink round the tower and the jetty with the lines on, gone with them off', inked.every(([, off, on]) => on > off + INKED), inked.map(([name, off, on]) => `${name} ${off} -> ${on}`).join(', '));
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
