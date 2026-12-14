// Made-up maps of water, shared by the checks that measure it (watercheck.mjs) and the frame
// time on them (perf.mjs map=floor_test): served in the bundle, nothing written.

// the water over its floor: columns going down from a sandy beach (x 0-3, level 0) through
// water right at its surface (x 4-7, level 0), two columns each at -1 ... -7 (x 8-21), then -8;
// the sea (oceanic) in rows 0-11, then a sea of -8 with an Abyss in it (x 14-23, z 13-18), grass
// (z 20-23), a lake (inland) at the same levels in rows 24-37 (x 4-27), grass round it
const NEGATIVE = '!#$%&()*+,-/:;<=>?@[';
const floorLevel = (x) => (x < 8 ? 0 : x < 22 ? -(Math.floor((x - 8) / 2) + 1) : -8);
export const floorMap = { id: 'floor_test', name: 'Floor test', width: 32, height: 40, legend: { g: 'grass', s: 'sand', o: 'ocean', w: 'water' }, terrain: [], levels: [] };
for (let z = 0; z < floorMap.height; z++) {
  let t = '';
  let l = '';
  for (let x = 0; x < floorMap.width; x++) {
    let [c, lv] = ['g', '0'];
    const sunk = (v) => (v < 0 ? NEGATIVE[-v - 1] : '0');
    if (x < 4 && (z < 20 || z >= 22)) c = 's';
    else if (z < 12) [c, lv] = ['o', sunk(floorLevel(x))];
    else if (z < 20) [c, lv] = ['o', x >= 14 && x <= 23 && z >= 13 && z <= 18 ? '~' : sunk(-8)];
    else if (z >= 24 && z <= 37 && x <= 27) [c, lv] = ['w', sunk(floorLevel(x))];
    t += c;
    l += lv;
  }
  floorMap.terrain.push(t);
  floorMap.levels.push(l);
}

// the maps by id, for a check that serves one of them
export const waterMaps = { floor_test: floorMap };
