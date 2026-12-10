// A meadow's blades and flowers made on the GPU as they're drawn, in the built site's map
// editor: a made-up map (64 x 64 of tall ground growing a meadow, a plateau a level up in its
// middle, a strip of short grass along its west edge), its meadow a grass, daisies and poppies
// (in clusters). Looked at from four distances: blades drawn, culled on the GPU; up close the
// finest templates, far off the simplest; what they cost in vertices within what the picture
// can show; flowers among them; the frame rate; no error. Then the wind: up close, the blades
// sway (the picture changes from one moment to the next), still when the wind is calm, and
// still in the wind when the plants are rigid (their terrain's Rigidity 1), swaying in the
// shipped world's breeze (strength 0.2, no gusts) about as much as before the gusts drove it;
// in gusts, neighbouring blades lean together and the gusts' fronts roll downwind (east, then
// west), and together in a steady wind (gusts 0) too. With --webgl, the page without
// WebGPU (WebGL 2: no compute shaders, the CPU culling patch by patch). Screenshots to
// screenshots/blades-*.png (blades-webgl-*.png). Exits 1 when something fails.
//     node tools/bladecheck.mjs [--webgl]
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

// the map: 64 x 64, the meadow but a strip of short grass along x 0 to 2, a plateau a level up
// from 24 to 40 each way
const S = 64;
const field = (id) => {
  const terrain = [];
  const levels = [];
  for (let z = 0; z < S; z++) {
    let t = '';
    let l = '';
    for (let x = 0; x < S; x++) {
      t += x < 3 ? 'g' : 'm';
      l += x >= 24 && x < 40 && z >= 24 && z < 40 ? '1' : '0';
    }
    terrain.push(t);
    levels.push(l);
  }
  return { id, name: id, width: S, height: S, legend: { g: 'grass', m: 'meadow_check' }, terrain, levels };
};
const plants = [
  { name: 'Meadow grass', shape: 'blade', weight: 1, height: [0.3, 0.55], width: 0.035, lean: 0.25, bend: 0.4 },
  { name: 'Daisy', shape: 'flower', weight: 0.1, height: [0.18, 0.32], width: 0.012, lean: 0.1, bend: 0.15, petals: 8, petal: '#f6f3ea', heart: '#eab92a', bloom: 0.09 },
  { name: 'Poppy', shape: 'flower', weight: 0.08, height: [0.3, 0.5], width: 0.012, lean: 0.1, bend: 0.15, petals: 4, petal: '#d0301e', heart: '#2a1a12', bloom: 0.12, clusters: 0.6 },
];
// the wind as the page is opened (a breeze from the west), and whether the plants give to it
// (their terrain's Rigidity: 0, or 1 for plants that never move)
let wind = { direction: 90, strength: 0.7, gusts: 0.3 };
let giving = true;
// how many pixels the shipped breeze moved up close before the gusts drove the sway (the build
// at be11a66, two runs; `moving`)
const BREEZE = 14200;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/meadow_check.json'] = field('meadow_check');
  const tall = bundle.files['terrains/tall_grass.json'];
  bundle.files['terrains/meadow_check.json'] = { ...tall, id: 'meadow_check', name: 'Meadow check', rigidity: giving ? 0 : 1, growth: { meadow: { plants, density: 48, patchy: 0.3, clump: 0.6, clumping: 0.5 } } };
  // the colours as they are: no cloud shadows drifting over, no colour steps
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  world.wind = wind;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9521, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const num = async (key) => Number(await data(key));
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(250);
};
const press = async (name, wait = 400) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(wait);
};
const shot = (name) => browser.screenshot(join(shots, `blades-${webgl ? 'webgl-' : ''}${name}.png`));
// a look from `view` (x, z, distance, yaw, pitch): once the squares are in and a second's
// stats are, the blades drawn, their vertices, the frame rate, how many with each template
const look = async (view, name) => {
  await cmd(`view:${view}`);
  await sleep(3500);
  const out = { blades: await num('blades'), vertices: await num('bladeverts'), fps: await num('fps'), templates: (await data('bladetemplates')).split(',').map(Number) };
  await shot(name);
  console.log(`  ${name} (${view}): ${out.blades} blades, ${out.vertices} vertices, ${out.fps} fps; by template ${out.templates.join(' ')}`);
  return out;
};

// the page opened on the test map, the wind as `wind` says and the plants giving to it or not
const open = async (w, gives = true) => {
  wind = w;
  giving = gives;
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 240000 : 90000, what: 'the menu' });
  await cmd('map:meadow_check');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "meadow_check"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd('view:32,32,24,0,50');
  await browser.waitFor('Number(document.body.dataset.blades ?? 0) > 0', { timeout: 60000, what: 'blades drawn' });
};
// how many pixels of the view (its middle, clear of the panels) change from one moment to the
// next, up close among the blades: what the wind moves
const moving = async (name) => {
  await cmd('view:20,52,6,0,35');
  await sleep(3000);
  const [l, t, r, b] = (await data('viewrect')).split(',').map(Number);
  const a = await browser.pixels(join(shots, `blades-${webgl ? 'webgl-' : ''}${name}-a.png`));
  await sleep(700);
  const c = await browser.pixels(join(shots, `blades-${webgl ? 'webgl-' : ''}${name}-b.png`));
  let n = 0;
  for (let y = Math.round(t + 40); y < b - 40; y += 2) {
    for (let x = Math.round(l + 40); x < r - 40; x += 2) {
      const i = (y * a.width + x) * 4;
      if (Math.max(Math.abs(a.rgba[i] - c.rgba[i]), Math.abs(a.rgba[i + 1] - c.rgba[i + 1]), Math.abs(a.rgba[i + 2] - c.rgba[i + 2])) > 28) n++;
    }
  }
  return n;
};

// the gusts, seen in how the blades move: from two frames, how far each block of 24 pixels of
// the view's middle moved (the move within 6 pixels matching it best) along the way the wind
// blows on the screen. Neighbouring blades leaning together show as neighbouring blocks moving
// alike (`together`: the correlation of the moves of blocks side by side, 1 all alike, 0 each
// its own); a front rolling downwind as that pattern of moves gone on from one pair of frames
// to the next (`shifted`: the move downwind matching it best, in pixels, as watercheck's
// `shift`)
const B = 24;
const R = 6;
const grey = (img, [l, t, r, b]) => {
  const w = r - l;
  const h = b - t;
  const out = new Float32Array(w * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = ((t + y) * img.width + l + x) * 4;
      out[y * w + x] = img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
    }
  }
  return { w, h, l: out };
};
const moves = (a, b, [wx, wy]) => {
  const w = Math.floor((a.w - 2 * R) / B);
  const h = Math.floor((a.h - 2 * R) / B);
  const out = new Float64Array(w * h);
  for (let by = 0; by < h; by++) {
    for (let bx = 0; bx < w; bx++) {
      const x0 = R + bx * B;
      const y0 = R + by * B;
      let best = [0, 0, Infinity];
      for (let dy = -R; dy <= R; dy++) {
        for (let dx = -R; dx <= R; dx++) {
          let sum = 0;
          for (let y = y0; y < y0 + B; y += 2) {
            for (let x = x0; x < x0 + B; x += 2) sum += Math.abs(a.l[y * a.w + x] - b.l[(y + dy) * a.w + x + dx]);
          }
          if (sum < best[2] || (sum === best[2] && Math.abs(dx) + Math.abs(dy) < Math.abs(best[0]) + Math.abs(best[1]))) best = [dx, dy, sum];
        }
      }
      out[by * w + bx] = best[0] * wx + best[1] * wy;
    }
  }
  return { w, h, l: out };
};
const together = (d) => {
  const m = d.l.reduce((s, v) => s + v, 0) / d.l.length;
  let num = 0;
  let den = 0;
  let n = 0;
  for (let y = 0; y < d.h; y++) {
    for (let x = 0; x < d.w; x++) {
      const v = d.l[y * d.w + x] - m;
      den += v * v;
      if (x + 1 < d.w) { num += v * (d.l[y * d.w + x + 1] - m); n++; }
      if (y + 1 < d.h) { num += v * (d.l[(y + 1) * d.w + x] - m); n++; }
    }
  }
  return den > 0 ? (num / n) / (den / d.l.length) : 0;
};
// (along the wind's way on the screen only, `way`, up to `reach` blocks either way: a front is
// long across the wind, so a move across it would match about as well)
const shifted = (a, b, way, reach) => {
  let best = [0, Infinity];
  for (let s = -reach; s <= reach; s++) {
    const dx = Math.round(s * way[0]);
    const dy = Math.round(s * way[1]);
    let sum = 0;
    let n = 0;
    for (let y = Math.max(0, -dy); y < Math.min(a.h, a.h - dy); y++) {
      for (let x = Math.max(0, -dx); x < Math.min(a.w, a.w - dx); x++) {
        sum += Math.abs(a.l[y * a.w + x] - b.l[(y + dy) * a.w + x + dx]);
        n++;
      }
    }
    // (half the blocks overlapping at least)
    if (n >= (a.w * a.h) / 2 && sum / n < best[1]) best = [s * B, sum / n];
  }
  return best[0];
};
// the field in a wind of strength 0.6 blowing `direction` with `gusts`, from above at a slant:
// how alike neighbouring blocks move (averaged over seven pairs of frames), and how far the
// pattern of their moves went on downwind from one pair to the next (pixels, summed over six),
// against how far the wind's gusts go in that time
const gusty = async (direction, gusts, name) => {
  await open({ direction, strength: 0.6, gusts });
  await cmd('view:14,14,28,0,40');
  await sleep(3500);
  const [l, t, r, b] = (await data('viewrect')).split(',').map(Number);
  const box = [Math.round(l + 40), Math.round(t + 60), Math.round(r - 40), Math.round(b - 40)];
  // the way the wind blows on the screen, and a cell's pixels that way
  await cmd('point:14,0,14');
  await sleep(150);
  const [ax, ay] = (await data('point')).split(',').map(Number);
  const rad = (direction * Math.PI) / 180;
  await cmd(`point:${14 + 2 * Math.sin(rad)},0,${14 - 2 * Math.cos(rad)}`);
  await sleep(150);
  const [bx, by] = (await data('point')).split(',').map(Number);
  const cell = Math.hypot(bx - ax, by - ay) / 2;
  const way = [(bx - ax) / (2 * cell), (by - ay) / (2 * cell)];
  const frames = [];
  const times = [];
  const N = 8;
  for (let k = 0; k < N; k++) {
    times.push(Date.now());
    frames.push(grey(await browser.pixels(k === 0 ? join(shots, `blades-${webgl ? 'webgl-' : ''}${name}.png`) : undefined), box));
  }
  const fields = frames.slice(1).map((f, k) => moves(frames[k], f, way));
  const alike = fields.reduce((s, d) => s + together(d), 0) / fields.length;
  // the gusts go 4.2 + 10 x 0.6 cells a second
  const gap = (times[N - 1] - times[0]) / (N - 1) / 1000;
  const expect = 10.2 * gap * cell * (N - 2);
  let along = 0;
  for (let k = 0; k + 1 < fields.length; k++) along += shifted(fields[k], fields[k + 1], way, Math.ceil((2 * expect) / (N - 2) / B));
  console.log(`  gusts ${gusts}, wind ${direction}: neighbours move alike ${alike.toFixed(2)}; their pattern went ${along} px downwind in ${N - 2} pairs (the gusts ${expect.toFixed(0)}; ${cell.toFixed(0)} px a cell, ${(gap * 1000).toFixed(0)} ms a frame)`);
  return { alike, along, expect };
};

try {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await open(wind);
  if (webgl) check('culled on the CPU (WebGL 2)', (await data('bladesgpu')) === '0', await data('bladesgpu'));
  else check('culled on the GPU (WebGPU)', (await data('bladesgpu')) === '1', await data('bladesgpu'));
  const mid = await look('32,32,24,0,50', 'mid');
  const near = await look('20,52,6,0,35', 'near');
  const far = await look('32,32,70,0,55', 'far');
  const farthest = await look('32,32,160,0,60', 'farthest');
  const flowers = (at) => at.templates[3] + at.templates[4] + at.templates[5];
  check('blades drawn, flowers among them', mid.blades > 2000 && flowers(mid) > 0 && flowers(mid) < mid.blades / 3, `${mid.blades} blades, ${flowers(mid)} flowers`);
  check('  up close the finest', near.templates[0] > near.templates[2] && near.templates[0] > 0, near.templates.join(' '));
  // (on WebGL 2 a patch takes the finest template its nearest blade needs: from far off the
  // middle one, the simplest only from the farthest)
  const simplest = webgl ? far.templates[0] === 0 && farthest.templates[2] > farthest.templates[1] : far.templates[2] > far.templates[0];
  check('  far off the simplest, never the finest', simplest && farthest.templates[0] === 0, `${far.templates.join(' ')} / ${farthest.templates.join(' ')}`);
  // the share drawn falls with the pixels a cell covers: from far off a cell holds a blade or
  // two of the 48 it grows
  const cells = S * (S - 3);
  check('  from the farthest only a few of every cell\'s', farthest.blades < cells * 48 * 0.1, `${farthest.blades} drawn of ${cells * 48} grown`);
  for (const [name, at] of [['mid', mid], ['near', near], ['far', far], ['farthest', farthest]]) {
    check(`  ${name}: within what the picture shows`, at.vertices > 0 && at.vertices < 1400 * 900 * 4, `${at.vertices} vertices`);
  }
  check('  the frame keeps up', mid.fps >= 20 && far.fps >= 20, `${mid.fps} and ${far.fps} fps`);
  // the wind: the blades sway (the picture changes moment to moment), not when it's calm, nor
  // when the plants are rigid
  const windy = await moving('windy');
  await open({ ...wind, strength: 0 });
  const calm = await moving('calm');
  // the grass gives way under the walker: with the wind calm, the picture round the walker's
  // feet (the walker itself left out) differs with the trampling on and off, and not far off
  await press('uiWalk', 400);
  await cmd('walkto:20,53');
  await cmd('view:20,52,10,0,45');
  await sleep(2500);
  const screen = async (x, y, z) => {
    await cmd(`point:${x},${y},${z}`);
    await sleep(150);
    return (await data('point')).split(',').map(Number);
  };
  const [fx, fy] = await screen(20.5, 0, 53.5);
  const [hx, hy] = await screen(20.5, 1.7, 53.5);
  const [rx] = await screen(22.5, 0, 53.5);
  const reach = Math.abs(rx - fx);
  const half = Math.max(24, reach * 0.3);
  const inSprite = (x, y) => Math.abs(x - fx) < half && y > Math.min(fy, hy) - 10 && y < Math.max(fy, hy) + 12;
  const differing = (a, b, x0, y0, x1, y1) => {
    let n = 0;
    for (let y = Math.round(y0); y < y1; y += 2) {
      for (let x = Math.round(x0); x < x1; x += 2) {
        if (inSprite(x, y)) continue;
        const i = (y * a.width + x) * 4;
        if (Math.max(Math.abs(a.rgba[i] - b.rgba[i]), Math.abs(a.rgba[i + 1] - b.rgba[i + 1]), Math.abs(a.rgba[i + 2] - b.rgba[i + 2])) > 28) n++;
      }
    }
    return n;
  };
  const on = await browser.pixels(join(shots, `blades-${webgl ? 'webgl-' : ''}trample-on.png`));
  await cmd('trample:off');
  await sleep(700);
  const off = await browser.pixels(join(shots, `blades-${webgl ? 'webgl-' : ''}trample-off.png`));
  await sleep(700);
  const off2 = await browser.pixels();
  // round the feet: a cell each way; far off: the view's left, clear of it
  const [l] = (await data('viewrect')).split(',').map(Number);
  const round = differing(on, off, fx - reach * 0.5, fy - reach * 0.35, fx + reach * 0.5, fy + reach * 0.35);
  const still = differing(off, off2, fx - reach * 0.5, fy - reach * 0.35, fx + reach * 0.5, fy + reach * 0.35);
  const away = differing(on, off, l + 30, fy - reach * 0.35, Math.max(l + 90, fx - reach * 1.2), fy + reach * 0.35);
  console.log(`  trampling: ${round} pixels differ round the walker's feet (on against off), ${still} between two frames off, ${away} further off; pushers ${await data('pushers')}`);
  check('the grass gives way under the walker', round > 150 && round > 6 * Math.max(still, 1) && away < 60, `${round} round the feet, ${still} still, ${away} far off (reach ${reach} px)`);
  await cmd('trample:on');
  await press('uiWalk', 400);
  await open(wind, false);
  const rigid = await moving('rigid');
  // the shipped world's own wind (content/data/settings/world.json: a breeze, no gusts)
  await open({ direction: 150, strength: 0.2, gusts: 0 });
  const breeze = await moving('breeze');
  console.log(`  moving: ${windy} pixels in the wind, ${calm} calm, ${rigid} rigid in the wind, ${breeze} in the shipped breeze`);
  check('the blades sway in the wind', windy > 1500 && windy > 10 * Math.max(calm, 1), `${windy} pixels change, ${calm} when calm`);
  check('  still when the wind is calm', calm < 150, `${calm} pixels`);
  check("  a rigid terrain's plants (its Rigidity 1) stand still in the wind", rigid < 150, `${rigid} pixels`);
  // (the build before the gusts moved BREEZE pixels here: at least half that)
  check('  they sway in the shipped breeze (strength 0.2, no gusts)', breeze >= BREEZE / 2, `${breeze} pixels change, ${BREEZE} before the gusts`);
  // the gusts: neighbouring blades lean together as a front rolls by (not each in its own
  // time: about 0 before the gusts drove the sway), swaying together in a steady wind too
  // (gusts 0), and the fronts go downwind, whichever way
  const east = await gusty(90, 0.5, 'gusts');
  const west = await gusty(270, 0.5, 'gusts-west');
  const steady = await gusty(90, 0, 'steady');
  check('neighbouring blades lean together as the gusts roll by', east.alike >= 0.2 && west.alike >= 0.2, `east ${east.alike.toFixed(2)} alike, west ${west.alike.toFixed(2)}`);
  check('  and sway together in a steady wind (gusts 0)', steady.alike >= 0.15, `${steady.alike.toFixed(2)} alike`);
  const downwind = (m) => m.along > 0.25 * m.expect && m.along < 2 * m.expect;
  check('  the gusts roll downwind (east, and west)', downwind(east) && downwind(west), `east ${east.along} px on (the gusts ${east.expect.toFixed(0)}), west ${west.along} (${west.expect.toFixed(0)})`);
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
} catch (e) {
  check('ran to its end', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
