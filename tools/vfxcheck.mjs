// The committed sample particle systems, in the built site: the fireflies the map test_meadow
// plays of itself (`meadow_fireflies`) and the glow its stone well plays (`well_glow`), and
// Glow Dance's own effect (`glow_dance`, with its nested `glow_flash`), played by the move's
// timeline. In the map editor on test_meadow at night: both placed systems spawn and live, the
// well's halo and the fireflies' pulses are lights (night only); against a copy of the map
// without them (served in the bundle): the well's mouth shines and the frame over it is
// brighter (the bloom), the ground beside the well is lit by its light (both backends), and on
// WebGPU the emissive glow lights it further (brighter with the indirect light on than off); on
// WebGL 2 the indirect light changes nothing and nothing fails. From the game's own camera
// (from the south, 58 degrees down) the grass south of the well and the ring's top are lit by
// the glow and the air over its roof is brighter (the motes), each by a margin the records
// before the fix (the halo inside the roof, its light low, the motes few and small) never gave
// on either backend; from straight above, the frame over the roof is brighter (the motes risen
// through it). By day the lights are gone and
// the fireflies are few. The Particles row of the Options (few, many) scales the particles alive
// and caps the lights, from the page and from the Options screen itself. The Timeline panel on
// Glow Dance plays its vfx clip (particles alive in the Timeline's own systems). In the
// overworld at night the placed systems play too, the walker put down beside the well: the same
// three spots read lit from the game's camera there (against the copy without effects, walked
// the same), with the pixelation off and on (in its big
// pixels). In a battle (the wild encounter staged on a bare scene served here, a party of one
// wickmoth knowing Glow Dance alone): its system spawned on the stage plays, and the move
// picked from the battle menu plays its timeline with its system alive on the stage. No error
// in the page. With --webgl, the page without WebGPU.
// Screenshots to screenshots/vfxs-*.png (vfxs-webgl-*.png). Exits 1 when something fails.
//     node tools/vfxcheck.mjs [--webgl]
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

// the map and the prop as committed, and copies without their systems: the control
const MAP = 'test_meadow';
const PLAIN = 'vfx_meadow_plain';
const WELL = 'stone_well';
// the battle's scene: bare ground, no sheets (the stage needs only a spot)
const STAGE = 'vfx_stage';
const scene = { map: STAGE, width: 16, height: 16, sheets: {}, ground: [], boxes: [], cutouts: [] };
const rewrite = (path, body) => {
  if (path !== 'content/bundle.json') return body;
  const bundle = JSON.parse(body.toString('utf8'));
  const map = bundle.files[`maps/${MAP}.json`];
  const well = bundle.files[`props/${WELL}.json`];
  if (!map || !well) throw new Error(`the bundle lacks maps/${MAP} or props/${WELL}`);
  const plainWell = { ...well, id: `${WELL}_plain` };
  delete plainWell.vfx;
  const plain = { ...map, id: PLAIN, name: 'Meadow without effects', props: (map.props ?? []).map((p) => (p.prop === WELL ? { ...p, prop: plainWell.id } : p)) };
  delete plain.vfx;
  bundle.files[`maps/${PLAIN}.json`] = plain;
  bundle.files[`props/${plainWell.id}.json`] = plainWell;
  // the battle: the region staged on the bare scene, a party of one knowing Glow Dance alone
  for (const [key, r] of Object.entries(bundle.files)) {
    if (key.startsWith('regions/')) r.map = STAGE;
  }
  bundle.files['parties/player.json'] = { id: 'player', name: 'Tester', members: [{ creature: 'wickmoth', level: 12, moves: ['glow_dance'] }] };
  // the colours as they are: no cloud shadows drifting over, no colour steps; the light as the
  // defaults have it
  const world = bundle.files['settings/world.json'];
  world.toon = { ...(world.toon ?? {}), cloud_shadow: 0, color_steps: 0 };
  delete world.light;
  return Buffer.from(JSON.stringify(bundle));
};
const handle = async (req, res, path) => {
  if (path !== `content/assets/maps/${STAGE}/scene.json`) return false;
  res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'no-store' });
  res.end(JSON.stringify(scene));
  return true;
};

const server = await serve(0, { rewrite, handle });
const angle = process.env.ANGLE ?? 'd3d11';
const browser = await Browser.launch({ width: 1400, height: 900, port: 9553, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', `--use-angle=${angle}`, '--enable-unsafe-webgpu', '--mute-audio'] });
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
const tag = (name) => `vfxs-${webgl ? 'webgl-' : ''}${name}`;
const shot = (name) => browser.pixels(join(shots, `${tag(name)}.png`));
// where a point of the world lands on the screen
const at = async ([x, y, z]) => {
  await cmd(`point:${x},${y},${z}`);
  await sleep(150);
  return (await data('point')).split(',').map(Number);
};
// the brightness (linear, out of 255) and the colour (the mean rgb) round a point of a shot
const linear = (v) => Math.pow(v / 255, 2.2) * 255;
const spot = (img, [px, py], r = 6) => {
  if (!(px > r + 2 && py > r + 2 && px < img.width - r - 2 && py < img.height - r - 2)) return { bright: NaN, rgb: [0, 0, 0] };
  let sum = 0;
  const rgb = [0, 0, 0];
  let n = 0;
  for (let y = py - r; y <= py + r; y++) {
    for (let x = px - r; x <= px + r; x++) {
      const i = (y * img.width + x) * 4;
      sum += linear(img.rgba[i]) * 0.2126 + linear(img.rgba[i + 1]) * 0.7152 + linear(img.rgba[i + 2]) * 0.0722;
      for (let k = 0; k < 3; k++) rgb[k] += img.rgba[i + k];
      n++;
    }
  }
  return { bright: sum / n, rgb: rgb.map((v) => Math.round(v / n)) };
};
const hex = (rgb) => `#${rgb.map((v) => v.toString(16).padStart(2, '0')).join('')}`;
// how many pixels of the 3D view (or of `box`, [left, top, right, bottom]) are much brighter in
// `b` than in `a` (summed rgb up by `by`)
const VIEW = [270, 70, 1150, 850];
const brighter = (a, b, by = 60, box = VIEW) => {
  let n = 0;
  for (let y = Math.max(box[1], VIEW[1]); y < Math.min(box[3], VIEW[3]); y++) {
    for (let x = Math.max(box[0], VIEW[0]); x < Math.min(box[2], VIEW[2]); x++) {
      const i = (y * a.width + x) * 4;
      if (b.rgba[i] + b.rgba[i + 1] + b.rgba[i + 2] - (a.rgba[i] + a.rgba[i + 1] + a.rgba[i + 2]) > by) n++;
    }
  }
  return n;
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

// the well stands at (12, 6) on the map, its feet at that point; its system at the top of its
// ring (0.7 up) and the halo 0.4 over that, in the open under its roof (the model's roof starts
// 1.6 up): seen from the north, low, where the glow shows between the ring and the roof (from
// the south the house and the roof are in the way). The fireflies' box is centred on (18, 18).
const WELL_AT = [12, 6];
const WELL_VIEW = `view:${WELL_AT[0]},${WELL_AT[1]},6,180,25`;
const FLIES_VIEW = 'view:18,18,22,0,55';
// the spot read: the well's mouth (the motes and the halo, 1.1 up)
const SPOTS = { mouth: [WELL_AT[0], 1.1, WELL_AT[1]] };
// the game's own view of the well: the overworld camera, from the south, 58 degrees down
// (PLAY_DISTANCE 28, PLAY_PITCH 58, yaw 0 in crates/game/src/mapedit.rs), where the roof hides
// whatever sits under it; what it sees that the glow must carry: the grass a cell and a half
// south of the well's centre, the ring's top at its south, and the air just over the roof (the
// motes risen through it)
const GAME_VIEW = `view:${WELL_AT[0]},${WELL_AT[1]},28,0,58`;
const GAME = { grass: [WELL_AT[0], 0.05, WELL_AT[1] + 1.5], ring: [WELL_AT[0], 0.7, WELL_AT[1] + 0.7], roof: [WELL_AT[0], 2.5, WELL_AT[1]] };
// what the glow must add on each spot over the copy without it (linear brightness of 255, at
// its brightest over a few moments): each threshold about midway between what the records
// before the fix gave (the halo 1.6 up, inside the roof, its light 1.2 at most, the motes few
// and small) and what the fixed ones give (the halo 1.1 up in the open, its light 2.5 at range
// 6, the motes bigger and longer-lived), measured on both backends at Normal, 23:30:
//   `game`, the editor's view set to the game's camera: on WebGPU grass +37 before and +86
//   after, ring +44 and +81, the air over the roof +4 (+1 to +4 over several runs) and +57;
//   on WebGL 2 (no indirect light: the grass gains from the point light alone) grass +24 and
//   +55, ring +34 and +57, roof 0 and +69;
//   `world`, the same spots in the overworld, the camera on the walker beside the well (the
//   spots elsewhere on the screen, the motes' plume seen from further east: smaller gains):
//   on WebGPU grass +19 and +44, ring +44 and +81, roof +2 and +20; on WebGL 2 grass +13 and
//   +29, ring +34 and +57, roof +1 and +14; the grass again once every prop and building was
//   drawn toon (the cottage's roof edge, lit in steps now, at that spot in this view): +12.5
//   and +28.6 on WebGPU, +8.5 and +19.4 on WebGL 2;
//   `top`, the patch over the roof from straight above: 0 before on both, +49 (WebGPU) and
//   +55 (WebGL 2) after
const GAIN = webgl
  ? { game: { grass: 40, ring: 45, roof: 30 }, world: { grass: 14, ring: 45, roof: 7 }, top: 24 }
  : { game: { grass: 60, ring: 62, roof: 30 }, world: { grass: 20, ring: 62, roof: 11 }, top: 24 };
// the well from straight above (10 cells up, 85 degrees down): the roof hides whatever is under
// it, so only the motes risen through it (over its top, 2.2 up) can brighten the frame over it
const TOP_VIEW = `view:${WELL_AT[0]},${WELL_AT[1]},10,0,85`;
const TOP = [WELL_AT[0], 2.6, WELL_AT[1]];
// in the overworld the camera follows the walker: put down two cells and a half east of the
// well and three and a half south of it (`walkto`), off the spots' lines of sight (the
// see-through cone round the walker dithers what stands between it and the camera) and short
// of the well's own event cells (x 10 to 13, z 7 to 8: a dialog)
const WALK_AT = [14, 9];
// the editor open on `id`, at `hours`, the camera as given, settled: a screenshot and its spots
const openMap = async (id, hours) => {
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  await cmd(`map:${id}`);
  await browser.waitFor(`document.body.dataset.state === "maps" && document.body.dataset.map === ${JSON.stringify(id)} && document.body.dataset.loading === "0"`, { timeout: 90000, what: `the map ${id}` });
  await browser.waitFor('(document.body.dataset.layout ?? "") !== ""', { what: 'the panels laid out' });
  await sleep(1500);
  if ((await data('layout')).includes('assets=bottom')) await press('uiAssets');
  await cmd(`period:${hours}`);
  // still: no roaming creatures, no grid lines
  if ((await data('roaming')) !== '0' && (await data('roaming')) !== '') await press('uiCreatures');
  await browser.key('g');
  await sleep(500);
};
const look = async (name, view, setup = '') => {
  if (setup) await cmd(setup);
  await cmd(view);
  await sleep(3000);
  const pts = {};
  for (const [k, p] of Object.entries(SPOTS)) pts[k] = await at(p);
  await sleep(300);
  const img = await shot(name);
  const out = { img, alive: Number(await data('vfxalive')), systems: Number(await data('vfx')), lights: Number(await data('lights')) };
  for (const k of Object.keys(SPOTS)) out[k] = spot(img, pts[k]);
  console.log(`  ${name}: ${Object.keys(SPOTS).map((k) => `${k} ${out[k].bright.toFixed(1)} ${hex(out[k].rgb)}`).join(', ')}; ${out.alive} alive in ${out.systems} systems, ${out.lights} lights`);
  return out;
};
// the map open, seen from the game's own camera (the editor's view set to it, or none: the
// overworld's, on the walker): a screenshot and its three spots, each at its brightest over a
// few moments (the halo breathes over 4 s, the motes come and go)
const game = async (name, view = GAME_VIEW) => {
  if (view) await cmd(view);
  await sleep(3000);
  const pts = {};
  for (const [k, p] of Object.entries(GAME)) pts[k] = await at(p);
  await sleep(300);
  const out = {};
  for (let k = 0; k < 6; k++) {
    const img = k === 0 ? await shot(name) : await browser.pixels();
    for (const key of Object.keys(GAME)) {
      const s = spot(img, pts[key]);
      if (!out[key] || s.bright > out[key].bright) out[key] = s;
    }
    await sleep(500);
  }
  console.log(`  ${name}: ${Object.keys(GAME).map((k) => `${k} ${out[k].bright.toFixed(1)} ${hex(out[k].rgb)}`).join(', ')}`);
  return out;
};
// the glow read on the three spots against the copy without it: the grass south of the well
// lit by its light, the ring's top at its south lit teal, the air over the roof brighter (the
// motes risen through it), each by its margin (`gain`)
const glows = (what, well, plain, gain) => {
  check(`${what} the grass south of the well is lit by the glow (against the copy without it)`, well.grass.bright > plain.grass.bright + gain.grass, `${well.grass.bright.toFixed(1)} ${hex(well.grass.rgb)} against ${plain.grass.bright.toFixed(1)} ${hex(plain.grass.rgb)}: +${(well.grass.bright - plain.grass.bright).toFixed(1)} of the ${gain.grass} asked`);
  check("  the ring's top at its south lit, teal", well.ring.bright > plain.ring.bright + gain.ring && well.ring.rgb[1] > well.ring.rgb[0] + 10 && well.ring.rgb[2] > well.ring.rgb[0] + 10, `${well.ring.bright.toFixed(1)} ${hex(well.ring.rgb)} against ${plain.ring.bright.toFixed(1)} ${hex(plain.ring.rgb)}: +${(well.ring.bright - plain.ring.bright).toFixed(1)} of the ${gain.ring} asked`);
  check('  the air over the roof brighter (the motes risen through it)', well.roof.bright > plain.roof.bright + gain.roof, `${well.roof.bright.toFixed(1)} ${hex(well.roof.rgb)} against ${plain.roof.bright.toFixed(1)} ${hex(plain.roof.rgb)}: +${(well.roof.bright - plain.roof.bright).toFixed(1)} of the ${gain.roof} asked`);
};
// the map open, seen from straight above the well: the patch over its roof (wide: the motes
// drift) at its brightest over a few moments, a screenshot, and its frames kept for a count of
// the roof's pixels lit against another's
const top = async (name) => {
  await cmd(TOP_VIEW);
  await sleep(3000);
  const p = await at(TOP);
  await sleep(300);
  let best = { bright: -1, rgb: [0, 0, 0] };
  const frames = [];
  for (let k = 0; k < 6; k++) {
    const img = k === 0 ? await shot(name) : await browser.pixels();
    frames.push(img);
    const s = spot(img, p, 20);
    if (s.bright > best.bright) best = s;
    await sleep(500);
  }
  console.log(`  ${name}: over the roof ${best.bright.toFixed(1)} ${hex(best.rgb)}`);
  return { ...best, at: p, frames };
};
// the roof's pixels (a box round where its top is on the screen) lit in the brightest of
// `well`'s frames against the first of `plain`'s
const roofLit = (plain, well) => {
  const [px, py] = well.at;
  const box = [px - 100, py - 100, px + 100, py + 100];
  return Math.max(...well.frames.map((f) => brighter(plain.frames[0], f, 40, box)));
};
// the overworld at night on `id`, the walker put down beside the well: the three spots from
// the game's own camera there
const world = async (id, name) => {
  await cmd(`time:23:30;explore:${id}`);
  await browser.waitFor('document.body.dataset.state === "explore" && document.body.dataset.walker !== undefined && document.body.dataset.walker !== ""', { timeout: 90000, what: `the overworld on ${id}` });
  await sleep(3000);
  await cmd(`walkto:${WALK_AT[0]},${WALK_AT[1]}`);
  const stood = await until('walker', (v) => v === `${WALK_AT[0]},${WALK_AT[1]}`);
  check(`  the walker put down beside the well on ${id}`, stood === `${WALK_AT[0]},${WALK_AT[1]}`, `at ${stood}`);
  await sleep(1500);
  return game(name, null);
};

try {
  await browser.viewport(1400, 900);
  if (webgl) await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: "Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined, configurable: true });" });
  await browser.goto(url);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: webgl ? 420000 : 90000, what: 'the menu' });
  check(webgl ? 'on WebGL 2' : 'on WebGPU', webgl !== /webgpu/i.test(await data('backend')), await data('backend'));
  await cmd('particles:normal;indirect:on;pixelation:off');

  // 1. the control: the meadow without its effects, at night, the well and the fireflies' field
  await openMap(PLAIN, '23:30');
  check("the editor's time at 23:30", (await data('hours')) === '23:30', await data('hours'));
  const plainWell = await look('control-well', WELL_VIEW);
  check('the copy without effects plays none', plainWell.systems === 0 && plainWell.alive === 0, `${plainWell.systems} systems, ${plainWell.alive} alive`);
  // (the map's own lamps in that view: the particle lights come on top of them)
  const lamps = plainWell.lights;
  const plainGame = await game('control-game-well');
  const plainTop = await top('control-top-well');
  await cmd(FLIES_VIEW);
  await sleep(2500);
  const plainField = await shot('control-field');

  // 2. the map as committed, at night: both placed systems spawn and live, their lights on
  await openMap(MAP, '23:30');
  const placed = await until('vfxplaced', (v) => Number(v) >= 2);
  check('the map and its well place their systems (fireflies and the well glow)', Number(placed) === 2 && Number(await data('vfx')) === 2, `${placed} placed, ${await data('vfx')} systems`);
  // the copy without effects opened after it, in the same page (back to the menu, a fresh
  // editor on the copy, as `map:` opens one): the page's count says none placed, not the
  // meadow's 2 it once kept; then the meadow again for what follows
  await cmd('back');
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 60000, what: 'the menu after the meadow' });
  await cmd(`map:${PLAIN}`);
  await browser.waitFor(`document.body.dataset.state === "maps" && document.body.dataset.map === ${JSON.stringify(PLAIN)} && document.body.dataset.loading === "0"`, { timeout: 90000, what: `the map ${PLAIN} after the meadow` });
  const placedAfter = await until('vfxplaced', (v) => v === '0');
  check('the copy without effects after the meadow: none placed', placedAfter === '0' && Number(await data('vfx')) === 0, `${placedAfter} placed, ${await data('vfx')} systems`);
  await openMap(MAP, '23:30');
  await until('vfxplaced', (v) => Number(v) >= 2);
  const night = await look('night-well', WELL_VIEW);
  check('  alive at night', night.alive > 20, `${night.alive} alive`);
  check(`  their lights drawn (the halo, the pulses) on top of the map's ${lamps}: within the Normal budget of 4`, night.lights > lamps && night.lights - lamps <= 4, `${night.lights} lights`);
  // the glow at the well's mouth, between the ring and the roof: its motes and halo come and
  // go (the halo breathes over 4 s), so the brightest of a few moments
  const mouthOver = async (name) => {
    let best = { bright: -1, rgb: [0, 0, 0] };
    const p = await at(SPOTS.mouth);
    for (let k = 0; k < 6; k++) {
      const s = spot(k === 0 ? (await shot(`${name}-moments`)) : await browser.pixels(), p);
      if (s.bright > best.bright) best = s;
      await sleep(500);
    }
    return best;
  };
  const mouth = await mouthOver('night-well');
  check("the well's mouth glows between the ring and the roof (against the copy without the glow)", mouth.bright > plainWell.mouth.bright + 8, `${mouth.bright.toFixed(1)} ${hex(mouth.rgb)} at its brightest against ${plainWell.mouth.bright.toFixed(1)} ${hex(plainWell.mouth.rgb)}`);
  check('  teal, as its Tint says', mouth.rgb[1] > mouth.rgb[0] + 10 && mouth.rgb[2] > mouth.rgb[0] + 10, hex(mouth.rgb));
  // 2a. from the game's own camera (from the south, 58 degrees down) nothing under the roof
  // shows: the glow must read on the grass south of the well (its light), on the ring's top at
  // its south (lit teal) and in the air over the roof (the motes), against the copy without it,
  // each by the margin the records before the fix never gave
  const gameWell = await game('game-well');
  glows("from the game's camera", gameWell, plainGame, GAIN.game);
  // from straight above, the roof hides the halo and its light: the motes risen through it
  // brighten the frame over it
  const topWell = await top('top-well');
  check('from straight above the frame over the roof is brighter (the motes risen through it)', topWell.bright > plainTop.bright + GAIN.top, `${topWell.bright.toFixed(1)} ${hex(topWell.rgb)} against ${plainTop.bright.toFixed(1)} ${hex(plainTop.rgb)}: +${(topWell.bright - plainTop.bright).toFixed(1)} of the ${GAIN.top} asked; ${roofLit(plainTop, topWell)} pixels of the roof lit`);

  // 2b. the same system in the open (spawned by hand on the meadow's grass, as its record is):
  // the halo shines and the frame over it is brighter (the bloom); the ground beside it is lit
  // by its light (both backends); on WebGPU the emissive glow lights it further (brighter with
  // the indirect light on than off); on WebGL 2 the indirect light changes nothing
  // (open grass east of the big trees, west of the garden's fence)
  const [OX, OZ] = [27.5, 15.5];
  const OPEN_VIEW = `view:${OX},${OZ + 1.5},9,0,35`;
  const OPEN = { halo: [OX, 0.6, OZ], over: [OX, 1.6, OZ], beside: [OX + 2, 0.05, OZ], far: [OX - 3, 0.05, OZ + 2] };
  const open = async (name, setup) => {
    await cmd('vfx:off');
    if (setup) await cmd(setup);
    await cmd(OPEN_VIEW);
    await sleep(3000);
    const pts = {};
    for (const [k, p] of Object.entries(OPEN)) pts[k] = await at(p);
    await sleep(300);
    const img = await shot(name);
    const out = { lights: Number(await data('lights')) };
    for (const k of Object.keys(OPEN)) out[k] = spot(img, pts[k]);
    console.log(`  ${name}: ${Object.keys(OPEN).map((k) => `${k} ${out[k].bright.toFixed(1)} ${hex(out[k].rgb)}`).join(', ')}; ${out.lights} lights`);
    return out;
  };
  const none = await open('open-none', '');
  const glow = await open('open-well-glow', `vfx:well_glow@${OX},${OZ}`);
  check('the well glow spawned in the open: its halo shines', glow.halo.bright > none.halo.bright + 15 && glow.halo.rgb[1] > glow.halo.rgb[0] + 10, `${glow.halo.bright.toFixed(1)} ${hex(glow.halo.rgb)} against ${none.halo.bright.toFixed(1)} without it`);
  check('  the frame over it brighter (the bloom)', glow.over.bright > none.over.bright + 1, `${glow.over.bright.toFixed(1)} against ${none.over.bright.toFixed(1)}`);
  const farAdded = Number.isNaN(glow.far.bright - none.far.bright) ? 0 : glow.far.bright - none.far.bright;
  check('  the ground beside it lit by its light', glow.beside.bright > none.beside.bright + 1 && glow.beside.bright - none.beside.bright > farAdded + 1, `${glow.beside.bright.toFixed(1)} against ${none.beside.bright.toFixed(1)} without it; far off ${glow.far.bright.toFixed(1)} against ${none.far.bright.toFixed(1)}`);
  const unlit = await open('open-well-glow-indirect-off', `indirect:off;vfx:well_glow@${OX},${OZ}`);
  await cmd('indirect:on;vfx:off');
  if (!webgl) {
    check('  on WebGPU the glow lights the ground further (brighter with the indirect light on than off)', glow.beside.bright > unlit.beside.bright + 0.5, `${glow.beside.bright.toFixed(1)} against ${unlit.beside.bright.toFixed(1)} with the indirect light off`);
  } else {
    check('  on WebGL 2 the indirect light changes nothing, and nothing fails', Math.abs(glow.beside.bright - unlit.beside.bright) < 2 && (await data('state')) === 'maps', `${glow.beside.bright.toFixed(1)} against ${unlit.beside.bright.toFixed(1)} with the indirect light off`);
  }
  await sleep(1500);
  await cmd(FLIES_VIEW);
  await sleep(3000);
  const field = await shot('night-fireflies');
  const flies = brighter(plainField, field);
  check('fireflies over the meadow at night (pixels lit against the copy without them)', flies > 60, `${flies} pixels lit`);

  // 3. by day: the lights are night-only, the fireflies gone (the well's motes stay)
  await cmd('period:12:00');
  await sleep(7000);
  const day = await look('day-well', WELL_VIEW);
  check('by day no particle light', day.lights === 0, `${day.lights} lights`);
  check('  fewer particles (the fireflies spawn by night alone)', day.alive < night.alive * 0.6 && day.alive > 0, `${day.alive} alive by day, ${night.alive} at night`);
  await cmd(FLIES_VIEW);
  await sleep(2500);
  await shot('day-fireflies');

  // 4. the Particles budget, from the page: few against many
  await cmd('period:23:30;particles:few');
  await sleep(8000);
  const few = { alive: Number(await data('vfxalive')), lights: Number(await data('lights')) };
  await cmd('particles:many');
  await sleep(8000);
  const many = { alive: Number(await data('vfxalive')), lights: Number(await data('lights')) };
  await cmd('particles:normal');
  check('Particles: Few spawns far fewer than Many', few.alive > 0 && few.alive < many.alive * 0.6, `${few.alive} alive at Few, ${many.alive} at Many`);
  check(`  and the particle lights within each one's budget (1, 8) on top of the map's ${lamps}`, few.lights - lamps <= 1 && many.lights - lamps <= 8 && many.lights >= few.lights, `${few.lights} lights at Few, ${many.lights} at Many`);
  const fps = Number(await data('fps'));
  check('the frame keeps up', fps >= 20, `${fps} fps`);

  // 5. the Timeline panel on Glow Dance plays its vfx clip
  await press('uiAbilities', 800);
  await press('uiAbility_glow_dance', 600);
  check('Glow Dance picked in the Abilities window', (await until('ability', (v) => v === 'glow_dance')) === 'glow_dance', await data('ability'));
  await press('uiEditTimeline', 800);
  check('  its timeline shown', (await until('timeline', (v) => v === 'glow_dance')) === 'glow_dance', `${await data('timeline')}, ${await data('clips')} clips`);
  await press('uiAbilities', 600);
  // the stand-in user where the view looks: the open grass east of the big trees
  await cmd('view:27.5,15.5,8,0,30');
  await sleep(800);
  await press('uiStandHere', 500);
  await press('uiTimelinePlay', 300);
  const tlAlive = Number(await until('tlvfxalive', (v) => Number(v) > 0, 6000));
  check('  played: particles alive in the Timeline\'s systems', tlAlive > 0, `${tlAlive} alive, t ${await data('tlt')}`);
  await sleep(500);
  await shot('timeline');
  await press('uiTimelinePlay', 300);
  await press('uiTimeline', 600);

  // 6. the Options screen's Particles row (Graphics, Quality): Few picked and kept
  await cmd('back');
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 60000, what: 'the menu again' });
  await sleep(1000);
  await press('uiOptions', 800);
  await press('uiTab_Graphics', 600);
  if (!(await data('uiParticles_Few'))) await press('uiSection_Quality', 600);
  await press('uiParticles_Few', 500);
  await shot('options');
  await press('uiOptionsDone', 800);
  check('the Options row Particles: Few picked and kept', (await data('keptoptions')).includes('"particles":"few"'), await data('keptoptions'));
  await cmd('particles:normal');

  // 7. the overworld at night: first the copy without effects, the walker put down beside the
  // well and the three spots read from the game's own camera there; then the map as committed:
  // the placed systems play, the glow reads on the same spots, and the pixelation off and on
  const plainWorld = await world(PLAIN, 'control-explore-well');
  await cmd('back');
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 60000, what: 'the menu after the copy' });
  await sleep(1000);
  const worldWell = await world(MAP, 'explore-well');
  const worldPlaced = await until('vfxplaced', (v) => Number(v) >= 2);
  const worldAlive = Number(await until('vfxalive', (v) => Number(v) > 0));
  check('in the overworld at night the map plays its systems', Number(worldPlaced) === 2 && worldAlive > 0, `${worldPlaced} placed, ${worldAlive} alive, the walker at ${await data('walker')}`);
  glows('  and there, from the game\'s camera,', worldWell, plainWorld, GAIN.world);
  const smooth = await shot('explore');
  await cmd('pixelation:0.35');
  await sleep(1500);
  const pixels = await shot('explore-pixelation');
  check('the pixelation on (0.35)', (await data('retro')).startsWith('0.35'), await data('retro'));
  check('  big pixels indeed', blocky(pixels) > blocky(smooth) + 0.2, `${(blocky(pixels) * 100).toFixed(0)}% of pixels as their neighbour, ${(blocky(smooth) * 100).toFixed(0)}% without`);
  await cmd('pixelation:off');
  await cmd('back');
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 60000, what: 'the menu once more' });

  // 8. a battle, the player's side played by hand: Glow Dance's own system spawned on the stage
  // (as the move's clip spawns it, with the clip's parameters) plays there; then, once it is
  // over, the move picked from the battle menu as a player does (Fight, the first move, its
  // target, as tools/timelinebattle.mjs picks one): its timeline plays and its system lives on
  // the stage (the AI, left to itself, prefers the basic attack)
  await browser.click(700, 450); // the canvas has the keys
  await cmd('auto:0;text:fast;time:23:30;start:route_1_wild');
  const state = await until('state', (v) => v === 'battle' || v === 'error', 60000);
  check('the wild battle staged', state === 'battle', `${state} ${await data('error')}`);
  const menu = await until('menu', (v) => v === 'open', 60000);
  await sleep(500);
  await cmd('vfx:glow_dance&Colour=#ffe27a&Size=1');
  const stageAlive = Number(await until('vfxalive', (v) => Number(v) > 3, 4000));
  check("Glow Dance's system spawned on the battle stage plays", stageAlive > 3 && Number(await data('vfx')) >= 1, `${stageAlive} alive in ${await data('vfx')} systems`);
  await shot('battle-spawned');
  const over = await until('vfxalive', (v) => Number(v) === 0, 8000);
  await browser.key('ArrowDown');
  await browser.key('z');
  await sleep(250);
  await browser.key('z');
  await sleep(250);
  await browser.key('z');
  let played = '';
  let alive = 0;
  let first = 0;
  let taken = false;
  const end = Date.now() + 20000;
  while (Date.now() < end && !(played && taken) && (await data('state')) === 'battle') {
    const p = await data('playing');
    if (p.startsWith('glow_dance')) played = p;
    const n = played ? Number(await data('vfxalive')) : 0;
    if (n > 0 && !first) first = Date.now();
    alive = Math.max(alive, n);
    // (the picture half a second into it: the motes risen, the core still there)
    if (first && Date.now() - first > 400 && !taken) {
      await shot('battle');
      taken = true;
    }
    await sleep(100);
  }
  check('Glow Dance picked from the battle menu: its timeline plays', played.startsWith('glow_dance'), `${played || 'nothing'} (the menu ${menu || 'never open'}, ${over} alive before it, round ${await data('round')})`);
  check('  its system alive on the stage', alive > 0, `${alive} alive at most`);
  check('no error in the page', browser.errors.length === 0, browser.errors.slice(0, 3).join(' | '));
} catch (e) {
  check('ran to its end', false, e.message);
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
