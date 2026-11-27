// Underground ramps and walking between dug levels in the built site's map editor, on a
// made-up map served in the bundle (a mountain six levels up on ground at 0, dug along z 4: a
// cavern on 2 at its west end, a tunnel on 2 from it, a ramp dug at the tunnel's east end down
// to a tunnel on 1, a ramp dug in its mouth down to the ground outside): the map opens with
// its two dug ramps; on foot from outside, up the mouth's ramp, along the lower tunnel, up the
// ramp between the tunnels, into the cavern, the walker's floor and height rising a level at
// each ramp and never up to the mountain's top; never through the tunnel's walls, nor up onto
// the top from the tunnel, nor through the cavern's end; the ground over the walker cut away
// once it's under it (the cavern's floor seen where the mountain's top was), and back once
// it's out; the map saved with each ramp's floor, opened again the same. Screenshots to
// screenshots/under-*.png. Exits 1 when something fails.
//     node tools/undercheck.mjs
import { mkdirSync, readFileSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const shots = join(root, 'screenshots');
const downloads = join(root, 'build', 'downloads-under');
mkdirSync(shots, { recursive: true });
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

// the map: 16 x 10 of grass on level 0, the mountain (6) from x 2 to 11 and z 2 to 7; dug: the
// cavern (x 3 to 5, z 3 to 5) on 2, three levels high; the upper tunnel (x 6, 7) on 2, two
// high; the lower tunnel on 1 (x 8 three high, over the ramp's foot; x 9 to 11 two high)
const W = 16;
const H = 10;
const TOP = 6;
const mountain = (x, z) => x >= 2 && x <= 11 && z >= 2 && z <= 7;
const levels = [];
for (let z = 0; z < H; z++) {
  let l = '';
  for (let x = 0; x < W; x++) l += mountain(x, z) ? String(TOP) : '0';
  levels.push(l);
}
const voids = [];
for (let z = 3; z <= 5; z++) for (let x = 3; x <= 5; x++) voids.push({ at: [x, z], from: 2, to: 5 });
voids.push({ at: [6, 4], from: 2, to: 4 }, { at: [7, 4], from: 2, to: 4 }, { at: [8, 4], from: 1, to: 4 });
for (let x = 9; x <= 11; x++) voids.push({ at: [x, 4], from: 1, to: 3 });
voids.sort((a, b) => a.at[1] - b.at[1] || a.at[0] - b.at[0]);
const ramps = [
  { at: [7, 4], size: [1, 1], up: 'w', rough: 0.5, seed: 4, floor: 2 },
  { at: [11, 4], size: [1, 1], up: 'w', rough: 1, seed: 9, floor: 1 },
];
let map = { id: 'under_test', name: 'Under test', width: W, height: H, format: 2, legend: { g: 'grass' }, terrain: levels.map(() => 'g'.repeat(W)), levels, voids, ramps };
let levelHeight = 1;
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/under_test.json'] = map;
  const world = bundle.files['settings/world.json'];
  levelHeight = ((world.character_height ?? 1.5) + (world.level_padding ?? 0.5)) / 2;
  // the colours as they are: no cloud shadows drifting over, no colour steps
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const browser = await Browser.launch({ width: 1400, height: 900, port: 9523, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu', '--mute-audio'] });
const url = `http://127.0.0.1:${server.address().port}/index.html?saves=downloads`;
const data = (key) => browser.evaluate(`document.body.dataset[${JSON.stringify(key)}] ?? ''`);
const cmd = async (c) => {
  await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(c)}, true)`);
  await sleep(250);
};
const at = async (name) => (await data(name)).split(',').map(Number);
const press = async (name, wait = 400) => {
  const [x, y] = await at(name);
  if (!(x > 0 && y > 0)) throw new Error(`${name} isn't on screen`);
  await browser.click(x, y);
  await sleep(wait);
};
const screen = async (x, y, z) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return at('point');
};
const shot = (name) => browser.screenshot(join(shots, `under-${name}.png`));
const key = (v) => `${v.at[0]},${v.at[1]},${v.from},${v.to}`;
const want = new Set(voids.map(key));
const same = (a, b) => a.size === b.size && [...a].every((v) => b.has(v));
const held = async () => new Set((await data('voids')).split(';').filter(Boolean));
const openMap = async () => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 90000, what: 'the menu' });
  await cmd('map:under_test');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "under_test"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await browser.click(700, 889); // the status bar: the canvas gets the keys
};
// a patch of a screenshot round a point: how green (grass: high; rock and shade: low) and how
// blue (the sky: high) it is
const tint = (seen, [x, y]) => {
  let green = 0;
  let blue = 0;
  for (let dy = -2; dy <= 2; dy++) {
    for (let dx = -2; dx <= 2; dx++) {
      const i = (Math.round(y + dy) * seen.width + Math.round(x + dx)) * 4;
      const [r, g, b] = [seen.rgba[i], seen.rgba[i + 1], seen.rgba[i + 2]];
      green += g - (r + b) / 2;
      blue += b - (r + g) / 2;
    }
  }
  return { green: green / 25, blue: blue / 25 };
};
const showTint = (t) => `green ${t.green.toFixed(0)}, blue ${t.blue.toFixed(0)}`;

try {
  await browser.viewport(1400, 900);
  await browser.downloadsTo(downloads);
  await openMap();
  check('the map opens with its two dug ramps and its hollows', (await data('ramps')) === '2' && same(await held(), want), `${await data('ramps')} ramps, ${(await held()).size} hollows`);

  // 1. on foot from outside: up the mouth's ramp, along the lower tunnel, up the ramp between
  // the tunnels, into the cavern
  await cmd('view:8,6,24,0,50');
  await press('uiWalk');
  await cmd('walkto:13,4');
  // seen from high up: the cavern's floor under the mountain's top, not its south face
  await cmd('view:13,4,20,0,70');
  await sleep(600);
  const step = async (k, cell, floor, what) => {
    await browser.key(k);
    await sleep(350);
    const got = await data('walker');
    const under = await data('underfloor');
    check(what, got === cell && under === floor, `walker ${got} on "${under}" (wanted ${cell} on "${floor}")`);
    return Number(await data('walkery'));
  };
  check('outside, on the ground: nothing cut', (await data('underfloor')) === '' && (await data('ceilingcut')) === '0.00', `on "${await data('underfloor')}", cut ${await data('ceilingcut')}`);
  await sleep(800);
  await shot('1-outside');
  const heights = [Number(await data('walkery'))];
  heights.push(await step('ArrowLeft', '12,4', '', 'to the mouth'));
  heights.push(await step('ArrowLeft', '11,4', '1', 'onto the mouth\'s ramp, under the mountain'));
  heights.push(await step('ArrowLeft', '10,4', '1', '  up it into the lower tunnel'));
  await step('ArrowUp', '10,4', '1', '  not through the tunnel\'s wall');
  heights.push(await step('ArrowLeft', '9,4', '1', '  along it'));
  heights.push(await step('ArrowLeft', '8,4', '1', '  to the ramp\'s foot'));
  heights.push(await step('ArrowLeft', '7,4', '2', 'onto the ramp between the tunnels'));
  heights.push(await step('ArrowLeft', '6,4', '2', '  up it into the upper tunnel'));
  heights.push(await step('ArrowLeft', '5,4', '2', 'into the cavern'));
  await step('ArrowLeft', '4,4', '2', '  across it');
  await step('ArrowLeft', '3,4', '2', '  to its end');
  await step('ArrowLeft', '3,4', '2', '  not through its end');
  await step('ArrowUp', '3,3', '2', '  along its end');
  await step('ArrowUp', '3,3', '2', '  not up onto the top');
  const lh = levelHeight;
  const near = (a, b) => Math.abs(a - b) < 0.05;
  check('  the walker rising a level at each ramp, never up to the top', near(heights[0], 0) && near(heights[4], lh) && near(heights[7], 2 * lh) && heights.every((h, i) => i === 0 || h >= heights[i - 1] - 0.05) && Math.max(...heights) < 2 * lh + 0.05, heights.map((h) => h.toFixed(2)).join(' '));
  check('  on the ramps, between their floors', heights[2] > 0.2 * lh && heights[2] < 0.95 * lh && heights[6] > 1.2 * lh && heights[6] < 1.95 * lh, `${heights[2].toFixed(2)} on the mouth's, ${heights[6].toFixed(2)} on the next`);

  // 2. the ground over it cut away: the cavern's floor seen where the mountain's top was
  await step('ArrowDown', '3,4', '2', 'back to the cavern\'s middle row');
  await step('ArrowRight', '4,4', '2', '  its middle');
  await sleep(1200);
  check('under the mountain, the ground over the walker cut away', (await data('ceilingcut')) === '1.00', await data('ceilingcut'));
  const inside = await browser.pixels(join(shots, 'under-2-cavern.png'));
  // the cavern's floor just in front of the walker: rock, neither the top's grass nor the sky
  const floor = tint(inside, await screen(4.5, 2 * levelHeight + 0.05, 5.2));
  check('  the cavern\'s floor seen, not the grass over it', floor.green < 10 && floor.blue < 20, showTint(floor));
  // round the walker on the screen (the mountain all round it, seen from up here): the room,
  // its walls and the rock cut down to its ceiling, never the sky through the mountain
  const [wx, wy] = await screen(4.5, 2 * levelHeight + 0.8, 4.5);
  const sky = [];
  for (let k = 0; k < 16; k++) {
    const a = (k / 16) * 2 * Math.PI;
    const p = [wx + 150 * Math.cos(a), wy + 150 * Math.sin(a)];
    if (tint(inside, p).blue >= 20) sky.push(p.map(Math.round).join(','));
  }
  check('  round it, no sky through the mountain', sky.length === 0, sky.length ? `the sky at ${sky.join(' ')} (of 16 points round the walker)` : '16 points round the walker');

  // 3. back out: down both ramps, the cut gone again
  for (let x = 5; x <= 13; x++) {
    await browser.key('ArrowRight');
    await sleep(350);
  }
  check('back down both ramps and out', (await data('walker')) === '13,4' && (await data('underfloor')) === '' && near(Number(await data('walkery')), 0), `walker ${await data('walker')} on "${await data('underfloor')}" at ${await data('walkery')}`);
  await sleep(1200);
  check('  nothing cut out of doors', (await data('ceilingcut')) === '0.00', await data('ceilingcut'));
  await shot('3-out');
  await press('uiWalk');

  // 4. saved with each ramp's floor, the hollows as they were; opened again the same
  await press('uiSave');
  await sleep(1500);
  const saved = JSON.parse(readFileSync(join(downloads, 'under_test.json'), 'utf8'));
  check('saved as format 2 with the hollows', saved.format === 2 && same(new Set((saved.voids ?? []).map(key)), want), `format ${saved.format}, ${saved.voids?.length} hollows`);
  const savedRamps = (saved.ramps ?? []).map((r) => `${r.at};${r.up};${r.floor}`).sort().join(' ');
  check('  each ramp with its floor', savedRamps === '11,4;w;1 7,4;w;2', savedRamps);
  map = saved;
  await openMap();
  check('opened again: the same ramps and hollows', (await data('ramps')) === '2' && same(await held(), want), `${await data('ramps')} ramps, ${(await held()).size} hollows`);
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
