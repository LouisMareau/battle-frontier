// The solver's benchmark in the built site (WebAssembly): each spec of
// crates/world/tests/fixtures/wfc_bench.json sent to the game (the `wfcbench:` command), solved
// there by the same code as natively (`cargo test --release -p engine-world --test wfc_bench
// -- --ignored --nocapture`), timed by the page's clock, its report read back from the
// `wfcbench` hook and printed as a table row. Measures, checks nothing but that every spec
// answered. A spec at a time (a long one holds the page: its answer may take minutes):
//     node tools/wfcbench.mjs [only=TEXT]   (only the specs whose name has TEXT)
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const opt = Object.fromEntries(process.argv.slice(2).filter((a) => a.includes('=')).map((a) => a.split(/=(.*)/s).slice(0, 2)));
const { specs } = JSON.parse(readFileSync(join(root, 'crates', 'world', 'tests', 'fixtures', 'wfc_bench.json'), 'utf8'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;

const server = await serve(0);
const browser = await Browser.launch({ width: 1200, height: 800, port: 9537, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
try {
  await browser.goto(`http://localhost:${server.address().port}/index.html`);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 120000, what: 'the menu' });
  console.log(`| spec | runs | solved | contradiction | budget | ms mean | ms max | steps | backtracks | restarts | ns/step |`);
  console.log(`| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |`);
  for (const spec of specs.filter((s) => !opt.only || s.name.includes(opt.only))) {
    await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(`wfcbench:${JSON.stringify(spec)}`)}, true)`);
    const end = Date.now() + 600000;
    let answer = '';
    while (Date.now() < end && !answer.startsWith(`${spec.name}|`)) {
      await sleep(200);
      answer = await browser.evaluate('document.body.dataset.wfcbench ?? ""').catch(() => '');
    }
    const body = answer.startsWith(`${spec.name}|`) ? answer.slice(spec.name.length + 1) : '';
    if (!body.startsWith('{')) {
      console.log(`| ${spec.name} | no answer: ${JSON.stringify(body.slice(0, 120))} |`);
      failed++;
      continue;
    }
    const r = JSON.parse(body);
    console.log(`| ${r.name} | ${r.runs} | ${r.solved} | ${r.contradiction} | ${r.budget} | ${r.ms_mean.toFixed(2)} | ${r.ms_max.toFixed(2)} | ${r.steps} | ${r.backtracks} | ${r.restarts} | ${r.ns_per_step.toFixed(0)} |`);
  }
  if (browser.errors.length) console.log('page errors (not counted):\n' + browser.errors.join('\n'));
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} without an answer` : 'all answered');
process.exit(failed ? 1 : 0);
