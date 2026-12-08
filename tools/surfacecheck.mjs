// The water's surface in the built site, on a made-up map served in the bundle: the sea over a
// sandy floor stepping down westward (-1, -3, -6, -8, -10, then the Abyss), and a plateau at 3
// with two pits dug to 0 in it, one painted water (its rim at 3: a lake whose surface is at 3)
// and one dry. Red posts stand on the floors: the sea's surface lies at 0 (a post's foot under
// it is hidden, its top above it shows), the lake's at its rim, 3 (same); the dry pit's post
// shows whole until water is painted over the pit in the editor, then it's under the new lake
// too. Seen from above, the water darkens over deeper floor (the sea's, the lake's) and the
// Abyss stays darkest. Diving and swimming are `divecheck.mjs`'s. Screenshots to
// screenshots/surface-*.png. Exits 1 when something fails.
//     node tools/surfacecheck.mjs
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

// the map: 40 x 30. Levels' characters: '!' -1, '$' -3, '(' -6, '*' -8, ',' -10, '~' the Abyss
const W = 40;
const H = 30;
const SEA = ['~', '~', ',', ',', '*', '*', '(', '(', '$', '$', '!', '!'];
// the pits: a disc of radius 4 round each middle, dug to 0 inside 2.5, on a plateau at 3
const WET = [21.5, 7.5];
const DRY = [21.5, 21.5];
const pit = ([cx, cz], x, z) => Math.hypot(x + 0.5 - cx, z + 0.5 - cz);
const terrain = [];
const levels = [];
for (let z = 0; z < H; z++) {
  let t = '';
  let l = '';
  for (let x = 0; x < W; x++) {
    let c = 'g';
    let v = '0';
    if (x < SEA.length) {
      c = 's';
      v = SEA[x];
    } else if (x < 14) c = 's';
    else if (x >= 15 && x < 29) {
      v = '3';
      if (pit(WET, x, z) < 4) c = 'w';
      if (pit(WET, x, z) < 2.5 || pit(DRY, x, z) < 2.5) v = '0';
    }
    t += c;
    l += v;
  }
  terrain.push(t);
  levels.push(l);
}
// red posts, 0.6 across: a short one on the sea's floor at -6 (all under the surface), a tall
// one there (through it), and on each pit's floor at 0 one through the lake's surface at 3
const post = (id, h) => ({ id, name: id, category: 'decor', footprint: [1, 1], height: h, blocks: false, parts: [{ shape: 'box', size: [0.6, h, 0.6], at: [0, 0, 0], color: '#ff1a1a' }] });
const posts = [post('post_short', 3), post('post_tall', 9), post('post_pit', 5)];
const props = [[6, 6, 'post_short', -6], [6, 22, 'post_tall', -6], [21, 7, 'post_pit', 0], [21, 21, 'post_pit', 0]].map(([x, z, prop, level]) => ({ prop, at: [x + 0.5, z + 0.5], level }));
const map = { id: 'surface_test', name: 'Surface test', width: W, height: H, legend: { g: 'grass', s: 'sand', w: 'water' }, terrain, levels, props };
// a level's height, as the world says
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/surface_test.json'] = map;
  for (const p of posts) bundle.files[`props/${p.id}.json`] = p;
  const world = bundle.files['settings/world.json'];
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  // calm, no clouds' shadows, no colour steps: nothing but the water changes what's measured
  world.wind = { direction: 90, strength: 0, gusts: 0 };
  world.toon = Object.assign(world.toon ?? {}, { color_steps: 0, cloud_shadow: 0 });
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9507, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(250);
};
const press = async (name) => {
  const [x, y] = (await data(name)).split(',').map(Number);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(300);
};
// where a point of the world is on the screen
const screen = async (x, z, y = 0) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
const look = async (v, name) => {
  await cmd(`view:${v}`);
  await sleep(2000);
  return browser.pixels(name ? join(shots, `surface-${name}.png`) : undefined);
};
// how much of a box round a point of the screen is the posts' red
const red = (img, [cx, cy], r) => {
  let n = 0;
  let all = 0;
  for (let y = Math.round(cy - r); y <= cy + r; y++) {
    for (let x = Math.round(cx - r); x <= cx + r; x++) {
      const i = (y * img.width + x) * 4;
      const [R, G, B] = [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2]];
      all++;
      if (R > 70 && R > 2 * G && R > 2 * B) n++;
    }
  }
  return n / all;
};
// the light of a box round a point, over a few moments (the water moves)
const light = async (points, r) => {
  const sums = points.map(() => 0);
  for (let k = 0; k < 4; k++) {
    const img = await browser.pixels();
    points.forEach(([cx, cy], j) => {
      let sum = 0;
      let n = 0;
      for (let y = Math.round(cy - r); y <= cy + r; y++) {
        for (let x = Math.round(cx - r); x <= cx + r; x++) {
          const i = (y * img.width + x) * 4;
          sum += img.rgba[i] * 0.3 + img.rgba[i + 1] * 0.59 + img.rgba[i + 2] * 0.11;
          n++;
        }
      }
      sums[j] += sum / n / 4;
    });
    await sleep(400);
  }
  return sums;
};
const pct = (v) => `${(v * 100).toFixed(1)}%`;
// a post seen from above at a slant (steep enough that a pit's rim 2.5 cells off never hides
// it, low enough that a ray to its middle meets its face little higher than aimed): red over a
// small box at a height on its middle, under and over a surface
const sides = async (x, z, under, over, name) => {
  const img = await look(`${x},${z},14,0,35`, name);
  const [a, b] = [await screen(x, z, under), await screen(x, z, over)];
  // (a box a sixth of the post's width a side)
  const [l, r] = [await screen(x - 0.3, z, over), await screen(x + 0.3, z, over)];
  const s = Math.max(2, Math.abs(r[0] - l[0]) / 6);
  return [red(img, a, s), red(img, b, s)];
};

try {
  await browser.viewport(1400, 900);
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:surface_test');
  await browser.waitFor('document.body.dataset.map === "surface_test" && document.body.dataset.loading === "0"', { timeout: 30000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 450);
  await browser.key('g');
  await cmd('period:12:00');
  const lh = levelHeight;

  // 1. the sea's surface at 0: the short post on the floor at -6 is hidden; the tall one's
  // foot a hair under 0 is hidden and its shaft a hair over 0 shows
  {
    const img = await look('6.5,6.5,14,0,18', 'sea-short');
    const p = await screen(6.5, 6.5, -6 * lh + 2.5);
    check('the sea: a post under its surface is hidden', red(img, p, 6) < 0.02, `${pct(red(img, p, 6))} red`);
    const [under, over] = await sides(6.5, 22.5, -0.5 * lh, 0.3 * lh, 'sea-tall');
    check('  the surface at 0: a post through it hidden just under, seen just over', under < 0.05 && over > 0.5, `${pct(under)} red under, ${pct(over)} over`);
  }

  // 2. the lake: its surface at its rim's level (3), over its floor at 0
  {
    const [under, over] = await sides(21.5, 7.5, 2.5 * lh, 3.3 * lh, 'lake');
    check('the lake on the plateau: its surface at its rim (3), the post hidden under it, seen over it', under < 0.05 && over > 0.5, `${pct(under)} red under, ${pct(over)} over`);
    const [dryUnder, dryOver] = await sides(21.5, 21.5, 2.5 * lh, 3.3 * lh, 'dry');
    check('  the dry pit beside it: its post seen at both heights', dryUnder > 0.5 && dryOver > 0.5, `${pct(dryUnder)} and ${pct(dryOver)} red`);
  }

  // 3. the water darkens over deeper floor: the sea from above, over -1, -8 and the Abyss
  // (all the same sand), and the lake over its rim (at its surface) and its floor 3 down
  {
    await look('6,15,26,0,89', 'sea-top');
    const [a, b] = [await screen(10, 15), await screen(12, 15)];
    const r = Math.abs(b[0] - a[0]) / 4;
    const [shallow, deep, abyss] = await light([await screen(11, 15), await screen(5, 15), await screen(1, 15)], r);
    check('the sea darker over deeper floor (-8 against -1)', deep < shallow - 10, `${deep.toFixed(0)} against ${shallow.toFixed(0)}`);
    check('  the Abyss dark, darker than the deep floor', abyss < 70 && abyss <= deep, `${abyss.toFixed(0)} (the deep floor ${deep.toFixed(0)}, shallow ${shallow.toFixed(0)})`);
    await look('21.5,7.5,24,0,89', 'lake-top');
    const [c, d] = [await screen(20, 7.5, 3 * lh), await screen(22, 7.5, 3 * lh)];
    const q = Math.abs(d[0] - c[0]) / 8;
    // (the rim's cells on four sides, and the floor's round the post, not north-east of it:
    // its shadow at noon)
    // (one after another: they share the page's `point`)
    const at = async (cells) => {
      const out = [];
      for (const [x, z] of cells) out.push(await screen(x, z, 3 * lh));
      return out;
    };
    const [rimCells, floorCells] = [[], []];
    for (let z = 3; z <= 12; z++) {
      for (let x = 17; x <= 26; x++) {
        const d = pit(WET, x, z);
        if (d >= 2.5 && d < 4) rimCells.push([x + 0.5, z + 0.5]);
        else if (d < 2.5 && !(x >= 21 && z <= 7)) floorCells.push([x + 0.5, z + 0.5]);
      }
    }
    // (only what's in the 3D view)
    const [vx0, vy0, vx1, vy1] = (await data('viewrect')).split(',').map(Number);
    const shown = (ps) => ps.filter(([px, py]) => px - q * 3 > vx0 && px + q * 3 < vx1 && py - q * 3 > vy0 && py + q * 3 < vy1);
    const [rims, floors] = [shown(await at(rimCells)), shown(await at(floorCells))];
    const all = await light([...rims, ...floors], q * 3);
    const mean = (a) => a.reduce((s, v) => s + v, 0) / a.length;
    const [rim, middle] = [mean(all.slice(0, rims.length)), mean(all.slice(rims.length))];
    check('  the lake darker over its floor 3 down than at its rim', middle < rim - 5, `${middle.toFixed(0)} against ${rim.toFixed(0)} (${floors.length} and ${rims.length} cells)`);
  }

  // 4. the editor's water painting: the dry pit painted water as the wet one is (its rim on
  // 3, its floor on 0, a cell a click with the Ground tool) fills to 3, its post now under
  // the surface
  {
    await browser.click(700, 889); // the status bar: the canvas gets the keys
    await browser.key('2');
    check('the Ground tool, painting', (await data('tool')) === 'ground' && (await data('groundmode')) === 'paint', `${await data('tool')} ${await data('groundmode')}`);
    await cmd('brush:0');
    // (the toolbox settles after the tool's key: pressed again till it takes)
    for (let k = 0; k < 3 && (await data('terrain')) !== 'water'; k++) {
      await sleep(500);
      await press('uiTerrain_water');
    }
    check('  water picked', (await data('terrain')) === 'water', `${await data('terrain')} (its button at ${await data('uiTerrain_water')})`);
    await look('21.5,21.5,16,0,89');
    const paint = async (level, inside) => {
      for (let z = 17; z <= 26; z++) {
        for (let x = 17; x <= 26; x++) {
          const d = pit(DRY, x, z);
          if (d < 4 && (d < 2.5) === inside) {
            await browser.click(...(await screen(x + 0.5, z + 0.5, level * lh)));
            await sleep(60);
          }
        }
      }
    };
    for (let k = 0; k < 3; k++) await browser.key('PageUp');
    check('  level 3 picked for the rim', (await data('level')) === '3', await data('level'));
    await paint(3, false);
    for (let k = 0; k < 3; k++) await browser.key('PageDown');
    check('  level 0 picked for the floor', (await data('level')) === '0', await data('level'));
    await paint(0, true);
    await sleep(1500);
    await press('uiTerrain_grass');
    const [x, y] = await screen(21.5, 21.5, 0);
    await browser.click(x, y, 'right');
    await sleep(400);
    check('painted: the pit is water', (await data('terrain')) === 'water', `${await data('terrain')} at ${await data('groundcell')}`);
    const [under, over] = await sides(21.5, 21.5, 2.5 * lh, 3.3 * lh, 'painted');
    check('  its surface at 3 now: the post hidden under it, seen over it', under < 0.05 && over > 0.5, `${pct(under)} red under, ${pct(over)} over`);
  }
  if (browser.errors.length) check('no errors on the page', false, browser.errors.join(' | ').slice(0, 300));
} catch (e) {
  console.log(`FAIL ${e.message}`);
  failed++;
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
