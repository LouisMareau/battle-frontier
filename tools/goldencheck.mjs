// The solver's golden cases laid in the built site (WebAssembly) come out exactly as pinned:
// each case of crates/world/tests/fixtures/wfc_golden.json (a floors-style problem and its
// seed) is sent to the game (the `wfcgolden:` command), laid there by the same code as in
// `cargo test` (tests/golden.rs), and its lines read back from the `wfcgolden` hook. The two
// checks compare with the same expected lines, so a target that lays otherwise fails one of
// them. Another fixture (a planted one, to see it fail): fixture=PATH. Exits 1 when a case
// differs.
//     node tools/goldencheck.mjs [fixture=PATH]
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { Browser } from './cdp.mjs';
import { serve } from './serve.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const opt = Object.fromEntries(process.argv.slice(2).filter((a) => a.includes('=')).map((a) => a.split(/=(.*)/s).slice(0, 2)));
const fixture = opt.fixture ?? join(root, 'crates', 'world', 'tests', 'fixtures', 'wfc_golden.json');
const golden = JSON.parse(readFileSync(fixture, 'utf8'));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0;
const check = (what, ok, detail = '') => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? `: ${detail}` : ''}`);
  if (!ok) failed++;
};

const server = await serve(0);
const browser = await Browser.launch({ width: 1200, height: 800, port: 9535, profiles: join(root, 'build', 'chrome'), args: ['--ignore-gpu-blocklist', '--use-angle=d3d11', '--enable-unsafe-webgpu'] });
try {
  await browser.goto(`http://localhost:${server.address().port}/index.html`);
  await browser.waitFor('document.body.dataset.state === "menu"', { timeout: 120000, what: 'the menu' });
  console.log(`fixture: ${fixture}`);
  for (const { name, case: c, expected } of golden.cases) {
    await browser.evaluate(`(document.body.dataset.cmd = ${JSON.stringify(`wfcgolden:${JSON.stringify(c)}`)}, true)`);
    let answer = '';
    for (let i = 0; i < 100 && !answer.startsWith(`${name}|`); i++) {
      await sleep(100);
      answer = await browser.evaluate('document.body.dataset.wfcgolden ?? ""');
    }
    const lines = answer.startsWith(`${name}|`) ? answer.slice(name.length + 1).split(';').filter((l) => l) : [];
    const first = lines.findIndex((l, i) => l !== expected[i]);
    const at = first >= 0 ? first : lines.length === expected.length ? -1 : Math.min(lines.length, expected.length);
    check(`${name}: laid in WebAssembly as pinned (${expected.length} lines)`, at < 0,
      at < 0 ? `${lines.length} lines, the same` : `line ${at}: laid ${JSON.stringify(lines[at] ?? null)}, pinned ${JSON.stringify(expected[at] ?? null)} (${lines.length} laid${answer.startsWith(`${name}|`) ? '' : `, answer ${JSON.stringify(answer.slice(0, 120))}`})`);
  }
  if (browser.errors.length) console.log('page errors (not counted):\n' + browser.errors.join('\n'));
} finally {
  await browser.close();
  server.close();
}
console.log(failed ? `${failed} failed` : 'all good');
process.exit(failed ? 1 : 0);
