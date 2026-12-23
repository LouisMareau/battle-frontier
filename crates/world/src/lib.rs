//! Maps as the engine works on them: the content's map record decoded into a grid (a
//! terrain and a level per cell, tree areas), what stands on it, the trees the engine
//! places, which cells block, and the geometry to draw it all (`mesh`).

pub mod anim;
pub mod auto_detail;
pub mod bake;
pub mod buildings;
pub mod curves;
pub mod detail_layer;
pub mod detail_rules;
pub mod dive;
pub mod events;
pub mod floors;
pub mod fx;
pub mod timeline;
pub mod gltf_in;
pub mod gltf_out;
pub mod golden;
pub mod grass;
pub mod kit;
pub mod laid;
pub mod lights;
pub mod meadow;
pub mod mesh;
pub mod module_rename;
pub mod railings;
pub mod ramps;
pub mod solve_report;
pub mod sounds;
pub mod spawn;
pub mod stroke_ground;
pub mod stroke_layer;
pub mod templates;
pub mod trees;
pub mod vfx_places;
pub mod vfx_sim;
pub mod volume;
pub mod water;
pub mod wfc;
pub mod wfc_bench;
pub mod wfc_fuzz;

/// How many times the solvers have run (wave function collapse: `floors::lay`,
/// `railings::collapse`), for the tests that check where they run: a floor laid or a railing
/// put together once each count one, whatever came of it. Only ever counted up.
pub mod solves {
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub static FLOORS: AtomicUsize = AtomicUsize::new(0);
    pub static RAILINGS: AtomicUsize = AtomicUsize::new(0);
    /// every solve of the shared solver core (each `Solver` made): floors, railings, blocks,
    /// strokes, each window of a re-solve
    pub static WFC: AtomicUsize = AtomicUsize::new(0);

    /// (floors laid, railings put together) so far.
    pub fn so_far() -> (usize, usize) {
        (FLOORS.load(Ordering::Relaxed), RAILINGS.load(Ordering::Relaxed))
    }

    /// The shared solver's runs so far, whatever layer they were for.
    pub fn wfc() -> usize {
        WFC.load(Ordering::Relaxed)
    }
}

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};

use content::{side_step, Actor, Ambience, Building, Cells, Chunk, Content, Event, Level, Map, MapVfx, Placed, Ramp, SpawnLink, TreeArea, Void, Zone};

/// Whether two runs of cells are the same: a big map's rows are looked over after each edit
/// for what changed, so eight bytes at a time.
pub fn same<T: bytemuck::Pod>(a: &[T], b: &[T]) -> bool {
    let (a, b): (&[u8], &[u8]) = (bytemuck::cast_slice(a), bytemuck::cast_slice(b));
    let ((ca, ra), (cb, rb)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    ca.len() == cb.len() && ra == rb && ca.iter().zip(cb).all(|(x, y)| u64::from_ne_bytes(*x) == u64::from_ne_bytes(*y))
}

/// A quick hasher (FxHash's mix), for the digests of a big map's cells and props and for
/// looking up a prop's record for each of them: SipHash's care (against keys picked to
/// collide) isn't needed there.
#[derive(Clone, Copy, Default)]
pub struct Quick(pub u64);

impl Quick {
    fn mix(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.mix(u64::from_le_bytes(b));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.mix(n as u64);
    }

    fn write_u16(&mut self, n: u16) {
        self.mix(n as u64);
    }

    fn write_u32(&mut self, n: u32) {
        self.mix(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        self.mix(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.mix(n as u64);
    }
}

/// A map looked up with `Quick`.
pub type QuickMap<K, V> = HashMap<K, V, BuildHasherDefault<Quick>>;

/// A map, decoded. Cells are row by row, north first: index = z * width + x.
#[derive(Clone, Debug)]
pub struct WorldMap {
    pub id: String,
    pub name: String,
    pub region: Option<String>,
    pub width: usize,
    pub height: usize,
    /// terrain ids, by index (what `terrain` holds)
    pub terrains: Vec<String>,
    pub terrain: Vec<u16>,
    pub level: Vec<Level>,
    /// open space dug under the cells' tops, few and sorted (`Void::key`): what
    /// `normalize_voids` keeps them as
    pub voids: Vec<Void>,
    /// 0: none, else 1 + the index in `tree_areas`
    pub area: Vec<u8>,
    pub tree_areas: Vec<TreeArea>,
    pub props: Vec<Placed>,
    pub buildings: Vec<Building>,
    /// rows of cells along the top of a step, going down a level (`ramps`)
    pub ramps: Vec<Ramp>,
    /// cells laid with flooring out of doors: each one's tile and turn (`floors`)
    pub floors: Vec<content::CellTile>,
    /// jumps between two cells with one between them (`jumps`)
    pub jumps: Vec<content::Jump>,
    /// the solver's lists, in map cells (`Map::blocks`, `strokes`, `modules`, `wfc`): kept as
    /// read and saved back; the modules are drawn as laid, never solved again
    pub blocks: Vec<content::Block>,
    pub strokes: Vec<content::Stroke>,
    pub modules: Vec<content::ModulePut>,
    /// the ground under paths and rivers as it was before them (`Map::under`, `strokes`),
    /// sorted by `Under::key`
    pub under: Vec<content::Under>,
    /// the doors and windows put at a point on a wall face (`Map::wall_openings`), in map
    /// cells, sorted by `WallOpening::key`; a block put or taken out takes those whose wall it
    /// covers or removes (`prune_openings`)
    pub wall_openings: Vec<content::WallOpening>,
    pub wfc: BTreeMap<String, content::Wfc>,
    /// 0: none, else 1 + the index in `zones`
    pub zone: Vec<u8>,
    pub zones: Vec<Zone>,
    pub links: Vec<SpawnLink>,
    pub actors: Vec<Actor>,
    pub events: Vec<Event>,
    pub ambience: Vec<Ambience>,
    /// the particle systems the place plays of itself
    pub vfx: Vec<MapVfx>,
    /// the props that are doors (openings you can walk through), from `know_doors`
    pub door_props: Vec<String>,
    /// the door props' own sizes in sixteenths of a cell (`WallOpening::size`), from
    /// `know_doors`: what a door on a wall face (`wall_openings`) opens the way by
    pub door_sizes: Vec<(String, (i32, i32))>,
    /// the volume modules one walks up (`Module::stairs`) and the blocks each fills, from
    /// `know_doors`
    pub stair_modules: Vec<(String, u8)>,
    /// the characters the record used, so a saved map keeps its legend
    legend: BTreeMap<String, String>,
    /// stored as chunk files this many cells a side (0: as rows in the record)
    pub chunk: u16,
}

impl WorldMap {
    /// A new map, all of one terrain at level 0.
    pub fn new(id: &str, name: &str, width: usize, height: usize, terrain: &str) -> WorldMap {
        WorldMap {
            id: id.into(),
            name: name.into(),
            region: None,
            width,
            height,
            terrains: vec![terrain.into()],
            terrain: vec![0; width * height],
            level: vec![0; width * height],
            voids: vec![],
            area: vec![0; width * height],
            tree_areas: vec![],
            props: vec![],
            buildings: vec![],
            ramps: vec![],
            floors: vec![],
            jumps: vec![],
            blocks: vec![],
            strokes: vec![],
            modules: vec![],
            under: vec![],
            wall_openings: vec![],
            wfc: BTreeMap::new(),
            zone: vec![0; width * height],
            zones: vec![],
            links: vec![],
            actors: vec![],
            events: vec![],
            ambience: vec![],
            vfx: vec![],
            door_props: vec![],
            door_sizes: vec![],
            stair_modules: vec![],
            legend: BTreeMap::new(),
            chunk: 0,
        }
    }

    pub fn from_record(m: &Map) -> WorldMap {
        WorldMap::from_chunks(m, &[])
    }

    /// From the record and, for a chunked map, its chunk files (a square missing is blank).
    pub fn from_chunks(m: &Map, chunks: &[Chunk]) -> WorldMap {
        let cells = m.cells(chunks);
        let mut map = WorldMap {
            id: m.id.clone(),
            name: m.name.clone(),
            region: m.region.clone(),
            width: m.width as usize,
            height: m.height as usize,
            terrains: cells.terrains,
            terrain: cells.terrain,
            level: cells.level,
            voids: cells.voids,
            area: cells.area,
            tree_areas: m.tree_areas.clone(),
            props: m.props.clone(),
            buildings: m.buildings.clone(),
            ramps: m.ramps.clone(),
            floors: m.floors.clone(),
            jumps: m.jumps.clone(),
            blocks: cells.blocks,
            strokes: cells.strokes,
            modules: cells.modules,
            under: cells.under,
            wall_openings: cells.wall_openings,
            wfc: m.wfc.clone(),
            zone: cells.zone,
            zones: m.zones.clone(),
            links: m.links.clone(),
            actors: m.actors.clone(),
            events: m.events.clone(),
            ambience: m.ambience.clone(),
            vfx: m.vfx.clone(),
            door_props: vec![],
            door_sizes: vec![],
            stair_modules: vec![],
            legend: m.legend.clone(),
            chunk: m.chunk,
        };
        // a file edited by hand may hold voids out of shape: put back as a dig leaves them
        map.normalize_voids();
        // the buildings' railings, kept in the file as detail records, on their floors here
        content::railings_from_modules(&mut map.buildings, &mut map.modules);
        map
    }

    /// The detail layer's seed (`wfc.detail`): 0 until it's rolled again, the railings then
    /// as their floors' own seeds give them (`bake::detail_salt`).
    pub fn detail_seed(&self) -> u32 {
        self.wfc.get(content::ModuleLayer::Detail.name()).map_or(0, |w| w.seed)
    }

    /// The record: rows of characters, or for a chunked map the header alone (its cells
    /// are `to_chunks`).
    pub fn to_record(&self) -> Map {
        self.records().0
    }

    /// A chunked map's chunk files (blank squares left out); none for a map kept as rows.
    pub fn to_chunks(&self) -> Vec<Chunk> {
        self.records().1
    }

    /// The record and the chunk files, as the map is stored.
    pub fn records(&self) -> (Map, Vec<Chunk>) {
        // the railings as the file keeps them: detail records in the modules, the detail
        // layer's header with them (its seed as it is, 0 the first time)
        let (mut buildings, mut modules) = (self.buildings.clone(), self.modules.clone());
        content::railings_to_modules(&mut buildings, &mut modules);
        let mut wfc = self.wfc.clone();
        let detail = content::ModuleLayer::Detail.name();
        if modules.iter().any(|p| p.layer == content::ModuleLayer::Detail) {
            wfc.entry(detail.to_string()).or_insert(content::Wfc { seed: 0, v: content::WFC_VERSION });
        } else {
            wfc.remove(detail);
        }
        let header = Map {
            id: self.id.clone(),
            name: self.name.clone(),
            region: self.region.clone(),
            width: self.width as u16,
            height: self.height as u16,
            chunk: self.chunk,
            legend: self.legend.clone(),
            tree_areas: self.tree_areas.clone(),
            props: self.props.clone(),
            buildings,
            ramps: self.ramps.clone(),
            floors: self.floors.clone(),
            jumps: self.jumps.clone(),
            wfc,
            zones: self.zones.clone(),
            links: self.links.clone(),
            actors: self.actors.clone(),
            events: self.events.clone(),
            ambience: self.ambience.clone(),
            vfx: self.vfx.clone(),
            ..Default::default()
        };
        let cells = Cells {
            terrains: self.terrains.clone(),
            terrain: self.terrain.clone(),
            level: self.level.clone(),
            area: self.area.clone(),
            zone: self.zone.clone(),
            voids: self.voids.clone(),
            blocks: self.blocks.clone(),
            strokes: self.strokes.clone(),
            modules,
            under: self.under.clone(),
            wall_openings: self.wall_openings.clone(),
        };
        if self.chunk > 0 {
            header.with_chunks(&cells)
        } else {
            (header.with_rows(&cells), vec![])
        }
    }

    /// Learns which props are doors (for `wall_between`, and their sizes for `door_through`)
    /// and which modules are stairs (for `stairs_between`).
    pub fn know_doors(&mut self, content: &Content) {
        self.door_props = content.props.iter().filter(|p| p.category == "door").map(|p| p.id.clone()).collect();
        self.door_sizes = content.props.iter().filter(|p| p.category == "door").map(|p| (p.id.clone(), content::WallOpening::default().size(Some(p)))).collect();
        self.stair_modules = content
            .modules
            .iter()
            .filter(|m| m.stairs && m.layer == content::ModuleLayer::Volume)
            .filter_map(|m| Some((m.id.clone(), content::socket::occupancy_code(m)?)))
            .collect();
    }

    /// The index of a terrain in this map, added if it's new.
    pub fn terrain_index(&mut self, id: &str) -> u16 {
        match self.terrains.iter().position(|t| t == id) {
            Some(i) => i as u16,
            None => {
                self.terrains.push(id.into());
                (self.terrains.len() - 1) as u16
            }
        }
    }

    pub fn inside(&self, x: i32, z: i32) -> bool {
        x >= 0 && z >= 0 && (x as usize) < self.width && (z as usize) < self.height
    }

    pub fn index(&self, x: i32, z: i32) -> Option<usize> {
        self.inside(x, z).then(|| z as usize * self.width + x as usize)
    }

    /// A cell's level as painted (the Abyss too); None off the map.
    pub fn level_at(&self, x: i32, z: i32) -> Option<Level> {
        self.index(x, z).map(|i| self.level[i])
    }

    /// The level of a cell's ground: None off the map and on the Abyss, which has no floor
    /// (nothing is drawn there, nothing stands or steps on it, as past the map's edge).
    pub fn ground_at(&self, x: i32, z: i32) -> Option<Level> {
        self.level_at(x, z).filter(|&l| l != content::ABYSS)
    }

    pub fn terrain_at(&self, x: i32, z: i32) -> Option<&str> {
        self.index(x, z).map(|i| self.terrains[self.terrain[i] as usize].as_str())
    }

    /// Changes the size, keeping what's in the north-west corner; new cells get `fill`.
    pub fn resize(&mut self, width: usize, height: usize, fill: &str) {
        let t = self.terrain_index(fill);
        let mut terrain = vec![t; width * height];
        let mut level = vec![0; width * height];
        let mut area = vec![0; width * height];
        for z in 0..height.min(self.height) {
            for x in 0..width.min(self.width) {
                terrain[z * width + x] = self.terrain[z * self.width + x];
                level[z * width + x] = self.level[z * self.width + x];
                area[z * width + x] = self.area[z * self.width + x];
            }
        }
        let mut zone = vec![0; width * height];
        for z in 0..height.min(self.height) {
            for x in 0..width.min(self.width) {
                zone[z * width + x] = self.zone[z * self.width + x];
            }
        }
        (self.width, self.height, self.terrain, self.level, self.area, self.zone) = (width, height, terrain, level, area, zone);
        // a ramp the map no longer holds goes
        self.ramps.retain(|r| r.at[0] + r.size[0] as i32 <= width as i32 && r.at[1] + r.size[1] as i32 <= height as i32);
        self.props.retain(|p| p.at[0] < width as f64 && p.at[1] < height as f64);
        self.floors.retain(|t| t.cell[0] < width as i32 && t.cell[1] < height as i32);
        // a jump whose end the map no longer holds goes
        self.jumps.retain(|j| [j.from, j.to].iter().all(|c| c[0] < width as i32 && c[1] < height as i32));
        self.voids.retain(|v| v.at[0] < width as i32 && v.at[1] < height as i32);
        // the solver's records the map no longer holds go (a stroke runs on as drawn)
        self.blocks.retain(|b| b.at[0] < width as i32 && b.at[1] < height as i32);
        self.modules.retain(|m| m.at[0] <= width as i32 && m.at[1] <= height as i32);
        self.under.retain(|u| u.at[0] < width as i32 && u.at[1] < height as i32);
        // a door or window on a cell the map no longer holds goes (one whose box reaches past
        // the new edge goes with `prune_openings`, which the editor calls after this)
        self.wall_openings.retain(|o| o.at[0] < width as i32 && o.at[1] < height as i32);
    }

    /// Where one lands jumping from a cell the way `d` (a cell at a time), if a jump goes from
    /// there that way.
    pub fn jump_from(&self, from: (i32, i32), d: (i32, i32)) -> Option<(i32, i32)> {
        let c = [from.0, from.1];
        self.jumps.iter().filter(|j| j.way_from(c) == d).find_map(|j| j.from_cell(c)).map(|t| (t[0], t[1]))
    }

    /// Whether a cell is a jump's end (its level stays as it is).
    pub fn jump_end(&self, x: i32, z: i32) -> bool {
        self.jumps.iter().any(|j| j.has([x, z]))
    }

    /// A cell's flooring out of doors, if it's laid with one.
    pub fn floor_at(&self, x: i32, z: i32) -> Option<&content::CellTile> {
        self.floors.iter().find(|t| t.cell == [x, z])
    }

    /// A cell laid with `tile` turned `turn` quarter turns, mirrored first or not (put there
    /// `by_hand`: kept as it is, whatever a set's laying does round it), or with none: true
    /// when that changed it.
    pub fn set_floor(&mut self, x: i32, z: i32, laid: Option<(&str, u8, bool)>, by_hand: bool) -> bool {
        let before = self.floor_at(x, z).map(|t| (t.tile.clone(), t.turn, t.flip, t.by_hand));
        self.floors.retain(|t| t.cell != [x, z]);
        if let Some((tile, turn, flip)) = laid {
            self.floors.push(content::CellTile { cell: [x, z], tile: tile.to_string(), turn: turn % 4, flip, by_hand });
        }
        before != laid.map(|(t, r, f)| (t.to_string(), r % 4, f, by_hand))
    }

    /// Could a cell be laid with flooring, or have its flooring taken up? Only a cell of the
    /// map can. Changes nothing, so a preview can ask it; the editor's brush asks it first.
    pub fn can_floor(&self, x: i32, z: i32, _content: &Content) -> Result<(), &'static str> {
        if !self.inside(x, z) {
            return Err("off the map");
        }
        Ok(())
    }

    /// A tree area's letter that's free.
    pub fn free_mark(&self) -> String {
        ('a'..='z').chain('A'..='Z').find(|c| !self.tree_areas.iter().any(|a| a.mark.starts_with(*c))).unwrap_or('#').to_string()
    }

    /// A zone's letter that's free.
    pub fn free_zone_mark(&self) -> String {
        ('a'..='z').chain('A'..='Z').find(|c| !self.zones.iter().any(|z| z.mark.starts_with(*c))).unwrap_or('#').to_string()
    }

    /// Removes a zone, its cells and its links.
    pub fn remove_zone(&mut self, index: usize) {
        if index >= self.zones.len() {
            return;
        }
        let mark = self.zones.remove(index).mark;
        self.links.retain(|l| l.zone != mark);
        let gone = index as u8 + 1;
        for z in self.zone.iter_mut() {
            if *z == gone {
                *z = 0;
            } else if *z > gone {
                *z -= 1;
            }
        }
    }

    /// Is the cell on the edge of its tree area (an area cell next to one outside it)?
    pub fn area_edge(&self, x: i32, z: i32) -> bool {
        let Some(i) = self.index(x, z) else { return false };
        let a = self.area[i];
        a > 0 && [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dz)| self.index(x + dx, z + dz).map(|j| self.area[j] != a).unwrap_or(false))
    }

    /// The treeline around an edge cell of a tree area: the edge cells of the same area
    /// that face open ground the same way, connected to it, at most `reach` cells away.
    pub fn treeline(&self, x: i32, z: i32, reach: i32) -> Vec<(i32, i32)> {
        let Some(i) = self.index(x, z) else { return vec![] };
        let a = self.area[i];
        if a == 0 {
            return vec![];
        }
        let open = |x: i32, z: i32, d: (i32, i32)| self.index(x + d.0, z + d.1).map(|j| self.area[j] != a).unwrap_or(false);
        let Some(&side) = [(0, 1), (0, -1), (1, 0), (-1, 0)].iter().find(|&&d| open(x, z, d)) else { return vec![] };
        let mut out = vec![(x, z)];
        let mut todo = vec![(x, z)];
        while let Some((cx, cz)) = todo.pop() {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let n = (cx + dx, cz + dz);
                let inside = self.index(n.0, n.1).map(|j| self.area[j] == a).unwrap_or(false);
                if inside && open(n.0, n.1, side) && !out.contains(&n) && (n.0 - x).abs().max((n.1 - z).abs()) <= reach {
                    out.push(n);
                    todo.push(n);
                }
            }
        }
        out.sort();
        out
    }

    /// Removes a tree area and its cells.
    pub fn remove_area(&mut self, index: usize) {
        if index >= self.tree_areas.len() {
            return;
        }
        let mark = self.tree_areas.remove(index).mark;
        self.links.retain(|l| l.area != mark);
        let gone = index as u8 + 1;
        for a in self.area.iter_mut() {
            if *a == gone {
                *a = 0;
            } else if *a > gone {
                *a -= 1;
            }
        }
    }

    /// The cells a placed prop covers (its footprint, turned by quarter turns; along a ramp,
    /// the ramp's).
    pub fn footprint(&self, p: &Placed, content: &Content) -> Vec<(i32, i32)> {
        let Some(prop) = content.props.get(&p.prop) else { return vec![] };
        if let Some(r) = self.along_ramp(p, prop) {
            return r.cells();
        }
        let s = if prop.scalable() { p.scale.clamp(0.5, 1.0) } else { 1.0 };
        content::footprint_cells(p.at, p.turn, prop.footprint, s)
    }

    /// The ramp a placed prop stands on: the one its cell is on, on its level.
    pub fn ramp_of(&self, p: &Placed) -> Option<&Ramp> {
        let (x, z) = (p.at[0].floor() as i32, p.at[1].floor() as i32);
        self.ramp_at(x, z).filter(|_| self.level_at(x, z) == Some(p.level))
    }

    /// The ramp a placed prop lies along: it's made to (`Prop::ramp`: stairs, a mud slide),
    /// and it stands on one.
    pub fn along_ramp(&self, p: &Placed, prop: &content::Prop) -> Option<&Ramp> {
        prop.ramp.as_ref().and(self.ramp_of(p))
    }

    /// What lies along a ramp, if something does (one does, at most): the placed prop made
    /// to lie along ramps that stands on it.
    pub fn ramp_cover(&self, r: &Ramp, content: &Content) -> Option<&Placed> {
        self.props.iter().find(|p| {
            let (x, z) = (p.at[0].floor() as i32, p.at[1].floor() as i32);
            r.has(x, z) && self.level_at(x, z) == Some(p.level) && content.props.get(&p.prop).is_some_and(|q| q.ramp.is_some())
        })
    }

    /// Where a placed prop's model goes: on its cells' ground, turned and scaled; or, made to
    /// lie along ramps and on one, laid along it from end to end (`ramps::lay`), one copy
    /// stretched along it or a copy beside another.
    pub fn puts(&self, p: &Placed, prop: &content::Prop, level_height: f32) -> Vec<mesh::Put> {
        if let (Some(fit), Some(r)) = (&prop.ramp, self.ramp_of(p)) {
            return ramps::lay(r, fit, prop.footprint[0], p.level as f32 * level_height, level_height);
        }
        let scale = if prop.scalable() { p.scale as f32 } else { 1.0 };
        vec![mesh::Put::plain(mesh::placement(self.prop_foot(p, level_height), p.turn as f32, scale))]
    }

    /// Which cells the player can't walk on (on foot): tree areas, blocking terrain and
    /// water, blocking props, the Abyss. Cliffs are edges between cells, see `can_step`.
    pub fn blocked(&self, content: &Content) -> Vec<bool> {
        self.blocked_but(content, &|_| false)
    }

    /// `blocked`, the map's own props for which `gone` says so left out (a container whose
    /// item was taken, gone with it).
    pub fn blocked_but(&self, content: &Content, gone: &dyn Fn(&Placed) -> bool) -> Vec<bool> {
        let mut out = vec![false; self.width * self.height];
        // each of the map's terrains, walked on or not (looked up once, not for every cell)
        let walks: Vec<bool> = self.terrains.iter().map(|id| content.terrains.get(id).map(|t| t.walk == "walk").unwrap_or(true)).collect();
        for (i, b) in out.iter_mut().enumerate() {
            *b = self.area[i] > 0 || !walks.get(self.terrain[i] as usize).copied().unwrap_or(true) || self.level[i] == content::ABYSS;
        }
        // what stands on the ground floor of buildings, and outside them
        for b in &self.buildings {
            let Some(floor) = b.floors.first() else { continue };
            for p in floor.props.iter().chain(&b.outside) {
                if content.props.get(&p.prop).map(|q| q.blocks).unwrap_or(false) {
                    let placed = Placed { at: [p.at[0] + b.at[0] as f64, p.at[1] + b.at[1] as f64], level: b.level, ..p.clone() };
                    for (x, z) in self.footprint(&placed, content) {
                        if let Some(i) = self.index(x, z) {
                            out[i] = true;
                        }
                    }
                }
            }
        }
        // (what lies along a ramp is walked on, up and down it)
        for p in self.props.iter().filter(|p| !gone(p)) {
            if content.props.get(&p.prop).is_some_and(|q| q.blocks && self.along_ramp(p, q).is_none()) {
                for (x, z) in self.footprint(p, content) {
                    if let Some(i) = self.index(x, z) {
                        if self.level[i] == p.level {
                            out[i] = true;
                        }
                    }
                }
            }
        }
        out
    }

    /// Can the player step from one cell to the next (the ground lets them, nothing in the
    /// way)?
    pub fn can_step(&self, blocked: &[bool], from: (i32, i32), to: (i32, i32)) -> bool {
        match (self.index(from.0, from.1), self.index(to.0, to.1)) {
            (Some(a), Some(b)) => !blocked[b] && self.ground_steps(from, to) && !self.wall_between(from, to, self.level[a]),
            _ => false,
        }
    }

    /// Where a placed prop stands: its place, on the ground of its level there (a ramp's
    /// slope too).
    pub fn prop_foot(&self, p: &Placed, level_height: f32) -> glam::Vec3 {
        let pos = p.pos();
        let (x, z) = (pos[0] as f32, pos[1] as f32);
        glam::Vec3::new(x, self.ground_y(x, z, p.level, level_height), z)
    }

    /// The ramp a cell's top is on, if it's on one (not one dug under it: `ramp_on`).
    pub fn ramp_at(&self, x: i32, z: i32) -> Option<&Ramp> {
        self.ramps.iter().find(|r| r.floor.is_none() && r.has(x, z))
    }

    /// The ramp on floor `floor` of a cell (`footings`), if there's one: the top's ramp when
    /// that's its top, else one dug on that floor (`Ramp::floor`).
    pub fn ramp_on(&self, x: i32, z: i32, floor: Level) -> Option<&Ramp> {
        if self.level_at(x, z) == Some(floor) {
            return self.ramp_at(x, z);
        }
        self.ramps.iter().find(|r| r.floor == Some(floor) && r.has(x, z))
    }

    /// The ground's height at a point (in cells) of a cell on `level` (its top, or a floor dug
    /// under it): the level's, or where a ramp goes down from that level, the ramp's there.
    pub fn ground_y(&self, px: f32, pz: f32, level: Level, level_height: f32) -> f32 {
        let (x, z) = (px.floor() as i32, pz.floor() as i32);
        let base = level as f32 * level_height;
        match self.ramp_on(x, z, level) {
            Some(r) => ramps::height(r, base, level_height, px, pz),
            None => base,
        }
    }

    /// How high a cell's ground is, in levels, halfway along its side towards (dx, dz): its
    /// level, or on a ramp the ramp's (smooth) height there, a level down at its foot. None
    /// off the map and on the Abyss.
    pub fn edge_level(&self, x: i32, z: i32, (dx, dz): (i32, i32)) -> Option<f32> {
        let l = self.ground_at(x, z)? as f32;
        Some(match self.ramp_at(x, z) {
            Some(r) => l - 1.0 + ramps::profile(r.along(x as f64 + 0.5 + dx as f64 * 0.5, z as f64 + 0.5 + dz as f64 * 0.5).0 as f32),
            None => l,
        })
    }

    /// Does the ground let one step from a cell to the next: level with it, or up and down a
    /// ramp, from its foot to its top and along it (never off its sides, half a level from the
    /// ground beside)?
    pub fn ground_steps(&self, from: (i32, i32), to: (i32, i32)) -> bool {
        let d = (to.0 - from.0, to.1 - from.1);
        match (self.edge_level(from.0, from.1, d), self.edge_level(to.0, to.1, (-d.0, -d.1))) {
            (Some(a), Some(b)) => (a - b).abs() < 0.5,
            _ => false,
        }
    }

    /// Is there a building's wall (and no door) between two side-by-side cells, at a level
    /// (its floors `content::FLOOR_LEVELS` levels each)?
    pub fn wall_between(&self, a: (i32, i32), b: (i32, i32), level: Level) -> bool {
        let dir = (b.0 - a.0, b.1 - a.1);
        let side_of = |d: (i32, i32)| ["n", "e", "s", "w"].into_iter().find(|s| side_step(s) == Some(d));
        let span = content::FLOOR_LEVELS as i32;
        for bd in &self.buildings {
            // how far up the building, in levels (below 0 too: in i32, never wrapping)
            let up = level as i32 - bd.level as i32;
            if up < 0 || up >= bd.floors.len() as i32 * span {
                continue;
            }
            let floor = &bd.floors[(up / span) as usize];
            let (ra, rb) = ((a.0 - bd.at[0], a.1 - bd.at[1]), (b.0 - bd.at[0], b.1 - bd.at[1]));
            // the wall segment crossed: on the inside cell, facing the outside one
            let (cell, side) = match (bd.has(ra.0, ra.1), bd.has(rb.0, rb.1)) {
                (true, false) => (ra, side_of(dir)),
                (false, true) => (rb, side_of((-dir.0, -dir.1))),
                _ => continue,
            };
            let Some(side) = side else { continue };
            let door = floor.openings.iter().any(|o| {
                o.side == side && Building::segments(o).contains(&cell) && self.door_props.contains(&o.prop)
            });
            if !door {
                return true;
            }
        }
        false
    }

    /// A cell's voids, lowest first (none off the map).
    pub fn voids_at(&self, x: i32, z: i32) -> &[Void] {
        &self.voids[self.voids_range(x, z)]
    }

    /// Where a cell's voids are in `voids` (an empty range where they'd go, if it has none).
    fn voids_range(&self, x: i32, z: i32) -> std::ops::Range<usize> {
        let lo = self.voids.partition_point(|v| (v.at[1], v.at[0]) < (z, x));
        lo..lo + self.voids[lo..].partition_point(|v| v.at == [x, z])
    }

    /// Is slab `s` of a cell (the ground between levels `s` and `s + 1`) solid? Not off the
    /// map, on the Abyss, at or above its top, nor in one of its voids; below the lowest level
    /// yes (the rock under it all). What's drawn and what's dug go by it.
    pub fn solid(&self, x: i32, z: i32, s: Level) -> bool {
        match self.ground_at(x, z) {
            Some(top) => s < top && !self.voids_at(x, z).iter().any(|v| v.from <= s && s < v.to),
            None => false,
        }
    }

    /// The floors one can stand on in a cell, lowest first: each void's, then its top (none
    /// on the Abyss or off the map). Blocks are ground too: one covers the floor it stands on,
    /// its top is a floor where nothing fills the slab above, and one overhead roofs a floor.
    pub fn footings(&self, x: i32, z: i32) -> impl Iterator<Item = Footing> + '_ {
        let top = self.ground_at(x, z);
        let voids = if top.is_some() { self.voids_at(x, z) } else { &[] };
        let ground = voids.iter().map(|v| Footing { level: v.from, room: Some(v.to.saturating_sub(v.from)) }).chain(top.map(|level| Footing { level, room: None }));
        let blocks = self.blocks_in(x, z);
        if blocks.is_empty() || top.is_none() {
            return Floors::Ground(ground);
        }
        // levels that may be floors: the ground's, and each block's top
        let mut levels: Vec<Level> = ground.map(|f| f.level).chain(blocks.iter().map(|b| b.slab.saturating_add(1))).collect();
        levels.sort_unstable();
        levels.dedup();
        let filled = |s: Level| self.solid(x, z, s) || self.block_at(x, z, s).is_some();
        let highest = blocks.iter().map(|b| b.slab).max().unwrap_or(Level::MIN).max(top.unwrap_or(0));
        let mut floors = levels
            .into_iter()
            .filter(|&l| filled(l.saturating_sub(1)) && !filled(l))
            .map(|level| Footing { level, room: (level..=highest).find(|&s| filled(s)).map(|s| s - level) })
            .collect::<Vec<_>>();
        // a door through a wall block: a floor in it, on what's under it
        if !self.wall_openings.is_empty() {
            floors.extend(blocks.iter().filter(|b| filled(b.slab.saturating_sub(1))).filter_map(|b| Some(Footing { level: b.slab, room: Some(self.door_through(x, z, b.slab)?) })));
            floors.sort_by_key(|f| f.level);
        }
        Floors::Built(floors.into_iter())
    }

    /// A cell's blocks, lowest first (none off the map).
    fn blocks_in(&self, x: i32, z: i32) -> &[content::Block] {
        let lo = self.blocks.partition_point(|b| (b.at[1], b.at[0]) < (z, x));
        &self.blocks[lo..lo + self.blocks[lo..].partition_point(|b| b.at == [x, z])]
    }

    /// The volume module laid at node `at`, slab `s`.
    pub fn laid_at(&self, at: [i32; 2], s: Level) -> Option<&content::ModulePut> {
        let key = (content::ModuleLayer::Volume.name(), at[1], at[0], s);
        self.modules.binary_search_by(|p| p.key().cmp(&key)).ok().map(|i| &self.modules[i])
    }

    /// Do laid stairs carry one from floor `a` of a cell to floor `b` of the next, a level up
    /// or down? Stairs at either node of the side the two cells share, with their high blocks
    /// on the higher cell's side and their low slab under the lower floor (`Module::stairs`).
    pub fn stairs_between(&self, from: (i32, i32), a: Level, to: (i32, i32), b: Level) -> bool {
        if self.stair_modules.is_empty() || (a as i32 - b as i32).abs() != 1 {
            return false;
        }
        let high = if b > a { to } else { from };
        let s = a.min(b).saturating_sub(1);
        // the side's two nodes, and the high blocks (nw 1, ne 2, sw 4, se 8) the higher side has
        let (nodes, want) = if to.1 != from.1 {
            let z = from.1.max(to.1);
            ([[from.0, z], [from.0 + 1, z]], if high.1 == z { 0b1100 } else { 0b0011 })
        } else {
            let x = from.0.max(to.0);
            ([[x, from.1], [x, from.1 + 1]], if high.0 == x { 0b1010 } else { 0b0101 })
        };
        nodes.iter().filter_map(|&at| self.laid_at(at, s)).any(|p| {
            self.stair_modules.iter().any(|(id, code)| {
                let c = laid::laid_code(*code, p.turn, p.flip);
                *id == p.module && c & 0xf == 0xf && c >> 4 == want
            })
        })
    }

    /// A cell's floors as ramps see them (`content::Floors`: its voids' and its top), for
    /// `Ramp::problems_on` and `Ramp::rising_on`; None off the map.
    pub fn ramp_floors(&self, x: i32, z: i32) -> content::Floors {
        self.level_at(x, z).map(|top| content::floors_of(top, self.voids_at(x, z)))
    }

    /// Puts the voids back in shape after they were edited by hand or read from a file:
    /// sorted (`Void::key`), the ones of a cell that touch or overlap made one, none off the
    /// map, on the Abyss or empty; and a void reaching its cell's top is no void but lower
    /// ground: the top goes down to its floor.
    pub fn normalize_voids(&mut self) {
        let mut voids = std::mem::take(&mut self.voids);
        voids.sort_by_key(Void::key);
        let mut kept = Vec::with_capacity(voids.len());
        for cell in voids.chunk_by(|a, b| a.at == b.at) {
            kept.extend(self.tidy_cell(cell));
        }
        self.voids = kept;
    }

    /// One cell's voids, sorted by floor, merged and under the top (which goes down where one
    /// reached it); none off the map or on the Abyss.
    fn tidy_cell(&mut self, voids: &[Void]) -> Vec<Void> {
        let Some(at) = voids.first().map(|v| v.at) else { return vec![] };
        let Some(i) = self.index(at[0], at[1]).filter(|&i| self.level[i] != content::ABYSS) else { return vec![] };
        let mut out: Vec<Void> = vec![];
        for v in voids.iter().filter(|v| v.from < v.to) {
            match out.last_mut() {
                Some(last) if v.from <= last.to => last.to = last.to.max(v.to),
                _ => out.push(*v),
            }
        }
        // from the highest down: one reaching the top lowers it, one above it is nothing
        while let Some(v) = out.last().copied() {
            if v.to < self.level[i] {
                break;
            }
            self.level[i] = self.level[i].min(v.from);
            out.pop();
        }
        out
    }

    /// Sets a cell's top and keeps its voids in shape: the top goes where it's put (not down
    /// to a void it meets, as on load), so a void reaching it is cut off under it, or gone if
    /// nothing is left; the Abyss takes them all. What's saved then loads as it was left.
    pub fn set_level(&mut self, x: i32, z: i32, level: Level) {
        let Some(i) = self.index(x, z) else { return };
        self.level[i] = level;
        let range = self.voids_range(x, z);
        if range.is_empty() {
            return;
        }
        let cell: Vec<Void> = self.voids[range.clone()].iter().map(|v| Void { to: v.to.min(level.saturating_sub(1)), ..*v }).collect();
        let cell = self.tidy_cell(&cell);
        self.voids.splice(range, cell);
    }

    /// Whether a cell can take a block or a curve stroke at all: on the map, not the Abyss
    /// nor water, not on a ramp nor under a building. (Digging has its own rule, which lets
    /// the sea's floor be dug: `dig_floor`.)
    pub fn diggable(&self, x: i32, z: i32, content: &Content) -> Result<(), NoDig> {
        self.cell_diggable(x, z, content, false)
    }

    /// Whether `dig` can dig a cell at all: as `diggable`, but water under the sea's surface
    /// (0) is dug too, its floor going deeper and its terrain staying water. Water above the
    /// sea is a lake, whose surface is its lowest edge cell's: it isn't dug.
    pub fn dig_floor(&self, x: i32, z: i32, content: &Content) -> Result<(), NoDig> {
        self.cell_diggable(x, z, content, true)
    }

    fn is_water(&self, x: i32, z: i32, content: &Content) -> bool {
        self.terrain_at(x, z).and_then(|t| content.terrains.get(t)).is_some_and(|t| t.walk == "water")
    }

    /// `diggable`, or with `sea` `dig_floor`.
    fn cell_diggable(&self, x: i32, z: i32, content: &Content, sea: bool) -> Result<(), NoDig> {
        let Some(top) = self.level_at(x, z) else { return Err(NoDig::Off) };
        if top == content::ABYSS {
            return Err(NoDig::Abyss);
        }
        if self.is_water(x, z, content) {
            if !sea {
                return Err(NoDig::Water);
            }
            if self.surface_at(content, x, z) != Some(water::SEA) {
                return Err(NoDig::Lake);
            }
        }
        // (any ramp: one dug under the top would lose its roof, or its floor)
        if self.ramps.iter().any(|r| r.has(x, z)) {
            return Err(NoDig::Ramp);
        }
        if self.buildings.iter().any(|b| b.covers((x, z))) {
            return Err(NoDig::Building);
        }
        Ok(())
    }

    /// Does something stand on a cell's top: flooring, a jump's end, a placed prop, a
    /// character on its level or a block?
    fn stood_on(&self, x: i32, z: i32, content: &Content) -> bool {
        let Some(top) = self.level_at(x, z) else { return false };
        self.stood_at(x, z, top, content) || self.block_at(x, z, top).is_some()
    }

    /// Digs out slab `s` of a cell (the ground between levels `s` and `s + 1`): the top slab
    /// lowers the cell a level, one under it opens a void there (or grows one it touches).
    /// Nothing changes when the cell can't be dug (`dig_floor`), the slab is open already,
    /// above the top or under `min_level`, the cell would go down from under something
    /// standing on it, or it's the sea's floor and the slab is under its top (no hollows
    /// under water yet).
    pub fn dig(&mut self, x: i32, z: i32, s: Level, min_level: Level, content: &Content) -> Result<Dug, NoDig> {
        self.dig_floor(x, z, content)?;
        let i = self.index(x, z).ok_or(NoDig::Off)?;
        let top = self.level[i];
        if s < min_level {
            return Err(NoDig::BelowMin);
        }
        if s >= top {
            return Err(NoDig::AboveTop);
        }
        if !self.solid(x, z, s) {
            return Err(NoDig::Open);
        }
        if s < top - 1 && self.is_water(x, z, content) {
            return Err(NoDig::UnderWater);
        }
        let dug = if s == top - 1 {
            if self.stood_on(x, z, content) {
                return Err(NoDig::StoodOn);
            }
            self.level[i] = s;
            Dug::Lowered
        } else {
            Dug::Opened
        };
        // the cell's voids, tidied again with the new one (a lowered top may meet one)
        let range = self.voids_range(x, z);
        let mut cell: Vec<Void> = self.voids[range.clone()].to_vec();
        if dug == Dug::Opened {
            cell.push(Void { at: [x, z], from: s, to: s + 1 });
            cell.sort_by_key(Void::key);
        }
        let cell = self.tidy_cell(&cell);
        self.voids.splice(range, cell);
        Ok(dug)
    }

    /// Where the block at slab `s` of a cell is in `blocks`, or where it would go.
    fn block_index(&self, x: i32, z: i32, s: Level) -> Result<usize, usize> {
        self.blocks.binary_search_by_key(&(z, x, s), content::Block::key)
    }

    /// The volume layer's block at slab `s` of a cell, if there's one.
    pub fn block_at(&self, x: i32, z: i32, s: Level) -> Option<&content::Block> {
        self.block_index(x, z, s).ok().map(|i| &self.blocks[i])
    }

    /// Does something stand on level `level` of a cell: a placed prop or a character, or on
    /// its top flooring or a jump's end?
    fn stood_at(&self, x: i32, z: i32, level: Level, content: &Content) -> bool {
        let top = self.level_at(x, z) == Some(level);
        (top && (self.floor_at(x, z).is_some() || self.jump_end(x, z)))
            || self.actors.iter().any(|a| a.at == [x, z] && a.level == level)
            || self.props.iter().any(|p| p.level == level && self.footprint(p, content).contains(&(x, z)))
    }

    /// Could slab `s` of a cell (the space between levels `s` and `s + 1`) take a block of the
    /// volume layer? A block fills open space only: above the top or in a void, within the
    /// world's levels, on a cell that could be dug (`diggable`: not water, a ramp, a building
    /// nor the Abyss), with nothing standing in that slab and no block there yet. Changes
    /// nothing, so a preview can ask it; `add_block` asks it first.
    pub fn can_add(&self, x: i32, z: i32, s: Level, min_level: Level, max_level: Level, content: &Content) -> Result<(), NoBlock> {
        self.diggable(x, z, content)?;
        if s < min_level || s as i32 + 1 > max_level as i32 {
            return Err(NoBlock::Beyond);
        }
        if self.solid(x, z, s) {
            return Err(NoBlock::Ground);
        }
        if self.block_index(x, z, s).is_ok() {
            return Err(NoBlock::Taken);
        }
        if self.stood_at(x, z, s, content) {
            return Err(NoBlock::InTheWay);
        }
        Ok(())
    }

    /// Fills slab `s` of a cell with a block, kept in `blocks`' order; the inverse of
    /// `remove_block`, as `dig` is of the ground. Refused as `can_add` says. Gives the block
    /// put (the one cell changed); nothing changes when it's refused.
    pub fn add_block(&mut self, block: content::Block, min_level: Level, max_level: Level, content: &Content) -> Result<content::Block, NoBlock> {
        let ([x, z], s) = (block.at, block.slab);
        self.can_add(x, z, s, min_level, max_level, content)?;
        let Err(i) = self.block_index(x, z, s) else { return Err(NoBlock::Taken) };
        self.blocks.insert(i, block.clone());
        // a wall it covers takes its doors and windows with it
        self.prune_openings(content);
        Ok(block)
    }

    /// Could the block in slab `s` of a cell be taken out: there's one, and nothing stands on
    /// it? Changes nothing; `remove_block` asks it first.
    pub fn can_remove(&self, x: i32, z: i32, s: Level, content: &Content) -> Result<(), NoBlock> {
        if self.block_index(x, z, s).is_err() {
            return Err(NoBlock::Empty);
        }
        if self.stood_at(x, z, s + 1, content) {
            return Err(NoBlock::StoodOn);
        }
        Ok(())
    }

    /// Takes the block out of slab `s` of a cell: gives it (its style too, to put it back),
    /// or nothing changes when `can_remove` refuses.
    pub fn remove_block(&mut self, x: i32, z: i32, s: Level, content: &Content) -> Result<content::Block, NoBlock> {
        self.can_remove(x, z, s, content)?;
        let i = self.block_index(x, z, s).map_err(|_| NoBlock::Empty)?;
        let block = self.blocks.remove(i);
        // its walls' doors and windows go with it
        self.prune_openings(content);
        Ok(block)
    }

    /// Is the face of the block at slab `s` of cell `c` looking toward `d` a wall one can put
    /// a door or a window on: a block there, and in front of it open space (no block, no
    /// ground; past the map's edge is open)?
    pub fn open_face(&self, c: [i32; 2], s: i32, d: [i32; 2]) -> bool {
        let Ok(s) = Level::try_from(s) else { return false };
        let front = (c[0] + d[0], c[1] + d[1]);
        self.block_at(c[0], c[1], s).is_some() && (!self.inside(front.0, front.1) || (self.block_at(front.0, front.1, s).is_none() && !self.solid(front.0, front.1, s)))
    }

    /// Could this door or window be on the map (the one at `except` in `wall_openings` left
    /// out, as when it's moved)? Its kind a door or window prop with a look, a side, a size,
    /// its bottom not under its slab's floor, the face it names an open one (`open_face`) and
    /// every other face its box covers too, and no other opening on that wall overlapping it;
    /// the same rules the content check reads (`Content::check_openings`). Changes nothing.
    pub fn can_open(&self, o: &content::WallOpening, except: Option<usize>, content: &Content) -> Result<(), NoOpening> {
        let kind = content.props.get(&o.kind).filter(|p| (p.category == "door" || p.category == "window") && (p.model.is_some() || !p.parts.is_empty()));
        let kind = kind.ok_or(NoOpening::Kind)?;
        let (side, d) = o.side_index().zip(o.toward()).ok_or(NoOpening::Side)?;
        let size = o.size(Some(kind));
        if size.0 <= 0 || size.1 <= 0 || size.0 > 16 * 64 || size.1 > 16 * 64 {
            return Err(NoOpening::Size);
        }
        if o.v < 0 {
            return Err(NoOpening::UnderFloor);
        }
        if !self.open_face(o.at, o.slab as i32, d) {
            return Err(NoOpening::NoWall);
        }
        if o.faces(size).into_iter().any(|(c, s)| !self.open_face(c, s, d)) {
            return Err(NoOpening::Leaves);
        }
        let (line, along, up) = o.span(size).ok_or(NoOpening::Side)?;
        let overlaps = self.wall_openings.iter().enumerate().filter(|(i, other)| Some(*i) != except && other.side_index() == Some(side)).any(|(_, other)| {
            let osize = other.size(content.props.get(&other.kind));
            other.span(osize).is_some_and(|(l, a, u)| l == line && along[0] < a[1] && a[0] < along[1] && up[0] < u[1] && u[0] < up[1])
        });
        if overlaps {
            return Err(NoOpening::Overlaps);
        }
        Ok(())
    }

    /// Puts a door or window on a wall face, kept in `wall_openings`' order (`WallOpening::key`):
    /// where it went, or nothing changes when `can_open` refuses.
    pub fn put_opening(&mut self, o: content::WallOpening, content: &Content) -> Result<usize, NoOpening> {
        self.can_open(&o, None, content)?;
        let i = self.wall_openings.partition_point(|p| p.key() <= o.key());
        self.wall_openings.insert(i, o);
        Ok(i)
    }

    /// Moves the door or window at `i` in `wall_openings` to `to`, kept in order: where it went,
    /// or nothing changes when `can_open` refuses (it is left out of the overlap test).
    pub fn move_opening(&mut self, i: usize, to: content::WallOpening, content: &Content) -> Result<usize, NoOpening> {
        if i >= self.wall_openings.len() {
            return Err(NoOpening::Gone);
        }
        self.can_open(&to, Some(i), content)?;
        self.wall_openings.remove(i);
        let j = self.wall_openings.partition_point(|p| p.key() <= to.key());
        self.wall_openings.insert(j, to);
        Ok(j)
    }

    /// Takes out the doors and windows whose wall is gone: a face their box covers no longer a
    /// block's open one (`open_face`), the block taken out, one put in front, the ground raised
    /// in front of it or the map made smaller. Called by `add_block` and `remove_block`, and by
    /// the editor after it raises ground (`set_level`) or resizes the map (`resize`), so they
    /// go in the same undo step; gives those taken.
    pub fn prune_openings(&mut self, content: &Content) -> Vec<content::WallOpening> {
        if self.wall_openings.is_empty() {
            return vec![];
        }
        let (kept, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.wall_openings).into_iter().partition(|o| {
            let Some(d) = o.toward() else { return true };
            let size = o.size(content.props.get(&o.kind));
            self.open_face(o.at, o.slab as i32, d) && o.faces(size).into_iter().all(|(c, s)| self.open_face(c, s, d))
        });
        self.wall_openings = kept;
        gone
    }

    /// The room a door on a wall face opens through the block at slab `s` of a cell, in slabs:
    /// a door (`door_props`) on each of its two opposite faces, standing on its slab's floor (a
    /// quarter cell above it at most) across the middle of the face, the lower of the two's
    /// tops rounded up. A window opens no way, nor a door on one face only (a niche). The cell
    /// then has a floor at `s` (`footings`), level with the cells either side.
    pub fn door_through(&self, x: i32, z: i32, s: Level) -> Option<Level> {
        if self.wall_openings.is_empty() || self.door_sizes.is_empty() || self.block_at(x, z, s).is_none() {
            return None;
        }
        let floor = 16 * s as i32;
        let door_on = |side: &str| -> Option<i32> {
            // the face's middle along the map's axis, in 32nds
            let mid = 32 * if matches!(side, "n" | "s") { x } else { z } + 16;
            self.wall_openings.iter().filter(|o| o.side == side).find_map(|o| {
                let own = self.door_sizes.iter().find(|(id, _)| *id == o.kind)?.1;
                let size = (if o.w > 0 { o.w as i32 } else { own.0 }, if o.h > 0 { o.h as i32 } else { own.1 });
                let (_, along, up) = o.span(size)?;
                let on = o.faces(size).contains(&([x, z], s as i32)) && along[0] <= mid && mid <= along[1] && (floor..=floor + 4).contains(&up[0]);
                on.then_some(up[1])
            })
        };
        let top = [("n", "s"), ("e", "w")].into_iter().find_map(|(a, b)| Some(door_on(a)?.min(door_on(b)?)))?;
        Level::try_from((top - floor + 15).div_euclid(16)).ok()
    }

    /// How high floor `floor` of a cell is halfway along its side towards (dx, dz), in levels:
    /// a void's floor is flat, or a ramp dug on it its (smooth) height there, a level down at
    /// its foot; the top is `edge_level`'s. None if the cell has no such floor.
    pub fn edge_level_on(&self, x: i32, z: i32, (dx, dz): (i32, i32), floor: Level) -> Option<f32> {
        let top = self.ground_at(x, z)?;
        // a block's top is flat, and so is the floor a door opens through a block
        if self.block_at(x, z, floor.saturating_sub(1)).is_some() || self.door_through(x, z, floor).is_some() {
            return Some(floor as f32);
        }
        if top == floor {
            if self.block_at(x, z, top).is_some() {
                return None;
            }
            return self.edge_level(x, z, (dx, dz));
        }
        if !self.voids_at(x, z).iter().any(|v| v.from == floor) {
            return None;
        }
        Some(match self.ramp_on(x, z, floor) {
            Some(r) => floor as f32 - 1.0 + ramps::profile(r.along(x as f64 + 0.5 + dx as f64 * 0.5, z as f64 + 0.5 + dz as f64 * 0.5).0 as f32),
            None => floor as f32,
        })
    }

    /// The floor a step from floor `floor` of a cell onto the next lands on, if the player can
    /// take it: one level with it where the two cells meet, with room above both, and on the
    /// next cell's top nothing in the way (`blocked`, a building's wall, as `can_step`); under
    /// ground nothing is built. Laid stairs (`stairs_between`) carry one a level up or down.
    /// On a map with no voids and no blocks, `can_step` from the cell's top.
    pub fn step_on(&self, blocked: &[bool], from: (i32, i32), floor: Level, to: (i32, i32)) -> Option<Level> {
        let d = (to.0 - from.0, to.1 - from.1);
        if !self.footings(from.0, from.1).any(|f| f.level == floor && f.walkable()) {
            return None;
        }
        let a = self.edge_level_on(from.0, from.1, d, floor)?;
        let b = self.index(to.0, to.1)?;
        self.footings(to.0, to.1)
            .filter(|f| f.walkable())
            .find(|f| {
                let level_with = self.edge_level_on(to.0, to.1, (-d.0, -d.1), f.level).is_some_and(|e| (a - e).abs() < 0.5);
                (level_with || self.stairs_between(from, floor, to, f.level)) && (f.room.is_some() || (!blocked[b] && !self.wall_between(from, to, floor)))
            })
            .map(|f| f.level)
    }

    /// The dug floors one can walk on but never reach on foot from the ground under the sky,
    /// as (x, z, floor), in the map's order: a sealed cavern, a tunnel with no mouth, one a
    /// ramp's missing from, a block roofing a floor no one can get under. Walked from every
    /// floor under the sky (a top, or a block's) not `blocked`, through `step_on` only.
    pub fn unreached_floors(&self, blocked: &[bool]) -> Vec<(i32, i32, Level)> {
        let mut seen: std::collections::HashSet<(i32, i32, Level)> = std::collections::HashSet::new();
        let mut queue = std::collections::VecDeque::new();
        for z in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                let sky = self.footings(x, z).find(|f| f.room.is_none()).map(|f| f.level);
                if let (Some(top), Some(i)) = (sky, self.index(x, z)) {
                    if !blocked[i] && seen.insert((x, z, top)) {
                        queue.push_back((x, z, top));
                    }
                }
            }
        }
        while let Some((x, z, floor)) = queue.pop_front() {
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(f) = self.step_on(blocked, (x, z), floor, (x + dx, z + dz)) {
                    if seen.insert((x + dx, z + dz, f)) {
                        queue.push_back((x + dx, z + dz, f));
                    }
                }
            }
        }
        let mut out = vec![];
        for z in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                for f in self.footings(x, z).filter(|f| f.room.is_some() && f.walkable()) {
                    if !seen.contains(&(x, z, f.level)) {
                        out.push((x, z, f.level));
                    }
                }
            }
        }
        out
    }
}

/// The room a floor needs above it to be walked on, in levels: a building's floor's (the
/// character's height and some room above it).
pub const HEADROOM: Level = content::FLOOR_LEVELS as Level;

/// A floor one can stand on in a cell: its top, or a void's floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Footing {
    pub level: Level,
    /// the room above it, in levels (None: open to the sky)
    pub room: Option<Level>,
}

impl Footing {
    /// Is there room to walk on it (`HEADROOM`)? A lower void is a crawl hole, never walked.
    pub fn walkable(&self) -> bool {
        self.room.is_none_or(|r| r >= HEADROOM)
    }
}

/// A cell's floors (`WorldMap::footings`): the ground's as they are, or worked out with the
/// cell's blocks.
enum Floors<A> {
    Ground(A),
    Built(std::vec::IntoIter<Footing>),
}

impl<A: Iterator<Item = Footing>> Iterator for Floors<A> {
    type Item = Footing;

    fn next(&mut self) -> Option<Footing> {
        match self {
            Floors::Ground(a) => a.next(),
            Floors::Built(b) => b.next(),
        }
    }
}

/// What a dig did (`WorldMap::dig`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dug {
    /// the top slab: the cell went down a level
    Lowered,
    /// a slab under the top: a void opened there, or one beside it in the column grew
    Opened,
}

/// Why a dig changed nothing (`WorldMap::dig`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoDig {
    Off,
    Abyss,
    /// water, for a block or a curve stroke (`diggable`)
    Water,
    /// water above the sea: a lake, whose surface digging could lower (`dig_floor`)
    Lake,
    /// a slab under the sea's floor: no hollows under water yet
    UnderWater,
    Ramp,
    Building,
    /// the slab is dug out already
    Open,
    /// the slab is above the cell's top: nothing there
    AboveTop,
    /// the slab is under the world's lowest level
    BelowMin,
    /// the top slab, with something standing on it
    StoodOn,
}

impl NoDig {
    /// Why, in the editor's words.
    pub fn why(self) -> &'static str {
        match self {
            NoDig::Off => "off the map",
            NoDig::Abyss => "the Abyss has nothing to dig",
            NoDig::Water => "water can't be dug",
            NoDig::Lake => "a lake's water isn't dug, only the sea's",
            NoDig::UnderWater => "no hollows under water, only its floor goes down",
            NoDig::Ramp => "a ramp is there",
            NoDig::Building => "a building stands there",
            NoDig::Open => "open already",
            NoDig::AboveTop => "above the ground",
            NoDig::BelowMin => "below the lowest level",
            NoDig::StoodOn => "something stands on it",
        }
    }
}

/// Why adding or removing a block changed nothing (`WorldMap::add_block`, `remove_block`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoBlock {
    /// the cell can't take one, as it can't be dug (off the map, the Abyss, water, a ramp,
    /// a building)
    Cell(NoDig),
    /// the slab is the cell's ground
    Ground,
    /// a block is there already
    Taken,
    /// the slab is outside the world's levels
    Beyond,
    /// a prop, a character, flooring or a jump's end is in that slab
    InTheWay,
    /// no block there to remove
    Empty,
    /// something stands on the block
    StoodOn,
}

impl From<NoDig> for NoBlock {
    fn from(why: NoDig) -> NoBlock {
        NoBlock::Cell(why)
    }
}

impl NoBlock {
    /// Why, in the editor's words.
    pub fn why(self) -> &'static str {
        match self {
            NoBlock::Cell(NoDig::Abyss) => "the Abyss holds nothing",
            NoBlock::Cell(NoDig::Water) => "no blocks on water",
            NoBlock::Cell(why) => why.why(),
            NoBlock::Ground => "that's the ground",
            NoBlock::Taken => "a block is there already",
            NoBlock::Beyond => "outside the world's levels",
            NoBlock::InTheWay => "something is in the way",
            NoBlock::Empty => "no block there",
            NoBlock::StoodOn => "something stands on it",
        }
    }
}

/// Why a door or a window can't go where it's asked (`WorldMap::can_open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoOpening {
    /// its kind is no door or window prop with a look (a model or shapes)
    Kind,
    /// its side isn't n, e, s or w
    Side,
    /// no size, or more than 64 cells either way
    Size,
    /// its bottom is under its slab's floor
    UnderFloor,
    /// the face it names isn't a block's with open space in front
    NoWall,
    /// its box leaves the wall: past a corner, the run's end or the storey's top
    Leaves,
    /// it overlaps another door or window on that wall
    Overlaps,
    /// the one to move isn't there any more
    Gone,
}

impl NoOpening {
    /// Why, in the editor's words.
    pub fn why(self) -> &'static str {
        match self {
            NoOpening::Kind => "that kind has no door or window model",
            NoOpening::Side => "that's no wall's side",
            NoOpening::Size => "it has no size",
            NoOpening::UnderFloor => "its bottom is under the floor",
            NoOpening::NoWall => "no open wall there",
            NoOpening::Leaves => "it leaves the wall (past a corner or the storey's top)",
            NoOpening::Overlaps => "it overlaps another door or window",
            NoOpening::Gone => "it isn't there any more",
        }
    }
}

/// A small deterministic generator (mulberry32), so procedural things come out the same.
#[derive(Clone, Debug)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Rng {
        Rng(seed)
    }

    #[allow(clippy::should_implement_trait)] // a generator, not an iterator
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let mut t = self.0;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64 / 4294967296.0) as f32
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

/// A building's floor's height, for a level's (`content::FLOOR_LEVELS` levels of ground).
pub fn floor_height(level_height: f32) -> f32 {
    level_height * content::FLOOR_LEVELS as f32
}

/// "#rrggbb" to linear colour.
pub fn color(hex: &str) -> [f32; 4] {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0xff00ff);
    let c = |s: u32| {
        let s = (s & 255) as f32 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    [c(v >> 16), c(v >> 8), c(v), 1.0]
}

/// A linear colour as the records write it: "#rrggbb" (sRGB).
pub fn hex_color(c: [f32; 3]) -> String {
    let s = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", s(c[0]), s(c[1]), s(c[2]))
}

/// A map from the content, its chunk files read from disk under `root` when it's chunked.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_map(root: &std::path::Path, content: &Content, id: &str) -> Result<WorldMap, String> {
    let e = content.maps.entry(id).ok_or_else(|| format!("no map {id}"))?;
    let chunks = if e.value.chunked() { content::disk::read_chunks(root, e.space, &e.value)? } else { vec![] };
    let mut m = WorldMap::from_chunks(&e.value, &chunks);
    m.know_doors(content);
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{Floor, Opening};

    /// The world's top, as the game's settings put it.
    const TOP: Level = 60;

    #[test]
    fn flooring_out_of_doors_is_one_tile_a_cell_kept_in_the_record() {
        let mut m = WorldMap::new("t", "Test", 6, 4, "grass");
        assert!(m.set_floor(1, 1, Some(("stone", 1, false)), false));
        assert!(!m.set_floor(1, 1, Some(("stone", 5, false)), false), "the same tile the same way round: no change");
        assert!(m.set_floor(1, 1, Some(("stone", 2, false)), false), "turned another way");
        assert!(m.set_floor(1, 1, Some(("stone", 2, false)), true) && m.floor_at(1, 1).unwrap().by_hand, "put there by hand now");
        assert!(m.set_floor(1, 1, Some(("stone", 2, true)), true) && m.floor_at(1, 1).unwrap().flip, "mirrored now");
        assert!(m.set_floor(5, 3, Some(("stone", 0, false)), false));
        assert_eq!(m.floors.len(), 2, "one to a cell");
        assert_eq!(m.floor_at(1, 1).map(|t| (t.tile.as_str(), t.turn)), Some(("stone", 2)));
        let back = WorldMap::from_record(&m.to_record());
        assert_eq!(back.floors, m.floors, "kept in the record");
        m.resize(4, 4, "grass");
        assert_eq!(m.floors.len(), 1, "what the map no longer holds goes");
        assert!(m.set_floor(1, 1, None, false) && m.floors.is_empty());
    }

    #[test]
    fn walls_block_and_doors_let_you_in() {
        let mut m = WorldMap::new("t", "Test", 8, 8, "grass");
        m.door_props = vec!["door".into()];
        m.buildings.push(Building {
            id: "house".into(),
            at: [2, 2],
            cells: vec!["###".into(), "###".into()],
            floors: vec![Floor { tile: "wood".into(), openings: vec![Opening { prop: "door".into(), cell: [1, 1], side: "s".into(), width: 1 }], ..Default::default() }],
            ..Default::default()
        });
        let blocked = vec![false; 64];
        assert!(m.can_step(&blocked, (3, 4), (3, 3)), "in through the door");
        assert!(m.can_step(&blocked, (3, 3), (3, 4)), "and out");
        assert!(!m.can_step(&blocked, (2, 4), (2, 3)), "the wall beside it");
        assert!(!m.can_step(&blocked, (5, 2), (4, 2)), "the east wall");
        assert!(m.can_step(&blocked, (3, 3), (2, 3)), "inside");
        assert!(m.can_step(&blocked, (6, 2), (5, 2)), "outside");
    }

    #[test]
    fn the_abyss_is_never_walked_on_nor_stood_on() {
        let mut m = WorldMap::new("t", "Test", 5, 3, "grass");
        m.level.fill(-2);
        let abyss = m.index(2, 1).unwrap();
        m.level[abyss] = content::ABYSS;
        assert_eq!((m.level_at(2, 1), m.ground_at(2, 1), m.ground_at(1, 1)), (Some(content::ABYSS), None, Some(-2)));
        let blocked = m.blocked(&Content::default());
        assert!(blocked[abyss] && blocked.iter().filter(|&&b| b).count() == 1, "only the Abyss blocks");
        for from in [(1, 1), (3, 1), (2, 0), (2, 2)] {
            let d = (2 - from.0, 1 - from.1);
            assert!(!m.ground_steps(from, (2, 1)) && !m.ground_steps((2, 1), from), "{from:?}");
            assert!(!m.can_step(&blocked, from, (2, 1)) && !m.can_step(&[false; 15], from, (2, 1)), "{from:?}");
            assert_eq!(m.edge_level(2, 1, (-d.0, -d.1)), None);
        }
        // on ground below 0, walking goes on as on 0
        assert!(m.can_step(&blocked, (0, 0), (1, 0)) && m.can_step(&blocked, (1, 0), (2, 0)));
        assert_eq!(m.ground_y(0.5, 0.5, -2, 2.0), -4.0);
        // the round trip keeps it
        let back = WorldMap::from_record(&m.to_record());
        assert_eq!(back.level, m.level);
    }

    #[test]
    fn walls_stand_on_ground_below_0_too() {
        let mut m = WorldMap::new("t", "Test", 8, 8, "grass");
        m.level.fill(-3);
        m.buildings.push(Building {
            id: "hut".into(),
            at: [2, 2],
            level: -3,
            cells: vec!["##".into(), "##".into()],
            floors: vec![Floor::default(), Floor::default()],
            ..Default::default()
        });
        // two floors of two levels each: -3 to 0, the roof from 1
        for level in [-3, -2, -1, 0] {
            assert!(m.wall_between((1, 2), (2, 2), level), "level {level}");
        }
        for level in [-4, 1, 9, content::ABYSS] {
            assert!(!m.wall_between((1, 2), (2, 2), level), "level {level}");
        }
        assert!(!m.can_step(&[false; 64], (1, 2), (2, 2)) && m.can_step(&[false; 64], (1, 1), (2, 1)));
    }

    /// A small map as a mapper saves it, on -20, -1, 0 and the Abyss (rows: '[' -20, '!' -1,
    /// '~' the Abyss): valid, read into the engine's map at its levels, drawn and walked as
    /// they say, and written back word for word, in rows and in chunks.
    #[test]
    fn a_map_below_0_with_the_abyss_from_its_file_to_its_ground() {
        let saved = r#"{"id": "deep", "name": "Deep", "width": 5, "height": 3, "legend": {"g": "grass"}, "terrain": ["ggggg", "ggggg", "ggggg"], "levels": ["[[!0~", "[[!0~", "[!!00"]}"#;
        let m: Map = serde_json::from_str(saved).unwrap();
        let mut c = Content::default();
        c.terrains.put(content::Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, content::Space::Content);
        c.maps.put(m.clone(), content::Space::Content);
        let problems: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("maps/deep")).collect();
        assert!(problems.is_empty(), "{problems:?}");
        let w = WorldMap::from_record(&m);
        assert_eq!([w.level_at(0, 0), w.level_at(2, 0), w.level_at(3, 0), w.level_at(4, 0), w.level_at(1, 2)], [Some(-20), Some(-1), Some(0), Some(content::ABYSS), Some(-1)]);
        assert_eq!((w.ground_at(4, 1), w.ground_y(0.5, 0.5, -20, 2.0), w.ground_y(2.5, 0.5, -1, 2.0)), (None, -40.0, -2.0));
        // walked: along -20 and onto -1 ... no (a cliff); off 0 into the Abyss: no
        let blocked = w.blocked(&c);
        assert!(blocked[4] && blocked[9] && !blocked[14] && blocked.iter().filter(|&&b| b).count() == 2);
        assert!(w.can_step(&blocked, (0, 0), (1, 0)) && !w.can_step(&blocked, (1, 0), (2, 0)) && !w.can_step(&blocked, (3, 0), (4, 0)));
        assert!(w.can_step(&blocked, (1, 2), (2, 2)) && w.can_step(&blocked, (3, 2), (4, 2)));
        // drawn: a top on -20 at its height; on the Abyss no floor, only the top closing it
        // where the faces into it stop, under the lowest ground
        let (tops, _, _) = mesh::ground_region(&w, &c, 2.0, mesh::whole(&w), &mesh::Alone);
        assert!(tops.vertices.iter().any(|v| v.pos[0] > 0.2 && v.pos[0] < 0.8 && (v.pos[1] + 40.0).abs() < 1e-4));
        let foot = -40.0 - mesh::ABYSS_DEPTH * 2.0;
        let abyss: Vec<f32> = tops.vertices.iter().filter(|v| v.pos[0] > 4.01 && v.pos[2] < 1.99).map(|v| v.pos[1]).collect();
        assert!(!abyss.is_empty() && abyss.iter().all(|&y| (y - foot).abs() < 1e-4), "over the Abyss: {abyss:?}");
        // written back: the same rows
        assert_eq!(content::to_text(&w.to_record()), content::to_text(&m));
        assert_eq!(w.to_record().levels, ["[[!0~", "[[!0~", "[!!00"]);
        // in chunks: numbers, -128 the Abyss; read back from their text, the same cells
        let mut big = w.clone();
        big.chunk = content::CHUNK;
        let (header, chunks) = big.records();
        let text = content::to_text(&chunks[0]);
        assert!(text.contains("[-20, -20, -1, 0, -128]") && text.contains("[-20, -1, -1, 0, 0]"), "{text}");
        let read: Chunk = serde_json::from_str(&text).unwrap();
        let back = WorldMap::from_chunks(&header, &[read]);
        assert_eq!(back.level, w.level);
        assert_eq!(content::to_text(&back.to_chunks()[0]), text);
    }

    /// Every map of the game's (`BF_MAPS_ROOT`: another tree's) through the engine's map and
    /// back: the same record and chunk files, word for word; its levels the world's
    /// (`settings/world.json`: min_level to max_level, or the Abyss).
    #[test]
    fn the_games_maps_go_through_the_engine_unchanged() {
        use std::path::{Path, PathBuf};
        let root = std::env::var_os("BF_MAPS_ROOT").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let text = |p: &Path| std::fs::read_to_string(p).unwrap().replace("\r\n", "\n");
        let world: content::Settings = serde_json::from_str(&text(&root.join("content/data/settings/world.json"))).unwrap();
        let mut seen = vec![];
        for entry in std::fs::read_dir(root.join("content/data/maps")).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let was = text(&path);
            let m: Map = serde_json::from_str(&was).unwrap();
            let chunks = if m.chunked() { content::disk::read_chunks(&root, content::Space::Content, &m).unwrap() } else { vec![] };
            let w = WorldMap::from_chunks(&m, &chunks);
            if let Some(i) = w.level.iter().position(|&l| !world.cell_level_ok(l)) {
                panic!("{}: level {} at {}, {}: the world's are {} to {}, or the Abyss", m.id, w.level[i], i % w.width, i / w.width, world.min_level, world.max_level);
            }
            let (header, again) = w.records();
            assert_eq!(content::to_text(&header), was, "{}: its record", m.id);
            let mut files: Vec<(String, String)> = chunks.iter().map(|c| format!("{}_{}.json", c.chunk[0], c.chunk[1])).map(|f| { let t = text(&path.with_extension("").join(&f)); (f, t) }).collect();
            files.sort();
            let mut written: Vec<(String, String)> = again.iter().map(|c| (format!("{}_{}.json", c.chunk[0], c.chunk[1]), content::to_text(c))).collect();
            written.sort();
            assert_eq!(written, files, "{}: its chunk files", m.id);
            // and once more, from what it wrote: the same cells
            let back = WorldMap::from_chunks(&header, &again);
            assert!(back.level == w.level && back.terrain == w.terrain && back.area == w.area && back.zone == w.zone, "{}: the cells", m.id);
            seen.push(m.id);
        }
        seen.sort();
        assert!(seen.len() >= 3, "the game's maps: {seen:?}");
    }

    #[test]
    fn a_map_round_trips() {
        let mut m = WorldMap::new("t", "Test", 5, 4, "grass");
        let sand = m.terrain_index("sand");
        m.terrain[7] = sand;
        m.level[3] = 2;
        m.tree_areas.push(TreeArea { mark: "a".into(), ..Default::default() });
        m.area[0] = 1;
        let r = m.to_record();
        assert_eq!(r.terrain[1], "ggsgg");
        assert_eq!(r.levels[0], "00020");
        assert_eq!(r.areas[0], "a....");
        let back = WorldMap::from_record(&r);
        assert_eq!(back.terrain_at(2, 1), Some("sand"));
        assert_eq!(back.level_at(3, 0), Some(2));
        assert_eq!(back.area[0], 1);
        assert_eq!(back.to_record(), r);
    }

    #[test]
    fn a_chunked_map_round_trips() {
        let mut m = WorldMap::new("big", "Big", 150, 100, "grass");
        let sand = m.terrain_index("sand");
        let rock = m.terrain_index("rock");
        for z in 0..100 {
            for x in 0..150 {
                let i = z * 150 + x;
                if (x * 7 + z * 3) % 11 == 0 {
                    m.terrain[i] = sand;
                }
                if x > 120 && z > 70 {
                    m.terrain[i] = rock;
                    m.level[i] = 12;
                }
            }
        }
        m.tree_areas.push(TreeArea { mark: "a".into(), ..Default::default() });
        m.area[0] = 1;
        m.zones.push(Zone { mark: "z".into(), ..Default::default() });
        m.zone[150 * 99 + 149] = 1;
        m.chunk = content::CHUNK;
        let (header, chunks) = m.records();
        assert_eq!(header.chunk, 64);
        assert!(header.terrain.is_empty() && header.levels.is_empty() && header.legend.is_empty());
        assert_eq!(header.terrains, vec!["grass", "sand", "rock"]);
        assert_eq!(header.chunk_grid(), (3, 2));
        assert_eq!(chunks.len(), 6);
        let back = WorldMap::from_chunks(&header, &chunks);
        let grids = [
            ("terrain", back.terrain.iter().map(|&v| v as u32).collect::<Vec<u32>>(), m.terrain.iter().map(|&v| v as u32).collect::<Vec<u32>>()),
            ("level", back.level.iter().map(|&v| v as u32).collect(), m.level.iter().map(|&v| v as u32).collect()),
            ("area", back.area.iter().map(|&v| v as u32).collect(), m.area.iter().map(|&v| v as u32).collect()),
            ("zone", back.zone.iter().map(|&v| v as u32).collect(), m.zone.iter().map(|&v| v as u32).collect()),
        ];
        for (name, got, want) in &grids {
            let first = got.iter().zip(want).position(|(a, b)| a != b);
            assert!(first.is_none() && got.len() == want.len(), "{name} differs first at cell {first:?} (x {}, z {}): {:?} instead of {:?}", first.map(|i| i % 150).unwrap_or(0), first.map(|i| i / 150).unwrap_or(0), first.map(|i| got[i]), first.map(|i| want[i]));
        }
        assert_eq!(back.level_at(149, 99), Some(12), "levels past 9 need no letters");
        assert_eq!(back.chunk, 64);
        // a square left out is blank
        let partial: Vec<Chunk> = chunks.iter().filter(|c| c.chunk != [0, 0]).cloned().collect();
        let sparse = WorldMap::from_chunks(&header, &partial);
        assert_eq!(sparse.terrain_at(0, 0), Some("grass"));
        assert_eq!(sparse.terrain_at(149, 99), Some("rock"));
        // back to rows: the same cells
        let mut rows = back.clone();
        rows.chunk = 0;
        let r = rows.to_record();
        assert_eq!(r.terrain.len(), 100);
        let again = WorldMap::from_record(&r);
        let same = (0..150 * 100).all(|i| again.terrains[again.terrain[i] as usize] == m.terrains[m.terrain[i] as usize]);
        assert!(same, "the rows hold the same terrains (their numbers may differ: the legend orders them)");
    }

    #[test]
    fn jumps_land_on_their_other_end_and_go_with_the_cells_they_need() {
        let mut m = WorldMap::new("gap", "Gap", 8, 6, "grass");
        m.jumps.push(content::Jump { from: [2, 3], to: [4, 3], one_way: false });
        m.jumps.push(content::Jump { from: [5, 1], to: [5, 3], one_way: true });
        // from either end of the first, the way of its other end; from the second's first only
        assert_eq!((m.jump_from((2, 3), (1, 0)), m.jump_from((4, 3), (-1, 0))), (Some((4, 3)), Some((2, 3))));
        assert_eq!((m.jump_from((2, 3), (-1, 0)), m.jump_from((2, 3), (0, 1))), (None, None));
        assert_eq!((m.jump_from((5, 1), (0, 1)), m.jump_from((5, 3), (0, -1))), (Some((5, 3)), None));
        assert!(m.jump_end(4, 3) && m.jump_end(5, 1) && !m.jump_end(3, 3));
        // kept in the record, and back
        assert_eq!(WorldMap::from_record(&m.to_record()).jumps, m.jumps);
        // the map cut down to 5 wide: the jump whose end it no longer holds goes
        m.resize(5, 6, "grass");
        assert_eq!(m.jumps.iter().map(|j| j.from).collect::<Vec<_>>(), [[2, 3]]);
    }

    /// Grass to walk on and a pond, for digging.
    fn dig_content() -> Content {
        let mut c = Content::default();
        for (id, walk) in [("grass", "walk"), ("pond", "water")] {
            c.terrains.put(content::Terrain { id: id.into(), pattern: id.into(), walk: walk.into(), ..Default::default() }, content::Space::Content);
        }
        c
    }

    fn void(x: i32, z: i32, from: Level, to: Level) -> Void {
        Void { at: [x, z], from, to }
    }

    #[test]
    fn digging_lowers_the_top_and_opens_voids_under_it() {
        let c = dig_content();
        let mut m = WorldMap::new("hill", "Hill", 6, 3, "grass");
        m.level.fill(5);
        // the top slab: the cell goes down a level, nothing hollow
        assert_eq!(m.dig(1, 1, 4, -20, &c), Ok(Dug::Lowered));
        assert_eq!((m.level_at(1, 1), m.voids.len()), (Some(4), 0));
        // a slab under the top: a void with ground left above it
        assert_eq!(m.dig(2, 1, 2, -20, &c), Ok(Dug::Opened));
        assert_eq!(m.voids_at(2, 1), [void(2, 1, 2, 3)]);
        assert_eq!((0..7).map(|s| m.solid(2, 1, s)).collect::<Vec<_>>(), [true, true, false, true, true, false, false]);
        // the top and its edges stay as they were: what stands, grows and is walked up there
        assert_eq!((m.level_at(2, 1), m.ground_at(2, 1), m.edge_level(2, 1, (1, 0))), (Some(5), Some(5), Some(5.0)));
        // one beside it in the column grows it; one a slab away is another
        assert_eq!(m.dig(2, 1, 3, -20, &c), Ok(Dug::Opened));
        assert_eq!(m.voids_at(2, 1), [void(2, 1, 2, 4)]);
        assert_eq!(m.dig(2, 1, 0, -20, &c), Ok(Dug::Opened));
        assert_eq!(m.voids_at(2, 1), [void(2, 1, 0, 1), void(2, 1, 2, 4)]);
        assert_eq!(m.dig(2, 1, 1, -20, &c), Ok(Dug::Opened));
        assert_eq!(m.voids_at(2, 1), [void(2, 1, 0, 4)], "the slab between: one void");
        // below 0 too, down to the lowest level
        assert_eq!(m.dig(2, 1, -1, -20, &c), Ok(Dug::Opened));
        assert_eq!(m.voids_at(2, 1), [void(2, 1, -1, 4)]);
        // what isn't there to dig
        assert_eq!(m.dig(2, 1, 2, -20, &c), Err(NoDig::Open));
        assert_eq!((m.dig(2, 1, 5, -20, &c), m.dig(2, 1, 9, -20, &c)), (Err(NoDig::AboveTop), Err(NoDig::AboveTop)));
        assert_eq!(m.dig(3, 1, -21, -20, &c), Err(NoDig::BelowMin));
        assert_eq!(m.dig(6, 1, 0, -20, &c), Err(NoDig::Off));
        // the roof dug away: the void is open to the sky, so it's lower ground
        assert_eq!(m.dig(2, 1, 4, -20, &c), Ok(Dug::Lowered));
        assert_eq!((m.level_at(2, 1), m.voids.len()), (Some(-1), 0));
        // a neighbour's voids are its own
        m.dig(3, 1, 1, -20, &c).unwrap();
        m.dig(3, 0, 1, -20, &c).unwrap();
        m.dig(3, 2, 2, -20, &c).unwrap();
        assert_eq!((m.voids_at(3, 1), m.voids_at(2, 1), m.voids_at(4, 1)), (&[void(3, 1, 1, 2)][..], &[][..], &[][..]));
        assert_eq!(m.voids, [void(3, 0, 1, 2), void(3, 1, 1, 2), void(3, 2, 2, 3)], "sorted by row, then cell");
    }

    #[test]
    fn what_cant_be_dug_stays_as_it_is() {
        let c = dig_content();
        let mut m = WorldMap::new("t", "Test", 8, 4, "grass");
        m.level.fill(4);
        let abyss = m.index(0, 0).unwrap();
        m.level[abyss] = content::ABYSS;
        let pond = m.terrain_index("pond");
        m.terrain[1] = pond;
        m.ramps.push(Ramp { at: [2, 0], ..Default::default() });
        m.buildings.push(Building { id: "hut".into(), at: [3, 0], level: 4, cells: vec!["#".into()], floors: vec![content::Floor::default()], ..Default::default() });
        // (the pond is a lake: water above the sea isn't dug; blocks and strokes refuse any water)
        for (x, why, dig_why) in [(0, NoDig::Abyss, NoDig::Abyss), (1, NoDig::Water, NoDig::Lake), (2, NoDig::Ramp, NoDig::Ramp), (3, NoDig::Building, NoDig::Building)] {
            for s in [3, 1] {
                assert_eq!(m.dig(x, 0, s, -20, &c), Err(dig_why), "{x}, slab {s}");
            }
            assert_eq!(m.dig_floor(x, 0, &c), Err(dig_why));
            assert_eq!(m.diggable(x, 0, &c), Err(why));
        }
        assert_eq!(m.diggable(-1, 0, &c), Err(NoDig::Off));
        // what stands on a top: it isn't lowered from under it, but dug under
        m.set_floor(4, 1, Some(("stone", 0, false)), false);
        m.jumps.push(content::Jump { from: [5, 1], to: [7, 1], one_way: false });
        m.actors.push(Actor { id: "kid".into(), at: [6, 2], level: 4, ..Default::default() });
        for (x, z) in [(4, 1), (5, 1), (7, 1), (6, 2)] {
            assert_eq!(m.dig(x, z, 3, -20, &c), Err(NoDig::StoodOn), "{x}, {z}");
            assert_eq!(m.dig(x, z, 1, -20, &c), Ok(Dug::Opened), "{x}, {z}");
        }
        let before = (m.level.clone(), m.voids.clone());
        assert_eq!(m.voids.len(), 4);
        // a character on another level isn't on this top
        m.actors[0].level = 2;
        assert_eq!(m.dig(6, 2, 3, -20, &c), Ok(Dug::Lowered));
        assert_ne!(m.level, before.0);
        assert_eq!(m.voids, before.1);
    }

    #[test]
    fn the_seabed_goes_deeper_and_stays_water() {
        let c = dig_content();
        let mut m = WorldMap::new("t", "Test", 8, 4, "grass");
        m.level.fill(2);
        // the sea: a pond at -3 along the west, opening onto it; a lake: a pond at 2 inland
        let pond = m.terrain_index("pond");
        for z in 0..4 {
            for x in 0..4 {
                let i = m.index(x, z).unwrap();
                (m.terrain[i], m.level[i]) = (pond, -3);
            }
        }
        let lake = m.index(6, 1).unwrap();
        m.terrain[lake] = pond;
        let surfaces = m.water_surfaces(&c);
        assert_eq!((surfaces[m.index(1, 1).unwrap()], surfaces[lake]), (Some(0), Some(2)));
        // a sea cell inside, and one on its edge by the bank: a level deeper, still water,
        // and no surface moves
        for (x, z) in [(1, 1), (3, 2)] {
            assert_eq!(m.dig_floor(x, z, &c), Ok(()));
            assert_eq!(m.dig(x, z, -4, -20, &c), Ok(Dug::Lowered), "{x}, {z}");
            assert_eq!((m.level_at(x, z), m.terrain_at(x, z)), (Some(-4), Some("pond")));
            assert_eq!(m.surface_at(&c, x, z), Some(0));
        }
        assert_eq!(m.water_surfaces(&c), surfaces);
        let before = (m.level.clone(), m.voids.clone());
        // what stays refused: a hollow under the seabed, under the lowest level, a lake
        assert_eq!(m.dig(1, 1, -6, -20, &c), Err(NoDig::UnderWater));
        assert_eq!(m.dig(2, 1, -21, -20, &c), Err(NoDig::BelowMin));
        let i = m.index(0, 3).unwrap();
        m.level[i] = -20;
        assert_eq!(m.dig(0, 3, -21, -20, &c), Err(NoDig::BelowMin), "the lowest level is the floor");
        m.level[i] = -3;
        for s in [1, 0] {
            assert_eq!(m.dig(6, 1, s, -20, &c), Err(NoDig::Lake), "slab {s}");
        }
        assert_eq!((&m.level, &m.voids), (&before.0, &before.1), "refused: nothing changed");
        assert_eq!(NoDig::Lake.why(), "a lake's water isn't dug, only the sea's");
        assert_eq!(NoDig::UnderWater.why(), "no hollows under water, only its floor goes down");
        // blocks and curve strokes still refuse the sea
        assert_eq!(m.diggable(1, 1, &c), Err(NoDig::Water));
        assert_eq!(m.add_block(block(1, 1, -4), -20, TOP, &c), Err(NoBlock::Cell(NoDig::Water)));
    }

    fn block(x: i32, z: i32, slab: Level) -> content::Block {
        content::Block { at: [x, z], slab, style: String::new() }
    }

    /// The map's files as text: the record and its chunk files.
    fn saved(m: &WorldMap) -> (String, Vec<String>) {
        let (map, chunks) = m.records();
        (content::to_text(&map), chunks.iter().map(content::to_text).collect())
    }

    #[test]
    fn blocks_fill_open_space_and_go_back_out() {
        let c = dig_content();
        for chunk in [0, 8] {
            let mut m = WorldMap::new("t", "Test", 12, 9, "grass");
            m.chunk = chunk;
            m.level.fill(2);
            m.dig(4, 4, 0, -20, &c).unwrap();
            let was = saved(&m);
            assert!(!was.0.contains("blocks") && was.1.iter().all(|t| !t.contains("blocks")), "no blocks, no list");
            // on the top, on a block, in a void; given back as put, kept in order
            let put = [block(9, 5, 2), block(1, 1, 2), block(1, 1, 3), block(4, 4, 0)];
            for b in &put {
                assert_eq!(m.add_block(b.clone(), -20, TOP, &c).as_ref(), Ok(b));
            }
            let brick = content::Block { style: "brick".into(), ..block(1, 1, 4) };
            m.add_block(brick.clone(), -20, TOP, &c).unwrap();
            assert_eq!(m.blocks, [block(1, 1, 2), block(1, 1, 3), brick.clone(), block(4, 4, 0), block(9, 5, 2)]);
            assert_eq!(m.block_at(1, 1, 4), Some(&brick));
            assert_eq!(m.block_at(1, 1, 5), None);
            // saved and read back: the same blocks, written the same again
            let blocked = saved(&m);
            let (rec, chunks) = m.records();
            let back = WorldMap::from_chunks(&rec, &chunks);
            assert_eq!((back.blocks.as_slice(), &back.voids, &back.level), (m.blocks.as_slice(), &m.voids, &m.level));
            assert_eq!(saved(&back), blocked);
            assert_eq!(rec.format, content::WFC_FORMAT);
            // taken back out in another order: the map as it was, to the byte
            for &(x, z, s) in &[(1, 1, 3), (9, 5, 2), (4, 4, 0), (1, 1, 2)] {
                assert_eq!(m.remove_block(x, z, s, &c).map(|b| b.key()), Ok((z, x, s)));
            }
            assert_eq!(m.remove_block(1, 1, 4, &c), Ok(brick), "its style too");
            assert_eq!(saved(&m), was, "chunk {chunk}");
        }
    }

    #[test]
    fn what_cant_take_a_block_stays_as_it_is() {
        let c = dig_content();
        let mut m = WorldMap::new("t", "Test", 8, 4, "grass");
        m.level.fill(4);
        let abyss = m.index(0, 0).unwrap();
        m.level[abyss] = content::ABYSS;
        let pond = m.terrain_index("pond");
        m.terrain[1] = pond;
        m.ramps.push(Ramp { at: [2, 0], ..Default::default() });
        m.buildings.push(Building { id: "hut".into(), at: [3, 0], level: 4, cells: vec!["#".into()], floors: vec![content::Floor::default()], ..Default::default() });
        m.dig(5, 2, 1, -20, &c).unwrap();
        m.add_block(block(6, 3, 4), -20, TOP, &c).unwrap();
        let before = m.clone();
        let refused = |m: &mut WorldMap, x: i32, z: i32, s: Level| m.add_block(block(x, z, s), -20, TOP, &c);
        for (x, why) in [(0, NoDig::Abyss), (1, NoDig::Water), (2, NoDig::Ramp), (3, NoDig::Building), (8, NoDig::Off)] {
            assert_eq!(refused(&mut m, x, 0, 4), Err(NoBlock::Cell(why)), "{x}");
        }
        assert_eq!(refused(&mut m, 4, 1, 3), Err(NoBlock::Ground), "the top slab");
        assert_eq!(refused(&mut m, 5, 2, 0), Err(NoBlock::Ground), "under a void");
        assert_eq!(refused(&mut m, 6, 3, 4), Err(NoBlock::Taken));
        assert_eq!((refused(&mut m, 4, 1, TOP), refused(&mut m, 4, 1, -21)), (Err(NoBlock::Beyond), Err(NoBlock::Beyond)));
        // the top slab, its top the world's top, is in: on a copy
        assert_eq!(TOP as u8, content::Settings::default().max_level);
        assert!(refused(&mut m.clone(), 4, 1, TOP - 1).is_ok());
        // what stands in the slab: flooring and a jump's end on the top, a character on its level
        m.set_floor(4, 1, Some(("stone", 0, false)), false);
        m.jumps.push(content::Jump { from: [5, 1], to: [7, 1], one_way: false });
        m.actors.push(Actor { id: "kid".into(), at: [6, 2], level: 4, ..Default::default() });
        m.actors.push(Actor { id: "mole".into(), at: [5, 2], level: 1, ..Default::default() });
        let stood = m.clone();
        for (x, z, s) in [(4, 1, 4), (5, 1, 4), (7, 1, 4), (6, 2, 4), (5, 2, 1)] {
            assert_eq!(refused(&mut m, x, z, s), Err(NoBlock::InTheWay), "{x}, {z}");
        }
        // over them it's free; a block on the top keeps the ground from being dug away
        assert!(refused(&mut m, 4, 1, 5).is_ok() && refused(&mut m, 6, 2, 5).is_ok());
        assert_eq!(m.dig(6, 3, 3, -20, &c), Err(NoDig::StoodOn));
        // nothing to take out, or something stands on it
        assert_eq!(m.remove_block(6, 3, 5, &c), Err(NoBlock::Empty));
        m.actors.push(Actor { id: "cat".into(), at: [6, 3], level: 5, ..Default::default() });
        assert_eq!(m.remove_block(6, 3, 4, &c), Err(NoBlock::StoodOn));
        m.actors.pop();
        m.remove_block(4, 1, 5, &c).unwrap();
        m.remove_block(6, 2, 5, &c).unwrap();
        assert_eq!(saved(&m), saved(&stood));
        // refused: nothing changed
        assert_eq!((m.blocks.as_slice(), &m.level, &m.voids), (before.blocks.as_slice(), &before.level, &before.voids));
        assert_eq!(NoBlock::Cell(NoDig::Water).why(), "no blocks on water");
    }

    #[test]
    fn can_add_and_can_remove_ask_without_changing() {
        let c = dig_content();
        let mut m = WorldMap::new("t", "Test", 8, 4, "grass");
        m.level.fill(4);
        let abyss = m.index(0, 0).unwrap();
        m.level[abyss] = content::ABYSS;
        let pond = m.terrain_index("pond");
        m.terrain[1] = pond;
        m.ramps.push(Ramp { at: [2, 0], ..Default::default() });
        m.buildings.push(Building { id: "hut".into(), at: [3, 0], level: 4, cells: vec!["#".into()], floors: vec![content::Floor::default()], ..Default::default() });
        m.dig(5, 2, 1, -20, &c).unwrap();
        m.add_block(block(6, 3, 4), -20, TOP, &c).unwrap();
        m.set_floor(4, 1, Some(("stone", 0, false)), false);
        m.actors.push(Actor { id: "kid".into(), at: [6, 2], level: 4, ..Default::default() });
        m.actors.push(Actor { id: "cat".into(), at: [6, 3], level: 5, ..Default::default() });
        let before = m.clone();
        let adds = [
            ((0, 0, 4), Err(NoBlock::Cell(NoDig::Abyss))),
            ((1, 0, 4), Err(NoBlock::Cell(NoDig::Water))),
            ((2, 0, 4), Err(NoBlock::Cell(NoDig::Ramp))),
            ((3, 0, 4), Err(NoBlock::Cell(NoDig::Building))),
            ((8, 0, 4), Err(NoBlock::Cell(NoDig::Off))),
            ((4, 2, TOP), Err(NoBlock::Beyond)),
            ((4, 2, -21), Err(NoBlock::Beyond)),
            ((4, 2, 3), Err(NoBlock::Ground)),
            ((6, 3, 4), Err(NoBlock::Taken)),
            ((4, 1, 4), Err(NoBlock::InTheWay)),
            ((6, 2, 4), Err(NoBlock::InTheWay)),
            ((4, 2, 4), Ok::<(), NoBlock>(())),
        ];
        for ((x, z, s), want) in adds {
            assert_eq!(m.can_add(x, z, s, -20, TOP, &c), want, "can_add {x}, {z}, {s}");
            // add_block refuses the same, and takes what can_add allows
            assert_eq!(m.clone().add_block(block(x, z, s), -20, TOP, &c).map(|_| ()), want, "add_block {x}, {z}, {s}");
        }
        let removes = [((6, 3, 5), Err(NoBlock::Empty)), ((6, 3, 4), Err(NoBlock::StoodOn))];
        for ((x, z, s), want) in removes {
            assert_eq!(m.can_remove(x, z, s, &c), want, "can_remove {x}, {z}, {s}");
            assert_eq!(m.clone().remove_block(x, z, s, &c).map(|_| ()), want, "remove_block {x}, {z}, {s}");
        }
        m.actors.pop();
        assert_eq!(m.can_remove(6, 3, 4, &c), Ok(()));
        m.actors.push(before.actors.last().unwrap().clone());
        // asking changed nothing
        assert_eq!((m.blocks.as_slice(), &m.level, &m.voids, &m.actors), (before.blocks.as_slice(), &before.level, &before.voids, &before.actors));
        // every refusal has words for the player
        for no in [NoBlock::Cell(NoDig::Abyss), NoBlock::Ground, NoBlock::Taken, NoBlock::Beyond, NoBlock::InTheWay, NoBlock::Empty, NoBlock::StoodOn] {
            assert!(!no.why().is_empty(), "{no:?}");
        }
    }

    #[test]
    fn blocks_are_floors_and_roofs() {
        let c = dig_content();
        let mut m = WorldMap::new("t", "Test", 6, 3, "grass");
        m.level.fill(2);
        m.dig(3, 1, 0, -20, &c).unwrap();
        for b in [block(1, 1, 2), block(1, 1, 3), block(2, 1, 4), block(3, 1, 0)] {
            m.add_block(b, -20, TOP, &c).unwrap();
        }
        let at = |x: i32| m.footings(x, 1).collect::<Vec<_>>();
        // a column of two on the top: its top is the floor, the ground under it is covered
        assert_eq!(at(1), [Footing { level: 4, room: None }]);
        // one floating two up: the ground is a floor roofed two levels up, the block's top the sky's
        assert_eq!(at(2), [Footing { level: 2, room: Some(2) }, Footing { level: 5, room: None }]);
        // one filling a void: no floor in there any more
        assert_eq!(at(3), [Footing { level: 2, room: None }]);
        // a cell without blocks as before
        assert_eq!(at(0), [Footing { level: 2, room: None }]);
        // a block's top is flat; a covered top has no edge
        assert_eq!((m.edge_level_on(1, 1, (1, 0), 4), m.edge_level_on(1, 1, (1, 0), 2)), (Some(4.0), None));
        // the walk starts from the sky floors: the floor under the floating block is reached
        // from beside it, and none is left unreached
        let blocked = vec![false; 18];
        assert_eq!(m.unreached_floors(&blocked), []);
        assert_eq!(m.step_on(&blocked, (0, 1), 2, (1, 1)), None, "up two levels");
        assert_eq!(m.step_on(&blocked, (2, 0), 2, (2, 1)), Some(2), "in under the block");
    }

    /// A step of blocks: a row one high in front of a row two high. Laid stairs on the side they
    /// share carry one up and down, as turned; without them, no way up.
    #[test]
    fn stairs_carry_one_a_level() {
        let c = dig_content();
        let mut m = WorldMap::new("t", "Test", 6, 4, "grass");
        for x in 1..=3 {
            for b in [block(x, 1, 0), block(x, 2, 0), block(x, 2, 1)] {
                m.add_block(b, -20, TOP, &c).unwrap();
            }
        }
        let blocked = vec![false; 24];
        let up = |m: &WorldMap, x: i32| m.step_on(&blocked, (x, 1), 1, (x, 2));
        assert_eq!((1..=3).map(|x| up(&m, x)).collect::<Vec<_>>(), [None, None, None]);
        // stairs (high blocks south, as written) at node [2, 2]: the columns either side of it
        let stairs = (String::from("stairs"), 0x0f | 0b1100 << 4);
        m.stair_modules = vec![stairs.clone()];
        let laid = |turn: u8| content::ModulePut { layer: content::ModuleLayer::Volume, at: [2, 2], slab: 0, module: "stairs".into(), turn, flip: false, by_hand: false };
        m.modules = vec![laid(0)];
        assert_eq!((1..=3).map(|x| up(&m, x)).collect::<Vec<_>>(), [Some(2), Some(2), None]);
        assert_eq!(m.step_on(&blocked, (1, 2), 2, (1, 1)), Some(1), "and down");
        assert!(m.stairs_between((2, 1), 1, (2, 2), 2) && !m.stairs_between((2, 1), 1, (2, 2), 3));
        // from the ground onto the step: no stairs there
        assert_eq!(m.step_on(&blocked, (1, 0), 0, (1, 1)), None);
        // turned to face the other way, or not stairs at all: no way up
        m.modules = vec![laid(2)];
        assert_eq!(up(&m, 1), None);
        m.modules = vec![laid(0)];
        m.stair_modules = vec![];
        assert_eq!(up(&m, 1), None);
        // learnt from the content: a module marked stairs
        let mut with = c.clone();
        with.modules.put(content::Module { id: "stairs".into(), stairs: true, occupancy: Some(content::Occupancy { low: "1111".into(), high: "0011".into() }), ..Default::default() }, content::Space::Content);
        m.know_doors(&with);
        assert_eq!(m.stair_modules, [stairs]);
        assert_eq!(up(&m, 1), Some(2));
    }

    /// Every committed map and the block house: what `unreached_floors` says is exactly the
    /// roofed floors a walk from every sky floor through `step_on` never reaches; on the house
    /// each laid stairs module carries one up a level.
    #[test]
    fn walkability_agrees_with_unreached_floors() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let content = content::disk::load(&root);
        let mut seen_house = false;
        for id in content.maps.iter().map(|m| m.id.clone()).collect::<Vec<_>>() {
            let m = load_map(&root, &content, &id).unwrap();
            let blocked = m.blocked(&content);
            let mut reached = std::collections::BTreeSet::new();
            let mut queue = vec![];
            for z in 0..m.height as i32 {
                for x in 0..m.width as i32 {
                    if let Some(f) = m.footings(x, z).find(|f| f.room.is_none()) {
                        if !blocked[m.index(x, z).unwrap()] && reached.insert((x, z, f.level)) {
                            queue.push((x, z, f.level));
                        }
                    }
                }
            }
            while let Some((x, z, f)) = queue.pop() {
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if let Some(g) = m.step_on(&blocked, (x, z), f, (x + dx, z + dz)) {
                        if reached.insert((x + dx, z + dz, g)) {
                            queue.push((x + dx, z + dz, g));
                        }
                    }
                }
            }
            let mut want = vec![];
            for z in 0..m.height as i32 {
                for x in 0..m.width as i32 {
                    want.extend(m.footings(x, z).filter(|f| f.room.is_some() && f.walkable() && !reached.contains(&(x, z, f.level))).map(|f| (x, z, f.level)));
                }
            }
            assert_eq!(m.unreached_floors(&blocked), want, "{id}");
            if id == "block_house" {
                seen_house = true;
                assert!(!m.stair_modules.is_empty());
                let mut stairs = 0;
                for p in m.modules.iter().filter(|p| p.module == "stairs") {
                    let (lo, hi) = (p.slab + 1, p.slab + 2);
                    let [x, z] = p.at;
                    let cells = [(x - 1, z - 1), (x, z - 1), (x - 1, z), (x, z)];
                    let goes = cells.iter().any(|&a| cells.iter().any(|&b| (a.0 - b.0).abs() + (a.1 - b.1).abs() == 1 && m.step_on(&blocked, a, lo, b) == Some(hi)));
                    assert!(goes, "the stairs at {:?} slab {} carry one up", p.at, p.slab);
                    stairs += 1;
                }
                assert!(stairs > 0);
            }
        }
        assert!(seen_house);
    }

    #[test]
    fn voids_are_put_back_in_shape() {
        let mut m = WorldMap::new("t", "Test", 4, 3, "grass");
        m.level.fill(6);
        m.level[2 * 4 + 3] = content::ABYSS;
        m.voids = vec![
            void(1, 1, 3, 4),
            void(0, 1, 1, 2),
            void(1, 1, 0, 2),
            void(1, 1, 1, 3), // overlaps both: one void 0 to 4
            void(2, 0, 2, 2), // empty
            void(9, 0, 1, 2), // off the map
            void(3, 2, 1, 2), // on the Abyss
            void(0, 0, 4, 6), // up to the top: lower ground
            void(2, 2, 2, 3),
            void(2, 2, 4, 9), // past the top: the top goes down to 4, and 2 to 3 stays
        ];
        m.normalize_voids();
        assert_eq!(m.voids, [void(0, 1, 1, 2), void(1, 1, 0, 4), void(2, 2, 2, 3)]);
        assert_eq!((m.level_at(0, 0), m.level_at(2, 2), m.level_at(1, 1), m.level_at(3, 2)), (Some(4), Some(4), Some(6), Some(content::ABYSS)));
        // all done already: nothing moves
        let once = (m.voids.clone(), m.level.clone());
        m.normalize_voids();
        assert_eq!((m.voids.clone(), m.level.clone()), once);
        // the map cut down: what it no longer holds goes
        m.resize(2, 3, "grass");
        assert_eq!(m.voids, [void(0, 1, 1, 2), void(1, 1, 0, 4)]);
    }

    /// A top set over voids stays where it's put: a void reaching it is cut off under it or
    /// gone, the Abyss takes them all, raising leaves them be; other cells' voids are kept,
    /// and what's left is in shape already (load changes nothing).
    #[test]
    fn a_top_set_over_voids_keeps_them_under_it() {
        let mut m = WorldMap::new("t", "Test", 4, 3, "grass");
        m.level.fill(8);
        m.voids = vec![void(1, 0, 4, 6), void(1, 1, 1, 2), void(1, 1, 3, 6), void(2, 1, 1, 3), void(3, 1, 2, 4)];
        m.normalize_voids();
        let kept = m.voids.clone();
        // down to 5: 3 to 6 cut to 3 to 4, 1 to 2 kept
        m.set_level(1, 1, 5);
        assert_eq!((m.level_at(1, 1), m.voids_at(1, 1)), (Some(5), &[void(1, 1, 1, 2), void(1, 1, 3, 4)][..]));
        // down to 2: 1 to 3 has nothing left under the top
        m.set_level(2, 1, 2);
        assert_eq!((m.level_at(2, 1), m.voids_at(2, 1)), (Some(2), &[][..]));
        // the Abyss: none
        m.set_level(3, 1, content::ABYSS);
        assert_eq!((m.level_at(3, 1), m.voids_at(3, 1)), (Some(content::ABYSS), &[][..]));
        // up: as they were; off the map: nothing
        m.set_level(1, 0, 9);
        assert_eq!((m.level_at(1, 0), m.voids_at(1, 0)), (Some(9), &kept[..1]));
        m.set_level(9, 9, 1);
        let once = (m.voids.clone(), m.level.clone());
        m.normalize_voids();
        assert_eq!((m.voids.clone(), m.level.clone()), once);
    }

    /// A dug map (a hole, a tunnel across a chunk's edge, a cavern) is saved as format 2 and
    /// read back to the same cells, as rows and as chunks, and saved again to the same text;
    /// filled in, it's saved as before; voids out of shape in a file are tidied on reading.
    #[test]
    fn a_dug_map_is_saved_and_read_back_as_it_was() {
        let c = dig_content();
        let mut m = WorldMap::new("hill", "Hill", 70, 4, "grass");
        m.level.fill(5);
        assert_eq!(m.dig(20, 2, 4, -20, &c), Ok(Dug::Lowered), "a hole");
        for x in 60..68 {
            assert_eq!(m.dig(x, 1, 2, -20, &c), Ok(Dug::Opened), "the tunnel at {x}");
        }
        for (x, z, s) in [(10, 1, 1), (10, 1, 2), (10, 1, 3), (11, 1, 2), (10, 2, 2)] {
            m.dig(x, z, s, -20, &c).unwrap();
        }
        assert_eq!(m.voids_at(10, 1), [void(10, 1, 1, 4)], "the cavern's tall cell");
        let text = |r: &Map| content::to_text(r);
        let chunk_texts = |cs: &[Chunk]| cs.iter().map(content::to_text).collect::<Vec<_>>();
        // rows
        let r = m.to_record();
        assert_eq!((r.format, r.voids.len()), (content::VOID_FORMAT, m.voids.len()));
        let read: Map = serde_json::from_str(&text(&r)).unwrap();
        let back = WorldMap::from_record(&read);
        assert_eq!((&back.level, &back.voids), (&m.level, &m.voids));
        assert_eq!(text(&back.to_record()), text(&r), "saved again: the same text");
        // chunks: the tunnel's voids in the two squares it runs through
        let mut big = m.clone();
        big.chunk = content::CHUNK;
        let (header, chunks) = big.records();
        assert_eq!((header.format, header.voids.len()), (content::VOID_FORMAT, 0));
        assert_eq!(chunks.iter().map(|c| c.voids.len()).collect::<Vec<_>>(), [3 + 4, 4], "the cavern's 3 voids and 4 of the tunnel's; its other 4");
        let header: Map = serde_json::from_str(&text(&header)).unwrap();
        let read: Vec<Chunk> = chunk_texts(&chunks).iter().map(|t| serde_json::from_str(t).unwrap()).collect();
        let back = WorldMap::from_chunks(&header, &read);
        assert_eq!((&back.level, &back.voids), (&m.level, &m.voids));
        let (h2, c2) = back.records();
        assert_eq!((text(&h2), chunk_texts(&c2)), (text(&header), chunk_texts(&chunks)));
        // filled in: no format, no voids, as an old map
        let mut filled = m.clone();
        filled.voids.clear();
        let r = filled.to_record();
        assert_eq!((r.format, r.voids.len()), (0, 0));
        assert!(!text(&r).contains("format") && !text(&r).contains("voids"));
        // a file's voids touching and up to the top: merged, and the top lowered
        let hand = Map { voids: vec![void(3, 0, 1, 2), void(3, 0, 2, 3), void(4, 0, 3, 5)], ..filled.to_record() };
        let tidy = WorldMap::from_record(&hand);
        assert_eq!(tidy.voids, [void(3, 0, 1, 3)]);
        assert_eq!(tidy.level_at(4, 0), Some(3));
    }

    #[test]
    fn a_cells_floors_are_its_voids_and_its_top() {
        let mut m = WorldMap::new("t", "Test", 3, 1, "grass");
        m.level.fill(7);
        m.voids = vec![void(1, 0, -2, -1), void(1, 0, 1, 3)];
        let floors: Vec<Footing> = m.footings(1, 0).collect();
        assert_eq!(floors, [Footing { level: -2, room: Some(1) }, Footing { level: 1, room: Some(2) }, Footing { level: 7, room: None }]);
        assert_eq!(floors.iter().map(Footing::walkable).collect::<Vec<_>>(), [false, true, true], "a level of room is a crawl hole");
        assert_eq!(m.footings(0, 0).collect::<Vec<_>>(), [Footing { level: 7, room: None }]);
        m.level[0] = content::ABYSS;
        assert_eq!((m.footings(0, 0).count(), m.footings(5, 0).count()), (0, 0));
        assert_eq!((m.edge_level_on(1, 0, (1, 0), 1), m.edge_level_on(1, 0, (1, 0), 7), m.edge_level_on(1, 0, (1, 0), 2)), (Some(1.0), Some(7.0), None));
    }

    /// A hill (level 4) with ground at 1 to its west and 0 to its south, and a tunnel at 1
    /// dug through it from the west.
    #[test]
    fn a_tunnel_is_walked_through_and_its_walls_hold() {
        let c = dig_content();
        let mut m = WorldMap::new("t", "Test", 7, 4, "grass");
        for z in 0..4 {
            for x in 0..7 {
                m.level[z * 7 + x] = if z == 3 { 0 } else if x < 2 { 1 } else { 4 };
            }
        }
        for x in 2..6 {
            for s in [1, 2] {
                assert_eq!(m.dig(x, 1, s, -20, &c), Ok(Dug::Opened));
            }
        }
        assert_eq!(m.voids_at(4, 1), [void(4, 1, 1, 3)]);
        let mut blocked = vec![false; 28];
        // trees on the hill over the tunnel block its top, not the tunnel
        blocked[m.index(3, 1).unwrap()] = true;
        // in at the mouth from the ground beside it, along, and out again
        assert_eq!(m.step_on(&blocked, (1, 1), 1, (2, 1)), Some(1));
        assert_eq!(m.step_on(&blocked, (2, 1), 1, (3, 1)), Some(1));
        assert_eq!(m.step_on(&blocked, (3, 1), 1, (2, 1)), Some(1));
        assert_eq!(m.step_on(&blocked, (2, 1), 1, (1, 1)), Some(1));
        // its walls: the rock beside it, and its end
        assert_eq!(m.step_on(&blocked, (3, 1), 1, (3, 0)), None);
        assert_eq!(m.step_on(&blocked, (3, 1), 1, (3, 2)), None);
        assert_eq!(m.step_on(&blocked, (5, 1), 1, (6, 1)), None);
        // over it on the hill, as before: the top floor, blocked where the trees are
        assert_eq!(m.step_on(&blocked, (2, 0), 4, (2, 1)), Some(4));
        assert_eq!(m.step_on(&blocked, (2, 1), 4, (3, 1)), None);
        assert_eq!(m.step_on(&blocked, (1, 1), 1, (1, 0)), Some(1));
        // a floor the cell doesn't have isn't stood on; a ledge isn't stepped down
        assert_eq!(m.step_on(&blocked, (3, 1), 2, (4, 1)), None);
        assert_eq!(m.step_on(&blocked, (2, 3), 0, (2, 2)), None);
        // a crawl hole: dug a level high, never walked into
        assert_eq!(m.dig(5, 2, 1, -20, &c), Ok(Dug::Opened));
        assert_eq!(m.step_on(&blocked, (5, 1), 1, (5, 2)), None);
        // the walk up there and down here never mixes: the top doesn't know the tunnel
        assert!(m.can_step(&blocked, (2, 0), (2, 1)) && !m.can_step(&blocked, (1, 1), (2, 1)));
    }

    /// On a map with no voids, a step from a cell's top goes where `can_step` says and lands
    /// on the next cell's top: hills, a ramp, the Abyss, a building's walls, blocked cells.
    #[test]
    fn with_no_voids_a_step_is_as_it_always_was() {
        let mut m = WorldMap::new("t", "Test", 9, 9, "grass");
        let mut rng = Rng::new(7);
        for l in m.level.iter_mut() {
            *l = (rng.next() * 3.0) as Level - 1;
        }
        // a ramp up north from 1 to 2
        for (x, z, l) in [(4, 3, 2), (4, 4, 2), (4, 5, 1)] {
            m.level[z * 9 + x] = l;
        }
        m.ramps.push(Ramp { at: [4, 4], up: "n".into(), ..Default::default() });
        m.level[8 * 9 + 8] = content::ABYSS;
        m.level[8 * 9 + 7] = 0;
        m.buildings.push(Building { id: "hut".into(), at: [1, 1], level: m.level[9 + 1], cells: vec!["##".into()], floors: vec![content::Floor::default()], ..Default::default() });
        let blocked: Vec<bool> = (0..81).map(|_| rng.next() < 0.15).collect();
        let mut steps = 0;
        for z in 0..9 {
            for x in 0..9 {
                for d in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (from, to) = ((x, z), (x + d.0, z + d.1));
                    let was = m.can_step(&blocked, from, to).then(|| m.level_at(to.0, to.1).unwrap());
                    let top = m.ground_at(x, z).unwrap_or(0);
                    assert_eq!(m.step_on(&blocked, from, top, to), was, "{from:?} to {to:?}");
                    steps += was.is_some() as usize;
                }
            }
        }
        assert!(steps > 40, "some steps were taken: {steps}");
        assert!(m.step_on(&blocked, (4, 5), 1, (4, 4)).is_some() || blocked[4 * 9 + 4], "up the ramp");
    }
}
