// The World view and walking across maps, in a headless Chrome: opens the test meadow,
// shows the world it's in (its pieces where content/data/worlds/test_world.json puts them:
// the field east of the meadow, a map kept as chunk files, and the shores west of it), the
// meadow and the field drawn in their cells' terrain colours, drags the field away and back
// (its seam goes and comes back, the shores' stays), saves (downloads) the world;
// finds the field drawn east of the meadow (held around it, with the other pieces in the
// camera's reach), walks out through the gap in the meadow's east woods into it at once
// (nothing to load, its squares there already) and back; and double-clicks the field to
// edit it, the view staying where it was. What it takes for granted about the world is
// written below, and checked before anything opens.
// Screenshots go to screenshots/world-*.png.
//     node tools/worldcheck.mjs
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });

// The world as its file has it: the pieces the page shows and saves, whatever is added to
// it. The steps below drag, walk and click across the meadow's east seam, so they need the
// meadow at 0,0 and the field right east of it, at 40,0.
const world = JSON.parse(readFileSync(join(root, 'content', 'data', 'worlds', 'test_world.json'), 'utf8'));
const placed = (pieces) => pieces.map((p) => `${p.map}@${p.at?.join(',')}`).join(';');
const pieces = placed(world.pieces);
const at = (map) => world.pieces.find((p) => p.map === map)?.at.join(',');
if (at('test_meadow') !== '0,0' || at('east_field') !== '40,0') {
  console.log(`FAIL the world's file: the steps need test_meadow@0,0 and east_field@40,0, it has ${pieces}`);
  console.log('1 failed');
  process.exit(1);
}
// Where its pieces touch, as World::seams (crates/content/src/model.rs) finds them in the
// maps' levels; counted by hand, so a piece put against another, or levels changed along
// an edge, means new numbers here. The field's: the meadow's east edge, 30 cells, 3 of them
// a level apart (the meadow's x 39, z 0-2). The shores': the meadow's west edge, 30 cells,
// level 0 on both sides.
const SEAMS = 2;
const MISMATCHES = 3; // all on the field's seam
const shown = (seams, mismatches) => `${world.id};pieces:${world.pieces.length};seams:${seams};mismatches:${mismatches}`;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const server = await serve(0);
const browser = await Browser.launch({ width: 1400, height: 900, port: 9491, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(200);
};
let failed = 0;
const check = (what, ok, detail = '') => {
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
};
const expect = async (what, key, want) => {
  const got = await data(key);
  check(what, String(got) === String(want), `${key} = ${got}${String(got) === String(want) ? '' : ` (wanted ${want})`}`);
};
// `around`: the maps held around the open one (hold_around in
// crates/game/src/mapedit/around.rs), every other piece of its world within the camera's
// reach, comma-joined; so the one a step is about is looked for among them (the shores, by
// the meadow's west edge, are near too), and the open map is never one of them
const holds = async (what, map, open) => {
  const got = await data('around');
  const ids = got.split(',');
  check(what, ids.includes(map) && ids.every((id) => id !== open && world.pieces.some((p) => p.map === id)), `around = ${got}`);
};
const ui = async (name) => (await data(name)).split(',').map(Number);
const press = async (name) => {
  const [x, y] = await ui(name);
  await browser.click(x, y);
  await sleep(150);
};
const shot = async (name) => {
  await sleep(400);
  await browser.screenshot(join(shots, `world-${name}.png`));
};

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  // saving downloads each file here, as this check reads them (the browser keeps them otherwise)
  await browser.goto(`http://127.0.0.1:${server.address().port}/index.html?saves=downloads`);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:test_meadow');
  await browser.waitFor('document.body.dataset.state === "maps"', { what: 'the map editor' });
  await sleep(1200);
  // the asset browser closed (it comes open, along the bottom): the view as these steps knew it
  await browser.waitFor('(document.body.dataset.layout ?? "") !== ""', { what: 'the panels laid out' });
  if ((await data('layout')).includes('assets=bottom')) {
    await press('uiAssets');
    await sleep(400);
  }
  await browser.click(700, 889); // the status bar: the canvas gets the keys

  // 1. the World view shows the world this map is in
  await press('uiWorld');
  await sleep(600);
  await expect('the world shown', 'world', shown(SEAMS, MISMATCHES));
  await expect('its pieces', 'pieces', pieces);
  // the meadow and the field drawn in their cells' terrain colours (the field's once its
  // chunk files are in)
  const tiles = async (map) => Number((await data(`uiPieceTiles_${map}`)) || 0);
  await browser.waitFor('Number(document.body.dataset.uiPieceTiles_east_field || 0) > 1', { what: "the field's terrain colours" });
  check("the meadow in its terrains' colours", (await tiles('test_meadow')) > 1, `uiPieceTiles_test_meadow = ${await tiles('test_meadow')}`);
  const fieldTiles = await tiles('east_field');
  check("the field in its terrains' colours", fieldTiles > 1, `uiPieceTiles_east_field = ${fieldTiles}`);
  await shot('1-world');

  // 2. the field dragged 8 cells east (its seam gone while apart, the shores' kept), then back
  const zoom = Number(await data('worldzoom'));
  const [px, py] = await ui('uiPiece_east_field');
  await browser.drag([[px, py], [px + 3, py], [px + zoom * 4, py], [px + zoom * 8, py]]);
  const moved = placed(world.pieces.map((p) => (p.map === 'east_field' ? { ...p, at: [48, 0] } : p)));
  await expect('the field moved east', 'pieces', moved);
  await expect("one seam fewer while apart (the shores' stays)", 'world', shown(SEAMS - 1, 0));
  const [qx, qy] = await ui('uiPiece_east_field');
  await browser.drag([[qx, qy], [qx - 3, qy], [qx - zoom * 4, qy], [qx - zoom * 8, qy]]);
  await expect('and back', 'pieces', pieces);
  await expect('  its picture kept', 'uiPieceTiles_east_field', fieldTiles);
  await expect(`the seam again, ${MISMATCHES} cells of it a step`, 'world', shown(SEAMS, MISMATCHES));

  // 3. saved: the download holds every piece, where the world's file has it
  await press('uiSaveWorld');
  for (let i = 0; i < 40 && !existsSync(join(downloads, 'test_world.json')); i++) await sleep(200);
  const saved = existsSync(join(downloads, 'test_world.json')) ? JSON.parse(readFileSync(join(downloads, 'test_world.json'), 'utf8')) : null;
  check('the world downloaded', placed(saved?.pieces ?? []) === pieces, JSON.stringify(saved?.pieces));
  await press('uiWorld');

  // 4. the field drawn east of the meadow: held around it, some squares built (the shores'
  // count too: the step across below is what finds the field's there)
  await cmd('view:38,14.5,14,0,58');
  await browser.waitFor('(document.body.dataset.around ?? "").split(",").includes("east_field")', { what: 'the field held around the meadow' });
  await holds('the field held around the meadow', 'east_field', 'test_meadow');
  await browser.waitFor('Number((document.body.dataset.aroundsquares || "0/1").split("/")[0]) > 0', { what: 'some squares built around the meadow' });
  await shot('2-around');

  // 5. on foot through the gap in the east woods, into the field at once, and back
  await press('uiWalk');
  await expect('walking from the gap', 'walker', '38,14');
  await browser.key('ArrowRight');
  await sleep(320);
  await expect("to the meadow's edge", 'walker', '39,14');
  await browser.key('ArrowRight');
  await sleep(120);
  await expect('across the seam, at once', 'map', 'east_field');
  await expect('  nothing to load', 'loading', '0');
  check('  its squares there already', !(await data('squares')).startsWith('0/'), await data('squares'));
  await holds('  the meadow held around it now', 'test_meadow', 'east_field');
  await sleep(300);
  await expect('  where it stepped', 'walker', '0,14');
  await expect('a map kept as chunk files', 'chunked', 1);
  await shot('3-across');
  await browser.key('ArrowRight');
  await sleep(320);
  await expect('on along the path', 'walker', '1,14');
  await browser.key('ArrowLeft');
  await sleep(320);
  await browser.key('ArrowLeft');
  await sleep(120);
  await expect('back in the meadow, at once', 'map', 'test_meadow');
  await sleep(300);
  await expect('back in the meadow', 'walker', '39,14');
  await browser.key('Escape');

  // 6. a double-click on the field: it's the map edited now, the view where it was
  await cmd('point:41.5,0,12.5');
  await sleep(150);
  const [fx, fy] = (await data('point')).split(',').map(Number);
  await browser.dblclick(fx, fy);
  await sleep(300);
  await expect('the field edited after a double-click', 'map', 'east_field');
  await holds('  the meadow around it', 'test_meadow', 'east_field');
  await shot('4-editing-the-field');
  console.log('fps', await data('fps'), 'worst frame', await data('maxgap'), 'ms');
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
