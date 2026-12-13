// The solver's whole check, before a pull request that touches crates/world solving or a kit:
// 1. the fuzz and regression harness (crates/world/tests/wfc_fuzz.rs: random edits of blocks
//    and strokes on random maps, the volume_*, curves_styles and detail_edits specs, every
//    result checked, held to the limits committed in tests/fixtures/wfc_thresholds.json), its
//    table printed;
// 2. the walkability oracle: WorldMap::unreached_floors against the solver's connectivity over
//    every committed map and random block maps (tests/walk_oracle.rs), and against a walk of
//    its own (the engine-world test walkability_agrees_with_unreached_floors);
// 3. the golden cases (tests/fixtures/wfc_golden.json: floors, the block house's volumes, a
//    yard's strokes, the block house's detail) laid natively (tests/golden.rs) and in the built
//    site (tools/goldencheck.mjs, WebAssembly): the same lines on both targets;
// 4. constraints as data (tests/declared_constraints.rs): a kit whose records declare a count
//    and a walk, read from disk, grown from blocks then laid again round an edit, its counts
//    and walkways kept and the map outside the window untouched, or nothing laid (D2).
// cargo test runs 1 to 4's native parts in CI too; the site part needs a build (trunk build
// --release) and Chrome, so it's here only. native: skip the site. fixture=PATH: another golden
// fixture for both (a planted one, to see them fail). Prints each part's time; exits 1 when a
// part fails.
//     node tools/wfccheck.mjs [native] [fixture=PATH]
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const args = process.argv.slice(2);
const opt = Object.fromEntries(args.filter((a) => a.includes('=')).map((a) => a.split(/=(.*)/s).slice(0, 2)));
const native = args.includes('native');
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

/** Runs a command in the project, its output shown; whether it passed, and its seconds. */
function run(what, cmd, argv, env = {}) {
  const started = Date.now();
  const r = spawnSync(cmd, argv, { cwd: root, encoding: 'utf8', env: { ...process.env, ...env }, maxBuffer: 64 << 20 });
  const secs = (Date.now() - started) / 1000;
  const out = `${r.stdout ?? ''}${r.stderr ?? ''}`;
  const ok = r.status === 0;
  if (!ok) console.log(out.split('\n').filter((l) => /FAIL|panicked|error|assert|left|right|over its limit|invalid/.test(l)).slice(0, 40).join('\n') || out.slice(-4000));
  check(`${what} (${secs.toFixed(1)} s)`, ok, r.error ? String(r.error) : '');
  return { ok, out, secs };
}

if (opt.fixture) opt.fixture = resolve(opt.fixture);
const golden = opt.fixture ? { WFC_GOLDEN: opt.fixture } : {};
// built once first, so the parts' times are the tests' own
run('engine-world tests built', 'cargo', ['test', '-p', 'engine-world', '--no-run']);
const fuzz = run('fuzz harness within its committed limits', 'cargo', ['test', '-p', 'engine-world', '--test', 'wfc_fuzz', '--', '--nocapture'], { WFC_FUZZ_REPORT: '1' });
for (const line of fuzz.out.split('\n').filter((l) => /^(volume|curves|detail)_\w+\s+edits|^fuzz:/.test(l))) console.log(`     ${line.trim()}`);
run('walkability oracle against the solver\'s connectivity', 'cargo', ['test', '-p', 'engine-world', '--test', 'walk_oracle']);
run('walkability against a walk of its own', 'cargo', ['test', '-p', 'engine-world', '--lib', 'walkability_agrees_with_unreached_floors']);
run('golden cases laid natively as pinned', 'cargo', ['test', '-p', 'engine-world', '--test', 'golden'], golden);
run('constraints declared in data kept through growth and D2', 'cargo', ['test', '-p', 'engine-world', '--test', 'declared_constraints']);
if (native) {
  console.log('skip the golden cases in the built site (native)');
} else {
  const site = run('golden cases laid in WebAssembly as pinned', process.execPath, ['tools/goldencheck.mjs', ...(opt.fixture ? [`fixture=${opt.fixture}`] : [])]);
  for (const line of site.out.split('\n').filter((l) => /^(ok|FAIL) /.test(l))) console.log(`     ${line.trim()}`);
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
