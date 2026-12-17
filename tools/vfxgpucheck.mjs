// Particles simulated on the GPU, in the built site: a made-up grass map at night with two
// particle systems of its own spawned on it (`vfx:`), the same fountain of additive `#glow`
// sprites (thrown up, pulled down, swirled, slowed, grown and faded over their lives) asking
// for the GPU (`sim: "gpu"`) and for the CPU. In the map editor: on WebGPU the GPU one's emitter
// is simulated there (the `vfxgpu` hook: 1) and the CPU one's isn't (0); both play (particles
// alive, as many give or take) and both draw, about as much of the frame changed by one as by
// the other, round the same spot; the frame keeps up. With --webgl, the page without WebGPU:
// the GPU one falls back to the CPU (`vfxgpu` 0) and plays and draws as the CPU one does, no
// error. Screenshots to screenshots/vfxgpu-*.png (vfxgpu-webgl-*.png). Exits 1 when something
// fails.
//     node tools/vfxgpucheck.mjs [--webgl]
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
const map = { id: 'vfxgpu_check', name: 'GPU particles check', width: W, height: H, legend: { g: 'grass' }, terrain: Array(H).fill('g'.repeat(W)), levels: Array(H).fill('0'.repeat(W)) };
// the fountain, simulated where `sim` says
const fountain = (id, sim) => ({
  id,
  name: `GPU particles check (${sim})`,
  loop: true,
  duration: 2.0,
  bounds: { centre: [0, 2, 0], extent: [4, 3, 4] },
  scalability: { max_distance: 60 },
  emitters: [
    {
      id: 'fountain',
      sim,
      max_particles: 256,
      update: [{ module: 'spawn_rate', per_second: 120 }],
      particle_spawn: [
        { module: 'initial_position', shape: 'sphere', radius: 0.3, offset: [0, 0.5, 0] },
        { module: 'initial_velocity', shape: 'cone', axis: [0, 1, 0], angle: 25, speed: { range: [3, 5] } },
        { module: 'initial_lifetime', seconds: { range: [1.0, 1.6] } },
        { module: 'initial_size', size: { range: [0.25, 0.4] } },
        { module: 'initial_color', color: '#ffb040' },
      ],
      particle_update: [
        { module: 'gravity', accel: -5.0 },
        { module: 'curl_noise', strength: 1.5, frequency: 0.6 },
        { module: 'drag', amount: 0.4 },
        { module: 'scale_by_age', curve: [[0, 0.6], [0.3, 1.2], [1, 0.3]] },
        { module: 'colour_by_age', color: '#40a0ff', alpha: { curve: [[0, 1], [1, 0.2]] } },
      ],
      renderers: [{ type: 'sprite', texture: '#glow', blend: 'additive', glow: 1 }],
    },
  ],
});
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  bundle.files['maps/vfxgpu_check.json'] = map;
  bundle.files['vfx/vfxgpu_check.json'] = fountain('vfxgpu_check', 'gpu');
  bundle.files['vfx/vfxgpu_check_cpu.json'] = fountain('vfxgpu_check_cpu', 'cpu');
  // the colours as they are: no cloud shadows drifting over, no colour steps; the light as
  // the defaults have it
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  delete world.light;
  return Buffer.from(JSON.stringify(bundle));
};

const server = await serve(0, { rewrite });
const angle = process.env.ANGLE ?? 'd3d11';
const browser = await Browser.launch({ width: 1400, height: 900, port: 9551, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${angle}`, '--enable-unsafe-webgpu', '--mute-audio'] });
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
const tag = (name) => `vfxgpu-${webgl ? 'webgl-' : ''}${name}`;
// where a point of the world lands on the screen
const at = async ([x, y, z]) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
// the brightness (linear, out of 255) round a point of screenshot `shot`
const linear = (v) => Math.pow(v / 255, 2.2) * 255;
const bright = (shot, [px, py], r = 12) => {
  if (!(px > r + 2 && py > r + 2 && px < shot.width - r - 2 && py < shot.height - r - 2)) return NaN;
  let sum = 0;
  let n = 0;
  for (let y = py - r; y <= py + r; y++) {
    for (let x = px - r; x <= px + r; x++) {
      const i = (y * shot.width + x) * 4;
      sum += linear(shot.rgba[i]) * 0.2126 + linear(shot.rgba[i + 1]) * 0.7152 + linear(shot.rgba[i + 2]) * 0.0722;
      n++;
    }
  }
  return sum / n;
};
// the share of a screenshot's pixels that differ from another's by more than `by` (summed rgb)
const differ = (a, b, by = 30) => {
  let n = 0;
  for (let i = 0; i < a.rgba.length; i += 4) {
    if (Math.abs(a.rgba[i] - b.rgba[i]) + Math.abs(a.rgba[i + 1] - b.rgba[i + 1]) + Math.abs(a.rgba[i + 2] - b.rgba[i + 2]) > by) n++;
  }
  return n / (a.rgba.length / 4);
};

// the systems' point, where it's looked at from, and the spot read (the fountain's middle)
const [SX, SZ] = [20.5, 15.5];
const VIEW = `${SX},${SZ},22,0,40`;
const MIDDLE = [SX, 2.0, SZ];
// with system `id` spawned (none: nothing), settled: its screenshot, the spot, the hooks
const look = async (name, id) => {
  await cmd('vfx:off');
  if (id) await cmd(`vfx:${id}@${SX},${SZ}`);
  await cmd(`view:${VIEW}`);
  await sleep(3000);
  const point = await at(MIDDLE);
  await sleep(300);
  const shot = await browser.pixels(join(shots, `${tag(name)}.png`));
  const out = { shot, middle: bright(shot, point), alive: Number(await data('vfxalive')), systems: Number(await data('vfx')), gpu: Number(await data('vfxgpu')), fps: Number(await data('fps')) };
  console.log(`  ${name}: middle ${out.middle.toFixed(1)}; ${out.systems} systems, ${out.alive} alive, ${out.gpu} emitters on the GPU, ${out.fps} fps`);
  return out;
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
  await cmd('particles:normal;pixelation:off');
  await cmd('map:vfxgpu_check');
  await browser.waitFor('document.body.dataset.state === "maps" && document.body.dataset.map === "vfxgpu_check"', { timeout: 60000, what: 'the test map' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  // night, still: no roaming creatures, no grid lines
  await cmd('period:23:30');
  await press('uiCreatures');
  await browser.key('g');
  await sleep(1500);

  const none = await look('none', '');
  const gpu = await look('gpu', 'vfxgpu_check');
  const cpu = await look('cpu', 'vfxgpu_check_cpu');
  const [gpuShare, cpuShare] = [differ(none.shot, gpu.shot), differ(none.shot, cpu.shot)];
  console.log(`  the frame changed: ${(gpuShare * 100).toFixed(2)}% by the GPU's fountain, ${(cpuShare * 100).toFixed(2)}% by the CPU's`);
  if (!webgl) {
    check("the GPU's fountain is simulated on the GPU (vfxgpu 1)", gpu.gpu === 1 && gpu.systems === 1, `${gpu.gpu} emitters on the GPU`);
  } else {
    check("without compute shaders the GPU's fountain falls back to the CPU (vfxgpu 0)", gpu.gpu === 0 && gpu.systems === 1, `${gpu.gpu} emitters on the GPU`);
  }
  check("the CPU's fountain stays on the CPU (vfxgpu 0)", cpu.gpu === 0 && cpu.systems === 1, `${cpu.gpu} emitters on the GPU`);
  check('both play, as many alive give or take', gpu.alive > 60 && cpu.alive > 60 && Math.abs(gpu.alive - cpu.alive) < Math.max(gpu.alive, cpu.alive) * 0.25, `${gpu.alive} alive on the GPU's, ${cpu.alive} on the CPU's`);
  check("the GPU's fountain draws", gpuShare > 0.002 && gpu.middle > none.middle + 5, `${(gpuShare * 100).toFixed(2)}% of the frame changed; its middle ${gpu.middle.toFixed(1)} against ${none.middle.toFixed(1)} without`);
  check("  about as much as the CPU's, round the same spot", gpuShare > cpuShare * 0.5 && gpuShare < cpuShare * 2 && cpu.middle > none.middle + 5, `${(gpuShare * 100).toFixed(2)}% against ${(cpuShare * 100).toFixed(2)}%; middles ${gpu.middle.toFixed(1)} and ${cpu.middle.toFixed(1)}`);
  check('the frame keeps up', gpu.fps >= 20, `${gpu.fps} fps`);
  await cmd('vfx:off');
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
} catch (e) {
  check('ran to its end', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
