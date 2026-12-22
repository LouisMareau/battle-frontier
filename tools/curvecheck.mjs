// The curves layer in the built site's map editor, on a made-up map served in the bundle (grass
// two levels up, a hill four up in the east, the sea along the south): paths drawn into a
// network with an end, lines, corners, a tee and a cross, a path joining two named anchors, a
// walled yard, a long fence and a river from the hill's top down to the sea, each a stroke
// command (`stroke:`, one undo step as the Strokes tool's). The map saved and read back here:
// every stroke piece's sockets mate with its neighbours' (its open sides each meet a piece of
// its style opening back), the path has every junction kind, the fence a post at least every
// three cells; the ground no stroke keeps anything of is the map's as it was, and what's kept
// under the strokes is what was there; the river is one flat bed under its water's surface (the
// water rules: a body's surface is its lowest edge cell's, the sea's 0). A path changed: the
// pieces that changed are within its window (8 links of its cells, the widest a re-solve
// grows to), the rest and the other styles byte for byte as they were, and the ground changed
// only on its cells; a fence laid again with another salt: nothing but the fence changed. An
// anchor the path can't reach: the stroke says where the gap is and its cells are marked; set
// back, the report goes. The river deleted: its ground back as it was, nothing kept under it;
// one undo: all of it back. All deleted: the ground the map's own. The same strokes drawn on a
// fresh page: the same pieces, byte for byte. The game on the map as saved: its pieces drawn,
// the solver never run (the `wfcsolves` hook, every run of the shared solver, stays 0).
// Screenshots to screenshots/curve-*.png. Exits 1 when something fails.
//     node tools/curvecheck.mjs
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-curves');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: grass at 2, a hill at 4 (x 20 to 25, z 2 to 9), the sea at -1 on the last two rows
const W = 32;
const H = 24;
const levels = Array.from({ length: H }, (_, z) => Array.from({ length: W }, (_, x) => (z >= 22 ? '!' : x >= 20 && x <= 25 && z >= 2 && z <= 9 ? '4' : '2')).join(''));
const terrain = Array.from({ length: H }, (_, z) => (z >= 22 ? 'o' : 'g').repeat(W));
const base = { id: 'curve_test', name: 'Curve test', width: W, height: H, legend: { g: 'grass', o: 'ocean' }, terrain, levels };
let served = base;
// the bundle's stroke modules and terrains, as this check reads the saved pieces
const modules = {};
const terrains = {};
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/curve_test.json'] = served;
  for (const [file, rec] of Object.entries(bundle.files)) {
    if (file.startsWith('modules/') && rec.layer === 'stroke') modules[rec.id] = rec;
    if (file.startsWith('terrains/')) terrains[rec.id] = rec;
  }
  return Buffer.from(JSON.stringify(bundle));
};
const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9542, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html?saves=downloads`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
// a command, and the frame that takes it (the page drops `cmd` once read)
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await browser.waitFor('document.body.dataset.cmd === undefined', { timeout: 20000, what: `the command ${c}` });
  await sleep(250);
};
const press = async (name) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(300);
};
const shot = async (name) => {
  await sleep(500);
  await browser.screenshot(join(shots, `curve-${name}.png`));
};
const saveMap = async () => {
  rmSync(join(downloads, 'curve_test.json'), { force: true });
  await press('uiSave');
  for (let k = 0; k < 40; k++) {
    try {
      return JSON.parse(readFileSync(join(downloads, 'curve_test.json'), 'utf8'));
    } catch {
      await sleep(250);
    }
  }
  throw new Error('the map was never saved');
};
const open = async () => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:curve_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "curve_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd('view:16,12,30,0,62');
  // (the keys go to the map)
  await browser.click(700, 889);
};

// cells as half-cell points (a cell's middle), and a straight stroke's cells
const P = (x, z) => [2 * x + 1, 2 * z + 1];
const pts = (...cells) => cells.flatMap(([x, z]) => P(x, z)).join(',');
const straight = (cells) => {
  const out = [];
  for (let k = 0; k + 1 < cells.length; k++) {
    const [[ax, az], [bx, bz]] = [cells[k], cells[k + 1]];
    const n = Math.max(Math.abs(bx - ax), Math.abs(bz - az));
    for (let i = 0; i <= n; i++) out.push(`${ax + Math.sign(bx - ax) * i},${az + Math.sign(bz - az) * i}`);
  }
  return [...new Set(out)];
};
// the strokes, in the order drawn (their index in the map's list)
const STROKES = [
  ['path', [[1, 3], [12, 3]]],
  ['path', [[6, 3], [6, 12]]],
  ['path', [[2, 8], [12, 8]]],
  ['path', [[12, 3], [12, 8]]],
  ['path', [[2, 16], [10, 16]]],
  ['wall', [[14, 11], [18, 11], [18, 15], [14, 15], [14, 11]]],
  ['fence', [[1, 19], [18, 19]]],
  ['river', [[23, 3], [23, 21]]],
];
const RIVER = 7;
const FENCE = 6;
const drawAll = async () => {
  for (const [style, cells] of STROKES) await cmd(`stroke:draw,${style},1,${pts(...cells)}`);
  await cmd('stroke:anchors,4,cell:2,16|cell:10,16');
};

// a saved map's cells: terrain ids, levels, voids by cell (rows: 0-9, a-z, then A-Z for 36 to
// 61; below 0 NEGATIVE's characters; '~' the Abyss)
const NEGATIVE = '!#$%&()*+,-/:;<=>?@[';
const LEVELS = '0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ';
const level = (c) => (c === '~' ? -128 : NEGATIVE.includes(c) ? -(NEGATIVE.indexOf(c) + 1) : LEVELS.indexOf(c));
const ground = (m) => {
  const cells = {};
  for (let z = 0; z < m.height; z++) {
    for (let x = 0; x < m.width; x++) cells[`${x},${z}`] = { terrain: m.legend[m.terrain[z][x]], level: level(m.levels[z][x]), voids: [] };
  }
  for (const v of m.voids ?? []) cells[`${v.at[0]},${v.at[1]}`].voids.push([v.from, v.to]);
  return cells;
};
const BASE = ground(base);
const groundDiff = (a, b, skip = new Set()) => Object.keys(a).filter((c) => !skip.has(c) && JSON.stringify(a[c]) !== JSON.stringify(b[c]));

// each cell's water surface, as `WorldMap::water_surfaces`: a 4-connected body of water cells
// has its lowest edge cell's level (one beside a cell on the map that isn't water), at least
// the sea's 0; any other cell under 0 has the sea's
const surfaces = (m) => {
  const g = ground(m);
  const wet = (c) => g[c] && g[c].level !== -128 && terrains[g[c].terrain]?.walk === 'water';
  const out = {};
  for (const c of Object.keys(g)) out[c] = !wet(c) && g[c].level < 0 ? 0 : null;
  const seen = new Set();
  for (const start of Object.keys(g)) {
    if (!wet(start) || seen.has(start)) continue;
    const body = [start];
    seen.add(start);
    let edge = null;
    let high = -999;
    for (let k = 0; k < body.length; k++) {
      const [x, z] = body[k].split(',').map(Number);
      high = Math.max(high, g[body[k]].level);
      for (const [dx, dz] of SIDES) {
        const n = `${x + dx},${z + dz}`;
        if (!g[n]) continue;
        if (!wet(n)) edge = edge === null ? g[body[k]].level : Math.min(edge, g[body[k]].level);
        else if (!seen.has(n)) {
          seen.add(n);
          body.push(n);
        }
      }
    }
    for (const c of body) out[c] = Math.max(edge ?? high, 0);
  }
  return out;
};

// the stroke pieces of a saved map by cell, each with its sockets (north, east, south, west)
// as laid: mirrored first if `flip` (east and west swap, each tag mirrored), then turned
const SIDES = [[0, -1], [1, 0], [0, 1], [-1, 0]];
const FACES = ['north', 'east', 'south', 'west'];
const tag = (t) => {
  const m = /^([^+\-@]+)([+-])?(?:@(\d))?$/.exec(t);
  return { name: m[1], sign: m[2] ?? null, rot: m[3] === undefined ? null : Number(m[3]) };
};
const mirrored = (t) => ({ name: t.name, sign: t.sign === '+' ? '-' : t.sign === '-' ? '+' : null, rot: t.rot === null ? null : (4 - t.rot) % 4 });
const mates = (a, b) => a.name === b.name && a.rot === b.rot && ((a.sign === null && b.sign === null) || (a.sign !== null && b.sign !== null && a.sign !== b.sign));
const pieces = (m) => {
  const out = {};
  for (const p of (m.modules ?? []).filter((p) => p.layer === 'stroke')) {
    const mod = modules[p.module];
    let f = FACES.map((s) => (mod?.sockets?.[s] ? tag(mod.sockets[s]) : null));
    if (p.flip) f = [f[0], f[3], f[2], f[1]].map((t) => t && mirrored(t));
    for (let k = 0; k < (p.turn ?? 0) % 4; k++) f = [f[3], f[0], f[1], f[2]];
    out[`${p.at[0]},${p.at[1]}`] = { record: JSON.stringify(p), module: p.module, style: mod?.style, post: !!mod?.post, faces: f };
  }
  return out;
};
// what doesn't fit: a piece of no stroke module, an open side meeting no piece of its style
// opening back with a mating socket, a closed side facing a piece of its style open to it
const misfits = (ps) => {
  const out = [];
  for (const [c, p] of Object.entries(ps)) {
    if (!p.style) {
      out.push(`${c}: ${p.module} is no stroke module`);
      continue;
    }
    const [x, z] = c.split(',').map(Number);
    SIDES.forEach(([dx, dz], s) => {
      const n = ps[`${x + dx},${z + dz}`];
      const back = n && n.style === p.style ? n.faces[(s + 2) % 4] : null;
      if (p.faces[s] && !(back && mates(p.faces[s], back))) out.push(`${c} ${p.module} open ${FACES[s]}, ${n ? `${n.module} there` : 'nothing there'}`);
      if (!p.faces[s] && back) out.push(`${c} ${p.module} closed ${FACES[s]}, ${n.module} open to it`);
    });
  }
  return out;
};
// the cells of a saved map's strokes (all straight between their points here) with no piece of
// their style: a stroke laid nothing there (a river lays none)
const bare = (m, ps) => {
  const out = [];
  for (const s of m.strokes ?? []) {
    if (s.style === 'river') continue;
    const cells = straight(s.points.map(([x, z]) => [Math.floor(x / 2), Math.floor(z / 2)]));
    out.push(...cells.filter((c) => ps[c]?.style !== s.style).map((c) => `${s.style} ${c}`));
  }
  return out;
};
// the links of a style's pieces (both pieces open to each other), as neighbours by cell
const links = (ps, style, into = {}) => {
  for (const [c, p] of Object.entries(ps)) {
    if (p.style !== style) continue;
    const [x, z] = c.split(',').map(Number);
    SIDES.forEach(([dx, dz], s) => {
      const n = `${x + dx},${z + dz}`;
      if (p.faces[s] && ps[n]?.style === style && ps[n].faces[(s + 2) % 4]) (into[c] ??= new Set()).add(n);
    });
  }
  return into;
};
// how many links from `from` to each cell reached, within `r`
const hops = (graph, from, r) => {
  const d = Object.fromEntries(from.map((c) => [c, 0]));
  const queue = [...from];
  while (queue.length) {
    const c = queue.shift();
    if (d[c] >= r) continue;
    for (const n of graph[c] ?? []) {
      if (d[n] === undefined) {
        d[n] = d[c] + 1;
        queue.push(n);
      }
    }
  }
  return d;
};
const changed = (a, b) => [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((c) => a[c]?.record !== b[c]?.record);
const kind = (p) => p.module.replace(/^[a-z]+_/, '');

let first = null;
try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  await open();
  check('the bundle\'s stroke kit and terrains', Object.keys(modules).length >= 19 && terrains.ocean?.walk === 'water' && terrains.water?.walk === 'water', `${Object.keys(modules).length} stroke modules`);
  const solvedBefore = Number(await data('wfcsolves'));

  // 1. everything drawn, then saved and read back
  await drawAll();
  check('eight strokes drawn', (await data('strokes')).split('/').filter(Boolean).length === STROKES.length, `${await data('strokes')} / ${await data('status')}`);
  check('  no stroke reported', (await data('strokereport')) === '', await data('strokereport'));
  check('  the editor ran the solver for them (the count the game is checked by is live)', Number(await data('wfcsolves')) > solvedBefore, `${solvedBefore} then ${await data('wfcsolves')}`);
  await shot('1-drawn');
  const s1 = await saveMap();
  first = s1;
  const p1 = pieces(s1);
  check('saved: format 5, the strokes and their pieces', s1.format === 5 && s1.strokes?.length === STROKES.length && Object.keys(p1).length === 44 + 16 + 18, `format ${s1.format}, ${s1.strokes?.length} strokes, ${Object.keys(p1).length} pieces`);
  // (the content check refuses a layer laid with no header: its seed and the solver's version)
  check('  the stroke layer\'s header, its seed and the solver\'s version', Number.isInteger(s1.wfc?.stroke?.seed) && s1.wfc.stroke.v >= 1, JSON.stringify(s1.wfc ?? null));
  check('  every piece\'s sockets mate along its chain', misfits(p1).length === 0, misfits(p1).slice(0, 6).join('; '));
  check('  every cell a stroke goes through has its piece', bare(s1, p1).length === 0, bare(s1, p1).slice(0, 8).join('; '));
  const pathKinds = new Set(Object.values(p1).filter((p) => p.style === 'path').map(kind));
  check('  the path has every junction kind', ['end', 'line', 'corner', 'tee', 'cross'].every((k) => pathKinds.has(k)), [...pathKinds].join(' '));
  check('  the wall\'s yard: its corners and its lines', Object.values(p1).filter((p) => p.style === 'wall' && kind(p) === 'corner').length === 4, Object.values(p1).filter((p) => p.style === 'wall').map(kind).join(' '));
  const fence = straight(STROKES[FENCE][1]).map((c) => p1[c]);
  let run = 0;
  let longest = 0;
  for (const p of fence) {
    run = p?.post ? 0 : run + 1;
    longest = Math.max(longest, run);
  }
  check('  the fence: a piece in each of its cells, never more than 3 without a post', fence.every(Boolean) && longest <= 3, fence.map((p) => (p ? (p.post ? 'P' : '-') : '?')).join(''));
  const g1 = ground(s1);
  const kept = Object.fromEntries((s1.under ?? []).map((u) => [`${u.at[0]},${u.at[1]}`, { terrain: u.terrain, level: u.level, voids: u.voids ?? [] }]));
  check('  the ground no stroke keeps anything of is as it was', groundDiff(BASE, g1, new Set(Object.keys(kept))).length === 0, groundDiff(BASE, g1, new Set(Object.keys(kept))).slice(0, 8).join(' '));
  const wrongUnder = Object.keys(kept).filter((c) => JSON.stringify(kept[c]) !== JSON.stringify(BASE[c]));
  check('  what\'s kept under the strokes is what was there', Object.keys(kept).length > 0 && wrongUnder.length === 0, `${Object.keys(kept).length} kept, wrong: ${wrongUnder.slice(0, 6).join(' ')}`);
  const paths = Object.keys(kept).filter((c) => g1[c].terrain === 'dirt');
  check('  the paths\' cells dirt, at their level', paths.length === straight([[1, 3], [12, 3]]).length + 9 + 10 + 4 + 9 && paths.every((c) => g1[c].level === BASE[c].level), `${paths.length} cells`);
  const river = straight(STROKES[RIVER][1]);
  const sf = surfaces(s1);
  const beds = [...new Set(river.map((c) => g1[c].level))];
  check('  the river: one flat bed, all of it water', beds.length === 1 && river.every((c) => g1[c].terrain === 'water'), `beds ${beds.join(' ')}`);
  const dry = river.filter((c) => !(sf[c] !== null && g1[c].level <= sf[c]));
  check('  every cell of it under its water\'s surface, the sea\'s', dry.length === 0 && river.every((c) => sf[c] === 0), `dry: ${dry.join(' ')}; surfaces ${[...new Set(river.map((c) => sf[c]))].join(' ')}`);
  check('  dug down to it through the hill', g1['23,5'].level === 0 && BASE['23,5'].level === 4, `${g1['23,5'].level}`);

  // 2. a path changed (the short one south from the corner, two cells longer): only its window
  await cmd(`stroke:change,3,1,${pts([12, 3], [12, 10])}`);
  const s2 = await saveMap();
  const p2 = pieces(s2);
  check('a path changed: every piece still fits', misfits(p2).length === 0, misfits(p2).slice(0, 6).join('; '));
  check('  every cell of it has its piece', bare(s2, p2).length === 0, `${bare(s2, p2).slice(0, 8).join('; ')} / ${await data('strokereport')}`);
  const edit = [...straight([[12, 3], [12, 8]]), ...straight([[12, 3], [12, 10]])];
  const reach = hops(links(p2, 'path', links(p1, 'path')), [...new Set(edit)], 8);
  const moved = changed(p1, p2);
  const outside = moved.filter((c) => reach[c] === undefined);
  check('  the pieces that changed are within 8 links of its cells', moved.length > 0 && outside.length === 0, `${moved.length} changed; outside: ${outside.join(' ')}`);
  const far = Object.keys(p1).filter((c) => p1[c].style === 'path' && reach[c] === undefined);
  check('  the path pieces further off, and the other styles\', byte for byte', far.length > 0 && far.every((c) => p1[c].record === p2[c]?.record) && Object.keys(p1).filter((c) => p1[c].style !== 'path').every((c) => p1[c].record === p2[c]?.record), `${far.length} path pieces further off: ${far.join(' ')}`);
  const g2 = ground(s2);
  check('  the ground changed only on its new cells', JSON.stringify(groundDiff(g1, g2)) === JSON.stringify(['12,9', '12,10']), groundDiff(g1, g2).join(' '));
  await shot('2-changed');

  // 3. the fence laid again with another salt: nothing but the fence
  await cmd(`stroke:salt,${FENCE},5`);
  const s3 = await saveMap();
  const p3 = pieces(s3);
  const fenceMoved = changed(p2, p3);
  check('the fence re-rolled: its pieces fit, only fence pieces changed, the ground as it was', misfits(p3).length === 0 && bare(s3, p3).length === 0 && fenceMoved.every((c) => p3[c]?.style === 'fence') && groundDiff(g2, ground(s3)).length === 0 && JSON.stringify(s3.under) === JSON.stringify(s2.under),
    `${fenceMoved.length} changed: ${fenceMoved.map((c) => `${c} ${p3[c]?.module}`).join(' ')}`);

  // 4. an anchor the path can't reach: the gap said and its cells marked; set back, it goes
  await cmd(`stroke:draw,path,1,${pts([12, 16], [14, 16])}`);
  await cmd('stroke:anchors,4,cell:2,16|cell:14,16');
  const report = await data('strokereport');
  const marked = (await data('strokeunsolved')).split(';').filter(Boolean);
  check('an anchor across a gap: the stroke says where', report.includes("can't join") && report.includes('cell:14,16'), report);
  check('  the gap\'s two cells marked', JSON.stringify(marked.sort()) === JSON.stringify(['10,16', '12,16']), marked.join(' '));
  await shot('4-gap');
  await cmd('stroke:anchors,4,cell:2,16|cell:10,16');
  check('  set back: no report, no cell marked', (await data('strokereport')) === '' && (await data('strokeunsolved')) === '', `${await data('strokereport')} ${await data('strokeunsolved')}`);
  await cmd(`stroke:delete,${STROKES.length}`);
  const s4 = await saveMap();
  check('  the new path deleted: the map as before it', JSON.stringify(s4.modules) === JSON.stringify(s3.modules) && JSON.stringify(s4.under) === JSON.stringify(s3.under) && groundDiff(ground(s3), ground(s4)).length === 0,
    changed(pieces(s3), pieces(s4)).join(' '));

  // 5. the river deleted: its ground given back; one undo brings all of it again
  await cmd(`stroke:delete,${RIVER}`);
  const s5 = await saveMap();
  const g5 = ground(s5);
  const notBack = river.filter((c) => JSON.stringify(g5[c]) !== JSON.stringify(BASE[c]));
  check('the river deleted: its cells\' ground as it was, the hill whole', notBack.length === 0 && g5['23,5'].level === 4, notBack.slice(0, 6).join(' '));
  check('  nothing kept under it any more', !(s5.under ?? []).some((u) => u.at[0] === 23), `${(s5.under ?? []).filter((u) => u.at[0] === 23).length} kept`);
  await browser.key('z', { ctrl: true });
  await sleep(800);
  const s6 = await saveMap();
  check('  one undo: the river, its ground, its water and what was under it, all back', JSON.stringify(s6.strokes) === JSON.stringify(s4.strokes) && JSON.stringify(s6.under) === JSON.stringify(s4.under) && groundDiff(ground(s4), ground(s6)).length === 0 && JSON.stringify(s6.modules) === JSON.stringify(s4.modules),
    `${s6.strokes?.length} strokes; ground off at ${groundDiff(ground(s4), ground(s6)).slice(0, 6).join(' ')}`);

  // 6. all deleted: the ground the map's own
  for (let i = STROKES.length - 1; i >= 0; i--) await cmd(`stroke:delete,${i}`);
  const s7 = await saveMap();
  check('every stroke deleted: the ground the map\'s own, nothing kept, no piece', groundDiff(BASE, ground(s7)).length === 0 && !(s7.under?.length) && !(s7.strokes?.length) && Object.keys(pieces(s7)).length === 0,
    `ground off at ${groundDiff(BASE, ground(s7)).slice(0, 8).join(' ')}; ${s7.under?.length ?? 0} kept, ${s7.strokes?.length ?? 0} strokes`);
  check('  and no stroke header left (nothing laid on the layer)', !s7.wfc?.stroke, JSON.stringify(s7.wfc ?? null));
  await shot('6-cleared');

  // 7. the same strokes drawn on a fresh page: the same pieces, byte for byte
  await open();
  await drawAll();
  const again = await saveMap();
  check('the same strokes drawn again on a fresh page: the same pieces and ground', JSON.stringify(again.modules) === JSON.stringify(s1.modules) && JSON.stringify(again.under) === JSON.stringify(s1.under) && groundDiff(ground(s1), ground(again)).length === 0,
    changed(p1, pieces(again)).slice(0, 8).join(' '));

  // 8. the game on the map as saved: its pieces drawn, the solver never run
  served = s1;
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('explore:curve_test');
  await browser.waitFor('document.body.dataset.state === "explore"', { timeout: 60000, what: 'the game on the test map' });
  await sleep(3000);
  check('the game on the saved map: its stroke pieces drawn', Number(await data('moduleverts')) > 0, `${await data('moduleverts')} vertices`);
  check('  the solver never run (nor a floor laid, nor a railing)', (await data('wfcsolves')) === '0' && (await data('solves')) === '0:0', `wfcsolves ${await data('wfcsolves')}, solves ${await data('solves')}`);
  await shot('8-game');
  if (browser.errors.length) {
    failed++;
    console.log('PAGE ERRORS:\n' + browser.errors.join('\n'));
  }
} catch (e) {
  console.log('FAIL', e.message);
  failed++;
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
