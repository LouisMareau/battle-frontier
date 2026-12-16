// The encounters the checks play, found in the content by what they are (so the scripts
// name none): both spaces' records, the game's own over placeholders with the same id, and
// only those a battle can be staged for (their region's battle map is there).
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));

/// A collection's records of both spaces by id (the game's own win), each with its space.
function records(collection) {
  const all = new Map();
  for (const space of ['temporary', 'content']) {
    const dir = join(root, space, 'data', collection);
    if (!existsSync(dir)) continue;
    for (const f of readdirSync(dir).filter((f) => f.endsWith('.json'))) {
      const r = JSON.parse(readFileSync(join(dir, f), 'utf8'));
      all.set(r.id, { ...r, space });
    }
  }
  return [...all.values()];
}

export function encounters() {
  // a battle loads its region's map, <space>/assets/maps/<map>/scene.json (the game's
  // App::start): an encounter of a region without one can't be played
  const staged = new Set(records('regions').filter((r) => r.map && existsSync(join(root, r.space, 'assets', 'maps', r.map, 'scene.json'))).map((r) => r.id));
  return records('encounters')
    .filter((e) => staged.has(e.region))
    .sort((a, b) => (a.order ?? 0) - (b.order ?? 0) || a.id.localeCompare(b.id));
}

/// The first encounter of a kind ("gym", "wild", "trainer"), the nth one if asked, with a
/// battle size if asked.
export function pick(kind, { nth = 0, size } = {}) {
  const list = encounters().filter((e) => e.kind === kind && (size === undefined || e.size === size));
  return list[nth]?.id;
}
