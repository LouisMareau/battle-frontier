// The editor's items and drops, driven in a headless Chrome: the asset browser's Items folder
// (every item, its category, cost and where it comes from), a creature's Drops window (its
// item picker listing only droppable items), a drop added, a rate past 100 and an item set
// gathered while a creature drops it, each shown in the content check's words and put right,
// and the creature's and the item's records saved (downloaded). Screenshots go to
// screenshots/drops-*.png.
//     node tools/dropcheck.mjs
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-drops');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const server = await serve(0);
const browser = await Browser.launch({ width: 1400, height: 900, port: 9545, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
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
const ui = async (name) => (await data(name)).split(',').map(Number);
const press = async (name) => {
  const [x, y] = await ui(name);
  await browser.click(x, y);
  await sleep(200);
};
// a number typed into a DragValue: a click opens it for typing
const typeInto = async (name, value) => {
  await press(name);
  await browser.key('a', { ctrl: true });
  await browser.type(String(value));
  await browser.key('Enter');
  await sleep(300);
};
const shown = async () => (await data('shown')).split(',').filter(Boolean);
const shot = async (name) => {
  await sleep(400);
  await browser.screenshot(join(shots, `drops-${name}.png`));
};

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  await browser.goto(`http://127.0.0.1:${server.address().port}/index.html?saves=downloads`);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:test_meadow');
  await browser.waitFor('document.body.dataset.state === "maps"', { what: 'the map editor' });
  await sleep(1200);
  if (!(await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await sleep(300);

  // 1. the Items folder: every item, with its category, cost and where it comes from
  await press('uiFolder_Items');
  await expect('the Items folder shown', 'folder', 'Items');
  const items = await shown();
  check('every item listed', items.includes('fur_tuft') && items.includes('potion') && items.includes('idp'), items.join(' '));
  check('  each with its category, cost and source', (await data('uiPocketPick_sprig')) !== '' && (await data('uiCost_sprig')) !== '' && (await data('uiSource_potion_gathered')) !== '');
  await expect('  the content check finds nothing', 'dropproblems', 0);
  await shot('1-items');

  // 2. a creature's drops: its window, the picker's items only the droppable ones
  await press('uiFolder_Creatures');
  check('Tumbelin listed with its drops', (await shown()).includes('tumbelin') && (await data('uiDrops_tumbelin')) !== '', (await shown()).join(' '));
  await press('uiDrops_tumbelin');
  await expect('its Drops window open', 'dropsedit', 'tumbelin');
  await expect('  its two drops', 'droprows', 2);
  const droppable = (await data('droppable')).split(',');
  check('  the picker lists only droppable items', droppable.includes('fur_tuft') && droppable.includes('moth_dust') && !droppable.includes('potion') && !droppable.includes('idp'), droppable.join(' '));
  await press('uiDropPick_0');
  await sleep(200);
  check('  and shows them', (await data('uiDropItem_0_sprig')) !== '' && (await data('uiDropItem_0_potion')) === '');
  await browser.key('Escape');
  await sleep(200);

  // 3. a drop added; a rate past 100 is in the check's words, then put right
  await press('uiDropAdd');
  await expect('a drop added', 'droprows', 3);
  await expect('  the creature to save', 'creaturesdirty', 1);
  await typeInto('uiDropRate_2', 150);
  check('a rate past 100: the content check says so', Number(await data('dropproblems')) === 1, `${await data('dropproblems')} problem(s)`);
  await shot('2-rate');
  await typeInto('uiDropRate_2', 25);
  await expect('  put right', 'dropproblems', 0);

  // 4. an item Tumbelin drops set gathered: never both, in the check's words; set back
  await press('uiFolder_Items');
  await press('uiSource_fur_tuft_gathered');
  await expect('an item changed', 'itemsdirty', 1);
  check('  gathered while Tumbelin drops it: the content check says so', Number(await data('dropproblems')) >= 1, `${await data('dropproblems')} problem(s)`);
  await shot('3-gathered');
  await press('uiSource_fur_tuft_dropped');
  await expect('  set back: nothing wrong', 'dropproblems', 0);
  // (sprig found by the filter: its row may sit below the list's fold)
  await press('uiAssetFilter');
  await browser.key('a', { ctrl: true });
  await browser.type('sprig');
  await sleep(300);
  await typeInto('uiCost_sprig', 99);
  await expect('  its cost changed: two items to save', 'itemsdirty', 2);
  await press('uiAssetFilter');
  await browser.key('a', { ctrl: true });
  await browser.key('Backspace');
  // (the filter let go of the keyboard, so Ctrl+S reaches the editor)
  await press('uiFolder_Items');

  // 5. saved: the creature's and the items' records downloaded as changed
  await browser.key('s', { ctrl: true });
  const got = (name) => existsSync(join(downloads, name));
  const wanted = ['tumbelin.json', 'sprig.json'];
  for (let i = 0; i < 50 && !wanted.every(got); i++) await sleep(200);
  check('downloads', wanted.every(got), wanted.map((n) => `${n}: ${got(n) ? 'yes' : 'no'}`).join(', '));
  if (got('tumbelin.json')) {
    const t = JSON.parse(readFileSync(join(downloads, 'tumbelin.json'), 'utf8'));
    check('tumbelin: three drops, the new one at 25%', t.drops?.length === 3 && t.drops[2].rate === 25 && droppable.includes(t.drops[2].item), JSON.stringify(t.drops));
  }
  if (got('sprig.json')) {
    const s = JSON.parse(readFileSync(join(downloads, 'sprig.json'), 'utf8'));
    check('sprig: its new cost, still dropped', s.price === 99 && s.source === 'drop', `${s.price} · ${s.source}`);
  }
  if (got('fur_tuft.json')) {
    const f = JSON.parse(readFileSync(join(downloads, 'fur_tuft.json'), 'utf8'));
    check('fur_tuft: set back to dropped', f.source === 'drop', f.source);
  }
  await expect('nothing left to save', 'itemsdirty', 0);
  await expect('  nor creatures', 'creaturesdirty', 0);
  await shot('4-saved');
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
