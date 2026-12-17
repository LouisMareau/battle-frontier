// The Visual effects panel, in the built site, with no JSON typed: on a made-up grass map, a
// new particle system made in the panel (New, with its id typed), an emitter added to it in the
// system's view, then in the emitter's view (a double-click on it) a spawn_rate module in its
// update lane and a sprite renderer, from the Add menu; back to the system's view, saved (kept
// in the browser: the kept file is the system as made). Played on the view (the preview): its
// particles alive, drawn as the renderers' batches, pixels round the view's middle lit up by them.
// The page loaded again: the system opened from the asset browser's Visual effects is the one
// saved (the same text, the same graph). No error in the page. Screenshots to
// screenshots/vfxedit-*.png. Exits 1 when something fails.
//     node tools/vfxeditcheck.mjs
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
mkdirSync(shots, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: 40 x 30 cells of grass at level 0
const [W, H] = [40, 30];
const MAP = 'vfx_edit_check';
const map = { id: MAP, name: 'VFX editor check', width: W, height: H, legend: { g: 'grass' }, terrain: Array(H).fill('g'.repeat(W)), levels: Array(H).fill('0'.repeat(W)) };
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files[`maps/${MAP}.json`] = map;
  return Buffer.from(JSON.stringify(bundle));
};
// the system made, and where Save keeps it
const ID = 'edit_check_sparks';
const FILE = `content/data/vfx/${ID}.json`;

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9551, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(300);
};
const where = async (name) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  return [x, y];
};
const press = async (name, wait = 400) => {
  const [x, y] = await where(name);
  await browser.click(x, y);
  await sleep(wait);
};
// a hook's value, once it says what's expected (or after `ms`)
const until = async (key, ok, ms = 5000) => {
  const end = Date.now() + ms;
  let v = await data(key);
  while (!ok(v) && Date.now() < end) {
    await sleep(150);
    v = await data(key);
  }
  return v;
};
// a menu item under a submenu: the menu opened, the submenu hovered, the item clicked
const pick = async (menu, sub, item) => {
  await press(menu, 500);
  const [x, y] = await where(sub);
  await browser.move(x, y);
  await sleep(600);
  await press(item, 600);
};
// how many pixels in a box turned much brighter from one screenshot to the next (their summed rgb
// up by more than `by`): the preview's sprites are white and additive, while the grass's sway and
// the panel's own labels move far less
const brighter = (a, b, [x0, y0, x1, y1], by = 150) => {
  let n = 0;
  for (let y = Math.max(0, Math.round(y0)); y < Math.min(a.height, Math.round(y1)); y++) {
    for (let x = Math.max(0, Math.round(x0)); x < Math.min(a.width, Math.round(x1)); x++) {
      const i = (y * a.width + x) * 4;
      if (b.rgba[i] + b.rgba[i + 1] + b.rgba[i + 2] - (a.rgba[i] + a.rgba[i + 1] + a.rgba[i + 2]) > by) n++;
    }
  }
  return n;
};
// the editor open on the test map, the asset browser closed, the camera on the map's middle
const editor = async () => {
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd(`map:${MAP}`);
  await browser.waitFor(`document.body.dataset.state === "maps" && document.body.dataset.map === "${MAP}"`, { timeout: 60000, what: 'the test map' });
  await browser.waitFor('(document.body.dataset.layout ?? "") !== ""', { what: 'the panels laid out' });
  await sleep(1500);
  await cmd('period:12:00;view:20,15,18,0,50');
  await sleep(800);
};
// the Visual effects panel open (its toggle, unless the kept layout has it open already)
const panel = async () => {
  if (!(await data('uiVfxPick'))) await press('uiVfx', 800);
  return (await data('uiVfxPick')) !== '';
};

try {
  await browser.viewport(1400, 900);
  await browser.goto(url);
  await editor();
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  check('the Visual effects panel opens', await panel());

  // 1. a new system: its id typed, New
  await press('uiVfxNewId');
  await browser.type(ID);
  await sleep(300);
  await press('uiVfxNew', 800);
  check('New makes the system and opens it', (await until('vfxedit', (v) => v === ID)) === ID && (await data('vfxview')) === 'system', `${await data('vfxedit')} ${await data('vfxview')}`);
  check('  to be saved', (await data('vfxdirty')) === '1', await data('vfxdirty'));
  const bare = Number(await data('vfxnodes'));

  // 2. an emitter, in the system's view; its own view by a double-click on it
  await press('uiVfxAddEmitter', 800);
  check('Add emitter adds its node', Number(await until('vfxnodes', (v) => Number(v) > bare)) > bare && (await data('uiVfxNode_emitter1')) !== '', `${bare} -> ${await data('vfxnodes')} nodes`);
  await press('uiVfxFit', 600);
  await browser.pixels(join(shots, 'vfxedit-system.png'));
  const [ex, ey] = await where('uiVfxNode_emitter1');
  console.log(`  the emitter's title at ${ex},${ey}; the canvas round ${await data('uiVfxCanvas')}`);
  await browser.dblclick(ex, ey);
  check("a double-click opens the emitter's view", (await until('vfxview', (v) => v === 'emitter:emitter1')) === 'emitter:emitter1', await data('vfxview'));

  // 3. a spawn_rate module in its update lane, a sprite renderer: from the Add menu
  const before = Number(await data('vfxnodes'));
  await pick('uiVfxAdd', 'uiVfxAdd_update', 'uiVfxAdd_update_spawn_rate');
  await pick('uiVfxAdd', 'uiVfxAdd_renderer', 'uiVfxAdd_renderer_sprite');
  const after = Number(await until('vfxnodes', (v) => Number(v) >= before + 2));
  check('the module and the renderer added (two nodes)', after >= before + 2, `${before} -> ${after} nodes; ${await data('vfxsaid')}`);
  check('  each one Undo step', (await data('vfxundo')).startsWith('3,') || (await data('vfxundo')).startsWith('4,'), await data('vfxundo'));
  await press('uiVfxBack', 600);
  check('Back to the system view', (await data('vfxview')) === 'system', await data('vfxview'));
  await browser.pixels(join(shots, 'vfxedit-graph.png'));

  // 4. saved: kept in the browser, the system as made
  await press('uiVfxSave', 1000);
  check('Save: nothing left to save', (await until('vfxdirty', (v) => v === '0')) === '0', await data('vfxdirty'));
  await cmd(`kept:${FILE}`);
  const kept = JSON.parse((await data('keptfile')) || '{}');
  const e = kept.emitters?.[0] ?? {};
  check('  kept in the browser: the system as made', kept.id === ID && e.id === 'emitter1' && e.update?.[0]?.module === 'spawn_rate' && e.renderers?.[0]?.type === 'sprite', JSON.stringify(kept));
  check('  made a loop, at a point (New\'s default)', kept.loop === true && kept.placement === undefined, JSON.stringify(kept));
  const text = await data('vfxtext');
  const nodes = await data('vfxnodes');

  // 5. played on the view: its particles alive, drawn, and seen round the view's middle (where the
  // preview plays): the panel docked along the bottom first, since floating it covers that middle
  await press('uiPaneDock_vfx', 1500);
  const [, top] = await where('uiPaneGrip_vfx');
  const box = [1400 * 0.3, 60, 1400 * 0.7, top - 16];
  const still = await browser.pixels(join(shots, 'vfxedit-before.png'));
  await press('uiVfxPreview', 2500);
  check('the preview plays', (await data('vfxpreview')) === 'playing', await data('vfxpreview'));
  // (ten a second, each living as long as the catalogue's default: a few at a time)
  // (a few alive before the frame is taken: right after it starts over there may be one)
  const alive = Number(await until('vfxpreviewalive', (v) => Number(v) >= 3));
  check('  its particles alive', alive > 0, `${alive} alive`);
  check('  drawn as the renderers draw (a batch on the view)', Number(await data('vfxbatches')) >= 1, `${await data('vfxbatches')} batches; ${await data('vfxpreviewerror')}`);
  const playing = await browser.pixels(join(shots, 'vfxedit-preview.png'));
  const lit = brighter(still, playing, box);
  check("  seen on the view: pixels round its middle lit up", lit >= 12, `${lit} pixels lit in ${box.map(Math.round).join(',')}`);
  await press('uiVfxPreview', 500);
  check('  and stops', (await data('vfxpreview')) === 'off', await data('vfxpreview'));
  // closed, so after the reload the asset browser's top line is in sight (Open opens it again)
  await press('uiPaneClose_vfx', 1200);

  // 6. the page loaded again: the system opened from the asset browser is the one saved
  await browser.goto(url);
  await editor();
  if (!(await data('uiFolder_Vfx'))) await press('uiAssets', 800);
  await press('uiFolder_Vfx', 800);
  check('after a reload the asset browser lists it', (await data('shown')).split(',').includes(ID), await data('shown'));
  await press(`uiVfxOpen_${ID}`, 1000);
  await panel();
  check('  opened: the record as saved', (await until('vfxedit', (v) => v === ID)) === ID && (await until('vfxtext', (v) => v === text)) === text, `${await data('vfxedit')} ${await data('vfxtext')} against ${text}`);
  check('  the same graph', (await data('vfxnodes')) === nodes && (await data('vfxview')) === 'system', `${await data('vfxnodes')} nodes against ${nodes}`);
  check('  nothing to save', (await data('vfxdirty')) === '0', await data('vfxdirty'));
  await browser.pixels(join(shots, 'vfxedit-reloaded.png'));
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
} catch (err) {
  check('ran to its end', false, err.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
