// Particle systems placed on a map, at a point or over an area, in the built site: a made-up
// grass map (its cells from x 20 on a level up: a step under the area) with two entries of its
// own, a made-up point system (still motes in a small sphere) and a made-up area system (still
// motes over its rect, half a cell up), each distribution (random, grid, jittered, edge) tried
// in turn, the first as the map's file has it, the others put in its place by the Effects
// tool's page commands. In the map editor at night, seen from straight above, against the same
// map without them: the `vfxplaced` hook counts both, the point one's motes light pixels at its
// cell and none a cell and a half out, the area's light pixels over the rect's footprint, on
// both sides of the step, and none in a band outside it. Then the tool through its page
// commands, on the raised part east of them: a point system placed (the hook rises, the entry
// picked: `data-vfxsel`), moved (its motes at the new cell, none at the old), an area system
// placed small and resized (its motes over the bigger rect), deleted (the hook falls, nothing
// picked), Undo (Ctrl+Z) bringing it back playing and Redo (Ctrl+Y) taking it off again, Undo
// past its placement letting the pick go; Save keeps the map in the browser with its entries and
// nothing else of it changed, and the page loaded again plays them all. New in the Visual effects
// panel makes a looping system, two seconds long, at a point. No error in the page. With --webgl,
// the page without WebGPU. Screenshots to screenshots/vfxp-*.png (vfxp-webgl-*.png). Exits 1 when
// something fails.
//     node tools/vfxplacecheck.mjs [--webgl]
// ANGLE=vulkan runs --webgl on ANGLE's Vulkan, where its D3D11 can hang a headless page.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
mkdirSync(shots, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const webgl = process.argv.includes('--webgl');
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};
console.log(`vfxplacecheck ${webgl ? '--webgl ' : ''}started ${new Date().toISOString()}`);

// the map: 40 x 30 cells of grass, the cells from x STEP on a level (one cell) up
const [W, H] = [40, 30];
const STEP = 20;
const LEVEL_HEIGHT = 1.0;
const MAP = 'vfxplace_check';
const PLAIN = 'vfxplace_plain';
const ground = (id, name) => ({ id, name, width: W, height: H, legend: { g: 'grass' }, terrain: Array(H).fill('g'.repeat(W)), levels: Array(H).fill('0'.repeat(STEP) + '1'.repeat(W - STEP)) });
// the ground's height at a point of the map
const gy = (x) => (x >= STEP ? LEVEL_HEIGHT : 0);
// the systems: still motes living about two seconds, `rate` a second, additive sprites a
// quarter of a cell wide with no glow boost and no light: few and plain, so the bloom round
// them stays within a cell (stacked bright ones flood a halo two cells wide)
const motes = (position, rate) => ({
  id: 'motes',
  max_particles: 256,
  update: [{ module: 'spawn_rate', per_second: rate }],
  particle_spawn: [
    { module: 'initial_position', ...position },
    { module: 'initial_lifetime', seconds: { range: [1.5, 2.5] } },
    { module: 'initial_size', size: 0.25 },
    { module: 'initial_color', color: '#ffd060' },
  ],
  renderers: [{ type: 'sprite', texture: '#glow', blend: 'additive' }],
});
// the point system: a dozen motes in a small sphere 0.8 up
const POINT = 'vfxplace_point';
const MOTE_UP = 0.8;
const point = { id: POINT, name: 'Placement check: a point', loop: true, duration: 0, bounds: { centre: [0, 1, 0], extent: [1, 1.5, 1] }, scalability: { max_distance: 60 }, emitters: [motes({ shape: 'sphere', radius: 0.25, offset: [0, MOTE_UP, 0] }, 6)] };
// the area systems, one a distribution, 8 by 6 cells of their own, about fifty motes half a
// cell up
const DISTRIBUTIONS = ['random', 'grid', 'jittered', 'edge'];
const areaId = (d) => `vfxplace_${d}`;
const SIZE = [8, 6];
const AREA_UP = 0.5;
const BOUNDS = { centre: [0, 1, 0], extent: [1, 2, 1] };
const area = (d) => ({ id: areaId(d), name: `Placement check: ${d}`, loop: true, duration: 0, placement: 'area', area: { distribute: d, spacing: 1, jitter: 0.5, size: SIZE }, bounds: BOUNDS, scalability: { max_distance: 60 }, emitters: [motes({ offset: [0, AREA_UP, 0] }, 24)] });
// the map's entries: the point system on the flat part, the area one over the step (its
// anchor on the flat side, the system's own size)
const POINT_AT = [9.5, 9.5];
const AREA_AT = [19.5, 15.5];
const map = { ...ground(MAP, 'Placement check'), vfx: [{ system: POINT, at: POINT_AT }, { system: areaId('random'), at: AREA_AT }] };
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files[`maps/${MAP}.json`] = map;
  bundle.files[`maps/${PLAIN}.json`] = ground(PLAIN, 'Placement check without its systems');
  bundle.files[`vfx/${POINT}.json`] = point;
  for (const d of DISTRIBUTIONS) bundle.files[`vfx/${areaId(d)}.json`] = area(d);
  // the colours as they are: no cloud shadows drifting over, no colour steps; the light as the
  // defaults have it
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  delete world.light;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const angle = process.env.ANGLE ?? 'd3d11';
const browser = await Browser.launch({ width: 1400, height: 900, port: 9555, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${angle}`, '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(300);
};
const press = async (name, wait = 400) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(wait);
};
// a hook's value once it says what's expected (or after `ms`)
const until = async (key, ok, ms = 8000) => {
  const end = Date.now() + ms;
  let v = await data(key);
  while (!ok(v) && Date.now() < end) {
    await sleep(200);
    v = await data(key);
  }
  return v;
};
const tag = (name) => `vfxp-${webgl ? 'webgl-' : ''}${name}`;
const shot = (name) => browser.pixels(join(shots, `${tag(name)}.png`));
// the canvas given the keys (a click on the status bar, which no tool minds)
const focus = () => browser.click(700, 889);
// where a point of the world lands on the screen
const at = async ([x, y, z]) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
// the 3D view on the screen ([left, top, right, bottom]), read from the editor
let VIEW = [270, 70, 1150, 850];
const readView = async () => {
  const v = (await data('viewrect')).split(',').map(Number);
  if (v.length === 4 && v.every((n) => Number.isFinite(n))) VIEW = v;
};
// how many pixels of `box` ([left, top, right, bottom], within the view) are much brighter in
// `b` than in `a` (summed rgb up by `by`)
const brighter = (a, b, box, by = 60) => {
  let n = 0;
  for (let y = Math.max(box[1], VIEW[1]); y < Math.min(box[3], VIEW[3]); y++) {
    for (let x = Math.max(box[0], VIEW[0]); x < Math.min(box[2], VIEW[2]); x++) {
      const i = (y * a.width + x) * 4;
      if (b.rgba[i] + b.rgba[i + 1] + b.rgba[i + 2] - (a.rgba[i] + a.rgba[i + 1] + a.rgba[i + 2]) > by) n++;
    }
  }
  return n;
};
// the pixels lit in `outer` but not in `inner` (`inner` within `outer`)
const ring = (a, b, inner, outer) => brighter(a, b, outer) - brighter(a, b, inner);
const bbox = (pts) => [Math.floor(Math.min(...pts.map((p) => p[0]))), Math.floor(Math.min(...pts.map((p) => p[1]))), Math.ceil(Math.max(...pts.map((p) => p[0]))), Math.ceil(Math.max(...pts.map((p) => p[1])))];
const show = (box) => box.join(',');
// the screen box of a flat rect `w` by `d` cells round `centre`, `up` over the ground under
// each corner (the motes' height), grown `m` cells each way
const footprint = async (centre, [w, d], up, m = 0) => {
  const pts = [];
  for (const [sx, sz] of [[-1, -1], [1, -1], [-1, 1], [1, 1]]) {
    const x = centre[0] + sx * (w / 2 + m);
    const z = centre[1] + sz * (d / 2 + m);
    pts.push(await at([x, gy(x) + up, z]));
  }
  return bbox(pts);
};
// the screen box of a point system's cell: `r` cells round `at`, at the motes' height
const cell = (at, r = 0.75) => footprint(at, [0, 0], MOTE_UP, r);
// the motes of a point system at `at` (lit pixels in its cell) and none a cell and a half out
// (a band from 1.5 to 3.5 cells round it)
const pointBoxes = async (at) => ({ inner: await cell(at), near: await cell(at, 1.5), far: await cell(at, 3.5) });
// the editor open on `id`, at `hours`, settled: still (no roaming creatures, no grid lines)
const openMap = async (id, hours) => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  // (what this browser kept of the editor's saves read before the editor opens)
  await until('keeping', (v) => v !== 'loading', 20000);
  await cmd(`map:${id}`);
  await browser.waitFor(`document.body.dataset.state === "maps" && document.body.dataset.map === ${JSON.stringify(id)} && document.body.dataset.loading === "0"`, { timeout: 90000, what: `the map ${id}` });
  await browser.waitFor('(document.body.dataset.layout ?? "") !== ""', { what: 'the panels laid out' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd(`period:${hours}`);
  if ((await data('roaming')) !== '0' && (await data('roaming')) !== '') await press('uiCreatures');
  await focus();
  await browser.key('g');
  await sleep(500);
  await readView();
};
// the camera straight above the area (30 cells up: the rect and three cells round it in the
// view) and above the point (16 cells up)
const AREA_VIEW = `view:${AREA_AT[0]},${AREA_AT[1]},30,0,89`;
const POINT_VIEW = `view:${POINT_AT[0]},${POINT_AT[1]},16,0,89`;
// the view set and settled: a screenshot and the hooks
const look = async (name, view, settle = 3000) => {
  await cmd(view);
  await sleep(settle);
  const img = await shot(name);
  const out = { img, alive: Number(await data('vfxalive')), systems: Number(await data('vfx')), placed: await data('vfxplaced'), sel: await data('vfxsel'), fps: Number(await data('fps')) };
  console.log(`  ${name}: ${out.alive} alive in ${out.systems} systems, ${out.placed || 0} placed, picked "${out.sel}", ${out.fps} fps`);
  return out;
};
// the area's boxes on the screen, from the area view: the rect's footprint at the motes'
// height, the band round it (from 1.25 to 3.25 cells out), and the step's line across it
const areaBoxes = async (centre, size) => {
  const inner = await footprint(centre, size, AREA_UP);
  const near = await footprint(centre, size, AREA_UP, 1.25);
  const far = await footprint(centre, size, AREA_UP, 3.25);
  const low = await at([STEP, AREA_UP, centre[1]]);
  const high = await at([STEP, gy(STEP) + AREA_UP, centre[1]]);
  const step = Math.round((low[0] + high[0]) / 2);
  return { inner, near, far, left: [inner[0], inner[1], step, inner[3]], right: [step, inner[1], inner[2], inner[3]] };
};
// the tool left for Select (the digit 1), so its gizmos (rings, outlines, handles) aren't in
// the frame read
const noGizmos = async () => {
  await focus();
  await browser.key('1');
  await sleep(300);
  return data('tool');
};

try {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl !== /webgpu/i.test(await data('backend')), await data('backend'));
  await cmd('particles:normal;indirect:on;pixelation:off');

  // 1. the control: the map without its systems, at night, from above the area and the point
  await openMap(PLAIN, '23:30');
  check("the editor's time at 23:30", (await data('hours')) === '23:30', await data('hours'));
  const plainArea = await look('control-area', AREA_VIEW);
  check('the copy without systems plays none', plainArea.systems === 0 && plainArea.alive === 0 && (plainArea.placed === '0' || plainArea.placed === ''), `${plainArea.systems} systems, ${plainArea.alive} alive, ${plainArea.placed || 0} placed`);
  const areaBox = await areaBoxes(AREA_AT, SIZE);
  console.log(`  the area's footprint ${show(areaBox.inner)}, its band ${show(areaBox.near)} to ${show(areaBox.far)}, the step at x ${areaBox.left[2]}; the view ${show(VIEW)}`);
  const plainPoint = await look('control-point', POINT_VIEW);
  const pointBox = await pointBoxes(POINT_AT);
  console.log(`  the point's cell ${show(pointBox.inner)}, its band ${show(pointBox.near)} to ${show(pointBox.far)}`);

  // 2. the map as its file has it: its point and area systems play (vfxplaced 2)
  await openMap(MAP, '23:30');
  const placed = await until('vfxplaced', (v) => Number(v) >= 2);
  check('the map places its two systems (the point and the area)', placed === '2' && Number(await data('vfx')) === 2, `${placed} placed, ${await data('vfx')} systems`);
  // the point one at its cell: lit against the copy without it, nothing a cell and a half out
  const pt = await look('point', POINT_VIEW);
  const ptIn = brighter(plainPoint.img, pt.img, pointBox.inner);
  const ptOut = ring(plainPoint.img, pt.img, pointBox.near, pointBox.far);
  check('the point system lights its cell (against the copy without it)', ptIn > 40, `${ptIn} pixels lit in ${show(pointBox.inner)}`);
  check('  and nothing a cell and a half out', ptOut === 0, `${ptOut} pixels lit in the band`);
  // the area, each distribution in turn: the first as the file has it, the others put in its
  // place by the page commands (the entry deleted: the hook falls to 1; the next placed: it
  // rises to 2, the new entry picked), the tool left so its gizmos aren't read
  const margin = BOUNDS.centre[1] + BOUNDS.extent[1] - (gy(STEP) + AREA_UP + 0.15);
  console.log(`  the bounds' top ${BOUNDS.centre[1] + BOUNDS.extent[1]} over the anchor, the motes over the step up to ${(gy(STEP) + AREA_UP + 0.15).toFixed(2)}: a margin of ${margin.toFixed(2)} cells`);
  const counts = {};
  for (const d of DISTRIBUTIONS) {
    if (d !== 'random') {
      await cmd('vfxdel:1');
      const fell = await until('vfxplaced', (v) => v === '1');
      await cmd(`vfxplace:${areaId(d)}@${AREA_AT[0]},${AREA_AT[1]}~${SIZE[0]},${SIZE[1]}`);
      const rose = await until('vfxplaced', (v) => v === '2');
      check(`${d} put in the area's place by the page commands (the hook fell to ${fell} and rose to ${rose}, the new entry picked)`, fell === '1' && rose === '2' && (await data('vfxsel')) === '1', `picked "${await data('vfxsel')}"`);
      const tool = await noGizmos();
      check('  the tool left for Select (its gizmos out of the frame)', tool === 'select', tool);
    }
    const a = await look(`area-${d}`, AREA_VIEW);
    const inside = brighter(plainArea.img, a.img, areaBox.inner);
    const outside = ring(plainArea.img, a.img, areaBox.near, areaBox.far);
    const left = brighter(plainArea.img, a.img, areaBox.left);
    const right = brighter(plainArea.img, a.img, areaBox.right);
    counts[d] = { inside, outside, left, right, alive: a.alive };
    // (about thirty motes, each lighting some sixty pixels; the edge's fewest, one a point of
    // the perimeter: 470 on WebGPU, the random ones' 3000)
    check(`${d}: the area's motes light the rect's footprint (against the copy without them)`, inside > 150, `${inside} pixels lit in ${show(areaBox.inner)}, ${a.alive} alive`);
    check('  and none in the band outside it', outside === 0, `${outside} pixels lit from 1.25 to 3.25 cells out`);
    check('  on both sides of the step (the flat half and the one a level up)', left > 40 && right > 40, `${left} pixels on the flat side, ${right} on the raised one`);
  }
  console.log(`  counts: ${JSON.stringify(counts)}`);
  check('the frame keeps up', Number(await data('fps')) >= 20, `${await data('fps')} fps`);

  // 3. the tool through its page commands, on the raised part east of the area (nothing else
  // in the frame there, the camera 20 cells up): a point system placed and moved, an area
  // system placed small and resized, deleted, undone and redone; the pick (`data-vfxsel`)
  // following
  const TOOL_VIEW = 'view:30,8,20,0,89';
  const NEW_POINT = [26.5, 5.5];
  const MOVED_TO = [33.5, 5.5];
  const NEW_AREA = [30, 10];
  const SMALL = [2, 1];
  const BIG = [6, 3];
  await cmd(TOOL_VIEW);
  await sleep(1000);
  const before = await shot('tool-before');
  const newCell = await cell(NEW_POINT);
  const movedCell = await cell(MOVED_TO);
  // (the small rect's box a cell wider each way, for its motes' bloom)
  const small = await footprint(NEW_AREA, SMALL, AREA_UP, 1);
  const big = await footprint(NEW_AREA, BIG, AREA_UP);
  await cmd(`vfxplace:${POINT}@${NEW_POINT[0]},${NEW_POINT[1]}`);
  const three = await until('vfxplaced', (v) => v === '3');
  check('vfxplace puts a point system down: the hook rises to 3, the new entry picked', three === '3' && (await data('vfxsel')) === '2', `${three} placed, picked "${await data('vfxsel')}"`);
  await noGizmos();
  await sleep(2500);
  const placedShot = await shot('tool-placed');
  const atNew = brighter(before, placedShot, newCell);
  check('  its motes at its cell', atNew > 40, `${atNew} pixels lit in ${show(newCell)}`);
  await cmd(`vfxmove:2@${MOVED_TO[0]},${MOVED_TO[1]}`);
  await noGizmos();
  await sleep(2500);
  const movedShot = await shot('tool-moved');
  const atMoved = brighter(before, movedShot, movedCell);
  const atOld = brighter(before, movedShot, newCell);
  check('vfxmove carries it to the new cell (its motes there, none at the old one)', atMoved > 40 && atOld === 0 && (await data('vfxplaced')) === '3', `${atMoved} pixels lit at the new cell, ${atOld} at the old; ${await data('vfxplaced')} placed`);
  await cmd(`vfxplace:${areaId('random')}@${NEW_AREA[0]},${NEW_AREA[1]}~${SMALL[0]},${SMALL[1]}`);
  const four = await until('vfxplaced', (v) => v === '4');
  check('vfxplace puts an area system down at a size: the hook rises to 4, the entry picked', four === '4' && (await data('vfxsel')) === '3', `${four} placed, picked "${await data('vfxsel')}"`);
  await noGizmos();
  await sleep(2500);
  const smallShot = await shot('tool-small');
  const smallIn = brighter(before, smallShot, small);
  const smallOut = ring(before, smallShot, small, big);
  check('  its motes within the small rect, none in the bigger one round it', smallIn > 40 && smallOut === 0, `${smallIn} pixels lit within ${show(small)}, ${smallOut} between it and ${show(big)}`);
  await cmd(`vfxsize:3~${BIG[0]},${BIG[1]}`);
  await noGizmos();
  await sleep(2500);
  const bigShot = await shot('tool-resized');
  const bigOut = ring(before, bigShot, small, big);
  check('vfxsize spreads it over the bigger rect (its motes between the two)', bigOut > 40 && (await data('vfxplaced')) === '4', `${bigOut} pixels lit between ${show(small)} and ${show(big)}; ${await data('vfxplaced')} placed`);
  // deleted: the hook falls, nothing picked; Undo brings it back playing, Redo takes it off
  await cmd('vfxdel:3');
  const fell = await until('vfxplaced', (v) => v === '3');
  check('vfxdel takes it off: the hook falls to 3, nothing picked', fell === '3' && (await data('vfxsel')) === '', `${fell} placed, picked "${await data('vfxsel')}"`);
  await sleep(2500);
  const deletedShot = await shot('tool-deleted');
  const gone = brighter(before, deletedShot, big);
  check('  its motes gone', gone === 0, `${gone} pixels lit in ${show(big)}`);
  await focus();
  await browser.key('z', { ctrl: true });
  const rose = await until('vfxplaced', (v) => v === '4');
  check('Undo (Ctrl+Z) brings it back: the hook rises to 4', rose === '4', `${rose} placed`);
  await noGizmos();
  await sleep(2500);
  const undoneShot = await shot('tool-undone');
  const back = brighter(before, undoneShot, big);
  check('  playing again over its rect', back > 40, `${back} pixels lit in ${show(big)}`);
  await focus();
  await browser.key('y', { ctrl: true });
  const again = await until('vfxplaced', (v) => v === '3');
  check('Redo (Ctrl+Y) takes it off again: the hook falls to 3', again === '3', `${again} placed`);
  await browser.key('z', { ctrl: true });
  check('  and Undo brings it back once more', (await until('vfxplaced', (v) => v === '4')) === '4', `${await data('vfxplaced')} placed`);
  // the pick follows: the entry picked by the page command, then its placement undone (back
  // past its resize): nothing picked; redone twice: the four as they were
  await cmd('vfxsel:3');
  check('vfxsel picks it', (await data('vfxsel')) === '3', `picked "${await data('vfxsel')}"`);
  await focus();
  await browser.key('z', { ctrl: true });
  await sleep(500);
  await browser.key('z', { ctrl: true });
  const unplaced = await until('vfxplaced', (v) => v === '3');
  check('Undo past its placement: the hook falls to 3 and the pick is let go', unplaced === '3' && (await data('vfxsel')) === '', `${unplaced} placed, picked "${await data('vfxsel')}"`);
  await browser.key('y', { ctrl: true });
  await sleep(500);
  await browser.key('y', { ctrl: true });
  check('Redo twice: the four play again', (await until('vfxplaced', (v) => v === '4')) === '4', `${await data('vfxplaced')} placed`);

  // 4. saved: kept in the browser with its four entries, nothing else of the map changed; the
  // page loaded again plays them all
  await press('uiSave', 1500);
  await cmd(`kept:content/data/maps/${MAP}.json`);
  const kept = JSON.parse((await data('keptfile')) || '{}');
  const v = kept.vfx ?? [];
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  check('Save keeps the map in the browser with its four entries', v.length === 4 && v[0].system === POINT && same(v[0].at, POINT_AT) && v[1].system === areaId('edge') && same(v[1].size, SIZE) && v[2].system === POINT && same(v[2].at, MOVED_TO) && v[3].system === areaId('random') && same(v[3].at, NEW_AREA) && same(v[3].size, BIG), JSON.stringify(v));
  check('  and nothing else of the map changed', kept.id === MAP && kept.width === W && kept.height === H && same(kept.terrain, map.terrain) && same(kept.levels, map.levels) && same(kept.legend, map.legend), `${kept.width}x${kept.height}, ${kept.terrain?.length} terrain rows, ${kept.levels?.length} level rows`);
  await openMap(MAP, '23:30');
  const reloaded = await until('vfxplaced', (v) => Number(v) >= 4);
  check('the page loaded again: the map keeps its entries, the four play', reloaded === '4', `${reloaded} placed, ${await data('vfx')} systems`);
  await cmd('vfxsel:3');
  check('  the fourth picked by the page command', (await data('vfxsel')) === '3', `picked "${await data('vfxsel')}"`);
  await noGizmos();
  await cmd(TOOL_VIEW);
  await sleep(3000);
  const reloadedShot = await shot('reloaded');
  const reloadedLit = brighter(before, reloadedShot, big) + brighter(before, reloadedShot, movedCell);
  check('  playing where they were put', reloadedLit > 80, `${reloadedLit} pixels lit over the resized rect and at the moved cell`);

  // 5. New in the Visual effects panel makes a looping system, two seconds long, at a point
  const NEW_ID = 'vfxplace_new_loop';
  if (!(await data('uiVfxPick'))) await press('uiVfx', 800);
  check('the Visual effects panel opens', (await data('uiVfxPick')) !== '');
  await press('uiVfxNewId');
  await browser.type(NEW_ID);
  await sleep(300);
  await press('uiVfxNew', 800);
  check('New makes the system and opens it', (await until('vfxedit', (v) => v === NEW_ID)) === NEW_ID, `${await data('vfxedit')} ${await data('vfxview')}`);
  await press('uiVfxSave', 1000);
  await until('vfxdirty', (v) => v === '0');
  await cmd(`kept:content/data/vfx/${NEW_ID}.json`);
  const made = JSON.parse((await data('keptfile')) || '{}');
  check('  a loop, two seconds long, at a point (no placement written)', made.id === NEW_ID && made.loop === true && made.duration === 2 && made.placement === undefined && made.area === undefined, JSON.stringify(made));
  await shot('new-system');
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
} catch (e) {
  check('ran to its end', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(`vfxplacecheck ended ${new Date().toISOString()}`);
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
