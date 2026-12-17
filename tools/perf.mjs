// How fast the game draws, with the frame rate uncapped (no vsync, no 60 FPS limit) in a
// headless Chrome on the machine's GPU: frames per second, the time each frame keeps the
// page busy (the game's work, and waiting on the GPU when it's behind) per frame in the menu, the map editor (close, mid and whole-map views; at half resolution,
// without shadows, with sharper ones, without the creatures), walking, and a battle; and
// what was drawn (draw calls, triangles, squares of the world left out of sight). Uncapped, frames per second is what the machine
// could do, not the screen's rate: 120 means room for a 120 Hz screen.
//
//     trunk build --release && node tools/perf.mjs [map=test_meadow] [tile=1] [seconds=4] [size=1400x900] [only=NAME]
// The editing scene places props, then paints strokes (terrain, water, a level, a wood) and undoes.
// tile=N plays a map made of N x N copies of `map` (props, buildings and all), to see how
// the drawing holds up on big maps; it's added to the served bundle, nothing is written. shot=1
// also saves the whole-map view to screenshots/perf-whole-map[-xN].png; creatures=0 keeps the
// creatures off (on a huge map their path-finding is what costs, not the drawing). profile=NAME also samples where the
// processor's time goes in the scenes whose names contain NAME (the 25 functions taking most).
// webgl=1 times the page without WebGPU (WebGL 2; ANGLE=vulkan in the environment runs it on
// ANGLE's Vulkan, where its D3D11 hangs the page). map=floor_test times a made-up map of water
// (watermaps.mjs: the sea and a lake over floors 0 to -8, the Abyss), added to the served bundle.
// vfx=N plays N particles at the map's middle in the editor's scenes (systems of 1000 additive
// glowing sparks, a made-up record added to the served bundle; the Particles option on Many).
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { pick } from './encounters.mjs';
import { serve } from './serve.mjs';
import { waterMaps } from './watermaps.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const opt = Object.fromEntries(process.argv.slice(2).filter((a) => a.includes('=')).map((a) => a.split('=')));
const source = opt.map ?? 'test_meadow';
const tile = Number(opt.tile ?? 1);
const map = tile > 1 ? 'perf_stress' : source;
const webgl = opt.webgl === '1';
const seconds = Number(opt.seconds ?? 4);
const vfx = Number(opt.vfx ?? 0);
const [width, height] = (opt.size ?? '1400x900').split('x').map(Number);
const uncapped = ['--disable-gpu-vsync', '--disable-frame-rate-limit'];
const gpu = ['--ignore-gpu-blocklist', '--enable-gpu-rasterization', `--use-angle=${process.env.ANGLE ?? 'd3d11'}`, '--enable-unsafe-webgpu'];

/// `m` copied n x n times.
function tiled(m, n) {
  const [w, h] = [m.width, m.height];
  const out = { ...m, id: 'perf_stress', name: `Stress test: ${m.name}, ${n} x ${n}`, width: w * n, height: h * n, props: [], buildings: [], links: [] };
  for (const key of ['terrain', 'levels', 'areas', 'zone_cells']) {
    if (m[key]) out[key] = Array.from({ length: h * n }, (_, z) => m[key][z % h].repeat(n));
  }
  for (let i = 0; i < n; i++) {
    for (let j = 0; j < n; j++) {
      const [dx, dz] = [i * w, j * h];
      for (const p of m.props ?? []) out.props.push({ ...p, at: [p.at[0] + dx, p.at[1] + dz] });
      for (const b of m.buildings ?? []) out.buildings.push({ ...b, id: `${b.id}_${i}_${j}`, at: [b.at[0] + dx, b.at[1] + dz] });
      for (const l of m.links ?? []) out.links.push({ ...l, treeline: l.treeline.map(([x, z]) => [x + dx, z + dz]) });
    }
  }
  return out;
}
// a system of 1000 sparks alive (two emitters of 500, each 500 a second living a second)
const sparks = (id) => ({ id, max_particles: 500, update: [{ module: 'spawn_rate', per_second: 500 }], particle_spawn: [{ module: 'initial_position', shape: 'sphere', radius: 3, offset: [0, 2, 0] }, { module: 'initial_lifetime', seconds: 1.0 }, { module: 'initial_size', size: 0.2 }, { module: 'initial_color', color: '#ffa040' }], renderers: [{ type: 'sprite', texture: '#glow', blend: 'additive', glow: 2 }] });
const perfVfx = { id: 'perf_vfx', name: 'Perf sparks', loop: true, duration: 1.0, bounds: { centre: [0, 2, 0], extent: [4, 4, 4] }, scalability: { max_distance: 500 }, emitters: [sparks('a'), sparks('b')] };
const rewrite = (path, body) => {
  if ((tile <= 1 && !waterMaps[source] && !vfx) || path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  if (vfx) bundle.files['vfx/perf_vfx.json'] = perfVfx;
  if (waterMaps[source]) bundle.files[`maps/${source}.json`] = waterMaps[source];
  if (tile <= 1) return Buffer.from(JSON.stringify(bundle));
  const m = bundle.files[`maps/${source}.json`];
  if (!m) throw new Error(`no map ${source} in the content`);
  bundle.files['maps/perf_stress.json'] = tiled(m, tile);
  return Buffer.from(JSON.stringify(bundle));
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width, height, port: 9487, profiles: join(root, 'build', 'chrome'), args: [...gpu, ...uncapped] });
const data = (key) => browser.evaluate(`document.body.dataset.${key} ?? ''`);
const cmd = (c) => browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
const press = async (name) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  await browser.click(x, y);
};
const results = [];
const edits = [];
// where the time goes: Chrome's sampling profiler, self time by function
const profile = async (name) => {
  await browser.send('Profiler.enable');
  await browser.send('Profiler.setSamplingInterval', { interval: 100 });
  await browser.send('Profiler.start');
  await sleep(3000);
  const { profile: p } = await browser.send('Profiler.stop');
  const byId = new Map(p.nodes.map((n) => [n.id, n]));
  const self = new Map();
  for (const id of p.samples) {
    const f = byId.get(id).callFrame;
    const key = f.functionName || `(anonymous ${f.url.split('/').pop()}:${f.lineNumber})`;
    self.set(key, (self.get(key) ?? 0) + 1);
  }
  console.log(`profile of ${name} (${p.samples.length} samples):`);
  for (const [k, n] of [...self].sort((a, b) => b[1] - a[1]).slice(0, 25)) console.log(`  ${((100 * n) / p.samples.length).toFixed(1).padStart(5)}%  ${k}`);
};
// the median of `seconds` one-second windows (the first one after a change is skipped)
const measure = async (name) => {
  if (opt.only && !name.includes(opt.only)) return;
  await sleep(1500);
  const fps = [], cpu = [], peak = [], gap = [];
  for (let i = 0; i < seconds; i++) {
    await sleep(1000);
    fps.push(Number(await data('fps')));
    cpu.push(Number(await data('cpu')));
    peak.push(Number(await data('cpupeak')));
    gap.push(Number(await data('maxgap')));
  }
  const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)];
  if (opt.profile && name.includes(opt.profile)) await profile(name);
  const row = {
    scene: name, fps: median(fps), frameMs: +(1000 / median(fps)).toFixed(2), busyMs: median(cpu), busyWorstMs: Math.max(...peak), worstGapMs: Math.max(...gap),
    draws: Number(await data('draws')), triangles: Number(await data('tris')), shadowTriangles: Number(await data('shadowtris')), culled: Number(await data('culled')),
  };
  results.push(row);
  console.log(JSON.stringify(row));
};

try {
  await browser.viewport(width, height);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(`http://127.0.0.1:${server.address().port}/index.html`);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
  console.log('graphics:', await data('backend'), `· ${width}x${height}`, tile > 1 ? `· ${source} x ${tile * tile}` : `· ${map}`);
  await measure('menu');

  await cmd(`time:day;map:${map}`);
  await browser.waitFor('document.body.dataset.state === "maps"', { what: 'the map editor' });
  await sleep(1500);
  const [w, h] = (await data('mapsize') || '40x30').split('x').map(Number);
  if (opt.creatures === '0') await press('uiCreatures'); // off: a huge map's roaming creatures cost the processor, not the GPU
  const [cx, cz] = [w / 2, h / 2];
  if (vfx) {
    await cmd('particles:many');
    for (let k = 0; k < Math.ceil(vfx / 1000); k++) await cmd(`vfx:perf_vfx@${cx},${cz}`);
    await sleep(1500);
    console.log('particles alive:', await data('vfxalive'), 'in', await data('vfx'), 'systems');
  }
  await cmd(`view:${cx},${cz},14,30,40`);
  await measure('maps: close');
  await cmd(`view:${cx},${cz},35,30,40`);
  await measure('maps: mid');
  await cmd(`view:${cx},${cz},${Math.max(w, h) * 1.6},30,50`);
  await measure('maps: whole map');
  if (opt.shot) {
    await sleep(1500);
    await browser.screenshot(join(root, 'screenshots', `perf-whole-map${tile > 1 ? `-x${tile}` : ''}.png`));
    console.log('squares near/far:', await data('squares'), await data('far'));
    // and from the west edge looking east, where the far squares show as stand-ins
    await cmd(`view:40,${cz},220,270,20`);
    await sleep(3000);
    await browser.screenshot(join(root, 'screenshots', `perf-far-view${tile > 1 ? `-x${tile}` : ''}.png`));
    console.log('squares near/far from the edge:', await data('squares'), await data('far'));
    await cmd(`view:${cx},${cz},${Math.max(w, h) * 1.6},30,50`);
    await sleep(1500);
  }
  await cmd('scale:50');
  await measure('maps: whole map, 50% resolution');
  await cmd('scale:100;shadows:off');
  await measure('maps: whole map, no shadows');
  await cmd('shadows:high');
  await measure('maps: whole map, high shadows');
  await cmd('shadows:medium');
  if (opt.creatures !== '0') {
    await press('uiCreatures');
    await measure('maps: whole map, no creatures');
    await press('uiCreatures');
  }
  // editing: props placed one after the other (each rebuilds what changed): the worst frame
  if (!opt.only || 'editing'.includes(opt.only)) {
    await cmd(`view:${cx},${cz},22,30,45`);
    await sleep(1000);
    await browser.click(700, 889); // the status bar: the canvas gets the keys
    await browser.key('3');
    await sleep(500);
    const gaps = [];
    for (let k = 0; k < 6; k++) {
      await browser.click(560 + k * 40, 480);
      await sleep(1100);
      gaps.push(Number(await data('maxgap')));
    }
    const row = { scene: 'editing: a prop placed', worstGapMs: Math.max(...gaps), perPlacementMs: gaps };
    edits.push(row);
    console.log(JSON.stringify(row));
    await browser.key('z', { ctrl: true });
    // strokes over eight cells (terrain, water, a level up, a wood's cells) and an undo: the
    // worst frame of each (the worst gap, read while it goes on and a second after), and what
    // the costliest frame spent its time on (the `streamcost` hook)
    const point = async (x, y, z) => {
      await cmd(`point:${x},${y},${z}`);
      await sleep(150);
      return (await data('point')).split(',').map(Number);
    };
    const across = async (y, dz = 0) => {
      const pts = [];
      for (let k = 0; k < 8; k++) pts.push(await point(cx - 4 + k, y, cz + dz));
      return pts;
    };
    const worst = async (scene, act) => {
      await sleep(1200);
      let gap = 0;
      const watch = setInterval(async () => {
        gap = Math.max(gap, Number(await data('maxgap')));
      }, 100);
      await act();
      await sleep(1300);
      clearInterval(watch);
      const row = { scene, worstGapMs: gap, costs: await data('streamcost') };
      edits.push(row);
      console.log(JSON.stringify(row));
    };
    await browser.key('2');
    await sleep(300);
    const paint = async (terrain, y) => {
      await press(`uiTerrain_${terrain}`);
      await sleep(300);
      await browser.drag(await across(y));
    };
    await worst('editing: a stroke of terrain', () => paint('dirt', 0));
    await worst('editing: a stroke of water', () => paint('water', 0));
    await worst('editing: an undo', async () => {
      await browser.click(700, 889);
      await browser.key('z', { ctrl: true });
    });
    await browser.key('PageUp');
    await worst('editing: a stroke a level up', () => paint('grass', 2));
    await browser.key('PageDown');
    await browser.key('4');
    await sleep(300);
    await worst("editing: a stroke of a wood's cells", async () => browser.drag(await across(0, 3)));
    await browser.key('1');
  }
  await cmd(`view:${cx},${cz},22,30,45`); // walking: the camera close, as when playing
  await press('uiWalk');
  await measure('walking');
  await press('uiWalk');

  const encounter = pick('trainer', { size: 3 }) ?? pick('trainer');
  if (encounter) {
    await cmd('back');
    await browser.waitFor('document.body.dataset.state === "menu"', { what: 'the menu' });
    await cmd(`auto:1;text:fast;time:day;start:${encounter}`);
    await browser.waitFor('document.body.dataset.state === "battle"', { timeout: 60000, what: 'the battle' });
    await measure('battle');
  }
  if (results.length) {
    const slowest = results.reduce((a, b) => (b.fps < a.fps ? b : a), results[0]);
    console.log(`slowest: ${slowest.scene} at ${slowest.fps} fps (${slowest.frameMs} ms a frame; ${slowest.fps >= 120 ? 'room for 120 Hz' : slowest.fps >= 60 ? 'room for 60 Hz' : 'under 60'})`);
  }
  for (const e of edits) console.log(`${e.scene}: worst frame ${e.worstGapMs} ms (${e.worstGapMs <= 8.3 ? 'no hitch at 120 Hz' : e.worstGapMs <= 16.7 ? 'no hitch at 60 Hz' : 'a visible hitch'})`);
} finally {
  if (browser.errors.length) console.log('PAGE ERRORS:\n' + browser.errors.join('\n'));
  await browser.close();
  server.close();
}
