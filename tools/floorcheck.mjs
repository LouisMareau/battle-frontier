// Floors laid by wave function collapse, in the built site's map editor, on a made-up map
// served in the bundle: a house of 4 by 3 cells drawn with the Build tool, its ground floor
// painted all over with a set of floor tiles (the flagstones: small stones, a slab, and a long
// slab over two cells, either way): every two cells side by side agree on the edge between
// them (no long slab's half without its other half); "Lay it again" lays them another way,
// still fitting; a slab put by hand, turned, stays as it was put when the rest is laid again
// round it (which fits it); a long slab's half put by hand mirrored left to right across the
// house's middle (its copy mirrored, the set laid again round both, still fitting); then out of
// doors, the Ground tool's Floors tab laying the flagstones on the grass, every two cells
// agreeing again, one taken away; a half put by hand with quarter turns round a corner picked
// on the map (four, each turned on), then mirrored both ways (four, mirrored where the
// symmetry mirrors them), those taken away all round from one of them and the click undone in
// one step; downloaded, the map has each cell's tile, its turn and whether it's mirrored, the
// house's and the ground's. Laid again on several seeds, in the house and out of doors, each
// floor still fits. A set that can't fit (one tile with a rim on one side only, injected into
// the bundle: a cell needs a rim on every side facing out) lays nothing, overwrites nothing,
// and the editor says so in its status line and marks the cells (the `buildunsolved` and
// `floorunsolved` hooks); an undo clears the marks. The house's second floor, opened over a
// cell with a wooden railing, downloads with its railing's pieces laid (the detail layer's
// records in `modules`, a `wfc.detail` header, the map in format 4), and the game draws it, and the same map saved before anything was laid,
// without laying a floor or putting a railing together (the `solves` hook stays 0:0).
// Screenshots to screenshots/floor-*.png. Exits 1 when something fails.
//     node tools/floorcheck.mjs
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-floors');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// a level's height (the second floor's)
const UP = 2.0;
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

const W = 20;
const H = 16;
let map = { id: 'floor_test', name: 'Floor test', width: W, height: H, legend: { g: 'grass' }, terrain: Array(H).fill('g'.repeat(W)) };
// once downloaded: the same map saved before the editor kept what it lays (no detail records, no
// floor tiles but those put by hand), for the game to draw as it is
let raw = null;
// the set's tiles as the bundle has them: each one's edges (north, east, south, west) and turns
const tiles = {};
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/floor_test.json'] = map;
  if (raw) bundle.files['maps/floor_raw.json'] = raw;
  // a set no floor can be laid with: one tile, a rim on its north edge only
  bundle.files['props/odd_tile.json'] = {
    id: 'odd_tile', name: 'Odd tile', category: 'floor', footprint: [1, 1], height: 0.05,
    parts: [{ shape: 'box', size: [1.0, 0.05, 1.0], at: [0.0, 0.0, 0.0], color: '#c04060' }],
    floor: { set: 'odd', edges: ['rim', 'b', 'c', 'd'], weight: 1.0 },
  };
  for (const [file, rec] of Object.entries(bundle.files)) {
    if (file.startsWith('props/') && rec.floor?.set === 'flagstones') tiles[rec.id] = rec.floor;
  }
  return Buffer.from(JSON.stringify(bundle));
};
const server = await serve(0, { rewrite });
// tall enough for the Build tool's panel under the toolbox's tools, down to its last button
const [SW, SH] = [1400, 1000];
const browser = await Browser.launch({ width: SW, height: SH, port: 9516, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(200);
};
const at = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(100);
  return (await data('point')).split(',').map(Number);
};
const press = async (name) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0 && x < SW && y < SH)) throw new Error(`${name} isn't on screen (${x},${y})`);
  await browser.click(x, y);
  await sleep(200);
};
const shot = async (name) => {
  await sleep(500);
  await browser.screenshot(join(shots, `floor-${name}.png`));
};
// "x,z:tile:turn[:flip][:hand];..." (the `buildlaid` hook) as cells, and whether every two
// side by side agree (a mirrored tile's east and west swapped, then turned)
const SIDES = [[0, -1], [1, 0], [0, 1], [-1, 0]];
const parse = (laid) => Object.fromEntries(laid.split(';').filter(Boolean).map((e) => {
  const [cell, tile, turn, ...rest] = e.split(':');
  return [cell, { tile, turn: Number(turn), flip: rest.includes('flip'), hand: rest.includes('hand') }];
}));
const saved = (tiles) => Object.fromEntries((tiles ?? []).map((t) => [`${t.cell[0]},${t.cell[1]}`, { tile: t.tile, turn: t.turn ?? 0, flip: !!t.flip, hand: !!t.by_hand }]));
const same = (a, b) => JSON.stringify(Object.keys(a).sort().map((c) => [c, a[c]])) === JSON.stringify(Object.keys(b).sort().map((c) => [c, b[c]]));
const edge = (l, side) => {
  const s = (side + 4 - l.turn) % 4;
  return tiles[l.tile]?.edges[l.flip ? (4 - s) % 4 : s];
};
const lies = (l, tile, turn, flip) => !!l && l.tile === tile && l.turn === turn && l.flip === flip && l.hand;
const mismatches = (cells) => {
  const out = [];
  for (const [cell, l] of Object.entries(cells)) {
    const [x, z] = cell.split(',').map(Number);
    SIDES.forEach(([dx, dz], s) => {
      const n = cells[`${x + dx},${z + dz}`];
      const mine = edge(l, s);
      if (n && mine !== edge(n, (s + 2) % 4)) out.push(`${cell} ${l.tile}/${l.turn} vs ${x + dx},${z + dz} ${n.tile}/${n.turn}`);
      // past the floor: only joints (never half a long slab)
      if (!n && mine !== 'joint') out.push(`${cell} ${l.tile}/${l.turn}: ${mine} facing out`);
    });
  }
  return out;
};

try {
  await browser.viewport(SW, SH);
  await browser.downloadsTo(downloads);
  // saving downloads each file here, as this check reads them (the browser keeps them otherwise)
  await browser.goto(`http://127.0.0.1:${server.address().port}/index.html?saves=downloads`);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:floor_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "floor_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  check('the set in the bundle: four tiles', Object.keys(tiles).length === 4, Object.keys(tiles).join(' '));
  await cmd('view:10,7.5,13,0,62');
  await browser.click(700, 889);

  // 1. a house of 4 by 3 cells (its corner at 8, 6)
  await browser.key('5');
  await press('uiOldBuilding'); // a footprint-and-floors building: the Build panel's Old-style building
  for (const z of [6.5, 7.5, 8.5]) {
    await browser.drag([await at(8.5, 0, z), await at(9.5, 0, z), await at(10.5, 0, z), await at(11.5, 0, z)]);
  }
  await press('uiNext');
  check('a house of 4 by 3 cells, designed', (await data('build')) === 'design', await data('build'));

  // 2. its floor painted all over with the flagstones, a cell at a time (a drag through all)
  await press('uiTiles');
  await press('uiTileSet_flagstones');
  check('  the set as the brush', (await data('tilebrush')) === '#set:flagstones', await data('tilebrush'));
  const path = [];
  for (const [k, z] of [6.5, 7.5, 8.5].entries()) {
    const xs = k % 2 ? [11.5, 10.5, 9.5, 8.5] : [8.5, 9.5, 10.5, 11.5];
    for (const x of xs) path.push(await at(x, 0, z));
  }
  await browser.drag(path);
  await sleep(500);
  const first = parse(await data('buildlaid'));
  const wrong = mismatches(first);
  const longs = Object.values(first).filter((l) => l.tile.startsWith('flagstones_long')).length;
  check('every cell laid with the set, every two side by side agreeing', Object.keys(first).length === 12 && Object.values(first).every((l) => tiles[l.tile]) && wrong.length === 0,
    wrong.length ? wrong.join('; ') : `${Object.keys(first).length} cells, ${longs} long halves`);
  check('  each long slab whole (its halves in pairs)', longs % 2 === 0, `${longs}`);
  await shot('1-laid');

  // 3. laid again another way, still fitting
  await press('uiTileRelay');
  await sleep(400);
  const again = parse(await data('buildlaid'));
  const wrongAgain = mismatches(again);
  check('laid again: another way, every two still agreeing', JSON.stringify(again) !== JSON.stringify(first) && Object.keys(again).length === 12 && wrongAgain.length === 0,
    wrongAgain.join('; ') || 'another way');
  await shot('2-again');
  // 3a. laid again on more seeds: each still fitting, not all the same
  const seen = new Set([JSON.stringify(first), JSON.stringify(again)]);
  let seedsWrong = [];
  for (let k = 0; k < 4; k++) {
    await press('uiTileRelay');
    await sleep(300);
    const more = parse(await data('buildlaid'));
    const w = mismatches(more);
    if (Object.keys(more).length !== 12 || w.length) seedsWrong.push(`seed ${k + 3}: ${Object.keys(more).length} cells; ${w.join('; ')}`);
    seen.add(JSON.stringify(more));
  }
  check('  laid again on four more seeds: every one fitting', seedsWrong.length === 0 && seen.size >= 3, seedsWrong.join(' | ') || `${seen.size} different floors in 6 layings`);

  // 3b. a slab put by hand, a quarter turned: kept as it was put when the rest is laid again
  await press('uiTileBrush_flagstones_slab');
  await press('uiTileTurn');
  check('a tile of the set to put by hand, turned', (await data('tilebrush')) === 'flagstones_slab' && (await data('tileturn')) === '1', `${await data('tilebrush')} ${await data('tileturn')}`);
  await browser.click(...(await at(9.5, 0, 7.5)));
  await sleep(300);
  check('  put where clicked, as turned', parse(await data('buildlaid'))['1,1']?.tile === 'flagstones_slab' && parse(await data('buildlaid'))['1,1']?.turn === 1 && parse(await data('buildlaid'))['1,1']?.hand,
    JSON.stringify(parse(await data('buildlaid'))['1,1']));
  await press('uiTileSet_flagstones');
  await press('uiTileRelay');
  await sleep(400);
  const round = parse(await data('buildlaid'));
  const wrongRound = mismatches(round);
  check('  the rest laid again round it, fitting it; it stays', round['1,1']?.tile === 'flagstones_slab' && round['1,1'].turn === 1 && round['1,1'].hand && wrongRound.length === 0,
    wrongRound.join('; ') || JSON.stringify(round['1,1']));

  // 3c. a long slab's half put by hand mirrored left to right across the house's middle (x 2
  // from its corner, between its second and third cells): its copy at the other end, mirrored;
  // the set laid again round both, fitting each (the halves' other halves beside them)
  await press('uiTileBrush_flagstones_long_a');
  for (let i = 0; i < 3; i++) await press('uiTileTurn');
  await press('uiTileSym_mirror_x');
  check('  mirrored left to right round the floor\'s middle', (await data('tilesym')) === 'mirror_x' && (await data('tilecentre')) === '4,3' && (await data('tileturn')) === '0',
    `${await data('tilesym')} ${await data('tilecentre')} ${await data('tileturn')}`);
  await browser.click(...(await at(8.5, 0, 6.5)));
  await sleep(300);
  let sym = parse(await data('buildlaid'));
  check('  a half put by hand, its copy mirrored at the other end', lies(sym['0,0'], 'flagstones_long_a', 0, false) && lies(sym['3,0'], 'flagstones_long_a', 0, true),
    `${JSON.stringify(sym['0,0'])} ${JSON.stringify(sym['3,0'])}`);
  await press('uiTileSym_none');
  await press('uiTileSet_flagstones');
  await press('uiTileRelay');
  await sleep(400);
  sym = parse(await data('buildlaid'));
  const wrongSym = mismatches(sym);
  check('  the set laid again round them, fitting both (each half against another)', lies(sym['3,0'], 'flagstones_long_a', 0, true) && edge(sym['2,0'], 1) === 'long' && edge(sym['1,0'], 3) === 'long' && wrongSym.length === 0,
    wrongSym.join('; ') || `${JSON.stringify(sym['1,0'])} ${JSON.stringify(sym['2,0'])}`);
  await shot('2b-mirrored');

  // 3c'. a set that can't fit painted on a laid cell: it keeps its tile, the status says why,
  // the cell is marked
  await press('uiTileSet_odd');
  check("the set that can't fit as the brush", (await data('tilebrush')) === '#set:odd', await data('tilebrush'));
  const beforeOdd = await data('buildlaid');
  await browser.click(...(await at(10.5, 0, 8.5)));
  await sleep(400);
  check('  nothing laid, nothing overwritten; the cell marked, the status says why', (await data('buildlaid')) === beforeOdd && (await data('buildunsolved')) === '2,2'
    && (await data('status')).startsWith("The odd can't fit at 2,2"), `marked "${await data('buildunsolved')}", status "${await data('status')}"`);
  await shot('2b-unsolved');

  // 3d. a second floor, opened over its cell 1, 1 with a wooden railing round it
  await press('uiAddFloor');
  await press('uiFloor2');
  await press('uiStructure');
  await press('uiTiles');
  await press('uiTileHole');
  await browser.click(...(await at(9.5, UP, 7.5)));
  await sleep(300);
  check('a second floor, a hole in it with a wooden railing', (await data('buildholes')) === '1' && (await data('buildrailed')) === 'wood', `${await data('buildholes')} holes, railed: ${await data('buildrailed')}`);
  await shot('2c-railed');
  await press('uiFloor1');

  // 4. confirmed, downloaded: each cell's tile and its turn
  await press('uiConfirm');
  check('confirmed', (await data('build')) === '', await data('build'));
  await cmd('view:10,7.5,10,20,50');
  await shot('3-confirmed');

  // 5. out of doors: the Floors tab lays the flagstones on the grass (4 by 3 cells), each pair
  // agreeing again; one cell's taken away
  await cmd('view:4,11.5,13,0,62');
  await browser.click(700, 889);
  await browser.key('2');
  await press('uiGroundFloors');
  check('the Ground tool, its Floors tab', (await data('groundmode')) === 'floors', await data('groundmode'));
  await press('uiFloorSet_flagstones');
  check('  the set as the brush', (await data('floorbrush')) === '#set:flagstones', await data('floorbrush'));
  await cmd('brush:0');
  const ground = [];
  for (const [k, z] of [10.5, 11.5, 12.5].entries()) {
    const xs = k % 2 ? [5.5, 4.5, 3.5, 2.5] : [2.5, 3.5, 4.5, 5.5];
    for (const x of xs) ground.push(await at(x, 0, z));
  }
  await browser.drag(ground);
  await sleep(500);
  const outside = parse(await data('floorlaid'));
  const wrongOut = mismatches(outside);
  check('the grass laid with the set, every two side by side agreeing', Object.keys(outside).length === 12 && wrongOut.length === 0,
    wrongOut.join('; ') || `${Object.keys(outside).length} cells`);
  await shot('4-outside');
  await press('uiFloorBrush_flagstones_slab');
  await press('uiFloorTurn');
  await browser.click(...(await at(4.5, 0, 11.5)));
  await sleep(300);
  await press('uiFloorSet_flagstones');
  await press('uiFloorRelay');
  await sleep(400);
  const outRound = parse(await data('floorlaid'));
  const wrongOutRound = mismatches(outRound);
  check('  a slab put by hand out there too, the rest laid again round it', outRound['4,11']?.tile === 'flagstones_slab' && outRound['4,11'].turn === 1 && outRound['4,11'].hand && wrongOutRound.length === 0,
    wrongOutRound.join('; ') || JSON.stringify(outRound['4,11']));
  await press('uiFloorNone');
  await browser.click(...(await at(2.5, 0, 10.5)));
  await sleep(300);
  const after = parse(await data('floorlaid'));
  check('  one cell taken away', Object.keys(after).length === 11 && !after['2,10'], `${Object.keys(after).length} cells`);

  // 6. a half put by hand with quarter turns round a corner picked on the map (14, 6): four,
  // each a quarter further on; then mirrored both ways round it, mirrored first: four more,
  // mirrored where the symmetry mirrors them; taken away all round from one of them, and back
  // in one step with an undo
  await cmd('view:14,6,14,0,62');
  await browser.click(700, 889);
  // (the set's tiles are listed once the set is picked)
  await press('uiFloorSet_flagstones');
  await press('uiFloorBrush_flagstones_long_a');
  for (let i = 0; i < 3; i++) await press('uiFloorTurn');
  await press('uiFloorSym_turn4');
  check('quarter turns: no centre yet, the next click picks it', (await data('floorsym')) === 'turn4' && (await data('floorcentre')) === '' && (await data('floorturn')) === '0',
    `${await data('floorsym')} "${await data('floorcentre')}" ${await data('floorturn')}`);
  const before = await data('floorlaid');
  await browser.click(...(await at(14.04, 0, 5.97)));
  await sleep(300);
  check('  a corner picked, nothing laid by that click', (await data('floorcentre')) === '28,12' && (await data('floorlaid')) === before, await data('floorcentre'));
  await browser.click(...(await at(13.5, 0, 4.5)));
  await sleep(300);
  let four = parse(await data('floorlaid'));
  check('  one click, four halves round it, each a quarter on', lies(four['13,4'], 'flagstones_long_a', 0, false) && lies(four['15,5'], 'flagstones_long_a', 1, false)
    && lies(four['14,7'], 'flagstones_long_a', 2, false) && lies(four['12,6'], 'flagstones_long_a', 3, false),
    ['13,4', '15,5', '14,7', '12,6'].map((c) => `${c} ${JSON.stringify(four[c])}`).join(' '));
  await press('uiFloorFlip');
  await press('uiFloorSym_mirror_both');
  await browser.click(...(await at(11.5, 0, 3.5)));
  await sleep(300);
  four = parse(await data('floorlaid'));
  check('  mirrored both ways, put mirrored: four more, mirrored where the symmetry mirrors them', (await data('floorflip')) === '1'
    && lies(four['11,3'], 'flagstones_long_a', 0, true) && lies(four['16,3'], 'flagstones_long_a', 0, false)
    && lies(four['11,8'], 'flagstones_long_a', 2, false) && lies(four['16,8'], 'flagstones_long_a', 2, true),
    ['11,3', '16,3', '11,8', '16,8'].map((c) => `${c} ${JSON.stringify(four[c])}`).join(' '));
  await shot('5-symmetry');
  const mirrored = await data('floorlaid');
  await press('uiFloorNone');
  await browser.click(...(await at(16.5, 0, 8.5)));
  await sleep(300);
  const taken = parse(await data('floorlaid'));
  check('  taken away from one: from all four, the quarter turns' + "'" + ' kept', ['11,3', '16,3', '11,8', '16,8'].every((c) => !taken[c]) && ['13,4', '15,5', '14,7', '12,6'].every((c) => taken[c]),
    Object.keys(taken).join(' '));
  await browser.key('z', { ctrl: true });
  await sleep(500);
  check('  undone in one step: all four back', (await data('floorlaid')) === mirrored, (await data('floorlaid')).slice(0, 200));
  const after6 = parse(await data('floorlaid'));

  // 6b. out of doors, the set that can't fit: a click on the grass and one on a laid cell lay
  // nothing, the status says why, both cells marked; undone, the marks go and the ground is
  // as it was
  await press('uiFloorSym_none');
  await press('uiFloorSet_odd');
  const beforeOut = await data('floorlaid');
  await browser.click(...(await at(14.5, 0, 9.5)));
  await sleep(300);
  await browser.click(...(await at(14.5, 0, 7.5)));
  await sleep(300);
  check("the set that can't fit out of doors: nothing laid, the cells marked, the status says why", (await data('floorlaid')) === beforeOut && (await data('floorunsolved')) === '14,7;14,9'
    && (await data('status')).startsWith("The odd can't fit at 14,7"), `marked "${await data('floorunsolved')}", status "${await data('status')}"`);
  await shot('5b-unsolved');
  await browser.key('z', { ctrl: true });
  await sleep(500);
  check('  undone: the marks gone, the ground as it was', (await data('floorunsolved')) === '' && (await data('floorlaid')) === beforeOut, `marked "${await data('floorunsolved')}"`);
  // and the flagstones laid again round the hand-put halves on more seeds, each fitting
  await press('uiFloorSet_flagstones');
  let outWrong = [];
  for (let k = 0; k < 3; k++) {
    await press('uiFloorRelay');
    await sleep(300);
    const cells = parse(await data('floorlaid'));
    const w = mismatches(Object.fromEntries(Object.entries(cells).filter(([c]) => !['13,4', '15,5', '14,7', '12,6', '11,3', '16,3', '11,8', '16,8'].includes(c))));
    if (w.length) outWrong.push(`seed ${k + 1}: ${w.join('; ')}`);
  }
  check('  out of doors laid again on three more seeds: every one fitting', outWrong.length === 0, outWrong.join(' | ') || 'fitting');
  const after6b = parse(await data('floorlaid'));
  await press('uiSave');
  await sleep(1500);
  const record = JSON.parse(readFileSync(join(downloads, 'floor_test.json'), 'utf8'));
  check('downloaded: each cell its tile, its turn, whether mirrored, whether put by hand', same(saved(record.buildings?.[0]?.floors?.[0]?.tiles), sym),
    JSON.stringify(record.buildings?.[0]?.floors?.[0]?.tiles ?? null).slice(0, 300));
  check('  and the ground out of doors', same(saved(record.floors), after6b), JSON.stringify(record.floors ?? null).slice(0, 300));
  const pieces = (record.modules ?? []).filter((p) => p.layer === 'detail');
  const onFloors = (record.buildings ?? []).some((b) => b.floors.some((f) => (f.railings ?? []).length));
  check('  the hole\'s railing laid: its pieces kept as detail records, the map in format 4', record.format === 4 && record.wfc?.detail?.v >= 1 && !onFloors && pieces.length > 0 && pieces.every((p) => p.module.startsWith('wood_railing') && p.at.length === 2),
    `format ${record.format}, wfc ${JSON.stringify(record.wfc ?? null)}, ${pieces.length} pieces: ${pieces.map((p) => `${p.module} ${p.at} ${p.turn ?? 0}`).join('; ')}`);
  await shot('6-saved');

  // 7. the game draws it as kept, laying nothing; and the map as saved before anything was
  // kept laid, without laying it either (the hole bare, the flooring the floor's own)
  map = record;
  raw = JSON.parse(JSON.stringify(record));
  raw.id = 'floor_raw';
  delete raw.format;
  raw.modules = (raw.modules ?? []).filter((p) => p.layer !== 'detail');
  if (!raw.modules.length) delete raw.modules;
  if (raw.wfc) delete raw.wfc.detail;
  if (raw.wfc && !Object.keys(raw.wfc).length) delete raw.wfc;
  for (const b of raw.buildings) {
    for (const f of b.floors) {
      delete f.railings;
      f.tiles = (f.tiles ?? []).filter((t) => t.by_hand);
    }
  }
  for (const id of ['floor_test', 'floor_raw']) {
    await browser.goto(`http://127.0.0.1:${server.address().port}/index.html?saves=downloads`);
    await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
    await cmd(`explore:${id}`);
    await browser.waitFor('document.body.dataset.state === "explore"', { timeout: 60000, what: `the game on ${id}` });
    await sleep(3000);
    check(`the game on ${id}: its building drawn, no floor laid nor railing put together`, (await data('buildings')) === '1' && (await data('solves')) === '0:0',
      `${await data('buildings')} buildings, solves ${await data('solves')}`);
    await shot(`7-game-${id}`);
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
