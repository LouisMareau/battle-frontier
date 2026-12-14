// The map editor's JSON panel, driven in a headless Chrome: the panel opened on test_meadow,
// the map's record shown byte for byte as its file is (the `json` hook's size against the
// file's), one level character of the text changed and applied (the download has the new
// level, the view the raised cell), one Undo taking it back (the download as it was), then
// broken JSON refused with its reason (the `jsonError` hook) and the file shown unchanged,
// then the folding: Fold all puts the record's lists and objects on one line each (the
// `jsonFolds` hook: folded spans, lines shown, lines in all), the name typed in place beside
// them is applied with the folds kept (the download has it), Unfold all opens every line
// and the gutter's arrow by "levels" opens its rows.
// Screenshots go to screenshots/json-*.png. Exits 1 when something fails.
//     node tools/jsoncheck.mjs [map=test_meadow] [--webgl]
// --webgl: the page without WebGPU (WebGL 2), the menu waited for longer.
import { mkdirSync, readFileSync, rmSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const opt = Object.fromEntries(process.argv.slice(2).filter((a) => a.includes('=')).map((a) => a.split('=')));
const webgl = process.argv.includes('--webgl');
const map = opt.map ?? 'test_meadow';
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });

// the file as the repository has it (LF; a checkout with CRLF read the same)
const file = readFileSync(join(root, 'content', 'data', 'maps', `${map}.json`), 'utf8').replace(/\r\n/g, '\n');
const record = JSON.parse(file);
// the cell changed: on the map's middle row, the first cell at level 0 from the middle on,
// raised to 3 (a block the view shows)
const cz = Math.floor(record.height / 2);
const cx = record.levels[cz].indexOf('0', Math.floor(record.width / 2));
if (cx < 0) throw new Error(`${map}: no cell at level 0 on row ${cz}: ${record.levels[cz]}`);
const rows = file.split('\n');
const levelsAt = rows.findIndex((r) => r.trim() === '"levels": [');
if (levelsAt < 0) throw new Error(`${map}: no "levels" rows in the file`);
const rowAt = levelsAt + 1 + cz;
const changed = [...rows];
changed[rowAt] = rows[rowAt].replace(`"${record.levels[cz]}"`, `"${record.levels[cz].slice(0, cx)}3${record.levels[cz].slice(cx + 1)}"`);
if (changed[rowAt] === rows[rowAt]) throw new Error(`${map}: the levels row ${cz} wasn't found at line ${rowAt + 1}`);
const edited = changed.join('\n');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const server = await serve(0);
const browser = await Browser.launch({ width: 1400, height: 900, port: 9493, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
const data = (key) => browser.evaluate(`document.body.dataset.${key} ?? ''`);
const at = async (name) => (await data(name)).split(',').map(Number);
// a widget the editor marked, pressed
const press = async (name) => {
  const [x, y] = await at(name);
  if (!(x > 0 && y > 0)) throw new Error(`${name}: not on the screen`);
  await browser.click(x, y);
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
const shot = async (name) => {
  await sleep(400);
  await browser.screenshot(join(shots, `json-${webgl ? 'webgl-' : ''}${name}.png`));
};
// the whole text of the box replaced: the box clicked (near its top: its mark is the middle
// of the whole text, far below what the window shows), everything selected, the text typed
const replaceText = async (text) => {
  const [tx] = await at('uiJsonText');
  const [, ay] = await at('uiJsonApply');
  await browser.click(tx, ay + 80);
  await browser.key('a', { ctrl: true });
  await browser.type(text);
  await sleep(300);
};
// the map downloaded (the browser's Save) and read back; the file taken away for the next
const download = async () => {
  const path = join(downloads, `${map}.json`);
  rmSync(path, { force: true });
  await browser.click(700, 889); // the status bar: the keyboard back to the canvas, the box let go
  await press('uiSave');
  const end = Date.now() + 8000;
  while (!existsSync(path) && Date.now() < end) await sleep(100);
  await sleep(300);
  return JSON.parse(readFileSync(path, 'utf8'));
};
const hookBytes = async () => Number((await data('json')).split(';')[1]);
// the caret one character left in the box (the key with its Windows code, as a keyboard
// sends it: without the code the box doesn't move)
const caretLeft = async () => {
  const params = { key: 'ArrowLeft', code: 'ArrowLeft', windowsVirtualKeyCode: 37, nativeVirtualKeyCode: 37 };
  await browser.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', ...params });
  await browser.send('Input.dispatchKeyEvent', { type: 'keyUp', ...params });
  await sleep(120);
};

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(`http://127.0.0.1:${server.address().port}/index.html?saves=downloads`);
  // (on WebGL 2 the first load can hold the page for minutes compiling its shaders)
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  console.log('backend:', await data('backend'));
  await browser.evaluate(`(document.body.dataset.cmd = "map:${map}", true)`);
  await browser.waitFor('document.body.dataset.state === "maps"', { what: 'the map editor' });
  await sleep(1500);
  await browser.waitFor('(document.body.dataset.layout ?? "") !== ""', { what: 'the panels laid out' });
  if ((await data('layout')).includes('assets=bottom')) {
    await press('uiAssets');
    await sleep(400);
  }

  // 1. the panel opened: the map's record, as big as its file
  await press('uiJson');
  await browser.waitFor('(document.body.dataset.json ?? "") !== ""', { what: 'the JSON panel' });
  check('the JSON panel open', /json=(float|left|right|bottom)/.test(await data('layout')), await data('layout'));
  const [path0, bytes0] = (await data('json')).split(';');
  check('the map record picked', path0 === `content/data/maps/${map}.json`, path0);
  check('shown as big as its file', Number(bytes0) === Buffer.byteLength(file), `${bytes0} bytes, the file ${Buffer.byteLength(file)}`);
  await expect('nothing refused yet', 'jsonError', '');
  await shot('1-panel');

  // 2. one level character changed and applied: the cell raised in the view, in the download
  await replaceText(edited);
  await press('uiJsonApply');
  await sleep(600);
  await expect('applied without a complaint', 'jsonError', '');
  check('the text shown as big as the applied file', (await hookBytes()) === Buffer.byteLength(edited), `${await hookBytes()} bytes`);
  await expect('the map changed', 'dirty', 1);
  await shot('2-applied');
  const applied = await download();
  check(`the download has the cell ${cx},${cz} at level 3`, applied.levels[cz][cx] === '3', `row ${cz}: ${applied.levels[cz]}`);
  check('the rest of the download as the file', JSON.stringify({ ...applied, levels: [] }) === JSON.stringify({ ...record, levels: [] }));

  // 3. one Undo takes it back: the download as the file was
  await browser.key('z', { ctrl: true });
  await sleep(600);
  await shot('3-undone');
  const undone = await download();
  check(`undone: the cell ${cx},${cz} back at level 0`, undone.levels[cz][cx] === '0', `row ${cz}: ${undone.levels[cz]}`);
  check('undone: the download word for word the file', JSON.stringify(undone) === JSON.stringify(record));
  check('the box shows the file again', (await hookBytes()) === Buffer.byteLength(file), `${await hookBytes()} bytes`);

  // 4. broken JSON refused: a reason, the file shown unchanged, nothing applied
  await replaceText('{"id": "test_meadow", "width": 40,');
  await press('uiJsonApply');
  await sleep(600);
  const error = await data('jsonError');
  check('broken JSON refused with its reason', error.includes('line') && error.includes('column'), error);
  check('the file shown unchanged', (await data('json')) === `${path0};${bytes0}`, await data('json'));
  await shot('4-refused');
  const kept = await download();
  check('nothing applied: the download still the file', JSON.stringify(kept) === JSON.stringify(record));

  // 5. folding: Fold all puts every list and object of the record on one line; the name,
  // typed in place beside the folded lines, is applied with the folds kept; Unfold all
  // opens them all; the arrow by "levels" opens its rows
  await press('uiJsonReload');
  await sleep(400);
  await press('uiJsonFoldAll');
  await sleep(400);
  const folds = async () => (await data('jsonFolds')).split(';').map(Number);
  let [folded, shown, all] = await folds();
  check("Fold all folds the record's lists and objects", folded > 0 && shown < all, `jsonFolds = ${folded};${shown};${all}`);
  check('the whole file still behind the folded box', (await hookBytes()) === Buffer.byteLength(file), `${await hookBytes()} bytes`);
  await shot('5-folded');
  // the name is the box's third line: its row is found from the gutter's arrows (the file's
  // on line 1, the legend's on line 6), the line clicked past its end (the caret at its
  // end), back over the comma and the quote, " folded" typed
  const [tx] = await at('uiJsonText');
  const [, fileY] = await at('uiJsonFold_file');
  const [, legendY] = await at('uiJsonFold_legend');
  const rowHeight = (legendY - fileY) / 5;
  check('the gutter arrows on the rows', rowHeight > 8 && rowHeight < 30, `file ${fileY}, legend ${legendY}: ${rowHeight} px a row`);
  await browser.click(tx, fileY + 2 * rowHeight);
  await caretLeft();
  await caretLeft();
  await browser.type(' folded');
  await sleep(300);
  await expect('the typing beside the folds read back', 'jsonError', '');
  await press('uiJsonApply');
  await sleep(600);
  await expect('applied with the folds on', 'jsonError', '');
  [folded] = await folds();
  check('the folds stay after Apply', folded > 0, `jsonFolds = ${await data('jsonFolds')}`);
  const renamed = await download();
  check('the download has the new name', renamed.name === `${record.name} folded`, `name: ${renamed.name}`);
  check('the rest of the download as the file', JSON.stringify({ ...renamed, name: '' }) === JSON.stringify({ ...record, name: '' }));
  // one arrow: the folded "levels" opened (its rows, one a line, and its two own lines)
  const [foldedAll, shownAll] = await folds();
  await press('uiJsonFold_levels');
  await sleep(400);
  [folded, shown, all] = await folds();
  check('the arrow by "levels" opens its rows', folded === foldedAll - 1 && shown === shownAll + record.height + 1, `jsonFolds = ${folded};${shown};${all}, was ${foldedAll};${shownAll}, ${record.height} rows`);
  await shot('5-arrow');
  await press('uiJsonUnfoldAll');
  await sleep(400);
  [folded, shown, all] = await folds();
  check('Unfold all opens every line', folded === 0 && shown === all, `jsonFolds = ${folded};${shown};${all}`);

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
