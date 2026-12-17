// Particles as fake light, in the built site: a made-up grass map at night with a particle
// system of its own spawned on it (`vfx:`): a cloud of additive sprites on the built-in `#glow`
// texture with glow 2 and a `light` renderer (its intensity the user parameter Light, 0 unless
// asked), and a cloud of lit alpha sprites three cells west of it; and a copy with glow 0. In
// the map editor at night: the cloud shines and the frame round it is brighter than with the
// glow 0 copy (the bloom); on WebGPU the ground beside it is lit by it (brighter than grass far
// off, tinted its colour) and goes dark with the indirect light off (`indirect:off`); its light
// renderer, turned up, lights the ground like a lamp; by day the lit cloud takes the day's light
// and the additive one adds as much as at night. In the overworld (pixelation is drawn only in
// the game's screens): the system drawn with the pixelation off and on (`pixelation:0.35`), in
// its big pixels. The frame keeps up. With --webgl, the page without WebGPU: the system draws,
// nothing beside it lit (no compute shaders there), no error. Screenshots to
// screenshots/vfx-*.png (vfx-webgl-*.png). Exits 1 when something fails.
//     node tools/vfxlight.mjs [--webgl]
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

// the map: 40 x 30 cells of grass at level 0
const [W, H] = [40, 30];
const map = { id: 'vfx_check', name: 'Particle light check', width: W, height: H, legend: { g: 'grass' }, terrain: Array(H).fill('g'.repeat(W)), levels: Array(H).fill('0'.repeat(W)) };
// the system: the additive cloud a cell over the ground at its point, the lit one three cells
// west of it, both still (no velocity), a particle living a second
const cloud = (id, glow) => ({
  id,
  name: `Particle light check (glow ${glow})`,
  loop: true,
  duration: 1.0,
  bounds: { centre: [-1.5, 1, 0], extent: [4, 2, 2] },
  user: { Colour: { type: 'color', default: '#ff7a28' }, Light: { type: 'float', default: 0, min: 0, max: 8 } },
  scalability: { max_distance: 60 },
  emitters: [
    {
      id: 'sparks',
      max_particles: 64,
      update: [{ module: 'spawn_rate', per_second: 48 }],
      particle_spawn: [
        { module: 'initial_position', shape: 'sphere', radius: 0.4, offset: [0, 1, 0] },
        { module: 'initial_lifetime', seconds: 1.0 },
        { module: 'initial_size', size: 0.5 },
        { module: 'initial_color', color: { user: 'Colour' } },
      ],
      renderers: [
        { type: 'sprite', texture: '#glow', blend: 'additive', glow },
        { type: 'light', kind: 'point', color: { user: 'Colour' }, intensity: { user: 'Light' }, range: 4 },
      ],
    },
    {
      id: 'smoke',
      max_particles: 64,
      update: [{ module: 'spawn_rate', per_second: 48 }],
      particle_spawn: [
        { module: 'initial_position', shape: 'sphere', radius: 0.3, offset: [-3, 1, 0] },
        { module: 'initial_lifetime', seconds: 1.0 },
        { module: 'initial_size', size: 0.5 },
        { module: 'initial_color', color: '#d8d8d8' },
      ],
      renderers: [{ type: 'sprite', texture: '#white', blend: 'alpha', lit: true, soft: 0 }],
    },
  ],
});
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/vfx_check.json'] = map;
  bundle.files['vfx/vfx_check.json'] = cloud('vfx_check', 2);
  bundle.files['vfx/vfx_check_dim.json'] = cloud('vfx_check_dim', 0);
  // the colours as they are: no cloud shadows drifting over, no colour steps; the light as
  // the defaults have it
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  delete world.light;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const angle = process.env.ANGLE ?? 'd3d11';
const browser = await Browser.launch({ width: 1400, height: 900, port: 9549, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${angle}`, '--enable-unsafe-webgpu', '--mute-audio'] });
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
const tag = (name) => `vfx-${webgl ? 'webgl-' : ''}${name}`;
// where a point of the world lands on the screen
const at = async ([x, y, z]) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
// the brightness (linear, out of 255) and the colour (the mean rgb) round a point of the
// screenshot `shot`
const linear = (v) => Math.pow(v / 255, 2.2) * 255;
const ground = (shot, [px, py], r = 6) => {
  if (!(px > r + 2 && py > r + 2 && px < shot.width - r - 2 && py < shot.height - r - 2)) return { bright: NaN, rgb: [0, 0, 0] };
  let sum = 0;
  const rgb = [0, 0, 0];
  let n = 0;
  for (let y = py - r; y <= py + r; y++) {
    for (let x = px - r; x <= px + r; x++) {
      const i = (y * shot.width + x) * 4;
      sum += linear(shot.rgba[i]) * 0.2126 + linear(shot.rgba[i + 1]) * 0.7152 + linear(shot.rgba[i + 2]) * 0.0722;
      for (let k = 0; k < 3; k++) rgb[k] += shot.rgba[i + k];
      n++;
    }
  }
  return { bright: sum / n, rgb: rgb.map((v) => Math.round(v / n)) };
};
const hex = (rgb) => `#${rgb.map((v) => v.toString(16).padStart(2, '0')).join('')}`;

// the system's point, and where it's looked at from
const [SX, SZ] = [20.5, 15.5];
const VIEW = `${SX - 2},${SZ},24,0,55`;
// the spots read: the additive cloud, the frame over it (clear of its sparks, in its bloom),
// the ground two cells east of it, the lit cloud, grass far off
const SPOTS = { cloud: [SX, 1.0, SZ], over: [SX, 2.4, SZ], beside: [SX + 2.5, 0.05, SZ], lit: [SX - 3, 1.0, SZ], far: [SX - 7.5, 0.05, SZ + 4] };
// with `setup` (commands) done and settled, screenshot `name` and the spots in it
const look = async (name, setup) => {
  await cmd('vfx:off');
  if (setup) await cmd(setup);
  await cmd(`view:${VIEW}`);
  await sleep(2500);
  const pts = {};
  for (const [k, p] of Object.entries(SPOTS)) pts[k] = await at(p);
  await sleep(300);
  const shot = await browser.pixels(join(shots, `${tag(name)}.png`));
  const out = { lights: Number(await data('lights')), alive: Number(await data('vfxalive')) };
  for (const k of Object.keys(SPOTS)) out[k] = ground(shot, pts[k]);
  console.log(`  ${name}: ${Object.keys(SPOTS).map((k) => `${k} ${out[k].bright.toFixed(1)} ${hex(out[k].rgb)}`).join(', ')}; ${out.alive} alive, ${out.lights} lights`);
  return out;
};
const spawn = (id, more = '') => `vfx:${id}@${SX},${SZ}${more}`;
// the share of a screenshot's pixels that differ from another's by more than `by` (summed rgb)
const differ = (a, b, by = 30) => {
  let n = 0;
  for (let i = 0; i < a.rgba.length; i += 4) {
    if (Math.abs(a.rgba[i] - b.rgba[i]) + Math.abs(a.rgba[i + 1] - b.rgba[i + 1]) + Math.abs(a.rgba[i + 2] - b.rgba[i + 2]) > by) n++;
  }
  return n / (a.rgba.length / 4);
};
// the share of pixels the same as their right-hand neighbour (big pixels: most of them)
const blocky = (s) => {
  let same = 0;
  let n = 0;
  for (let y = 100; y < s.height - 100; y += 3) {
    for (let x = 0; x < s.width - 1; x++) {
      const i = (y * s.width + x) * 4;
      if (s.rgba[i] === s.rgba[i + 4] && s.rgba[i + 1] === s.rgba[i + 5] && s.rgba[i + 2] === s.rgba[i + 6]) same++;
      n++;
    }
  }
  return same / n;
};

try {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  // (ANGLE's Vulkan can show a blank canvas for a whole first load: loaded again then)
  for (let k = 0; k < 2; k++) {
    await sleep(2000);
    const s = await browser.pixels(join(shots, `${tag('menu')}.png`));
    let other = 0;
    for (let i = 0; i < s.rgba.length; i += 4) if (s.rgba[i] !== s.rgba[0] || s.rgba[i + 1] !== s.rgba[1] || s.rgba[i + 2] !== s.rgba[2]) other++;
    if (other > s.rgba.length / 400) break;
    console.log('  the menu came up blank: loaded again');
    await browser.goto(url);
    await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  }
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl !== /webgpu/i.test(await data('backend')), await data('backend'));
  await cmd('particles:normal;indirect:on;pixelation:off');
  await cmd('map:vfx_check');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "vfx_check"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  // night, still: no roaming creatures, no grid lines
  await cmd('period:23:30');
  check("the editor's time at 23:30", (await data('hours')) === '23:30', await data('hours'));
  await press('uiCreatures');
  await browser.key('g');
  await sleep(1500);

  // 1. at night: the cloud shines, and the frame over it is brighter than with the glow 0 copy
  const off = await look('night-none', '');
  const lit = await look('night', spawn('vfx_check'));
  check('the system plays (particles alive)', lit.alive > 10 && Number(await data('vfx')) === 1, `${lit.alive} alive, ${await data('vfx')} system`);
  const dim = await look('night-glow0', spawn('vfx_check_dim'));
  check('the additive cloud shines at night', lit.cloud.bright > off.cloud.bright + 30 && lit.cloud.rgb[0] > lit.cloud.rgb[2] + 20, `${lit.cloud.bright.toFixed(1)} ${hex(lit.cloud.rgb)} against ${off.cloud.bright.toFixed(1)} without it`);
  check('  brighter at glow 2 than at glow 0', lit.cloud.bright > dim.cloud.bright, `${lit.cloud.bright.toFixed(1)} against ${dim.cloud.bright.toFixed(1)}`);
  check('  the frame over it brighter than with the glow 0 copy (the bloom)', lit.over.bright > dim.over.bright + 1, `${lit.over.bright.toFixed(1)} against ${dim.over.bright.toFixed(1)}, ${off.over.bright.toFixed(1)} without a system`);
  check('the glow 0 copy still draws', dim.cloud.bright > off.cloud.bright + 10, `${dim.cloud.bright.toFixed(1)} against ${off.cloud.bright.toFixed(1)}`);

  // 2. the ground two cells beside: lit by the cloud on WebGPU (and dark with the indirect
  // light off), not on WebGL 2
  const unlit = await look('night-indirect-off', `indirect:off;${spawn('vfx_check')}`);
  await cmd('indirect:on');
  const added = lit.beside.bright - unlit.beside.bright;
  if (!webgl) {
    check('the ground beside the cloud is lit by it', lit.beside.bright > lit.far.bright + 3 && added > 2, `${lit.beside.bright.toFixed(1)} beside against ${lit.far.bright.toFixed(1)} far off; ${unlit.beside.bright.toFixed(1)} with the indirect light off`);
    check('  tinted its colour', lit.beside.rgb[0] - lit.beside.rgb[2] > unlit.beside.rgb[0] - unlit.beside.rgb[2] + 3, `${hex(lit.beside.rgb)} against ${hex(unlit.beside.rgb)} with the indirect light off`);
    check('  dark with the indirect light off (indirect:off)', unlit.beside.bright - off.beside.bright < (lit.beside.bright - off.beside.bright) * 0.5, `${unlit.beside.bright.toFixed(1)} against ${lit.beside.bright.toFixed(1)}, ${off.beside.bright.toFixed(1)} without a system`);
  } else {
    check('nothing beside the cloud lit by it without compute shaders (WebGL 2)', Math.abs(lit.beside.bright - dim.beside.bright) < 2 && Math.abs(added) < 1, `${lit.beside.bright.toFixed(1)} beside at glow 2, ${dim.beside.bright.toFixed(1)} at glow 0, ${unlit.beside.bright.toFixed(1)} indirect off`);
  }
  // its light renderer turned up (Light 6): the ground beside lit like a lamp, on both
  const lamp = await look('night-light', spawn('vfx_check', '&Light=6'));
  check('the light renderer lights the ground beside like a lamp', lamp.beside.bright > lit.beside.bright + 3, `${lamp.beside.bright.toFixed(1)} against ${lit.beside.bright.toFixed(1)} at Light 0`);
  check("  its lights the Particles budget's (Normal: 4), one a spark", lamp.lights === 4 && off.lights === 0, `${lamp.lights} lights for ${lamp.alive} sparks and smoke, ${off.lights} without a system`);
  const fps = Number(await data('fps'));
  check('the frame keeps up', fps >= 20, `${fps} fps`);

  // 4. by day: the lit cloud takes the day's light; the additive one adds as much as at night
  await cmd('period:12:00');
  const dayOff = await look('day-none', '');
  const day = await look('day', spawn('vfx_check'));
  check('by day the lit cloud is brighter than at night', day.lit.bright > lit.lit.bright * 1.5 && day.lit.bright > 20, `${day.lit.bright.toFixed(1)} ${hex(day.lit.rgb)} against ${lit.lit.bright.toFixed(1)} ${hex(lit.lit.rgb)}`);
  const [byDay, byNight] = [day.cloud.bright - dayOff.cloud.bright, lit.cloud.bright - off.cloud.bright];
  check('  the additive cloud adds as much by day as at night (unlit)', byDay > byNight * 0.5, `${byDay.toFixed(1)} added by day, ${byNight.toFixed(1)} at night`);
  await cmd('vfx:off;period:23:30');

  // 5. the pixelation, in the overworld (the editor never draws it): the system drawn with it
  // off and on, a cell and a half east of the walker
  await cmd('back');
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 60000, what: 'the menu again' });
  await cmd('time:23:30;explore:vfx_check');
  await browser.waitFor('document.body.dataset.state === "explore" && document.body.dataset.walker !== undefined && document.body.dataset.walker !== ""', { timeout: 60000, what: 'the overworld on the test map' });
  await sleep(2500);
  const [wx, wz] = (await data('walker')).split(',').map(Number);
  const pair = async (name, pixelation) => {
    await cmd(`pixelation:${pixelation}`);
    await sleep(1500);
    const before = await browser.pixels(join(shots, `${tag(`${name}-none`)}.png`));
    await cmd(`vfx:vfx_check@${wx + 2},${wz + 0.5}`);
    await sleep(2500);
    const after = await browser.pixels(join(shots, `${tag(name)}.png`));
    const alive = Number(await data('vfxalive'));
    await cmd('vfx:off');
    return { share: differ(before, after), blocky: blocky(after), alive };
  };
  const smooth = await pair('pixelation-off', 'off');
  const pixels = await pair('pixelation-on', '0.35');
  check('the pixelation on (0.35)', (await data('retro')).startsWith('0.35'), await data('retro'));
  await cmd('pixelation:off');
  check('in the overworld the system draws, pixelation off', smooth.alive > 10 && smooth.share > 0.001, `${(smooth.share * 100).toFixed(2)}% of the frame changed, ${smooth.alive} alive`);
  check('  and in the big pixels, pixelation on', pixels.alive > 10 && pixels.share > 0.001, `${(pixels.share * 100).toFixed(2)}% of the frame changed`);
  check('  big pixels indeed', pixels.blocky > smooth.blocky + 0.2, `${(pixels.blocky * 100).toFixed(0)}% of pixels as their neighbour, ${(smooth.blocky * 100).toFixed(0)}% without`);
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
} catch (e) {
  check('ran to its end', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
