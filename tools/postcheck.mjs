// The toon look, driven in a headless Chrome: every prop and creature is drawn with it, nothing
// ticked, so the well, the barrel and the crate each have ink lines round them (pixels of the
// ink's colour on the screen), whatever their records say (as old records may: the well's
// toon, the barrel's not toon, the crate's nothing); the Post-processing window turns the lines
// off (gone round each) and on, makes them wider, puts the whole picture in colour steps, and
// saves the look (a download of the world settings); the asset browser has no toon tag, and
// the three and a creature (its record saying toon too) changed there and saved: their records
// written without `toon`. The camera looks at the three from the east, over the stone path:
// the side of test_meadow with no tree near enough to fill the frame (a frame of leaves counts
// no ink whatever the look; the check says so first). Screenshots go to screenshots/post-*.png.
//     node tools/postcheck.mjs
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

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// the records as old ones may say it (the flag is read and ignored, never written again): the
// well's toon, the barrel's not toon, the crate's nothing; the first creature's toon
let creature = '';
// each prop's unstackable tag as served (switched in the asset browser below)
const unstackable = {};
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  for (const id of ['stone_well', 'barrel', 'crate']) unstackable[id] = !!bundle.files[`props/${id}.json`]?.unstackable;
  const set = (key, toon) => bundle.files[key] && (bundle.files[key].toon = toon);
  set('props/stone_well.json', true);
  set('props/barrel.json', false);
  creature = Object.keys(bundle.files).filter((k) => k.startsWith('creatures/')).sort()[0]?.slice('creatures/'.length, -'.json'.length) ?? '';
  set(`creatures/${creature}.json`, true);
  return Buffer.from(JSON.stringify(bundle));
};
const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9495, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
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
const press = async (name) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  await browser.click(x, y);
  await sleep(250);
};
const at = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
// every pixel of a screenshot inside boxes (cx, cy, r) around points of the world, once each
// where boxes overlap: `f` gets its offset in the rgba bytes
const inBoxes = (shot, boxes, f) => {
  const counted = new Uint8Array(shot.width * shot.height);
  for (const [cx, cy, r] of boxes) {
    for (let y = Math.max(0, cy - r); y < Math.min(shot.height, cy + r); y++) {
      for (let x = Math.max(0, cx - r); x < Math.min(shot.width, cx + r); x++) {
        const i = y * shot.width + x;
        if (counted[i]) continue;
        counted[i] = 1;
        f(i * 4);
      }
    }
  }
};
// ink: pixels of about the ink's colour (#2b2633) in the boxes
const INK = [0x2b, 0x26, 0x33];
// how many more ink pixels the lines on put in each prop's box than off, at least (330 to 560
// when this was set; none in the barrel's and the crate's when only what's ticked was toon)
const INKED = 100;
let last = null;
const ink = async (name, boxes) => {
  await sleep(700);
  const shot = await browser.pixels(join(shots, `post-${name}.png`));
  last = shot;
  let n = 0;
  inBoxes(shot, boxes, (i) => {
    if (INK.every((v, k) => Math.abs(shot.rgba[i + k] - v) < 22)) n++;
  });
  return n;
};
// the ink in each box of the last screenshot on its own (where boxes overlap, in each)
const inkEach = (boxes) =>
  boxes.map((box) => {
    let n = 0;
    inBoxes(last, [box], (i) => {
      if (INK.every((v, k) => Math.abs(last.rgba[i + k] - v) < 22)) n++;
    });
    return n;
  });
// a marked widget of the asset browser's list (along the bottom), scrolled into its sight
// (NaN when it isn't drawn)
const reach = async (name) => {
  let [x, y] = (await data(name)).split(',').map(Number);
  for (let i = 0; i < 30 && Number.isFinite(y) && !(y > 650 && y < 850); i++) {
    await browser.wheel(700, 760, Math.max(-120, Math.min(120, y - 750)));
    await sleep(120);
    [x, y] = (await data(name)).split(',').map(Number);
  }
  return [x, y];
};
// whether a box of a screenshot shows anything: inside the picture, and its pixels'
// brightness spread (their standard deviation) past a few levels. A camera inside a tree
// gives one flat green (a spread under 1); a prop on the ground gives 10 or more.
const seen = (shot, [cx, cy, r]) => {
  if (cx - r < 0 || cy - r < 0 || cx + r > shot.width || cy + r > shot.height) return { ok: false, detail: `off the picture at ${cx},${cy}` };
  let n = 0, sum = 0, squares = 0;
  inBoxes(shot, [[cx, cy, r]], (i) => {
    const l = 0.299 * shot.rgba[i] + 0.587 * shot.rgba[i + 1] + 0.114 * shot.rgba[i + 2];
    n++;
    sum += l;
    squares += l * l;
  });
  const mean = sum / n;
  const spread = Math.sqrt(Math.max(0, squares / n - mean * mean));
  return { ok: spread >= 4, detail: spread >= 4 ? `spread ${spread.toFixed(1)}` : `one flat colour (spread ${spread.toFixed(1)}): leaves only?` };
};
// how different two screenshots are in a box: the mean difference of a channel
const differ = (a, b, [cx, cy, r]) => {
  let sum = 0, n = 0;
  for (let y = cy - r; y < cy + r; y++) {
    for (let x = cx - r; x < cx + r; x++) {
      const i = (y * a.width + x) * 4;
      for (let k = 0; k < 3; k++) sum += Math.abs(a.rgba[i + k] - b.rgba[i + k]);
      n += 3;
    }
  }
  return sum / n;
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
  // still: no roaming creatures, no flag flapping, no grid lines
  await press('uiCreatures');
  await press('uiAnimate');
  await browser.key('g');
  // from the east over the stone path, the eye about x 22, z 6.5 (view:x,z,distance,yaw,pitch;
  // yaw 0 looks from the south, a positive yaw swings the eye east): the well, the cottage
  // left of it, the barrel and the crate in front. From the south-east, where this check first
  // looked, the eye now sits in the trees of test_meadow's area b (x 16-18, z 14-18).
  await cmd('view:14,8,12,100,45');
  await sleep(1500);
  const well = await at(12.0, 0.6, 6.0);
  const barrel = await at(15.5, 0.5, 8.5);
  const crate = await at(16.5, 0.5, 8.5);
  const boxes = [[well[0], well[1], 70], [barrel[0], barrel[1], 80], [crate[0], crate[1], 80]];

  // 0. the look as saved may be anything: from the defaults, the clouds' shadows off (they
  // drift: the pixels counted here would move with them)
  await press('uiPost');
  await press('uiPostDefaults');
  const [cx, cy, , ch] = (await data('uiPostCloudsRect')).split(',').map(Number);
  await browser.click(cx + 2, cy + ch / 2);
  await sleep(250);
  check("the clouds' shadows off for the counts", Number(await data('clouds')) === 0, await data('clouds'));
  await press('uiPost');
  await sleep(300);
  // the lines on, as the look has them: nothing ticked toon, every one of the three drawn so
  const on = await ink('1-lines', boxes);
  const onEach = inkEach(boxes);
  // the camera must see them: a box of one flat colour (leaves, with the camera in a tree)
  // counts no ink whatever the look, and the counts below would say nothing
  const names = ['the well', 'the barrel', 'the crate'];
  const sight = boxes.map((box, i) => ({ name: names[i], ...seen(last, box) }));
  check("the props in the camera's sight", sight.every((s) => s.ok), sight.map((s) => `${s.name}: ${s.detail}`).join(', '));

  // 1. the Post-processing window: lines off, back on, wider
  await press('uiPost');
  check('the window opens', (await data('post')) === 'open');
  await press('uiPostInk');
  check('  a change waits to be saved', (await data('postdirty')) === '1');
  await press('uiPost');
  const off = await ink('2-ink-off', boxes);
  const offEach = inkEach(boxes);
  check('  lines off: gone', off < on * 0.3, `${on} ink pixels with them, ${off} without`);
  // each of the three toon with nothing ticked, whatever its record says: ink round it with the
  // lines on, gone with them off
  check('  ink round each of them', onEach.every((n, i) => n > offEach[i] + INKED), names.map((n, i) => `${n} ${offEach[i]} -> ${onEach[i]}`).join(', '));
  await press('uiPost');
  await press('uiPostInk');
  const width0 = await data('toon');
  await press('uiPostWidth');
  const width1 = await data('toon');
  check('  wider lines', width0 !== width1 && width1.includes('ink'), `${width0} -> ${width1}`);
  await press('uiPost');
  const wide = await ink('3-wide', boxes);
  check('  more ink', wide > on * 1.3, `${on} -> ${wide} ink pixels`);
  // the whole picture in colour steps (the ground too, nothing toon there)
  const smooth = last;
  await press('uiPost');
  await press('uiPostSteps');
  check('  colour steps', /[2-9]\d* colour steps|1\d colour steps/.test(await data('toon')), await data('toon'));
  await press('uiPost');
  await ink('4-steps', boxes);
  // the stone path at the view's foot, nothing toon there: stones and joints, colours enough
  // that the steps can't all fall on their own colour (as one flat colour's could)
  const changed = differ(smooth, last, [900, 790, 40]);
  check('  the ground in steps', changed > 1.5, `${changed.toFixed(2)} levels apart on average`);
  await press('uiPost');
  await press('uiPostSave');
  await press('uiPost');
  check('the look saved', (await data('postdirty')) === '', await data('status'));

  // 2. the asset browser: no toon tag (nothing to tick); the three's unstackable tag switched,
  // and a creature given a drop
  await press('uiAssets');
  await sleep(300);
  const tags = ['stone_well', 'barrel', 'crate'].map((id) => `uiToon_${id}`).concat(['toonprops']);
  const left = [];
  for (const t of tags) if ((await data(t)) !== '') left.push(t);
  check('no toon tag in the asset browser', left.length === 0, left.join(', '));
  for (const id of ['stone_well', 'barrel', 'crate']) {
    // (found by the filter: the well's row may sit below the list's fold)
    await press('uiAssetFilter');
    await browser.key('a', { ctrl: true });
    await browser.type(id);
    await sleep(300);
    const [x, y] = await reach(`uiUnstackable_${id}`);
    const inSight = y > 650 && y < 850;
    check(`  the unstackable tag of ${id} in sight`, inSight, `${x},${y}`);
    if (inSight) await browser.click(x, y);
    await sleep(500);
  }
  check('  the props changed', (await data('assetsdirty')) === '3', await data('assetsdirty'));
  // the creature found by the filter too (a click elsewhere lets go of the keyboard, so Ctrl+S
  // reaches the editor)
  await press('uiAssetFilter');
  await browser.key('a', { ctrl: true });
  await browser.type(creature);
  await press('uiFolder_Creatures');
  await sleep(300);
  const shown = (await data('shown')).split(',').filter(Boolean);
  check(`  ${creature} listed under Creatures`, creature !== '' && shown.includes(creature), `${shown.length} listed`);
  const [dx, dy] = await reach(`uiDrops_${creature}`);
  if (dy > 650 && dy < 850) await browser.click(dx, dy);
  await sleep(400);
  check('  its drops open', (await data('dropsedit')) === creature, await data('dropsedit'));
  if ((await data('uiDropAdd')) !== '') await press('uiDropAdd');
  check('  one creature changed', (await data('creaturesdirty')) === '1', await data('creaturesdirty'));
  await press('uiAssets');

  // 3. saved: the props' and the creature's records, without toon (read, never written again)
  await browser.key('s', { ctrl: true });
  const got = (name) => existsSync(join(downloads, name));
  const records = ['stone_well', 'barrel', 'crate', creature];
  const wanted = ['world.json', ...records.map((id) => `${id}.json`)];
  for (let i = 0; i < 50 && !wanted.every(got); i++) await sleep(200);
  check('downloads', wanted.every(got), wanted.map((n) => `${n}: ${got(n) ? 'yes' : 'no'}`).join(', '));
  if (got('world.json')) {
    const w = JSON.parse(readFileSync(join(downloads, 'world.json'), 'utf8'));
    check('  the world settings, with the look', w.id === 'world' && w.toon?.ink === true && w.toon?.ink_width > 2 && w.toon?.color_steps >= 2, JSON.stringify(w.toon));
  }
  const saved = records.filter((id) => got(`${id}.json`)).map((id) => [id, JSON.parse(readFileSync(join(downloads, `${id}.json`), 'utf8'))]);
  const props = saved.filter(([id]) => id !== creature);
  check('  the props, changed', props.length === 3 && props.every(([id, r]) => !!r.unstackable !== unstackable[id]), props.map(([id, r]) => `${id}: ${r.unstackable ? 'unstackable' : 'stackable'} (${unstackable[id] ? 'unstackable' : 'stackable'} as served)`).join(', '));
  check('  no toon in the records', saved.length === records.length && saved.every(([, r]) => !('toon' in r)), saved.map(([id, r]) => `${id}: ${'toon' in r ? `toon ${r.toon}` : 'none'}`).join(', '));
  await press('uiAssets');
  check('nothing left to save', (await data('assetsdirty')) === '0' && (await data('creaturesdirty')) === '0', `${await data('assetsdirty')} props, ${await data('creaturesdirty')} creatures`);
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
