//! The game's content as data: creatures, moves, types, abilities, items, natures, growth
//! rates, egg groups, regions, encounters, parties, and the world (settings, terrains,
//! props, maps). One JSON file per record, in two spaces with the same layout:
//!
//! - `content/`: the game's own content. Committed; what the public game ships.
//! - `temporary/`: placeholders imported locally by a private tool (not in the repository), to
//!   build and test with until original content replaces them. Never committed.
//!
//! A space is `data/<collection>/<id>.json` + `assets/` (pictures and sounds its records
//! name). When both spaces have a record with the same id, the game's own wins. For the
//! browser, a space's files are packed into one `bundle.json` (`content bundle <space>`).

pub mod delete;
pub mod diff;
pub mod rename;
pub mod building;
pub mod model;
pub mod module;
pub mod module_use;
pub mod ramp;
pub mod recipe;
pub mod script;
pub mod socket;
pub mod vfx;

use std::collections::{BTreeMap, HashMap};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub use building::*;
pub use model::*;
pub use module::*;
pub use ramp::*;
pub use recipe::*;
pub use vfx::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Space {
    /// the game's own content (committed)
    Content,
    /// imported placeholders (never committed)
    Temporary,
}

impl Space {
    pub const ALL: [Space; 2] = [Space::Content, Space::Temporary];

    /// The space's folder at the root of the project (and of the site).
    pub fn dir(self) -> &'static str {
        match self {
            Space::Content => "content",
            Space::Temporary => "temporary",
        }
    }

    /// Where a record's asset path points, from the root.
    pub fn asset(self, path: &str) -> String {
        format!("{}/assets/{path}", self.dir())
    }
}

/// A kind of record, stored under `data/<COLLECTION>/`.
pub trait Record: Serialize + DeserializeOwned + Clone {
    const COLLECTION: &'static str;
    fn id(&self) -> &str;
}

macro_rules! record {
    ($t:ty, $c:literal) => {
        impl Record for $t {
            const COLLECTION: &'static str = $c;
            fn id(&self) -> &str {
                &self.id
            }
        }
    };
}
record!(TypeDef, "types");
record!(Creature, "creatures");
record!(Move, "moves");
record!(Ability, "abilities");
record!(Item, "items");
record!(Nature, "natures");
record!(GrowthRate, "growth_rates");
record!(EggGroup, "egg_groups");
record!(Region, "regions");
record!(Encounter, "encounters");
record!(Party, "parties");
record!(Settings, "settings");
record!(Terrain, "terrains");
record!(Prop, "props");
record!(Map, "maps");
record!(Spawns, "spawns");
record!(World, "worlds");
record!(Template, "templates");
record!(Fx, "fx");
record!(Module, "modules");
record!(Recipe, "recipes");
record!(VfxSystem, "vfx");
record!(VfxEmitter, "emitters");

pub const COLLECTIONS: [&str; 23] = [
    "types", "creatures", "moves", "abilities", "items", "natures", "growth_rates", "egg_groups", "regions", "encounters", "parties",
    "settings", "terrains", "props", "maps", "spawns", "worlds", "templates", "fx", "modules", "recipes", "vfx", "emitters",
];

#[derive(Clone, Debug)]
pub struct Entry<T> {
    pub value: T,
    pub space: Space,
}

/// The records of one kind, the game's own over temporary ones.
#[derive(Clone, Debug)]
pub struct Collection<T> {
    entries: Vec<Entry<T>>,
    index: HashMap<String, usize>,
}

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Collection { entries: vec![], index: HashMap::new() }
    }
}

impl<T: Record> Collection<T> {
    pub fn get(&self, id: &str) -> Option<&T> {
        self.index.get(id).map(|&i| &self.entries[i].value)
    }

    pub fn entry(&self, id: &str) -> Option<&Entry<T>> {
        self.index.get(id).map(|&i| &self.entries[i])
    }

    pub fn contains(&self, id: &str) -> bool {
        self.index.contains_key(id)
    }

    pub fn entries(&self) -> &[Entry<T>] {
        &self.entries
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|e| &e.value)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds a record; one with the same id is replaced by the game's own, or by a later
    /// one from the same space.
    fn insert(&mut self, value: T, space: Space) {
        self.put_in(value, space, false)
    }

    /// Adds or replaces a record whatever the spaces (the editor, saving one).
    pub fn put(&mut self, value: T, space: Space) {
        self.put_in(value, space, true)
    }

    /// Takes a record out (the editor, deleting one).
    pub fn remove(&mut self, id: &str) -> Option<Entry<T>> {
        let i = self.index.remove(id)?;
        let out = self.entries.remove(i);
        self.index = self.entries.iter().enumerate().map(|(i, e)| (e.value.id().to_string(), i)).collect();
        Some(out)
    }

    fn put_in(&mut self, value: T, space: Space, always: bool) {
        match self.index.get(value.id()) {
            Some(&i) => {
                if always || !(self.entries[i].space == Space::Content && space == Space::Temporary) {
                    self.entries[i] = Entry { value, space };
                }
            }
            None => {
                self.index.insert(value.id().to_string(), self.entries.len());
                self.entries.push(Entry { value, space });
            }
        }
    }

    /// Orders the records (by number, then id, for most collections).
    pub fn sort_by_key<K: Ord>(&mut self, key: impl Fn(&T) -> K) {
        self.entries.sort_by_key(|e| key(&e.value));
        self.index = self.entries.iter().enumerate().map(|(i, e)| (e.value.id().to_string(), i)).collect();
    }
}

/// A record as the text of its file: 2-space indents, short lists and small objects on one
/// line, lists of those one item per line, so records read well and diff line by line (the
/// same layout as the placeholder import writes).
pub fn to_text<T: Serialize>(record: &T) -> String {
    let value = serde_json::to_value(record).unwrap_or_default();
    let mut out = String::new();
    pretty(&value, 0, &mut out);
    out.push('\n');
    out
}

fn is_scalar(v: &serde_json::Value) -> bool {
    !v.is_array() && !v.is_object()
}

/// A list of scalars, or of lists of scalars, or an object of those: on one line.
fn inline(v: &serde_json::Value) -> Option<String> {
    use serde_json::Value;
    let flat = |x: &Value| is_scalar(x) || x.as_array().map(|a| a.iter().all(is_scalar)).unwrap_or(false);
    match v {
        Value::Array(a) if a.iter().all(flat) => {
            let items: Vec<String> = a.iter().map(|x| inline(x).unwrap_or_default()).collect();
            Some(format!("[{}]", items.join(", ")))
        }
        Value::Object(o) if o.values().all(flat) => {
            let items: Vec<String> = o.iter().map(|(k, x)| format!("{}: {}", serde_json::to_string(k).unwrap_or_default(), inline(x).unwrap_or_default())).collect();
            Some(if items.is_empty() { "{}".into() } else { format!("{{ {} }}", items.join(", ")) })
        }
        Value::Array(_) | Value::Object(_) => None,
        _ => Some(serde_json::to_string(v).unwrap_or_default()),
    }
}

fn pretty(v: &serde_json::Value, indent: usize, out: &mut String) {
    use serde_json::Value;
    let pad = "  ".repeat(indent);
    let inner = "  ".repeat(indent + 1);
    match v {
        Value::Object(o) if !o.is_empty() => {
            out.push_str("{\n");
            for (i, (k, x)) in o.iter().enumerate() {
                out.push_str(&inner);
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push_str(": ");
                pretty(x, indent + 1, out);
                out.push_str(if i + 1 < o.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad);
            out.push('}');
        }
        Value::Array(a) if !a.is_empty() => {
            if a.iter().all(is_scalar) {
                if let Some(line) = inline(v).filter(|l| l.len() <= 100) {
                    out.push_str(&line);
                    return;
                }
            }
            // one item per line: on one line if it fits, else laid out
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                out.push_str(&inner);
                match inline(x).filter(|l| l.len() <= 120) {
                    Some(line) => out.push_str(&line),
                    None => pretty(x, indent + 1, out),
                }
                out.push_str(if i + 1 < a.len() { ",\n" } else { "\n" });
            }
            out.push_str(&pad);
            out.push(']');
        }
        _ => out.push_str(&inline(v).unwrap_or_default()),
    }
}

/// A space's files in one file, for the browser.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bundle {
    /// "game-content/1"
    pub format: String,
    pub space: Space,
    /// "creatures/voltkit.json" -> the record
    pub files: BTreeMap<String, serde_json::Value>,
}

pub const FORMAT: &str = "game-content/1";

#[derive(Clone, Debug, Default)]
pub struct Content {
    pub types: Collection<TypeDef>,
    pub creatures: Collection<Creature>,
    pub moves: Collection<Move>,
    pub abilities: Collection<Ability>,
    pub items: Collection<Item>,
    pub natures: Collection<Nature>,
    pub growth_rates: Collection<GrowthRate>,
    pub egg_groups: Collection<EggGroup>,
    pub regions: Collection<Region>,
    pub encounters: Collection<Encounter>,
    pub parties: Collection<Party>,
    pub settings: Collection<Settings>,
    pub terrains: Collection<Terrain>,
    pub props: Collection<Prop>,
    pub maps: Collection<Map>,
    pub spawns: Collection<Spawns>,
    pub worlds: Collection<World>,
    pub templates: Collection<Template>,
    /// abilities' effects: hand-drawn flipbooks on simple meshes
    pub fx: Collection<Fx>,
    /// the pieces the map's solver lays (WFC)
    pub modules: Collection<Module>,
    /// patterns of blocks that force a tag on the modules laid there (volume layer)
    pub recipes: Collection<Recipe>,
    /// particle systems: emitters and their module stacks, played by id
    pub vfx: Collection<VfxSystem>,
    /// shared emitters the systems extend
    pub emitters: Collection<VfxEmitter>,
    /// what couldn't be read
    pub problems: Vec<String>,
}

/// The solver's lists a map has, named for a message: "blocks, modules and a wfc header".
fn solver_lists(blocks: bool, strokes: bool, modules: bool, wfc: bool) -> String {
    let names: Vec<&str> = [(blocks, "blocks"), (strokes, "strokes"), (modules, "modules"), (wfc, "a wfc header")].into_iter().filter(|(on, _)| *on).map(|(_, n)| n).collect();
    match names.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// What's out of place in a map's (or a chunk's) ground under strokes, `w` by `h` cells (a
/// chunk's square): a cell off it, or out of order, or twice.
fn under_order(under: &[Under], (w, h): (i32, i32)) -> Vec<String> {
    let mut out = vec![];
    for u in under.iter().filter(|u| u.at[0] < 0 || u.at[1] < 0 || u.at[0] >= w || u.at[1] >= h) {
        out.push(format!("under: the cell {}, {} is off the map (or its square): it's dropped", u.at[0], u.at[1]));
    }
    for pair in under.windows(2).filter(|p| p[0].key() >= p[1].key()) {
        let what = if pair[0].key() == pair[1].key() { "there twice: one a cell (a save keeps the first)" } else { "out of order (row by row): a save puts it in order" };
        out.push(format!("under: the cell {}, {} is {what}", pair[1].at[0], pair[1].at[1]));
    }
    out
}

/// What's out of order in a map's (or a chunk's) solver lists, as a save would put them: each
/// sorted by its key, one record a place.
fn solver_order(blocks: &[Block], strokes: &[Stroke], modules: &[ModulePut]) -> Vec<String> {
    let mut out = vec![];
    if !blocks.is_sorted_by_key(Block::key) {
        out.push("the blocks aren't in order (row by row, then up): a save puts them in order".to_string());
    }
    for pair in blocks.windows(2).filter(|p| p[0].key() == p[1].key()) {
        out.push(format!("two blocks at {}, {} slab {}: one a place (a save keeps the first)", pair[1].at[0], pair[1].at[1], pair[1].slab));
    }
    if !strokes.is_sorted() {
        out.push("the strokes aren't in order (by style, then points): a save puts them in order".to_string());
    }
    for pair in strokes.windows(2).filter(|p| p[0] == p[1]) {
        out.push(format!("the stroke \"{}\" is there twice (a save keeps one)", pair[1].style));
    }
    if !modules.is_sorted_by_key(ModulePut::key) {
        out.push("the modules aren't in order (by layer, row by row, then up): a save puts them in order".to_string());
    }
    for pair in modules.windows(2).filter(|p| p[0].place() == p[1].place()) {
        let p = &pair[1];
        out.push(format!("modules: {} node [{}, {}] slab {}: two modules there (a save keeps the first)", p.layer.name(), p.at[0], p.at[1], p.slab));
    }
    out
}

/// What's wrong with one chunk file of a chunked map, read as the square `cx`, `cz`
/// (`<cx>_<cz>.json`): the check's lines for it (`disk::check_chunks` says them for every
/// file on disk; the editor's JSON panel for a square edited by hand).
pub fn check_chunk(m: &Map, c: &Chunk, (cx, cz): (i32, i32), world: &Settings) -> Vec<String> {
    let at = format!("maps/{}", m.id);
    let name = format!("{cx}_{cz}.json");
    let mut out = vec![];
    if c.map != m.id || c.chunk != [cx, cz] {
        out.push(format!("{at}: chunk {name} says it's {} {:?}", c.map, c.chunk));
    }
    let n = m.chunk as usize;
    let shape = |rows: &[Vec<u8>]| rows.len() <= n && rows.iter().all(|r| r.len() <= n);
    let level_shape = c.levels.len() <= n && c.levels.iter().all(|r| r.len() <= n);
    if c.terrain.len() > n || c.terrain.iter().any(|r| r.len() > n) || !level_shape || !shape(&c.areas) || !shape(&c.zones) {
        out.push(format!("{at}: chunk {name} has rows past {n} cells"));
    }
    if c.terrain.iter().flatten().any(|&t| t as usize >= m.terrains.len()) {
        out.push(format!("{at}: chunk {name} uses a terrain past the map's list of {}", m.terrains.len()));
    }
    if c.levels.iter().flatten().any(|&l| !world.cell_level_ok(l)) {
        out.push(format!("{at}: chunk {name}: levels must be {} to {}, or the Abyss ({ABYSS})", world.min_level, world.max_level));
    }
    if c.areas.iter().flatten().any(|&a| a as usize > m.tree_areas.len()) {
        out.push(format!("{at}: chunk {name} names a tree area the map doesn't have"));
    }
    if c.zones.iter().flatten().any(|&z| z as usize > m.zones.len()) {
        out.push(format!("{at}: chunk {name} names a zone the map doesn't have"));
    }
    for v in c.voids.iter().filter(|v| !(0..n as i32).contains(&v[0]) || !(0..n as i32).contains(&v[1])) {
        out.push(format!("{at}: chunk {name}: the void at {}, {} is outside its square of {n} cells: it's dropped", v[0], v[1]));
    }
    for o in c.wall_openings.iter().filter(|o| !(0..n as i32).contains(&o.at[0]) || !(0..n as i32).contains(&o.at[1])) {
        out.push(format!("{at}: chunk {name}: the wall opening at {}, {} is outside its square of {n} cells: it's dropped", o.at[0], o.at[1]));
    }
    if !c.wall_openings.is_sorted_by_key(WallOpening::key) {
        out.push(format!("{at}: chunk {name}: the wall openings aren't in order (row by row, then slab, side n e s w, along and up): a save puts them in order"));
    }
    if c.voids.iter().any(|v| Level::try_from(v[2]).is_err() || Level::try_from(v[3]).is_err()) {
        out.push(format!("{at}: chunk {name}: a void's levels are past what a level holds: it's dropped"));
    }
    if !c.voids.is_sorted_by_key(|v| (v[1], v[0], v[2])) {
        out.push(format!("{at}: chunk {name}: the voids aren't in order (row by row, then by floor): a save puts them in order"));
    }
    // the solver's lists: each record the square's own, in order
    let (ox, oz) = (cx * n as i32, cz * n as i32);
    for b in c.blocks.iter().filter(|b| !(0..n as i32).contains(&b.at[0]) || !(0..n as i32).contains(&b.at[1])) {
        out.push(format!("{at}: chunk {name}: the block at {}, {} is outside its square of {n} cells: it's dropped", b.at[0], b.at[1]));
    }
    for p in &c.modules {
        let (mx, mz) = (ox + p.at[0], oz + p.at[1]);
        let own = node_square(mx, m.width, m.chunk) == cx && node_square(mz, m.height, m.chunk) == cz;
        if !own || mx > m.width as i32 || mz > m.height as i32 || p.at[0] < 0 || p.at[1] < 0 {
            out.push(format!("{at}: chunk {name}: modules: {} node [{}, {}] isn't one of its square's nodes: it's dropped", p.layer.name(), p.at[0], p.at[1]));
        }
    }
    for s in c.strokes.iter().filter(|s| m.stroke_square(s) != Some((cx, cz))) {
        let first = s.points.first().map(|p| format!("{p:?}")).unwrap_or_else(|| "nowhere".into());
        out.push(format!("{at}: chunk {name}: the stroke \"{}\" from {first} doesn't start in its square: it's dropped", s.style));
    }
    out.extend(solver_order(&c.blocks, &c.strokes, &c.modules).into_iter().map(|p| format!("{at}: chunk {name}: {p}")));
    out.extend(under_order(&c.under, (n as i32, n as i32)).into_iter().map(|p| format!("{at}: chunk {name}: {p}")));
    out
}

fn parse<T: Record>(path: &str, value: serde_json::Value) -> Result<T, String> {
    let record: T = serde_json::from_value(value).map_err(|e| format!("{path}: {e}"))?;
    let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".json");
    if record.id() != stem {
        return Err(format!("{path}: its id is \"{}\", the file says \"{stem}\"", record.id()));
    }
    Ok(record)
}

impl Content {
    /// Adds one record file, `path` = "<collection>/<id>.json".
    pub fn add(&mut self, space: Space, path: &str, value: serde_json::Value) -> Result<(), String> {
        let collection = path.split('/').next().unwrap_or("");
        macro_rules! go {
            ($field:ident) => {
                self.$field.insert(parse(path, value)?, space)
            };
        }
        match collection {
            "types" => go!(types),
            "creatures" => go!(creatures),
            "moves" => go!(moves),
            "abilities" => go!(abilities),
            "items" => go!(items),
            "natures" => go!(natures),
            "growth_rates" => go!(growth_rates),
            "egg_groups" => go!(egg_groups),
            "regions" => go!(regions),
            "encounters" => go!(encounters),
            "parties" => go!(parties),
            "settings" => go!(settings),
            "terrains" => go!(terrains),
            "props" => go!(props),
            "maps" => {
                // a later editor's map isn't read with what this one can't hold dropped (a
                // save would lose it)
                let m: Map = parse(path, value)?;
                if m.format > MAP_FORMAT {
                    return Err(format!("{path}: this map was made by a newer editor (format {}; this one reads up to {MAP_FORMAT})", m.format));
                }
                self.maps.insert(m, space)
            }
            "spawns" => go!(spawns),
            "worlds" => go!(worlds),
            "templates" => go!(templates),
            "fx" => go!(fx),
            "modules" => go!(modules),
            "recipes" => go!(recipes),
            "vfx" => go!(vfx),
            "emitters" => go!(emitters),
            other => return Err(format!("{path}: no collection named \"{other}\"")),
        }
        Ok(())
    }

    /// The collections the editor edits (the rest never change in it).
    pub const EDITED: [&'static str; 13] = ["props", "creatures", "items", "terrains", "templates", "maps", "settings", "moves", "fx", "worlds", "spawns", "vfx", "emitters"];

    /// Every record of a collection as JSON, by id, with its space (`EDITED` ones, else none).
    pub fn records_json(&self, collection: &str) -> Vec<(String, Space, serde_json::Value)> {
        macro_rules! go {
            ($field:ident) => {
                self.$field.entries().iter().map(|e| (e.value.id().to_string(), e.space, serde_json::to_value(&e.value).unwrap_or(serde_json::Value::Null))).collect()
            };
        }
        match collection {
            "props" => go!(props),
            "creatures" => go!(creatures),
            "items" => go!(items),
            "terrains" => go!(terrains),
            "templates" => go!(templates),
            "maps" => go!(maps),
            "settings" => go!(settings),
            "moves" => go!(moves),
            "fx" => go!(fx),
            "worlds" => go!(worlds),
            "spawns" => go!(spawns),
            "vfx" => go!(vfx),
            "emitters" => go!(emitters),
            _ => vec![],
        }
    }

    /// A collection taken as `other` has it (the editor: what's saved, noted as it saves).
    pub fn take_collection(&mut self, other: &Content, collection: &str) {
        macro_rules! go {
            ($field:ident) => {
                self.$field = other.$field.clone()
            };
        }
        match collection {
            "props" => go!(props),
            "creatures" => go!(creatures),
            "items" => go!(items),
            "terrains" => go!(terrains),
            "templates" => go!(templates),
            "maps" => go!(maps),
            "settings" => go!(settings),
            "moves" => go!(moves),
            "fx" => go!(fx),
            "worlds" => go!(worlds),
            "spawns" => go!(spawns),
            "vfx" => go!(vfx),
            "emitters" => go!(emitters),
            _ => {}
        }
    }

    /// Takes out the record a file under data/ holds ("<collection>/<id>.json", as `add` puts
    /// one in): whether there was one (the browser: a record the editor removed).
    pub fn remove_file(&mut self, path: &str) -> bool {
        let Some((collection, id)) = path.strip_suffix(".json").and_then(|p| p.split_once('/')) else { return false };
        macro_rules! go {
            ($field:ident) => {
                self.$field.remove(id).is_some()
            };
        }
        match collection {
            "types" => go!(types),
            "creatures" => go!(creatures),
            "moves" => go!(moves),
            "abilities" => go!(abilities),
            "items" => go!(items),
            "natures" => go!(natures),
            "growth_rates" => go!(growth_rates),
            "egg_groups" => go!(egg_groups),
            "regions" => go!(regions),
            "encounters" => go!(encounters),
            "parties" => go!(parties),
            "settings" => go!(settings),
            "terrains" => go!(terrains),
            "props" => go!(props),
            "maps" => go!(maps),
            "spawns" => go!(spawns),
            "worlds" => go!(worlds),
            "templates" => go!(templates),
            "fx" => go!(fx),
            "modules" => go!(modules),
            "recipes" => go!(recipes),
            "vfx" => go!(vfx),
            "emitters" => go!(emitters),
            _ => false,
        }
    }

    /// Adds a bundle's records; returns how many. Unreadable records go to `problems`.
    pub fn add_bundle(&mut self, text: &str) -> Result<usize, String> {
        let bundle: Bundle = serde_json::from_str(text).map_err(|e| format!("bundle: {e}"))?;
        if bundle.format != FORMAT {
            return Err(format!("bundle: format \"{}\", expected \"{FORMAT}\"", bundle.format));
        }
        let n = bundle.files.len();
        for (path, value) in bundle.files {
            if let Err(e) = self.add(bundle.space, &path, value) {
                self.problems.push(e);
            }
        }
        Ok(n)
    }

    /// Puts every collection in its order: by order or number, then id.
    pub fn sort(&mut self) {
        self.types.sort_by_key(|t| (t.order, t.id.clone()));
        self.creatures.sort_by_key(|c| (c.number, c.id.clone()));
        self.moves.sort_by_key(|m| (m.number, m.id.clone()));
        self.abilities.sort_by_key(|a| (a.number, a.id.clone()));
        self.items.sort_by_key(|i| (i.number, i.id.clone()));
        self.natures.sort_by_key(|n| (n.number, n.id.clone()));
        self.growth_rates.sort_by_key(|g| g.id.clone());
        self.egg_groups.sort_by_key(|g| g.id.clone());
        self.regions.sort_by_key(|r| (r.order, r.id.clone()));
        self.encounters.sort_by_key(|e| (e.order, e.id.clone()));
        self.parties.sort_by_key(|p| p.id.clone());
        self.settings.sort_by_key(|s| s.id.clone());
        self.terrains.sort_by_key(|t| (t.order, t.id.clone()));
        self.props.sort_by_key(|p| (p.category.clone(), p.id.clone()));
        self.maps.sort_by_key(|m| m.id.clone());
        self.spawns.sort_by_key(|s| s.id.clone());
        self.worlds.sort_by_key(|w| w.id.clone());
        self.templates.sort_by_key(|t| t.id.clone());
        self.fx.sort_by_key(|f| f.id.clone());
        self.modules.sort_by_key(|m| m.id.clone());
        self.recipes.sort_by_key(|r| r.id.clone());
        self.vfx.sort_by_key(|s| s.id.clone());
        self.emitters.sort_by_key(|e| e.id.clone());
    }

    /// One space's records as the files they're kept in: "<collection>/<id>.json" (under
    /// data/) and its text, as `disk::save` writes it.
    pub fn space_texts(&self, space: Space) -> BTreeMap<String, String> {
        fn texts<T: Record>(c: &Collection<T>, space: Space, out: &mut BTreeMap<String, String>) {
            for e in c.entries().iter().filter(|e| e.space == space) {
                out.insert(format!("{}/{}.json", T::COLLECTION, e.value.id()), to_text(&e.value));
            }
        }
        let mut out = BTreeMap::new();
        macro_rules! all {
            ($($field:ident),*) => {
                $(texts(&self.$field, space, &mut out);)*
            };
        }
        all!(types, creatures, moves, abilities, items, natures, growth_rates, egg_groups, regions, encounters, parties, settings, terrains, props, maps, spawns, worlds, templates, fx, modules, recipes, vfx, emitters);
        out
    }

    /// The world's measures (the "world" settings record, or the defaults).
    pub fn world(&self) -> Settings {
        self.settings.get("world").cloned().unwrap_or_default()
    }


    /// Records per space and collection.
    pub fn counts(&self) -> BTreeMap<(&'static str, Space), usize> {
        let mut out = BTreeMap::new();
        macro_rules! count {
            ($field:ident, $name:literal) => {
                for e in self.$field.entries() {
                    *out.entry(($name, e.space)).or_insert(0) += 1;
                }
            };
        }
        count!(types, "types");
        count!(creatures, "creatures");
        count!(moves, "moves");
        count!(abilities, "abilities");
        count!(items, "items");
        count!(natures, "natures");
        count!(growth_rates, "growth_rates");
        count!(egg_groups, "egg_groups");
        count!(regions, "regions");
        count!(encounters, "encounters");
        count!(parties, "parties");
        count!(settings, "settings");
        count!(terrains, "terrains");
        count!(props, "props");
        count!(maps, "maps");
        count!(spawns, "spawns");
        count!(worlds, "worlds");
        count!(templates, "templates");
        count!(fx, "fx");
        count!(modules, "modules");
        count!(recipes, "recipes");
        count!(vfx, "vfx");
        count!(emitters, "emitters");
        out
    }

    /// Every reference that points nowhere, and other mistakes a review should catch.
    /// The sets of floor tiles there are, each with its tiles (props of category "floor"
    /// with a `floor` saying the set), by name.
    pub fn floor_sets(&self) -> std::collections::BTreeMap<String, Vec<&Prop>> {
        let mut out: std::collections::BTreeMap<String, Vec<&Prop>> = Default::default();
        for p in self.props.iter().filter(|p| p.category == "floor") {
            if let Some(f) = &p.floor {
                out.entry(f.set.clone()).or_default().push(p);
            }
        }
        out
    }

    /// The railing styles there are: those with a span among the railing props.
    pub fn railing_styles(&self) -> Vec<String> {
        let mut out: Vec<String> = self.props.iter().filter_map(|p| p.railing.as_ref().filter(|r| r.is_span()).map(|r| r.style.clone())).collect();
        out.sort();
        out.dedup();
        out
    }

    /// A building's holes with railings of styles there are no pieces for.
    fn railing_problems(&self, b: &Building) -> Vec<String> {
        let styles = self.railing_styles();
        let mut out = vec![];
        for (f, floor) in b.floors.iter().enumerate() {
            for h in floor.holes.iter().filter(|h| !h.railing.is_empty() && !styles.contains(&h.railing)) {
                out.push(format!("building \"{}\": floor {}: a hole's railing \"{}\", no railing style of that name (props of category \"railing\")", b.id, f + 1, h.railing));
            }
        }
        out
    }

    pub fn validate(&self) -> Vec<String> {
        let mut out = self.problems.clone();
        let mut need = |ok: bool, what: String| {
            if !ok {
                out.push(what);
            }
        };
        for t in self.types.iter() {
            for d in t.against.keys() {
                need(self.types.contains(d), format!("types/{}: against \"{d}\", no such type", t.id));
            }
        }
        for c in self.creatures.iter() {
            let at = format!("creatures/{}", c.id);
            for e in c.light.iter().flat_map(|l| l.problems()) {
                need(false, format!("{at}: {e}"));
            }
            for e in c.sound.iter().flat_map(|s| s.problems()) {
                need(false, format!("{at}: {e}"));
            }
            need(!c.types.is_empty() && c.types.len() <= 2, format!("{at}: needs 1 or 2 types"));
            for t in &c.types {
                need(self.types.contains(t), format!("{at}: type \"{t}\", no such type"));
            }
            for a in &c.abilities {
                need(self.abilities.contains(a), format!("{at}: ability \"{a}\", no such ability"));
            }
            for g in &c.egg_groups {
                need(self.egg_groups.contains(g), format!("{at}: egg group \"{g}\", no such group"));
            }
            need(self.growth_rates.contains(&c.growth_rate), format!("{at}: growth rate \"{}\", no such rate", c.growth_rate));
            for i in c.held_items.common.iter().chain(c.held_items.rare.iter()) {
                need(self.items.contains(i), format!("{at}: held item \"{i}\", no such item"));
            }
            // its drops: droppable items (never gatherable ones), each once, a chance and a count;
            // the game's own creatures drop the game's own items
            let own = self.creatures.entry(&c.id).is_some_and(|e| e.space == Space::Content);
            for (k, d) in c.drops.iter().enumerate() {
                let what = format!("{at}: drops \"{}\"", d.item);
                match self.items.entry(&d.item) {
                    None => need(false, format!("{what}, no such item")),
                    Some(i) if i.value.gatherable() => need(false, format!("{what}, a gatherable item (source \"gather\"): an item is dropped or gathered, never both")),
                    Some(i) if !i.value.droppable() => need(false, format!("{what}, which isn't droppable (its source isn't \"drop\")")),
                    Some(i) if own && i.space == Space::Temporary => need(false, format!("{what}: in content/ but names a placeholder item: save the item in content/ too")),
                    Some(_) => {}
                }
                need(d.rate > 0.0 && d.rate <= 100.0, format!("{what}: rate {} (a percent: more than 0, at most 100)", d.rate));
                need(d.count[0] >= 1 && d.count[0] <= d.count[1], format!("{what}: count {} to {} (at least 1, the least first)", d.count[0], d.count[1]));
                need(!c.drops[..k].iter().any(|e| e.item == d.item), format!("{what} twice"));
            }
            let moves = c.learnset.level.iter().map(|(_, m)| m).chain(&c.learnset.machine).chain(&c.learnset.tutor).chain(&c.learnset.egg);
            for m in moves {
                need(self.moves.contains(m), format!("{at}: learns \"{m}\", no such move"));
            }
            for e in &c.evolutions {
                need(self.creatures.contains(&e.into), format!("{at}: evolves into \"{}\", no such creature", e.into));
                if let Some(i) = &e.item {
                    need(self.items.contains(i), format!("{at}: evolution item \"{i}\", no such item"));
                }
            }
        }
        // where an item comes from: dropped, gathered or neither, never both; a drop goes in a
        // pocket the Bag has, or it could never be kept
        let bag = self.world().bag;
        for i in self.items.iter() {
            need(i.source.is_empty() || model::ITEM_SOURCES.contains(&i.source.as_str()), format!("items/{}: source \"{}\" (drop, gather or none: an item is one or the other, never both)", i.id, i.source));
            need(!i.droppable() || bag.pocket(&i.pocket).is_some(), format!("items/{}: a drop in pocket \"{}\", which the Bag hasn't (settings: bag)", i.id, i.pocket));
        }
        // the game's own abilities name a mechanic the engine knows (or none yet); local
        // placeholders may name one that isn't built
        for e in self.abilities.entries().iter().filter(|e| e.space == Space::Content) {
            let a = &e.value;
            need(a.effect.is_empty() || model::ABILITY_EFFECTS.contains(&a.effect.as_str()), format!("abilities/{}: effect \"{}\", the engine knows no such mechanic", a.id, a.effect));
        }
        for m in self.moves.iter() {
            let at = format!("moves/{}", m.id);
            need(self.types.contains(&m.ty), format!("{at}: type \"{}\", no such type", m.ty));
            need(matches!(m.category.as_str(), "physical" | "special" | "status"), format!("{at}: category \"{}\"", m.category));
            let mut seen = vec![];
            for l in &m.levels {
                need((2..=5).contains(&l.level), format!("{at}: a level-up at level {}: 2 to 5", l.level));
                need(!seen.contains(&l.level), format!("{at}: level {} twice", l.level));
                seen.push(l.level);
            }
            for e in &m.evolutions {
                need(self.moves.contains(&e.into), format!("{at}: becomes \"{}\", no such ability", e.into));
                need(e.into != m.id, format!("{at}: becomes itself"));
                need(e.at_level <= 5, format!("{at}: becomes {} at level {}: up to 5", e.into, e.at_level));
                need(e.at_level > 0 || e.item.is_some(), format!("{at}: becomes {} at no level and with no item", e.into));
                if let Some(i) = &e.item {
                    need(self.items.contains(i), format!("{at}: evolution item \"{i}\", no such item"));
                }
            }
            for p in m.timeline.problems(&|id| self.fx.contains(id), &|id| self.vfx.get(id).map(|s| s.user.clone())) {
                need(false, format!("{at}: timeline: {p}"));
            }
        }
        for f in self.fx.iter() {
            for p in f.problems() {
                need(false, format!("fx/{}: {p}", f.id));
            }
        }
        // particle systems: each shared emitter on its own, each system with the emitters it
        // extends, then the systems they spawn in turn
        let shared_emitter = |id: &str| self.emitters.get(id).cloned();
        let user_of = |id: &str| self.vfx.get(id).map(|s| s.user.clone());
        for e in self.emitters.iter() {
            for p in e.problems(&shared_emitter, &user_of) {
                need(false, format!("emitters/{}: {p}", e.id));
            }
        }
        let mut spawns = BTreeMap::new();
        for s in self.vfx.iter() {
            for p in s.problems(&shared_emitter, &user_of) {
                need(false, format!("vfx/{}: {p}", s.id));
            }
            spawns.insert(s.id.clone(), s.spawns(&shared_emitter));
        }
        for p in vfx_nesting_problems(&spawns) {
            need(false, p);
        }
        let styles = self.world().strokes;
        for m in self.modules.iter() {
            for p in m.problems(&|id| self.modules.contains(id)) {
                need(false, format!("modules/{}: {p}", m.id));
            }
            if m.layer == ModuleLayer::Stroke && !m.style.is_empty() && !styles.0.contains_key(&m.style) {
                let known: Vec<&str> = styles.0.keys().map(String::as_str).collect();
                need(false, format!("modules/{}: style \"{}\": no such stroke style ({})", m.id, m.style, known.join(", ")));
            }
        }
        // each layer's modules as one kit: its size, dead variants, plain fallbacks
        for layer in [ModuleLayer::Volume, ModuleLayer::Stroke, ModuleLayer::Detail] {
            for p in module::kit_problems(self.modules.iter(), layer) {
                need(false, p);
            }
        }
        for r in self.recipes.iter() {
            let own = r.problems();
            let kit = if own.is_empty() { r.kit_problems(self.modules.iter()) } else { vec![] };
            for p in own.into_iter().chain(kit) {
                need(false, format!("recipes/{}: {p}", r.id));
            }
        }
        let member = |m: &Member, at: &str, out: &mut Vec<String>| {
            if !self.creatures.contains(&m.creature) {
                out.push(format!("{at}: creature \"{}\", no such creature", m.creature));
            }
            if m.name.chars().count() > model::NAME_MAX {
                out.push(format!("{at}: name \"{}\": {} letters at most", m.name, model::NAME_MAX));
            }
            for mv in &m.moves {
                if !self.moves.contains(mv) {
                    out.push(format!("{at}: move \"{mv}\", no such move"));
                }
            }
        };
        let world = self.world();
        for e in self.encounters.iter() {
            let at = format!("encounters/{}", e.id);
            if !self.regions.contains(&e.region) {
                out.push(format!("{at}: region \"{}\", no such region", e.region));
            }
            for m in &e.party {
                member(m, &at, &mut out);
            }
            for (period, pool) in &e.pools {
                for (c, _) in pool {
                    if !self.creatures.contains(c) {
                        out.push(format!("{at}: {period} pool has \"{c}\", no such creature"));
                    }
                }
            }
            out.extend(e.condition.problems(world.min_level, world.max_level).into_iter().map(|p| format!("{at}: condition: {p}")));
        }
        for p in self.parties.iter() {
            for m in &p.members {
                member(m, &format!("parties/{}", p.id), &mut out);
            }
        }
        for t in self.terrains.iter() {
            if !matches!(t.walk.as_str(), "walk" | "water" | "block") {
                out.push(format!("terrains/{}: walk \"{}\" (walk, water or block)", t.id, t.walk));
            }
            if !t.water.is_empty() && !model::WATERS.contains(&t.water.as_str()) {
                out.push(format!("terrains/{}: water \"{}\" ({})", t.id, t.water, model::WATERS.join(" or ")));
            }
            // how it's drawn: one of the patterns (none: plain), a look of its own in its ranges
            if !t.pattern.is_empty() && !model::PATTERNS.iter().any(|(id, _)| *id == t.pattern) {
                out.push(format!("terrains/{}: pattern \"{}\" ({})", t.id, t.pattern, model::PATTERNS.iter().map(|(id, _)| *id).collect::<Vec<_>>().join(", ")));
            }
            let l = &t.look;
            let at = format!("terrains/{}: look", t.id);
            let ranges = [("scale", l.scale, 0.1, 32.0), ("sharpness", l.sharpness, 0.0, 1.0), ("balance", l.balance, 0.0, 1.0), ("grain", l.grain, 0.0, 1.0), ("shine", l.shine, 0.0, 1.0), ("glow", l.glow, 0.0, 4.0), ("pulse", l.pulse, 0.0, 2.0), ("flow", l.flow, 0.0, 2.0), ("angle", l.angle, -360.0, 360.0)];
            for (what, v, lo, hi) in ranges {
                if !(lo..=hi).contains(&v) {
                    out.push(format!("{at}: {what} {v} ({lo} to {hi})"));
                }
            }
            if l.layers.len() > model::Look::LAYERS {
                out.push(format!("{at}: {} layers (at most {})", l.layers.len(), model::Look::LAYERS));
            }
            for (k, y) in l.layers.iter().enumerate() {
                let at = format!("{at}: layer {}", k + 1);
                if !model::LAYER_SHAPES.contains(&y.shape.as_str()) {
                    out.push(format!("{at}: shape \"{}\" ({})", y.shape, model::LAYER_SHAPES.join(", ")));
                }
                if !model::is_hex_colour(&y.color) {
                    out.push(format!("{at}: color \"{}\" (#rrggbb)", y.color));
                }
                let ranges = [("scale", y.scale, 0.02, 32.0), ("amount", y.amount, 0.0, 1.0), ("softness", y.softness, 0.0, 1.0), ("glow", y.glow, 0.0, 4.0), ("pulse", y.pulse, 0.0, 2.0), ("flow", y.flow, 0.0, 2.0), ("angle", y.angle, -360.0, 360.0), ("relief", y.relief, -1.0, 1.0)];
                for (what, v, lo, hi) in ranges {
                    if !(lo..=hi).contains(&v) {
                        out.push(format!("{at}: {what} {v} ({lo} to {hi})"));
                    }
                }
            }
            if !(0.0..=1.0).contains(&t.rigidity) {
                out.push(format!("terrains/{}: rigidity {} (0 to 1)", t.id, t.rigidity));
            }
            let g = &t.growth;
            for p in &g.props {
                if !self.props.contains(&p.prop) {
                    out.push(format!("terrains/{}: growth: no prop {}", t.id, p.prop));
                }
                if p.weight.is_nan() || p.weight <= 0.0 {
                    out.push(format!("terrains/{}: growth: {} weighs {} (more than 0)", t.id, p.prop, p.weight));
                }
            }
            let m = &g.meadow;
            if !m.is_empty() {
                let at = format!("terrains/{}: growth: meadow", t.id);
                if t.walk == "water" || t.pattern == "water" {
                    out.push(format!("{at} on water: nothing grows there"));
                }
                if !(0.0..=model::Meadow::MOST).contains(&m.density) {
                    out.push(format!("{at}: density {} (0 to {})", m.density, model::Meadow::MOST));
                }
                for (what, v, most) in [("patchy", m.patchy, 1.0), ("clump", m.clump, 8.0), ("clumping", m.clumping, 1.0)] {
                    if !(0.0..=most).contains(&v) {
                        out.push(format!("{at}: {what} {v} (0 to {most})"));
                    }
                }
                for (k, p) in m.plants.iter().enumerate() {
                    let at = format!("{at}: plant {}", k + 1);
                    if !model::PLANT_SHAPES.contains(&p.shape.as_str()) {
                        out.push(format!("{at}: shape \"{}\" ({})", p.shape, model::PLANT_SHAPES.join(", ")));
                    }
                    if p.shape == "model" && !self.props.contains(&p.prop) {
                        out.push(format!("{at}: no prop {}", p.prop));
                    }
                    if p.weight.is_nan() || p.weight <= 0.0 {
                        out.push(format!("{at}: weighs {} (more than 0)", p.weight));
                    }
                    for (what, r) in [("height", p.height), ("scale", p.scale)] {
                        if r.iter().any(|v| v.is_nan()) || r[0] <= 0.0 || r[0] > r[1] {
                            out.push(format!("{at}: {what} {} to {} (more than 0, the least first)", r[0], r[1]));
                        }
                    }
                    for (what, v, most) in [("width", p.width, 1.0), ("lean", p.lean, 1.0), ("bend", p.bend, 1.0), ("bloom", p.bloom, 1.0), ("clusters", p.clusters, 1.0), ("glow", p.glow, 4.0)] {
                        if !(0.0..=most).contains(&v) {
                            out.push(format!("{at}: {what} {v} (0 to {most})"));
                        }
                    }
                    if !(3..=model::Meadow::PETALS).contains(&p.petals) {
                        out.push(format!("{at}: {} petals (3 to {})", p.petals, model::Meadow::PETALS));
                    }
                    for (what, c) in [("color", &p.color), ("tip", &p.tip), ("petal", &p.petal), ("heart", &p.heart)] {
                        if !c.is_empty() && !model::is_hex_colour(c) {
                            out.push(format!("{at}: {what} \"{c}\" (#rrggbb, or nothing for its terrain's)"));
                        }
                    }
                }
            }
            if g.grows_props() {
                if t.pattern != "tall" {
                    out.push(format!("terrains/{}: growth on ground that isn't tall (pattern \"{}\"): nothing grows there", t.id, t.pattern));
                }
                if !(0.0..=model::Growth::MOST).contains(&g.density) {
                    out.push(format!("terrains/{}: growth: density {} (0 to {})", t.id, g.density, model::Growth::MOST));
                }
                if g.scale.iter().any(|v| v.is_nan()) || g.scale[0] <= 0.0 || g.scale[0] > g.scale[1] {
                    out.push(format!("terrains/{}: growth: scale {} to {} (more than 0, the least first)", t.id, g.scale[0], g.scale[1]));
                }
                if !(0.0..=1.0).contains(&g.patchy) {
                    out.push(format!("terrains/{}: growth: patchy {} (0 to 1)", t.id, g.patchy));
                }
            }
        }
        for s in self.settings.iter() {
            out.extend(s.toon.problems().into_iter().map(|e| format!("settings/{}: toon: {e}", s.id)));
            if s.max_level as i32 > LEVEL_TOP as i32 {
                out.push(format!("settings/{}: max_level {}: at most {LEVEL_TOP}, the highest level a map's rows can write", s.id, s.max_level));
            }
            if s.lifeforce == 0 {
                out.push(format!("settings/{}: lifeforce 0: 1 to 255 (100: a gauge of 100)", s.id));
            }
            if s.lifeforce_ko_cap == 0 || s.lifeforce_ko_cap > s.lifeforce {
                out.push(format!("settings/{}: lifeforce_ko_cap {}: 1 to the lifeforce ({})", s.id, s.lifeforce_ko_cap, s.lifeforce));
            }
            if s.base_prospecting == 0 {
                out.push(format!("settings/{}: base_prospecting 0: at least 1 (100: every drop's rate as written)", s.id));
            }
            out.extend(s.wind.problems().into_iter().map(|e| format!("settings/{}: wind: {e}", s.id)));
            out.extend(s.light.problems().into_iter().map(|e| format!("settings/{}: light: {e}", s.id)));
            for (name, style) in &s.strokes.0 {
                out.extend(style.problems().into_iter().map(|e| format!("settings/{}: strokes: \"{name}\": {e}", s.id)));
            }
            let st = &s.start;
            if !st.map.is_empty() {
                match self.maps.get(&st.map) {
                    None => out.push(format!("settings/{}: start: no map {}", s.id, st.map)),
                    Some(m) if st.at[0] < 0 || st.at[1] < 0 || st.at[0] >= m.width as i32 || st.at[1] >= m.height as i32 => {
                        out.push(format!("settings/{}: start: {}, {} is off {} ({} x {})", s.id, st.at[0], st.at[1], st.map, m.width, m.height))
                    }
                    Some(_) => {}
                }
            }
        }
        for p in self.props.iter() {
            if let Some(e) = p.emptied.as_deref().filter(|e| !self.props.contains(e)) {
                out.push(format!("prop \"{}\": its emptied look is \"{e}\", no such prop", p.id));
            }
            if p.footprint[0] == 0 || p.footprint[1] == 0 {
                out.push(format!("props/{}: an empty footprint", p.id));
            }
            if let Some(l) = &p.light {
                out.extend(l.problems().into_iter().map(|e| format!("props/{}: {e}", p.id)));
            }
            if let Some(s) = &p.sound {
                out.extend(s.problems().into_iter().map(|e| format!("props/{}: {e}", p.id)));
            }
            for (i, v) in p.vfx.iter().enumerate() {
                out.extend(self.vfx_spawned(&format!("props/{}: vfx {i} ({})", p.id, v.system), &v.system, &v.params));
            }
            for (what, v) in [("sway", p.wind.sway), ("flutter", p.wind.flutter)] {
                if !(0.0..=1.0).contains(&v) {
                    out.push(format!("props/{}: wind: {what} {v}: 0 to 1", p.id));
                }
            }
            match (&p.railing, p.category == "railing") {
                (Some(r), _) => out.extend(r.problems().into_iter().map(|e| format!("props/{}: {e}", p.id))),
                (None, true) => out.push(format!("props/{}: a railing piece says what it is (\"railing\": its style, span or post)", p.id)),
                (None, false) => {}
            }
            if let Some(f) = &p.floor {
                out.extend(f.problems().into_iter().map(|e| format!("props/{}: {e}", p.id)));
                if p.category != "floor" {
                    out.push(format!("props/{}: a tile of a set of floor tiles is a flooring (category \"floor\")", p.id));
                }
            }
            match (&p.ramp, p.category == "ramp") {
                (Some(f), _) => out.extend(f.problems(p.footprint).into_iter().map(|e| format!("props/{}: {e}", p.id))),
                (None, true) => out.push(format!("props/{}: what lies along ramps says how (\"ramp\": stretched or repeated along one)", p.id)),
                (None, false) => {}
            }
        }
        for m in self.maps.iter() {
            out.extend(self.check_map(m, &world));
        }
        for e in self.templates.entries() {
            out.extend(self.check_template(e));
        }
        let size = |id: &str| self.maps.get(id).map(|m| (m.width, m.height));
        for w in self.worlds.iter() {
            out.extend(w.problems(&size).into_iter().map(|p| format!("worlds/{}: {p}", w.id)));
        }
        for e in self.spawns.entries() {
            let s = &e.value;
            let at = format!("spawns/{}", s.id);
            let Some(map) = self.maps.get(&s.id) else {
                out.push(format!("{at}: no map \"{}\"", s.id));
                continue;
            };
            let periods_of = |at: &str, periods: &BTreeMap<String, Vec<(String, u8)>>, out: &mut Vec<String>| {
                for (period, pool) in periods {
                    if !matches!(period.as_str(), "morning" | "day" | "night") {
                        out.push(format!("{at}: \"{period}\" isn't morning, day or night"));
                    }
                    for (c, _) in pool {
                        match self.creatures.entry(c) {
                            None => out.push(format!("{at}: creature \"{c}\", no such creature")),
                            // the game's own records only name the game's own creatures
                            Some(ce) if e.space == Space::Content && ce.space == Space::Temporary => {
                                out.push(format!("{at}: in content/ but names the placeholder \"{c}\": save it in temporary/"))
                            }
                            _ => {}
                        }
                    }
                }
            };
            for (mark, periods) in &s.zones {
                if !map.zones.iter().any(|z| &z.mark == mark) {
                    out.push(format!("{at}: zone \"{mark}\", the map has none"));
                }
                periods_of(&at, periods, &mut out);
            }
            for (k, pool) in s.underwater.iter().enumerate() {
                let at = format!("{at}: underwater pool {}", k + 1);
                periods_of(&at, &pool.pools, &mut out);
                out.extend(pool.condition.problems(world.min_level, world.max_level).into_iter().map(|p| format!("{at}: condition: {p}")));
                if pool.condition.underwater == Some(false) {
                    out.push(format!("{at}: condition: underwater false, but the open water only fills while diving"));
                }
            }
        }
        out
    }

    /// A map's ramps on its cells: each on one level, the ground past its foot a level down,
    /// never on water.
    fn check_ramps(&self, at: &str, m: &Map, cells: &Cells, world: &Settings) -> Vec<String> {
        let (w, h) = (m.width as i32, m.height as i32);
        let index = |x: i32, z: i32| (x >= 0 && z >= 0 && x < w && z < h).then(|| (z * w + x) as usize);
        let level = |x: i32, z: i32| index(x, z).and_then(|i| cells.level.get(i).copied());
        let water = |i: usize| cells.terrain.get(i).and_then(|&t| cells.terrains.get(t as usize)).and_then(|id| self.terrains.get(id)).map(|t| t.walk == "water").unwrap_or(false);
        // each cell's floors: its voids' (sorted by cell, then floor) and its top
        let mut dug: HashMap<(i32, i32), Vec<Void>> = HashMap::new();
        for v in &cells.voids {
            dug.entry((v.at[0], v.at[1])).or_default().push(*v);
        }
        let floors = |x: i32, z: i32| level(x, z).map(|top| floors_of(top, dug.get(&(x, z)).map(|v| &v[..]).unwrap_or(&[])));
        let mut out = vec![];
        for r in &m.ramps {
            out.extend(r.problems_on(&floors, world.min_level).into_iter().map(|p| format!("{at}: {p}")));
            if r.floor.is_some() {
                // (under ground: no water, nothing lies along it)
                continue;
            }
            if r.cells().into_iter().filter_map(|(x, z)| index(x, z)).any(water) {
                out.push(format!("{at}: the ramp at {}, {} is on water", r.at[0], r.at[1]));
            }
            // what lies along it, on its level
            let top = level(r.at[0], r.at[1]);
            for p in m.props.iter().filter(|p| self.props.get(&p.prop).is_some_and(|q| q.ramp.is_some()) && r.has(p.at[0].floor() as i32, p.at[1].floor() as i32)) {
                if top.is_some_and(|l| l as i32 != p.level as i32) {
                    out.push(format!("{at}: \"{}\" lies along the ramp at {}, {} on level {}, but the ramp is on {}", p.prop, r.at[0], r.at[1], p.level, top.unwrap_or(0)));
                }
            }
        }
        out
    }

    /// What stands or happens on a map's Abyss cells, where nothing can: the Abyss has no
    /// floor and is never reached by walking (zones and tree areas may cover it).
    fn check_abyss(&self, at: &str, m: &Map, cells: &Cells, world: &Settings) -> Vec<String> {
        let (w, h) = (m.width as i32, m.height as i32);
        let abyss = |x: i32, z: i32| x >= 0 && z >= 0 && x < w && z < h && cells.level.get((z * w + x) as usize) == Some(&ABYSS);
        let mut out = vec![];
        let mut on = |what: String, x: i32, z: i32| {
            if abyss(x, z) {
                out.push(format!("{at}: {what} is on the Abyss at {x}, {z}: nothing can be there"));
            }
        };
        for a in &m.actors {
            on(format!("actor \"{}\"", a.id), a.at[0], a.at[1]);
        }
        for p in &m.props {
            on(format!("\"{}\"", p.prop), p.at[0].floor() as i32, p.at[1].floor() as i32);
        }
        for b in &m.buildings {
            if let Some((x, z)) = b.map_cells().into_iter().find(|&(x, z)| abyss(x, z)) {
                on(format!("building \"{}\"", b.id), x, z);
            }
        }
        for t in &m.floors {
            on("flooring".into(), t.cell[0], t.cell[1]);
        }
        for r in &m.ramps {
            if let Some((x, z)) = r.cells().into_iter().find(|&(x, z)| abyss(x, z)) {
                on(format!("the ramp at {}, {}", r.at[0], r.at[1]), x, z);
            }
        }
        for j in &m.jumps {
            for c in [j.from, j.to] {
                on(format!("the jump from {}, {} to {}, {}", j.from[0], j.from[1], j.to[0], j.to[1]), c[0], c[1]);
            }
        }
        for l in &m.links {
            if let Some(c) = l.treeline.iter().find(|c| abyss(c[0], c[1])) {
                on(format!("the treeline of the link to \"{}\"", l.zone), c[0], c[1]);
            }
        }
        if world.start.map == m.id {
            on("the start of new games".into(), world.start.at[0], world.start.at[1]);
        }
        out
    }

    /// A map's voids on its cells: each a floor under its ceiling, within the world's
    /// levels, under the cell's top with ground left above, not in the Abyss, and apart from
    /// the cell's other voids (touching ones are one void).
    fn check_voids(&self, at: &str, m: &Map, cells: &Cells, world: &Settings) -> Vec<String> {
        let w = m.width as i32;
        let mut out = vec![];
        let mut last: Option<Void> = None;
        for v in &cells.voids {
            let name = format!("the void at {}, {} from {} to {}", v.at[0], v.at[1], v.from, v.to);
            let top = cells.level.get((v.at[1] * w + v.at[0]) as usize).copied().unwrap_or(0);
            if v.from >= v.to {
                out.push(format!("{at}: {name}: its floor must be under its ceiling"));
            } else if (v.from as i32) < world.min_level as i32 || v.to as i32 > world.max_level as i32 {
                out.push(format!("{at}: {name}: voids are within levels {} to {}", world.min_level, world.max_level));
            } else if top == ABYSS {
                out.push(format!("{at}: {name} is in the Abyss, which has no ground to dig"));
            } else if v.to >= top {
                out.push(format!("{at}: {name} reaches the cell's top ({top}): ground stays above a void (a dug top is a lower level)"));
            }
            if last.is_some_and(|l| l.at == v.at && l.to >= v.from) {
                out.push(format!("{at}: {name} overlaps or touches another void of its cell: one void"));
            }
            last = Some(*v);
        }
        out
    }

    /// A map's solver lists on its cells (decoded, in map cells): blocks within the world's
    /// levels, strokes of two points or more on the map, laid modules that exist, are of their
    /// layer and are turned and mirrored as they can be, and a `wfc` header for each layer with
    /// something on it (and none for a layer without).
    fn check_solved(&self, at: &str, m: &Map, cells: &Cells, world: &Settings) -> Vec<String> {
        let (w, h) = (m.width as i32, m.height as i32);
        let (lo, hi) = (world.min_level as i32, world.max_level as i32);
        let mut out = vec![];
        for b in &cells.blocks {
            if (b.slab as i32) < lo || b.slab as i32 + 1 > hi {
                out.push(format!("{at}: the block at {}, {} slab {}: blocks are within levels {lo} to {hi}", b.at[0], b.at[1], b.slab));
            }
            // a block fills open space: above the cell's top or in one of its voids
            let top = cells.level.get((b.at[1] * w + b.at[0]) as usize).copied().unwrap_or(ABYSS);
            let first = cells.voids.partition_point(|v| (v.at[1], v.at[0]) < (b.at[1], b.at[0]));
            let dug = cells.voids[first..].iter().take_while(|v| v.at == b.at).any(|v| v.from <= b.slab && b.slab < v.to);
            if top != ABYSS && b.slab < top && !dug {
                out.push(format!("{at}: the block at {}, {} slab {} is in the ground (the cell's top is {top}): a block fills open space", b.at[0], b.at[1], b.slab));
            }
        }
        for s in &cells.strokes {
            let first = s.points.first().map(|p| format!("{p:?}")).unwrap_or_else(|| "nowhere".into());
            let name = format!("the stroke \"{}\" from {first}", s.style);
            let style = world.strokes.0.get(&s.style);
            if s.style.is_empty() {
                out.push(format!("{at}: {name}: no style"));
            } else if style.is_none() {
                let known: Vec<&str> = world.strokes.0.keys().map(String::as_str).collect();
                out.push(format!("{at}: {name}: no such style ({})", known.join(", ")));
            }
            if s.points.len() < 2 {
                out.push(format!("{at}: {name}: a stroke has two points or more"));
            }
            if let Some(p) = s.points.windows(2).find(|p| p[0] == p[1]) {
                out.push(format!("{at}: {name}: the point {:?} twice in a row: remove one", p[0]));
            }
            match style {
                Some(st) if !(st.width[0]..=st.width[1]).contains(&s.width) => {
                    out.push(format!("{at}: {name}: width {}: a {} stroke is {} to {} cells wide", s.width, s.style, st.width[0], st.width[1]))
                }
                None if !(1..=8).contains(&s.width) => out.push(format!("{at}: {name}: width {}: 1 to 8 cells", s.width)),
                _ => {}
            }
            if let Some(st) = style.filter(|st| st.grounds()) {
                match self.terrains.get(&st.terrain) {
                    None => out.push(format!("{at}: {name}: its style's terrain \"{}\": no such terrain", st.terrain)),
                    Some(t) if (t.walk == "water") != (st.kind == "river") => {
                        let is = if t.walk == "water" { "is" } else { "isn't" };
                        out.push(format!("{at}: {name}: its style's terrain \"{}\" {is} water, and it's a {}", st.terrain, st.kind))
                    }
                    Some(_) => {}
                }
            }
            for p in s.points.iter().filter(|p| !(0..=2 * w).contains(&p[0]) || !(0..=2 * h).contains(&p[1])) {
                out.push(format!("{at}: {name}: the point {p:?} is off the map (half cells: 0 to {}, 0 to {})", 2 * w, 2 * h));
            }
            if !s.anchors.is_empty() && style.is_some_and(|st| st.kind != "path") {
                out.push(format!("{at}: {name}: anchors: only a path joins anchors"));
            }
            for a in &s.anchors {
                match PathAnchor::parse(a).map(|p| p.cell(&m.id, &m.actors, &world.start)) {
                    None => out.push(format!("{at}: {name}: the anchor \"{a}\": {}", PathAnchor::GRAMMAR)),
                    Some(None) => out.push(format!("{at}: {name}: the anchor \"{a}\" isn't on this map")),
                    Some(Some(c)) if !(0..w).contains(&c[0]) || !(0..h).contains(&c[1]) => {
                        out.push(format!("{at}: {name}: the anchor \"{a}\" is off the map ({}, {})", c[0], c[1]))
                    }
                    Some(Some(_)) => {}
                }
            }
        }
        if cells.strokes.iter().any(|s| !s.anchors.is_empty()) && m.format < CURVE_FORMAT {
            out.push(format!("{at}: it has strokes with anchors, so its format is {CURVE_FORMAT} (an older editor would drop them)"));
        }
        for p in &cells.modules {
            let name = format!("modules: {} node [{}, {}] slab {}", p.layer.name(), p.at[0], p.at[1], p.slab);
            // a railing's piece is a detail record of its prop (`railings_to_modules`)
            let railing = module_use::railing_record(self, p);
            match self.modules.get(&p.module) {
                None if railing => {}
                // every map laying it: `disk::check_stale_modules`
                None => out.push(format!("{at}: {name}: no such module \"{}\" ({})", p.module, module_use::stale_module_hint(&p.module))),
                Some(module) => {
                    if module.layer != p.layer {
                        out.push(format!("{at}: {name}: \"{}\" is a {} module", p.module, module.layer.name()));
                    }
                    if p.flip && !module.mirror {
                        out.push(format!("{at}: {name}: flipped, but \"{}\" isn't to be mirrored (its \"mirror\")", p.module));
                    }
                }
            }
            if p.turn > 3 {
                out.push(format!("{at}: {name}: turn {}: 0 to 3", p.turn));
            }
            // a node is round the blocks under and over its corner, its slab one under theirs:
            // a block on the lowest slab has its node a slab lower, one on the top slab its node
            // there with only air over it
            if p.layer == ModuleLayer::Volume && ((p.slab as i32) < lo - 1 || p.slab as i32 + 1 > hi) {
                out.push(format!("{at}: {name}: a node is on slabs {} to {} (round blocks within levels {lo} to {hi})", lo - 1, hi - 1));
            }
        }
        let used = |layer: ModuleLayer| {
            cells.modules.iter().any(|p| p.layer == layer)
                || match layer {
                    ModuleLayer::Volume => !cells.blocks.is_empty(),
                    ModuleLayer::Stroke => !cells.strokes.is_empty(),
                    ModuleLayer::Detail => false,
                }
        };
        let layers = [ModuleLayer::Volume, ModuleLayer::Stroke, ModuleLayer::Detail];
        for (name, wfc) in &m.wfc {
            match layers.iter().find(|l| l.name() == name) {
                None => out.push(format!("{at}: wfc \"{name}\": no such layer (volume, stroke, detail)")),
                Some(&l) if !used(l) => out.push(format!("{at}: wfc {name}: nothing on that layer: remove it")),
                Some(_) => {}
            }
            if wfc.v == 0 {
                out.push(format!("{at}: wfc {name}: v 0: the solver's version it was laid with, 1 or more"));
            }
        }
        for l in layers.into_iter().filter(|&l| used(l) && !m.wfc.contains_key(l.name())) {
            out.push(format!("{at}: the {} layer has no wfc header (its seed and the solver's version)", l.name()));
        }
        out
    }

    /// A map's ground under its strokes (decoded, in map cells; the order and the cells off
    /// the map are `under_order`'s): of a terrain that exists, its top within the world's
    /// levels (never the Abyss: a stroke can't change it) and its voids under it, apart and
    /// within the levels; and some path or river stroke on the map to have put it there.
    /// (Which cells a stroke covers is the rasteriser's, in `world`: its tests tie the two.)
    /// The doors and windows on wall faces (`Map::wall_openings`, a chunked map's from its
    /// chunks), in map cells: each one's kind a door or window prop, its side one of n, e, s, w,
    /// a size, its bottom not under its slab's floor, the face it names and every face its box
    /// covers a block's with open space in front (no block, no ground; past the map's edge is
    /// open), and no two overlapping on one wall.
    pub fn check_openings(&self, at: &str, m: &Map, cells: &Cells) -> Vec<String> {
        let (w, h) = (m.width as i32, m.height as i32);
        let on_map = |c: [i32; 2]| c[0] >= 0 && c[1] >= 0 && c[0] < w && c[1] < h;
        let block = |c: [i32; 2], slab: i32| Level::try_from(slab).is_ok_and(|s| cells.blocks.binary_search_by_key(&(c[1], c[0], s), Block::key).is_ok());
        // what stands in front of a face: nothing (open space, as `check_solved` reads it), a
        // block or the ground
        let in_front = |c: [i32; 2], slab: i32| -> Option<&'static str> {
            if !on_map(c) {
                return None;
            }
            if block(c, slab) {
                return Some("a block");
            }
            let top = cells.level.get((c[1] * w + c[0]) as usize).copied().unwrap_or(ABYSS);
            let first = cells.voids.partition_point(|v| (v.at[1], v.at[0]) < (c[1], c[0]));
            let dug = cells.voids[first..].iter().take_while(|v| v.at == c).any(|v| v.from as i32 <= slab && slab < v.to as i32);
            (top != ABYSS && slab < top as i32 && !dug).then_some("the ground")
        };
        let mut out = vec![];
        // each wall (side, line) and the boxes on it: the opening's name, its span along and up
        type OnWall = (String, [i32; 2], [i32; 2]);
        let mut walls: BTreeMap<(usize, i32), Vec<OnWall>> = BTreeMap::new();
        for o in &cells.wall_openings {
            let name = format!("wall openings: the \"{}\" at {}, {} slab {} side \"{}\" u {}", o.kind, o.at[0], o.at[1], o.slab, o.side, o.u);
            let kind = self.props.get(&o.kind);
            match kind {
                None => out.push(format!("{at}: {name}: no such prop")),
                Some(p) if p.category != "door" && p.category != "window" => out.push(format!("{at}: {name}: the prop is a \"{}\", not a door or a window", p.category)),
                Some(_) => {}
            }
            let (Some(side), Some([dx, dz])) = (o.side_index(), o.toward()) else {
                out.push(format!("{at}: {name}: no such side (n, e, s or w)"));
                continue;
            };
            let size = o.size(kind);
            if size.0 <= 0 || size.1 <= 0 {
                out.push(format!("{at}: {name}: no size (its own w and h, else its kind's footprint and height)"));
                continue;
            }
            if size.0 > 16 * 64 || size.1 > 16 * 64 {
                out.push(format!("{at}: {name}: {} x {} sixteenths: at most 64 cells each way", size.0, size.1));
                continue;
            }
            if o.v < 0 {
                out.push(format!("{at}: {name}: v {}: its bottom is under the slab's floor", o.v));
            }
            // the face it names, then the others its box covers
            let named = (o.at, o.slab as i32);
            for (i, (c, slab)) in std::iter::once(named).chain(o.faces(size).into_iter().filter(|f| *f != named)).enumerate() {
                let face = if i == 0 { "its face".to_string() } else { format!("its box leaves the wall at {}, {} slab {slab}", c[0], c[1]) };
                if !on_map(c) || !block(c, slab) {
                    out.push(format!("{at}: {name}: {face}: no block there"));
                } else if let Some(what) = in_front([c[0] + dx, c[1] + dz], slab) {
                    out.push(format!("{at}: {name}: {face}: {what} in front of it"));
                }
            }
            if let Some((line, along, up)) = o.span(size) {
                walls.entry((side, line)).or_default().push((name, along, up));
            }
        }
        for boxes in walls.values() {
            for (i, (name, along, up)) in boxes.iter().enumerate() {
                for (other, a, u) in &boxes[..i] {
                    if along[0] < a[1] && a[0] < along[1] && up[0] < u[1] && u[0] < up[1] {
                        out.push(format!("{at}: {name}: it overlaps {}", other.trim_start_matches("wall openings: ")));
                    }
                }
            }
        }
        out
    }

    fn check_under(&self, at: &str, cells: &Cells, world: &Settings) -> Vec<String> {
        let (lo, hi) = (world.min_level as i32, world.max_level as i32);
        let mut out = vec![];
        for u in &cells.under {
            let name = format!("under: the cell {}, {}", u.at[0], u.at[1]);
            if !self.terrains.contains(&u.terrain) {
                out.push(format!("{at}: {name}: terrain \"{}\", no such terrain", u.terrain));
            }
            if !(lo..=hi).contains(&(u.level as i32)) {
                out.push(format!("{at}: {name}: level {}: within levels {lo} to {hi} (a stroke never covers the Abyss)", u.level));
            }
            let mut below = Level::MIN;
            for v in &u.voids {
                if v[0] >= v[1] || (v[0] as i32) < lo || v[1] >= u.level || v[0] <= below {
                    out.push(format!("{at}: {name}: the void {} to {}: each a floor under its ceiling, from level {lo}, apart from the others and lowest first, under the top ({})", v[0], v[1], u.level));
                }
                below = v[1];
            }
        }
        let grounds = |s: &Stroke| world.strokes.0.get(&s.style).is_some_and(|st| st.grounds());
        if !cells.under.is_empty() && !cells.strokes.iter().any(grounds) {
            out.push(format!("{at}: under: ground kept for strokes, but no path or river stroke on the map: remove it"));
        }
        out
    }

    /// What a chunked map's buildings haven't had laid yet (`Building::unbaked`), their
    /// railings read from the chunk files' modules.
    fn check_unbaked(&self, at: &str, m: &Map, cells: &Cells) -> Vec<String> {
        let mut railed = m.buildings.clone();
        railings_from_modules(&mut railed, &mut cells.modules.clone());
        railed.iter().flat_map(|b| b.unbaked(self)).map(|p| format!("{at}: {p}")).collect()
    }

    /// A map's jumps on its cells: both ends on one level, neither on water.
    fn check_jumps(&self, at: &str, m: &Map, cells: &Cells) -> Vec<String> {
        let (w, h) = (m.width as i32, m.height as i32);
        let index = |c: [i32; 2]| (c[0] >= 0 && c[1] >= 0 && c[0] < w && c[1] < h).then(|| (c[1] * w + c[0]) as usize);
        let water = |i: usize| cells.terrain.get(i).and_then(|&t| cells.terrains.get(t as usize)).and_then(|id| self.terrains.get(id)).map(|t| t.walk == "water").unwrap_or(false);
        let mut out = vec![];
        for j in &m.jumps {
            let (Some(a), Some(b)) = (index(j.from), index(j.to)) else { continue };
            let (la, lb) = (cells.level.get(a).copied().unwrap_or(0), cells.level.get(b).copied().unwrap_or(0));
            if la != lb {
                out.push(format!("{at}: the jump from {}, {} to {}, {}: its ends are on levels {la} and {lb} (one level)", j.from[0], j.from[1], j.to[0], j.to[1]));
            }
            for (i, c) in [(a, j.from), (b, j.to)] {
                if water(i) {
                    out.push(format!("{at}: the jump from {}, {} to {}, {}: {}, {} is water", j.from[0], j.from[1], j.to[0], j.to[1], c[0], c[1]));
                }
            }
        }
        out
    }

    /// What's wrong with one map's record (the check's own lines for it; a chunked map's
    /// squares are `check_chunk`).
    pub fn check_map(&self, m: &Map, world: &Settings) -> Vec<String> {
        let at = format!("maps/{}", m.id);
        let mut out = vec![];
        if let Some(r) = &m.region {
            if !self.regions.contains(r) {
                out.push(format!("{at}: region \"{r}\", no such region"));
            }
        }
        for (c, t) in &m.legend {
            if c.chars().count() != 1 {
                out.push(format!("{at}: legend key \"{c}\" must be one character"));
            }
            if !self.terrains.contains(t) {
                out.push(format!("{at}: legend \"{c}\" is \"{t}\", no such terrain"));
            }
        }
        let rows = |name: &str, rows: &[String], out: &mut Vec<String>| {
            if rows.len() != m.height as usize {
                out.push(format!("{at}: {} {name} rows, the map is {} high", rows.len(), m.height));
            }
            for (i, r) in rows.iter().enumerate() {
                if r.chars().count() != m.width as usize {
                    out.push(format!("{at}: {name} row {i} has {} cells, the map is {} wide", r.chars().count(), m.width));
                }
            }
        };
        if m.width > MAP_MAX || m.height > MAP_MAX || m.width == 0 || m.height == 0 {
            out.push(format!("{at}: {} x {} cells: 1 to {MAP_MAX} a side", m.width, m.height));
        }
        if !m.chunked() && (m.width > ROWS_MAX || m.height > ROWS_MAX) {
            out.push(format!("{at}: {} x {} cells in rows: past {ROWS_MAX} a side, a map keeps its cells in chunk files (\"chunk\": {CHUNK}; `content chunk {}`)", m.width, m.height, m.id));
        }
        if m.format > MAP_FORMAT {
            out.push(format!("{at}: format {}: this editor reads up to {MAP_FORMAT}", m.format));
        }
        if m.chunked() && !m.voids.is_empty() {
            out.push(format!("{at}: chunked, so its voids go in the chunk files: remove them"));
        }
        if m.format < RAIL_FORMAT && m.buildings.iter().any(|b| b.floors.iter().any(|f| !f.railings.is_empty())) {
            out.push(format!("{at}: a building has its railings laid, so its format is {RAIL_FORMAT} (an older editor would drop them)"));
        }
        // the solver's lists: in the rows' map, or in the chunks (`disk::check_chunks`), the
        // `wfc` header in the record either way
        for (name, there) in [("blocks", !m.blocks.is_empty()), ("strokes", !m.strokes.is_empty()), ("modules", !m.modules.is_empty())] {
            if m.chunked() && there {
                out.push(format!("{at}: chunked, so its {name} go in the chunk files: remove them"));
            }
        }
        let solved = !m.chunked() && !(m.blocks.is_empty() && m.strokes.is_empty() && m.modules.is_empty());
        if m.format < WFC_FORMAT && (solved || !m.wfc.is_empty()) {
            let rows = !m.chunked();
            let what = solver_lists(rows && !m.blocks.is_empty(), rows && !m.strokes.is_empty(), rows && !m.modules.is_empty(), !m.wfc.is_empty());
            out.push(format!("{at}: it has {what}, so its format is {WFC_FORMAT} (an older editor would drop them)"));
        }
        if !m.chunked() {
            for b in m.blocks.iter().filter(|b| b.at[0] < 0 || b.at[1] < 0 || b.at[0] >= m.width as i32 || b.at[1] >= m.height as i32) {
                out.push(format!("{at}: the block at {}, {} is off the map", b.at[0], b.at[1]));
            }
            // a node 0 to the width and height; a detail record's place, in half cells, twice that
            for p in &m.modules {
                let k = p.per_cell();
                let (w, h) = (k * m.width as i32, k * m.height as i32);
                if p.at[0] < 0 || p.at[1] < 0 || p.at[0] > w || p.at[1] > h {
                    let unit = if k == 2 { "half cells" } else { "nodes" };
                    out.push(format!("{at}: modules: {} node [{}, {}] is off the map ({unit} 0 to {w}, 0 to {h})", p.layer.name(), p.at[0], p.at[1]));
                }
            }
            out.extend(solver_order(&m.blocks, &m.strokes, &m.modules).into_iter().map(|p| format!("{at}: {p}")));
        }
        if !m.chunked() && (solved || !m.wfc.is_empty()) {
            out.extend(self.check_solved(&at, m, &m.cells(&[]), world));
        }
        if m.chunked() && !m.under.is_empty() {
            out.push(format!("{at}: chunked, so its ground under strokes goes in the chunk files: remove it"));
        }
        if !m.chunked() && !m.under.is_empty() {
            if m.format < CURVE_FORMAT {
                out.push(format!("{at}: it has ground under strokes, so its format is {CURVE_FORMAT} (an older editor would drop it)"));
            }
            out.extend(under_order(&m.under, (m.width as i32, m.height as i32)).into_iter().map(|p| format!("{at}: {p}")));
            out.extend(self.check_under(&at, &m.cells(&[]), world));
        }
        if m.chunked() && !m.wall_openings.is_empty() {
            out.push(format!("{at}: chunked, so its wall openings go in the chunk files: remove them"));
        }
        if !m.chunked() && !m.wall_openings.is_empty() {
            if m.format < OPENING_FORMAT {
                out.push(format!("{at}: it has wall openings, so its format is {OPENING_FORMAT} (an older editor would drop them)"));
            }
            for o in m.wall_openings.iter().filter(|o| o.at[0] < 0 || o.at[1] < 0 || o.at[0] >= m.width as i32 || o.at[1] >= m.height as i32) {
                out.push(format!("{at}: the wall opening at {}, {} is off the map", o.at[0], o.at[1]));
            }
            if !m.wall_openings.is_sorted_by_key(WallOpening::key) {
                out.push(format!("{at}: the wall openings aren't in order (row by row, then slab, side n e s w, along and up): a save puts them in order"));
            }
            out.extend(self.check_openings(&at, m, &m.cells(&[])));
        }
        if !m.chunked() && !m.voids.is_empty() {
            if m.format < VOID_FORMAT {
                out.push(format!("{at}: it has voids, so its format is {VOID_FORMAT} (an older editor would drop them)"));
            }
            for v in m.voids.iter().filter(|v| v.at[0] < 0 || v.at[1] < 0 || v.at[0] >= m.width as i32 || v.at[1] >= m.height as i32) {
                out.push(format!("{at}: the void at {}, {} is off the map", v.at[0], v.at[1]));
            }
            if !m.voids.is_sorted_by_key(Void::key) {
                out.push(format!("{at}: the voids aren't in order (row by row, then by floor): a save puts them in order"));
            }
            out.extend(self.check_voids(&at, m, &m.cells(&[]), world));
        }
        if m.chunked() {
            // the cells are in chunk files (checked from disk: `disk::check_chunks`)
            if !(8..=512).contains(&m.chunk) {
                out.push(format!("{at}: chunks of {} cells: 8 to 512", m.chunk));
            }
            if m.terrains.is_empty() {
                out.push(format!("{at}: chunked, but no terrains list"));
            }
            for t in &m.terrains {
                if !self.terrains.contains(t) {
                    out.push(format!("{at}: terrain \"{t}\", no such terrain"));
                }
            }
            if !m.terrain.is_empty() || !m.levels.is_empty() || !m.areas.is_empty() || !m.zone_cells.is_empty() {
                out.push(format!("{at}: chunked, so its rows are ignored: remove them"));
            }
        } else {
            rows("terrain", &m.terrain, &mut out);
            rows("levels", &m.levels, &mut out);
            if !m.areas.is_empty() {
                rows("areas", &m.areas, &mut out);
            }
        }
        let unknown: std::collections::BTreeSet<char> = m.terrain.iter().flat_map(|r| r.chars()).filter(|c| !m.legend.contains_key(&c.to_string())).collect();
        if !unknown.is_empty() {
            out.push(format!("{at}: terrain characters {unknown:?} aren't in the legend"));
        }
        if m.levels.iter().flat_map(|r| r.chars()).any(|c| !char_level(c).is_some_and(|l| world.cell_level_ok(l))) {
            out.push(format!("{at}: levels must be {} to {}, or the Abyss", world.min_level, world.max_level));
        }
        let marks: std::collections::BTreeSet<String> = m.tree_areas.iter().map(|a| a.mark.clone()).collect();
        if m.areas.iter().flat_map(|r| r.chars()).any(|c| c != '.' && !marks.contains(&c.to_string())) {
            out.push(format!("{at}: an area cell has a mark no tree area uses"));
        }
        for a in &m.tree_areas {
            for t in &a.trees {
                if !self.props.contains(t) {
                    out.push(format!("{at}: tree area \"{}\" uses \"{t}\", no such prop", a.mark));
                }
            }
        }
        for p in &m.props {
            if !self.props.contains(&p.prop) {
                out.push(format!("{at}: \"{}\" at {:?}, no such prop", p.prop, p.at));
            }
            // a container holds one item, always, a gathered one or one from neither (never a
            // droppable one); only a container holds one
            let container = self.props.get(&p.prop).is_some_and(|q| q.category == "container");
            match (&p.item, container) {
                (Some(item), _) if !self.items.contains(item) => out.push(format!("{at}: \"{}\" at {:?} holds \"{item}\", no such item", p.prop, p.at)),
                (Some(item), _) if self.items.get(item).is_some_and(|i| i.droppable()) => {
                    out.push(format!("{at}: \"{}\" at {:?} holds \"{item}\", which is droppable: containers hold gatherable items", p.prop, p.at))
                }
                (Some(_), false) => out.push(format!("{at}: \"{}\" at {:?} holds an item but isn't a container", p.prop, p.at)),
                (None, true) => out.push(format!("{at}: the container \"{}\" at {:?} holds nothing: pick its item (Select it: Holds)", p.prop, p.at)),
                _ => {}
            }
        }
        if !m.zone_cells.is_empty() {
            rows("zone_cells", &m.zone_cells, &mut out);
        }
        let zone_marks: std::collections::BTreeSet<String> = m.zones.iter().map(|z| z.mark.clone()).collect();
        if m.zone_cells.iter().flat_map(|r| r.chars()).any(|c| c != '.' && !zone_marks.contains(&c.to_string())) {
            out.push(format!("{at}: a zone cell has a mark no zone uses"));
        }
        for l in &m.links {
            if !marks.contains(&l.area) {
                out.push(format!("{at}: a link from tree area \"{}\", the map has none", l.area));
            }
            if !zone_marks.contains(&l.zone) {
                out.push(format!("{at}: a link to zone \"{}\", the map has none", l.zone));
            }
            if l.treeline.is_empty() {
                out.push(format!("{at}: a link to \"{}\" with no treeline", l.zone));
            }
        }
        let prop = |id: &str| self.props.get(id).map(|p| (p.category.clone(), p.footprint));
        let mut taken: BTreeMap<(i32, i32), String> = BTreeMap::new();
        // a map kept as rows has its railings in its record's modules; a chunked one in its
        // chunk files, looked at with them (`check_unbaked`)
        let mut railed = m.buildings.clone();
        railings_from_modules(&mut railed, &mut m.modules.clone());
        for (b, railed) in m.buildings.iter().zip(&railed) {
            out.extend(b.problems(&prop).into_iter().map(|p| format!("{at}: {p}")));
            out.extend(self.railing_problems(b).into_iter().map(|p| format!("{at}: {p}")));
            if !m.chunked() {
                out.extend(railed.unbaked(self).into_iter().map(|p| format!("{at}: {p}")));
            }
            if m.buildings.iter().filter(|o| o.id == b.id).count() > 1 {
                out.push(format!("{at}: two buildings with the id \"{}\"", b.id));
            }
            for (x, z) in b.map_cells() {
                if x < 0 || z < 0 || x >= m.width as i32 || z >= m.height as i32 {
                    out.push(format!("{at}: building \"{}\" goes off the map at {x}, {z}", b.id));
                    break;
                }
                if let Some(other) = taken.insert((x, z), b.id.clone()) {
                    out.push(format!("{at}: buildings \"{other}\" and \"{}\" both cover {x}, {z}", b.id));
                    break;
                }
            }
            if b.level == ABYSS || !world.cell_level_ok(b.level) {
                out.push(format!("{at}: building \"{}\" on level {}", b.id, b.level));
            } else if let Some(top) = b.floors.len().checked_sub(1).map(|f| floor_slab(b, f)).filter(|&l| l as i32 > world.max_level as i32) {
                out.push(format!("{at}: building \"{}\": floor {} stands on level {top}: floors are within levels {} to {}", b.id, b.floors.len(), world.min_level, world.max_level));
            }
        }
        // the flooring out of doors: floor tiles, on the map's cells, one to a cell
        let mut floored = std::collections::BTreeSet::new();
        for t in &m.floors {
            let [x, z] = t.cell;
            if x < 0 || z < 0 || x >= m.width as i32 || z >= m.height as i32 {
                out.push(format!("{at}: flooring at {x}, {z}, off the map"));
            }
            if !floored.insert((x, z)) {
                out.push(format!("{at}: two floorings at {x}, {z}: one to a cell"));
            }
            if !self.props.get(&t.tile).is_some_and(|p| p.category == "floor") {
                out.push(format!("{at}: flooring at {x}, {z}: \"{}\" isn't a flooring (a prop of category \"floor\")", t.tile));
            }
        }
        // the ramps: none over another or a building (on their cells: `check_ramps`); one dug
        // under ground over none on its floor (a cell's top and its dug floors are apart)
        let mut dug_ramps: BTreeMap<(i32, i32, Level), String> = BTreeMap::new();
        for r in &m.ramps {
            let name = format!("the ramp at {}, {}", r.at[0], r.at[1]);
            if let Some(f) = r.floor {
                if let Some((x, z, other)) = r.cells().into_iter().find_map(|(x, z)| dug_ramps.insert((x, z, f), name.clone()).map(|o| (x, z, o))) {
                    out.push(format!("{at}: {name} and {other} both cover {x}, {z} on level {f}"));
                }
                continue;
            }
            for (x, z) in r.cells() {
                if let Some(other) = taken.insert((x, z), name.clone()) {
                    let other = if other.starts_with("the ramp") { other } else { format!("building \"{other}\"") };
                    out.push(format!("{at}: {name} and {other} both cover {x}, {z}"));
                    break;
                }
            }
        }
        // what lies along ramps: on one, one to a ramp (on its level: `check_ramps`)
        let mut along: BTreeMap<usize, &str> = BTreeMap::new();
        for p in m.props.iter().filter(|p| self.props.get(&p.prop).is_some_and(|q| q.ramp.is_some())) {
            match m.ramps.iter().position(|r| r.floor.is_none() && r.has(p.at[0].floor() as i32, p.at[1].floor() as i32)) {
                None => out.push(format!("{at}: \"{}\" at {}, {} lies along ramps, but there's no ramp there", p.prop, p.at[0], p.at[1])),
                Some(i) => {
                    if let Some(other) = along.insert(i, &p.prop) {
                        let r = &m.ramps[i];
                        out.push(format!("{at}: \"{other}\" and \"{}\" both lie along the ramp at {}, {}: one to a ramp", p.prop, r.at[0], r.at[1]));
                    }
                }
            }
        }
        if !m.chunked() && !m.ramps.is_empty() {
            out.extend(self.check_ramps(&at, m, &m.cells(&[]), world));
        }
        // the jumps: ends in a line with one cell between, on the map, on no ramp nor under a
        // building, each once (on one level, not water: `check_jumps`)
        for (k, j) in m.jumps.iter().enumerate() {
            let name = format!("the jump from {}, {} to {}, {}", j.from[0], j.from[1], j.to[0], j.to[1]);
            if !Jump::spans(j.from, j.to) {
                out.push(format!("{at}: {name}: its ends are in a line with one cell between them (two cells apart, along x or z)"));
            }
            for c in [j.from, j.to] {
                if c[0] < 0 || c[1] < 0 || c[0] >= m.width as i32 || c[1] >= m.height as i32 {
                    out.push(format!("{at}: {name}: {}, {} is off the map", c[0], c[1]));
                } else if let Some(r) = m.ramps.iter().find(|r| r.floor.is_none() && r.has(c[0], c[1])) {
                    out.push(format!("{at}: {name}: {}, {} is on the ramp at {}, {}", c[0], c[1], r.at[0], r.at[1]));
                } else if let Some(b) = m.buildings.iter().find(|b| b.covers((c[0], c[1]))) {
                    out.push(format!("{at}: {name}: {}, {} is under building \"{}\"", c[0], c[1], b.id));
                }
            }
            if m.jumps[..k].iter().any(|o| o.joins(j.from, j.to)) {
                out.push(format!("{at}: {name} is there twice"));
            }
        }
        if !m.chunked() && !m.jumps.is_empty() {
            out.extend(self.check_jumps(&at, m, &m.cells(&[])));
        }
        if !m.chunked() {
            out.extend(self.check_abyss(&at, m, &m.cells(&[]), world));
        }
        // where props stand within their cells
        for p in &m.props {
            if let Some(q) = self.props.get(&p.prop) {
                let (w, d) = p.turned(q.footprint);
                if p.offset[0].abs() > w as f64 / 2.0 + 1e-6 || p.offset[1].abs() > d as f64 / 2.0 + 1e-6 {
                    out.push(format!("{at}: \"{}\" at {:?} stands outside its cells (offset {:?})", p.prop, p.at, p.offset));
                }
            }
        }
        // the actors, the events and the sounds of the place
        let actor_ids: Vec<String> = m.actors.iter().map(|a| a.id.clone()).collect();
        let maps: Vec<String> = self.maps.iter().map(|x| x.id.clone()).collect();
        let encounters: Vec<String> = self.encounters.iter().map(|x| x.id.clone()).collect();
        let known = script::Known { actors: Some(&actor_ids), maps: Some(&maps), encounters: Some(&encounters) };
        out.extend(self.check_story(&at, m.width as i32, m.height as i32, &m.actors, &m.events, &known));
        let on_map = |area: [i32; 4]| area[0] >= 0 && area[1] >= 0 && area[0] + area[2] <= m.width as i32 && area[1] + area[3] <= m.height as i32;
        for s in &m.ambience {
            let what = format!("{at}: ambience \"{}\"", s.file);
            if s.file.is_empty() || s.file.contains("..") {
                out.push(format!("{at}: an ambience needs a file under assets/"));
            }
            if !matches!(s.when.as_str(), "always" | "day" | "night" | "morning") {
                out.push(format!("{what}: when \"{}\" (always, day, night or morning)", s.when));
            }
            if s.volume < 0.0 || s.fade < 0.0 {
                out.push(format!("{what}: a volume and a fade of 0 or more"));
            }
            if s.area != [0, 0, 0, 0] && (s.area[2] < 1 || s.area[3] < 1 || !on_map(s.area)) {
                out.push(format!("{what}: its area {:?} must be cells on the map (x, z, width, height)", s.area));
            }
        }
        // the particle systems it plays of itself
        for (i, v) in m.vfx.iter().enumerate() {
            let what = format!("{at}: vfx {i} ({})", v.system);
            out.extend(self.vfx_spawned(&what, &v.system, &v.params));
            let written = v.size != [0.0; 2];
            if written && v.size.iter().any(|&e| e <= 0.0) {
                out.push(format!("{what}: size {:?}: over 0 on both sides", v.size));
            }
            if v.at[0] < 0.0 || v.at[1] < 0.0 || v.at[0] > m.width as f64 || v.at[1] > m.height as f64 {
                out.push(format!("{what}: at {:?}, off the map", v.at));
            } else if let Some(s) = self.vfx.get(&v.system).filter(|s| s.is_area()) {
                // an area's rect, the entry's size or the system's own, centred on `at`
                let size = if written { v.size } else { s.area.size };
                let (half_w, half_d) = (size[0] / 2.0, size[1] / 2.0);
                if size.iter().all(|&e| e > 0.0) && (v.at[0] - half_w < 0.0 || v.at[1] - half_d < 0.0 || v.at[0] + half_w > m.width as f64 || v.at[1] + half_d > m.height as f64) {
                    out.push(format!("{what}: its area at {:?}, size {size:?}, reaches off the map", v.at));
                }
            }
        }
        out
    }

    /// What's wrong with a particle system a map or a prop plays (`what` saying which): a
    /// system there is, and `params` it has, of their types.
    fn vfx_spawned(&self, what: &str, system: &str, params: &BTreeMap<String, serde_json::Value>) -> Vec<String> {
        let Some(s) = self.vfx.get(system) else { return vec![format!("{what}: no such vfx system")] };
        params
            .iter()
            .filter_map(|(k, v)| match s.user.get(k) {
                None => Some(format!("{what}: parameter \"{k}\": the system has no such user parameter")),
                Some(p) => p.refuses(v).map(|why| format!("{what}: parameter \"{k}\": {why}")),
            })
            .collect()
    }

    /// What's wrong with a place's actors and events (`w` × `h` cells): ids, looks, ways,
    /// triggers, areas and scripts.
    fn check_story(&self, at: &str, w: i32, h: i32, actors: &[Actor], events: &[Event], known: &script::Known) -> Vec<String> {
        let mut out = vec![];
        let on_map = |area: [i32; 4]| area[0] >= 0 && area[1] >= 0 && area[0] + area[2] <= w && area[1] + area[3] <= h;
        let mut event_ids: Vec<String> = vec![];
        let mut check_event = |e: &Event, owner: &str, out: &mut Vec<String>| {
            let what = format!("{at}: event \"{}\"{owner}", e.id);
            if e.id.is_empty() {
                out.push(format!("{at}: an event{owner} with no id"));
            }
            if event_ids.contains(&e.id) {
                out.push(format!("{what}: two events with that id"));
            }
            event_ids.push(e.id.clone());
            if !matches!(e.trigger.as_str(), "interact" | "enter" | "start") {
                out.push(format!("{what}: trigger \"{}\" (interact, enter or start)", e.trigger));
            }
            if owner.is_empty() && e.trigger != "start" && (e.area[2] < 1 || e.area[3] < 1 || !on_map(e.area)) {
                out.push(format!("{what}: its area {:?} must be cells on the map (x, z, width, height)", e.area));
            }
            for p in script::problems(&e.script, known) {
                out.push(format!("{what}: {p}"));
            }
        };
        for a in actors {
            let what = format!("{at}: actor \"{}\"", a.id);
            if a.id.is_empty() || !a.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                out.push(format!("{what}: its id must be lowercase letters, digits and _"));
            }
            if actors.iter().filter(|o| o.id == a.id).count() > 1 {
                out.push(format!("{what}: two actors with that id"));
            }
            match a.look.split_once(':') {
                Some(("creature", id)) if !self.creatures.contains(id) => out.push(format!("{what}: looks like creature \"{id}\", no such creature")),
                Some(("prop", id)) if !self.props.contains(id) => out.push(format!("{what}: looks like prop \"{id}\", no such prop")),
                Some(("creature", _)) | Some(("prop", _)) => {}
                Some(("sprite", path)) if !path.is_empty() => {}
                _ => out.push(format!("{what}: its look \"{}\" must be creature:<id>, sprite:<picture> or prop:<id>", a.look)),
            }
            if !on_map([a.at[0], a.at[1], 1, 1]) {
                out.push(format!("{what}: stands off the map at {:?}", a.at));
            }
            match a.moves.as_str() {
                "still" => {}
                "wander" if a.area[2] < 1 || a.area[3] < 1 || !on_map(a.area) => out.push(format!("{what}: wanders an area {:?} that must be cells on the map", a.area)),
                "path" if a.path.is_empty() => out.push(format!("{what}: walks a path with no cells")),
                "wander" | "path" => {}
                other => out.push(format!("{what}: moves \"{other}\" (still, wander or path)")),
            }
            if !(a.speed > 0.0 && a.speed <= 12.0) {
                out.push(format!("{what}: a speed over 0 and up to 12 cells a second"));
            }
            for e in &a.events {
                check_event(e, &format!(" of actor \"{}\"", a.id), &mut out);
            }
        }
        for e in events {
            check_event(e, "", &mut out);
        }
        out
    }

    /// What's wrong with a template: what it names, its buildings, its story. Its scripts may
    /// name actors it doesn't hold (they're on the maps it's put down on).
    fn check_template(&self, e: &Entry<Template>) -> Vec<String> {
        let t = &e.value;
        let at = format!("templates/{}", t.id);
        let mut out = vec![];
        let (w, h) = (t.size[0] as i32, t.size[1] as i32);
        if w < 1 || h < 1 {
            out.push(format!("{at}: a size of {w} × {h} cells"));
        }
        let inside = |x: f64, z: f64| x >= 0.0 && z >= 0.0 && x <= w as f64 && z <= h as f64;
        for p in &t.props {
            match self.props.get(&p.prop) {
                None => out.push(format!("{at}: \"{}\", no such prop", p.prop)),
                Some(_) if !inside(p.at[0], p.at[1]) => out.push(format!("{at}: \"{}\" at {:?} is outside its {w} × {h} cells", p.prop, p.at)),
                Some(_) => {}
            }
            if let Some(pe) = self.props.entry(&p.prop) {
                if e.space == Space::Content && pe.space == Space::Temporary {
                    out.push(format!("{at}: in content/ but names the placeholder prop \"{}\": save it in temporary/", p.prop));
                }
            }
        }
        let prop = |id: &str| self.props.get(id).map(|p| (p.category.clone(), p.footprint));
        for b in &t.buildings {
            out.extend(b.problems(&prop).into_iter().map(|p| format!("{at}: {p}")));
            out.extend(self.railing_problems(b).into_iter().map(|p| format!("{at}: {p}")));
            if t.buildings.iter().filter(|o| o.id == b.id).count() > 1 {
                out.push(format!("{at}: two buildings with the id \"{}\"", b.id));
            }
            if b.map_cells().iter().any(|&(x, z)| x < 0 || z < 0 || x >= w || z >= h) {
                out.push(format!("{at}: building \"{}\" goes outside its {w} × {h} cells", b.id));
            }
        }
        for a in &t.actors {
            if let Some(("creature", c)) = a.look.split_once(':') {
                if let Some(ce) = self.creatures.entry(c) {
                    if e.space == Space::Content && ce.space == Space::Temporary {
                        out.push(format!("{at}: in content/ but names the placeholder \"{c}\": save it in temporary/"));
                    }
                }
            }
        }
        let maps: Vec<String> = self.maps.iter().map(|x| x.id.clone()).collect();
        let encounters: Vec<String> = self.encounters.iter().map(|x| x.id.clone()).collect();
        let known = script::Known { actors: None, maps: Some(&maps), encounters: Some(&encounters) };
        out.extend(self.check_story(&at, w, h, &t.actors, &t.events, &known));
        out
    }
}

/// Reading a space from disk (the desktop, the tools).
#[cfg(not(target_arch = "wasm32"))]
pub mod disk {
    use super::*;
    use std::path::Path;

    /// Every record file of a space: ("<collection>/<id>.json", record).
    pub fn read_space(dir: &Path) -> Result<Vec<(String, serde_json::Value)>, String> {
        let data = dir.join("data");
        let mut out = vec![];
        for collection in COLLECTIONS {
            let Ok(list) = std::fs::read_dir(data.join(collection)) else { continue };
            let mut names: Vec<String> = list.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".json")).collect();
            names.sort();
            for name in names {
                let path = data.join(collection).join(&name);
                let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                let value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                out.push((format!("{collection}/{name}"), value));
            }
        }
        Ok(out)
    }

    /// Both spaces under `root` (the project folder), the game's own over the temporary.
    pub fn load(root: &Path) -> Content {
        let mut content = Content::default();
        for space in [Space::Temporary, Space::Content] {
            match read_space(&root.join(space.dir())) {
                Ok(files) => {
                    for (path, value) in files {
                        if let Err(e) = content.add(space, &path, value) {
                            content.problems.push(e);
                        }
                    }
                }
                Err(e) => content.problems.push(e),
            }
        }
        content.sort();
        content
    }

    /// Files records name that aren't there, under `root`: props' models and sounds,
    /// creatures' sounds, maps' ambience, actors' pictures, the sounds scripts play and the
    /// pictures particle systems draw.
    pub fn missing_files(root: &Path, content: &Content) -> Vec<String> {
        let mut out = vec![];
        let mut look = |space: Space, who: String, what: &str, file: &str| {
            let rel = space.asset(file);
            if !root.join(&rel).is_file() {
                out.push(format!("{who}: its {what} {rel} isn't there"));
            }
        };
        for e in content.props.entries() {
            let files = [e.value.model.as_deref().map(|m| ("model", m)), e.value.sound.as_ref().map(|s| ("sound", s.file.as_str()))];
            for (what, file) in files.into_iter().flatten() {
                look(e.space, format!("props/{}", e.value.id), what, file);
            }
        }
        for e in content.creatures.entries() {
            if let Some(s) = &e.value.sound {
                look(e.space, format!("creatures/{}", e.value.id), "sound", &s.file);
            }
        }
        for e in content.moves.entries() {
            for c in e.value.timeline.clips.iter().filter(|c| c.kind == "sound") {
                look(e.space, format!("moves/{}", e.value.id), "sound", &c.what);
            }
        }
        for e in content.fx.entries() {
            for (i, m) in e.value.meshes.iter().enumerate() {
                for (what, file) in [("source", &m.source), ("sheet", &m.sheet)] {
                    if !file.is_empty() {
                        look(e.space, format!("fx/{} mesh {i}", e.value.id), what, file);
                    }
                }
            }
        }
        // a system's emitters' own renderers (what one inherits is looked at on the shared emitter)
        for e in content.vfx.entries() {
            for (at, what, file) in e.value.textures() {
                look(e.space, format!("vfx/{}: {at}", e.value.id), what, file);
            }
        }
        for e in content.emitters.entries() {
            for (at, what, file) in e.value.textures() {
                look(e.space, format!("emitters/{}: {at}", e.value.id), what, file);
            }
        }
        for e in content
            .modules
            .entries()
            .iter()
            .filter(|e| !e.value.mesh.is_empty())
        {
            look(
                e.space,
                format!("modules/{}", e.value.id),
                "mesh",
                &e.value.mesh,
            );
        }
        for e in content.maps.entries() {
            let m = &e.value;
            let who = format!("maps/{}", m.id);
            for s in &m.ambience {
                look(e.space, who.clone(), "ambience", &s.file);
            }
            for a in &m.actors {
                if let Some(p) = a.look.strip_prefix("sprite:") {
                    look(e.space, format!("{who} actor {}", a.id), "picture", p);
                }
            }
            let scripts = m.events.iter().chain(m.actors.iter().flat_map(|a| a.events.iter()));
            for ev in scripts {
                for f in script::sound_files(&ev.script) {
                    look(e.space, format!("{who} event {}", ev.id), "sound", &f);
                }
            }
        }
        for e in content.templates.entries() {
            let t = &e.value;
            let who = format!("templates/{}", t.id);
            for a in &t.actors {
                if let Some(p) = a.look.strip_prefix("sprite:") {
                    look(e.space, format!("{who} actor {}", a.id), "picture", p);
                }
            }
            for ev in t.events.iter().chain(t.actors.iter().flat_map(|a| a.events.iter())) {
                for f in script::sound_files(&ev.script) {
                    look(e.space, format!("{who} event {}", ev.id), "sound", &f);
                }
            }
        }
        out
    }

    fn chunk_dir(root: &Path, space: Space, id: &str) -> std::path::PathBuf {
        root.join(space.dir()).join("data").join("maps").join(id)
    }

    /// A chunked map's chunk files (those that are there), under a space.
    pub fn read_chunks(root: &Path, space: Space, map: &Map) -> Result<Vec<Chunk>, String> {
        let dir = chunk_dir(root, space, &map.id);
        let mut out = vec![];
        let Ok(list) = std::fs::read_dir(&dir) else { return Ok(out) };
        let mut names: Vec<String> = list.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".json")).collect();
        names.sort();
        for name in names {
            let path = dir.join(&name);
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            out.push(serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?);
        }
        Ok(out)
    }

    /// Writes a chunked map's chunk files: those whose text changed; blank squares and
    /// squares not given lose their file. Returns (written, removed).
    pub fn save_chunks(root: &Path, space: Space, map: &Map, chunks: &[Chunk]) -> Result<(usize, usize), String> {
        let dir = chunk_dir(root, space, &map.id);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut keep = std::collections::BTreeSet::new();
        let (mut written, mut removed) = (0, 0);
        for c in chunks.iter().filter(|c| !c.is_blank()) {
            let name = format!("{}_{}.json", c.chunk[0], c.chunk[1]);
            let path = dir.join(&name);
            keep.insert(name);
            let text = to_text(c);
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
                std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
                written += 1;
            }
        }
        if let Ok(list) = std::fs::read_dir(&dir) {
            for e in list.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.ends_with(".json") && !keep.contains(&name) && std::fs::remove_file(e.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        Ok((written, removed))
    }

    /// Removes a map's chunk folder (a map stored as rows again, or gone); how many files.
    pub fn remove_chunks(root: &Path, space: Space, id: &str) -> usize {
        let dir = chunk_dir(root, space, id);
        let n = std::fs::read_dir(&dir).map(|l| l.count()).unwrap_or(0);
        std::fs::remove_dir_all(&dir).ok();
        n
    }

    /// What's wrong with the chunk files of the chunked maps.
    pub fn check_chunks(root: &Path, content: &Content) -> Vec<String> {
        let world = content.world();
        let mut out = vec![];
        for e in content.maps.entries() {
            let m = &e.value;
            if !m.chunked() {
                continue;
            }
            let at = format!("maps/{}", m.id);
            let dir = chunk_dir(root, e.space, &m.id);
            let Ok(list) = std::fs::read_dir(&dir) else { continue };
            let (gx, gz) = m.chunk_grid();
            let mut dug = false;
            // blocks, strokes, modules in some chunk
            let mut solved = [false; 3];
            let mut undercut = false;
            let mut opened = false;
            for entry in list.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.ends_with(".json") {
                    continue;
                }
                let Some((cx, cz)) = Chunk::parse_name(&name) else {
                    out.push(format!("{at}: chunk file {name}: named <x>_<z>.json"));
                    continue;
                };
                if cx < 0 || cz < 0 || cx >= gx || cz >= gz {
                    out.push(format!("{at}: chunk {cx}, {cz} is outside the map ({gx} x {gz} chunks)"));
                }
                let c: Chunk = match std::fs::read_to_string(entry.path()).map_err(|e| e.to_string()).and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string())) {
                    Ok(c) => c,
                    Err(err) => {
                        out.push(format!("{at}: chunk {name}: {err}"));
                        continue;
                    }
                };
                out.extend(check_chunk(m, &c, (cx, cz), &world));
                dug |= !c.voids.is_empty();
                solved[0] |= !c.blocks.is_empty();
                solved[1] |= !c.strokes.is_empty();
                solved[2] |= !c.modules.is_empty();
                undercut |= !c.under.is_empty();
                opened |= !c.wall_openings.is_empty();
            }
            if opened && m.format < OPENING_FORMAT {
                out.push(format!("{at}: it has wall openings, so its format is {OPENING_FORMAT} (an older editor would drop them)"));
            }
            if undercut && m.format < CURVE_FORMAT {
                out.push(format!("{at}: it has ground under strokes, so its format is {CURVE_FORMAT} (an older editor would drop it)"));
            }
            if dug && m.format < VOID_FORMAT {
                out.push(format!("{at}: it has voids, so its format is {VOID_FORMAT} (an older editor would drop them)"));
            }
            // (a header with a `wfc` and an older format is said by the record's own check)
            if solved.contains(&true) && m.format < WFC_FORMAT && m.wfc.is_empty() {
                out.push(format!("{at}: it has {}, so its format is {WFC_FORMAT} (an older editor would drop them)", solver_lists(solved[0], solved[1], solved[2], false)));
            }
            if let Ok(chunks) = read_chunks(root, e.space, m) {
                let cells = m.cells(&chunks);
                if solved.contains(&true) || !m.wfc.is_empty() {
                    out.extend(content.check_solved(&at, m, &cells, &world));
                }
                out.extend(content.check_voids(&at, m, &cells, &world));
                out.extend(content.check_under(&at, &cells, &world));
                if opened {
                    out.extend(content.check_openings(&at, m, &cells));
                }
                out.extend(content.check_ramps(&at, m, &cells, &world));
                out.extend(content.check_jumps(&at, m, &cells));
                out.extend(content.check_abyss(&at, m, &cells, &world));
                if m.chunked() {
                    out.extend(content.check_unbaked(&at, m, &cells));
                }
            }
        }
        out
    }

    /// The module ids the maps lay that no module has, one line each naming every map and
    /// node laying it (rows and chunk files, in one pass) and what to do
    /// (`module_use::stale_module_lines`).
    pub fn check_stale_modules(root: &Path, content: &Content) -> Vec<String> {
        let chunks_of = |e: &Entry<Map>| read_chunks(root, e.space, &e.value).unwrap_or_default();
        module_use::stale_module_lines(&module_use::stale_modules(content, &chunks_of))
    }

    /// Where the worlds' regions touch and the levels differ on the two sides: notes, not
    /// problems (a cliff at a seam is allowed; walking can't cross there).
    pub fn seam_notes(root: &Path, content: &Content) -> Vec<String> {
        let levels = |id: &str| {
            let e = content.maps.entry(id)?;
            let chunks = if e.value.chunked() { read_chunks(root, e.space, &e.value).ok()? } else { vec![] };
            Some((e.value.width, e.value.height, e.value.cells(&chunks).level))
        };
        let mut out = vec![];
        for w in content.worlds.iter() {
            for s in w.seams(&levels) {
                if !s.mismatches.is_empty() {
                    out.push(format!("worlds/{}: {} and {} meet along {} cells; the levels differ on {} of them (no walking across there)", w.id, s.a, s.b, s.cells, s.mismatches.len()));
                }
            }
        }
        out
    }

    /// Writes one record to `<root>/<space>/data/<collection>/<id>.json`; returns the path.
    pub fn save<T: Record>(root: &Path, space: Space, record: &T) -> Result<std::path::PathBuf, String> {
        let dir = root.join(space.dir()).join("data").join(T::COLLECTION);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join(format!("{}.json", record.id()));
        std::fs::write(&path, to_text(record)).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }

    /// Packs a space's files into its bundle.json (what the browser loads).
    pub fn write_bundle(dir: &Path, space: Space) -> Result<usize, String> {
        let files: BTreeMap<String, serde_json::Value> = read_space(dir)?.into_iter().collect();
        let n = files.len();
        let bundle = Bundle { format: FORMAT.into(), space, files };
        let text = serde_json::to_string(&bundle).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("bundle.json"), text).map_err(|e| e.to_string())?;
        Ok(n)
    }
}

/// Loads bundles (the browser): text of each space's bundle.json that exists.
pub fn from_bundles(bundles: &[&str]) -> Content {
    let mut content = Content::default();
    // temporary first, so the game's own records win
    let mut parsed: Vec<(Space, &str)> = bundles
        .iter()
        .filter_map(|t| serde_json::from_str::<serde_json::Value>(t).ok().and_then(|v| v.get("space").cloned()).and_then(|s| serde_json::from_value::<Space>(s).ok()).map(|s| (s, *t)))
        .collect();
    parsed.sort_by_key(|(s, _)| match s {
        Space::Temporary => 0,
        Space::Content => 1,
    });
    for (_, text) in parsed {
        if let Err(e) = content.add_bundle(text) {
            content.problems.push(e);
        }
    }
    content.sort();
    content
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every map of the game (rows and chunks) reads to its cells and writes back, from those
    /// cells, to the very same text: maps made before levels went below 0, or above 35 (A-Z in
    /// rows), need nothing done to them.
    #[test]
    fn the_games_maps_write_back_as_they_were() {
        use std::path::Path;
        // (BF_MAPS_ROOT: another tree's, e.g. a copy of a checkout with maps not committed yet)
        let root = std::env::var_os("BF_MAPS_ROOT").map(std::path::PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let dir = root.join("content/data/maps");
        let text = |p: &Path| std::fs::read_to_string(p).unwrap().replace("\r\n", "\n");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let was = text(&path);
            let m: Map = serde_json::from_str(&was).unwrap();
            assert_eq!(to_text(&m), was, "{}: read and written as it is", m.id);
            if m.chunked() {
                let chunks = disk::read_chunks(&root, Space::Content, &m).unwrap();
                let cells = m.cells(&chunks);
                let (header, again) = m.with_chunks(&cells);
                assert_eq!(to_text(&header), was, "{}: its header from its cells", m.id);
                let mut files: Vec<(String, String)> = std::fs::read_dir(dir.join(&m.id)).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().to_string(), text(&e.path()))).collect();
                files.sort();
                let mut written: Vec<(String, String)> = again.iter().map(|c| (format!("{}_{}.json", c.chunk[0], c.chunk[1]), to_text(c))).collect();
                written.sort();
                assert_eq!(written, files, "{}: its chunk files from its cells", m.id);
                assert_eq!(header.cells(&again), cells);
            } else {
                let cells = m.cells(&[]);
                assert!(cells.level.iter().all(|&l| l >= 0), "{}: an old map's levels", m.id);
                assert_eq!(to_text(&m.with_rows(&cells)), was, "{}: its rows from its cells", m.id);
            }
            seen += 1;
        }
        assert!(seen >= 2, "the game's maps: {seen}");
    }

    /// Cell levels are the world's `min_level` to `max_level` or the Abyss, in rows and in
    /// chunks, its `max_level` no higher than a row can write; nothing stands or starts on the
    /// Abyss.
    #[test]
    fn levels_out_of_range_and_things_on_the_abyss_are_said() {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        c.props.put(Prop { id: "rock".into(), name: "Rock".into(), category: "rock".into(), footprint: [1, 1], height: 0.5, ..Default::default() }, Space::Content);
        let mut m = Map { id: "deep".into(), name: "Deep".into(), width: 4, height: 2, ..Default::default() };
        m.legend.insert("g".into(), "grass".into());
        m.terrain = vec!["gggg".into(), "gggg".into()];
        let said = |c: &Content, m: &Map| {
            let mut c = c.clone();
            c.maps.put(m.clone(), Space::Content);
            c.validate().into_iter().filter(|p| p.starts_with("maps/deep")).collect::<Vec<_>>()
        };
        // -20 to 60 (Y) and the Abyss: nothing said
        m.levels = vec!["[!9Y".into(), "~~00".into()];
        assert!(said(&c, &m).is_empty(), "{:?}", said(&c, &m));
        // past 60 (Z), a character that isn't a level (.)
        for row in ["Z000", ".000"] {
            let bad = Map { levels: vec![row.into(), "0000".into()], ..m.clone() };
            assert_eq!(said(&c, &bad), ["maps/deep: levels must be -20 to 60, or the Abyss"], "{row}");
        }
        // a world whose ground stops at 0: -1 is out
        let mut shallow = c.clone();
        shallow.settings.put(Settings { min_level: 0, ..Default::default() }, Space::Content);
        assert_eq!(said(&shallow, &m), ["maps/deep: levels must be 0 to 60, or the Abyss"]);
        // a world that tops out at 9: 60 is out
        let mut low = c.clone();
        low.settings.put(Settings { max_level: 9, ..Default::default() }, Space::Content);
        assert_eq!(said(&low, &m), ["maps/deep: levels must be -20 to 9, or the Abyss"]);
        // a world that tops out at 20, as before: k (20) is in, K (46) isn't read as k any more
        let mut old = c.clone();
        old.settings.put(Settings { max_level: 20, ..Default::default() }, Space::Content);
        let row = |r: &str| Map { levels: vec![r.into(), "~~00".into()], ..m.clone() };
        assert!(said(&old, &row("[!9k")).is_empty(), "{:?}", said(&old, &row("[!9k")));
        assert_eq!(said(&old, &row("[!9K")), ["maps/deep: levels must be -20 to 20, or the Abyss"]);
        // a world as high as a row can write: Z (61) is in; one higher can't be written, so said
        let settings = |c: &Content| c.validate().into_iter().filter(|p| p.starts_with("settings/")).collect::<Vec<_>>();
        let mut top = c.clone();
        top.settings.put(Settings { max_level: LEVEL_TOP as u8, ..Default::default() }, Space::Content);
        assert!(said(&top, &row("[!9Z")).is_empty() && settings(&top).is_empty(), "{:?}", settings(&top));
        top.settings.put(Settings { max_level: LEVEL_TOP as u8 + 1, ..Default::default() }, Space::Content);
        assert_eq!(settings(&top), ["settings/world: max_level 62: at most 61, the highest level a map's rows can write"]);
        // on the Abyss (0, 1 and 1, 1): a prop, an actor, the start of new games
        let mut on = m.clone();
        on.props.push(Placed { prop: "rock".into(), at: [0.5, 1.5], ..Default::default() });
        on.actors.push(Actor { id: "diver".into(), look: "prop:rock".into(), at: [1, 1], ..Default::default() });
        on.props.push(Placed { prop: "rock".into(), at: [2.5, 1.5], ..Default::default() });
        let mut started = c.clone();
        started.settings.put(Settings { start: Start { map: "deep".into(), at: [1, 1], facing: 0.0 }, ..Default::default() }, Space::Content);
        let p = said(&started, &on);
        assert_eq!(p.len(), 3, "{p:?}");
        for word in ["\"rock\" is on the Abyss at 0, 1", "actor \"diver\" is on the Abyss at 1, 1", "the start of new games is on the Abyss at 1, 1"] {
            assert!(p.iter().any(|s| s.contains(word)), "{word}: {p:?}");
        }
        // chunks: numbers, -128 the Abyss; -21 and 61 said
        let root = std::env::temp_dir().join(format!("bf_levels_{}", std::process::id()));
        let maps = root.join("content/data/maps");
        std::fs::create_dir_all(maps.join("deep")).unwrap();
        let chunked = Map { chunk: 8, terrains: vec!["grass".into()], legend: BTreeMap::new(), terrain: vec![], levels: vec![], ..on.clone() };
        let chunk = |levels: Vec<Vec<Level>>| Chunk { map: "deep".into(), chunk: [0, 0], terrain: vec![vec![0; 4]; 2], levels, ..Default::default() };
        let mut cc = started.clone();
        cc.maps.put(chunked.clone(), Space::Content);
        let check = |levels: Vec<Vec<Level>>| {
            std::fs::write(maps.join("deep/0_0.json"), to_text(&chunk(levels))).unwrap();
            disk::check_chunks(&root, &cc)
        };
        let p = check(vec![vec![-20, -1, 9, 60], vec![ABYSS, ABYSS, 0, 0]]);
        assert_eq!(p.len(), 3, "the prop, the actor and the start on the Abyss: {p:?}");
        assert!(p.iter().all(|s| s.contains("on the Abyss")), "{p:?}");
        for bad in [-21, 61] {
            let p = check(vec![vec![bad, 0, 0, 0], vec![0; 4]]);
            assert_eq!(p, ["maps/deep: chunk 0_0.json: levels must be -20 to 60, or the Abyss (-128)"], "{bad}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A building's floors stand within the world's levels, its top floor as well as its ground
    /// floor: a tower of 7 floors on a hill at 48 has its top floor on 60, the world's top; one
    /// level higher, its top floor on 61 is said; its ground floor past the top, that alone.
    #[test]
    fn a_buildings_top_floor_stands_within_the_worlds_levels() {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), pattern: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        let mut m = Map { id: "hill".into(), name: "Hill".into(), width: 2, height: 1, ..Default::default() };
        m.legend.insert("g".into(), "grass".into());
        m.terrain = vec!["gg".into()];
        m.levels = vec!["MM".into()];
        let said = |level: Level, floors: usize| {
            let mut c = c.clone();
            let tower = Building { id: "tower".into(), level, cells: vec!["#".into()], floors: vec![Floor::default(); floors], ..Default::default() };
            c.maps.put(Map { buildings: vec![tower], ..m.clone() }, Space::Content);
            c.validate().into_iter().filter(|p| p.contains("on level")).collect::<Vec<_>>()
        };
        assert!(said(48, 7).is_empty(), "{:?}", said(48, 7));
        assert_eq!(said(49, 7), ["maps/hill: building \"tower\": floor 7 stands on level 61: floors are within levels -20 to 60"]);
        assert_eq!(said(61, 1), ["maps/hill: building \"tower\" on level 61"]);
    }

    /// A tall terrain growing grass props: none said of it when all is well; a prop that isn't
    /// there, a weight of nothing, sizes the wrong way round, too thick, and growth on ground
    /// that isn't tall, each said; and a terrain growing nothing keeps the word out of its file.
    #[test]
    fn what_grows_through_tall_ground_is_checked() {
        let mut c = Content::default();
        c.props.put(Prop { id: "tuft".into(), name: "Tuft".into(), category: "grass".into(), footprint: [1, 1], height: 0.4, ..Default::default() }, Space::Content);
        let growth = Growth { props: vec![Grower { prop: "tuft".into(), weight: 1.0 }], ..Default::default() };
        let with = |t: Terrain| {
            let mut c = c.clone();
            c.terrains.put(t, Space::Content);
            c.validate().into_iter().filter(|p| p.contains("growth")).collect::<Vec<_>>()
        };
        let tall = Terrain { id: "tall".into(), pattern: "tall".into(), walk: "walk".into(), growth: growth.clone(), ..Default::default() };
        assert!(with(tall.clone()).is_empty(), "{:?}", with(tall.clone()));
        let mut bad = tall.clone();
        bad.growth.props.push(Grower { prop: "nothing".into(), weight: 0.0 });
        bad.growth.scale = [1.5, 0.5];
        bad.growth.density = 40.0;
        let said = with(bad);
        for word in ["no prop nothing", "weighs 0", "scale 1.5 to 0.5", "density 40"] {
            assert!(said.iter().any(|p| p.contains(word)), "{word}: {said:?}");
        }
        assert_eq!(with(Terrain { pattern: "grass".into(), ..tall.clone() }).len(), 1, "growth on ground that isn't tall");
        assert!(!to_text(&Terrain { growth: Growth::default(), ..tall }).contains("growth"));
    }

    /// A meadow grows on any ground but water, with nothing said of it when all is well; its
    /// numbers out of their ranges, a plant of a shape there's none of, a model of a prop
    /// that isn't there, a colour that isn't one, each said; written with its terrain only when
    /// it has plants, and read back as it was.
    #[test]
    fn a_meadow_is_checked_and_kept() {
        let mut c = Content::default();
        c.props.put(Prop { id: "tuft".into(), name: "Tuft".into(), category: "grass".into(), footprint: [1, 1], height: 0.4, ..Default::default() }, Space::Content);
        let with = |t: Terrain| {
            let mut c = c.clone();
            c.terrains.put(t, Space::Content);
            c.validate().into_iter().filter(|p| p.contains("meadow")).collect::<Vec<_>>()
        };
        let plants = vec![Plant::default(), Plant { shape: "flower".into(), color: "#3a7a2a".into(), clusters: 0.8, ..Default::default() }, Plant { shape: "model".into(), prop: "tuft".into(), ..Default::default() }];
        let meadow = Meadow { plants, ..Default::default() };
        let lawn = Terrain { id: "lawn".into(), pattern: "grass".into(), walk: "walk".into(), growth: Growth { meadow: meadow.clone(), ..Default::default() }, ..Default::default() };
        assert!(with(lawn.clone()).is_empty(), "{:?}", with(lawn.clone()));
        let mut bad = lawn.clone();
        let m = &mut bad.growth.meadow;
        m.density = 400.0;
        m.clumping = 2.0;
        m.plants[0].shape = "tree".into();
        m.plants[1].height = [0.5, 0.2];
        m.plants[1].petals = 20;
        m.plants[1].tip = "green".into();
        m.plants[2].prop = "nothing".into();
        let said = with(bad);
        for word in ["density 400", "clumping 2", "shape \"tree\"", "height 0.5 to 0.2", "20 petals", "tip \"green\"", "no prop nothing"] {
            assert!(said.iter().any(|p| p.contains(word)), "{word}: {said:?}");
        }
        assert_eq!(with(Terrain { walk: "water".into(), pattern: "water".into(), ..lawn.clone() }), ["terrains/lawn: growth: meadow on water: nothing grows there"]);
        // kept: with its plants only, read back as it was
        let text = to_text(&lawn);
        assert!(text.contains("meadow") && !text.contains("\"props\": [\n"), "{text}");
        let back: Terrain = serde_json::from_str(&text).unwrap();
        assert_eq!(back.growth.meadow, meadow);
        assert!(!to_text(&Terrain { growth: Growth { meadow: Meadow::default(), ..Default::default() }, ..lawn }).contains("meadow"));
        // what's as a plant has it by default left out (a blade writes no petals), and a growth
        // of a meadow alone none of the props' settings
        assert_eq!(serde_json::to_value(Plant::default()).unwrap(), serde_json::json!({ "shape": "blade" }));
        assert!(!text.contains("petals") && !text.contains("\"props\"") && !text.contains("\"turn\""), "{text}");
    }

    /// A terrain of its own look: none said of it when all is well; a pattern there's none of,
    /// numbers out of their ranges, a layer of a shape there's none of or a colour that isn't
    /// one, too many layers, each said; its group by its category, else its pattern's name, a
    /// look of its own its name; its record with what's not its default only.
    #[test]
    fn a_look_of_its_own_is_checked_grouped_and_kept() {
        let with = |t: Terrain| {
            let mut c = Content::default();
            c.terrains.put(t, Space::Content);
            c.validate().into_iter().filter(|p| p.contains("terrains/")).collect::<Vec<_>>()
        };
        let look = Look { glow: 1.5, shine: 0.4, layers: vec![Layer { shape: "cracks".into(), color: "#ff5a14".into(), glow: 2.6, relief: -0.6, ..Default::default() }], ..Default::default() };
        let lava = Terrain { id: "lava".into(), name: "Lava".into(), pattern: "custom".into(), walk: "block".into(), color: "#ff5a10".into(), color2: "#ffb030".into(), look: look.clone(), ..Default::default() };
        assert!(with(lava.clone()).is_empty(), "{:?}", with(lava.clone()));
        let mut bad = lava.clone();
        bad.pattern = "glitter".into();
        assert!(with(bad.clone())[0].contains("pattern \"glitter\""));
        bad.pattern = "custom".into();
        bad.look.glow = 9.0;
        bad.look.layers[0].shape = "stars".into();
        bad.look.layers[0].color = "orange".into();
        bad.look.layers[0].relief = 2.0;
        bad.look.layers.extend(std::iter::repeat_n(Layer::default(), 4));
        let said = with(bad);
        for word in ["glow 9", "shape \"stars\"", "color \"orange\"", "relief 2", "5 layers"] {
            assert!(said.iter().any(|p| p.contains(word)), "{word}: {said:?}");
        }
        // its group
        assert_eq!(lava.category_name(), "Lava", "a look of its own: its name");
        assert_eq!(Terrain { pattern: "tall".into(), ..Default::default() }.category_name(), "Tall grass");
        assert_eq!(Terrain { category: "Embers".into(), ..lava.clone() }.category_name(), "Embers");
        // kept: what's not its default only, read back the same
        let text = to_text(&lava);
        assert!(text.contains("\"glow\": 1.5") && !text.contains("\"scale\"") && !text.contains("\"softness\"") && !text.contains("\"category\""), "{text}");
        let back: Terrain = serde_json::from_str(&text).unwrap();
        assert_eq!(back, lava);
        assert!(!to_text(&Terrain { look: Look::default(), ..lava }).contains("\"look\""));
    }

    #[test]
    fn a_new_games_start_is_on_a_map() {
        let mut c = Content::default();
        c.maps.put(Map { id: "meadow".into(), name: "Meadow".into(), width: 10, height: 8, ..Default::default() }, Space::Content);
        let with = |c: &Content, map: &str, at: [i32; 2]| {
            let mut c = c.clone();
            c.settings.put(Settings { start: Start { map: map.into(), at, facing: 0.0 }, ..Default::default() }, Space::Content);
            c.validate().into_iter().filter(|p| p.contains("start")).collect::<Vec<_>>()
        };
        assert!(with(&c, "meadow", [9, 7]).is_empty(), "on the map");
        assert!(with(&c, "", [0, 0]).is_empty(), "none: the first map");
        assert_eq!(with(&c, "nowhere", [0, 0]), ["settings/world: start: no map nowhere"]);
        assert_eq!(with(&c, "meadow", [10, 2]), ["settings/world: start: 10, 2 is off meadow (10 x 8)"]);
        // kept out of the record when it's not set
        assert!(!to_text(&Settings::default()).contains("start"));
    }

    /// The game's own abilities name a mechanic the engine knows, `dive` among them;
    /// temporary placeholders may name one that isn't built yet.
    #[test]
    fn abilities_name_a_mechanic_the_engine_knows() {
        assert!(ABILITY_EFFECTS.windows(2).all(|w| w[0] < w[1]), "sorted, each once");
        assert!(ABILITY_EFFECTS.contains(&DIVE));
        let said = |effect: &str, space: Space| {
            let mut c = Content::default();
            c.abilities.put(Ability { id: "gills".into(), name: "Gills".into(), effect: effect.into(), ..Default::default() }, space);
            c.validate().into_iter().filter(|p| p.starts_with("abilities/")).collect::<Vec<_>>()
        };
        for ok in ["dive", "float", ""] {
            assert!(said(ok, Space::Content).is_empty(), "{ok}: {:?}", said(ok, Space::Content));
        }
        assert_eq!(said("breathe_water", Space::Content), ["abilities/gills: effect \"breathe_water\", the engine knows no such mechanic"]);
        assert_eq!(said("Dive", Space::Content).len(), 1, "keys are lowercase");
        assert!(said("breathe_water", Space::Temporary).is_empty(), "a placeholder");
    }

    #[test]
    fn ramps_go_down_one_level_where_nothing_else_is() {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        c.terrains.put(Terrain { id: "pond".into(), walk: "water".into(), pattern: "water".into(), ..Default::default() }, Space::Content);
        // 6 x 6: a plateau on 2 up north (z 0, 1), a tower on 3 at its east end, the lowland
        // on 1, a pond at its south-west corner
        let mut legend = BTreeMap::new();
        legend.insert("g".to_string(), "grass".to_string());
        legend.insert("w".to_string(), "pond".to_string());
        let mut terrain = vec!["gggggg".to_string(); 6];
        terrain[5] = "wwgggg".into();
        let levels = ["222233", "222233", "111111", "111111", "111111", "111111"].map(String::from).to_vec();
        let ramps = vec![
            // along the plateau's edge, down to the lowland
            Ramp { at: [1, 1], size: [2, 1], up: "n".into(), ..Default::default() },
            // the tower's edge: 3 down to 1, no
            Ramp { at: [4, 1], size: [2, 1], up: "n".into(), ..Default::default() },
            // on the first one
            Ramp { at: [2, 1], size: [1, 1], up: "n".into(), ..Default::default() },
            // on the pond, its foot off the map
            Ramp { at: [0, 5], size: [1, 1], up: "n".into(), ..Default::default() },
        ];
        let m = Map { id: "hill".into(), name: "Hill".into(), width: 6, height: 6, legend, terrain, levels, ramps, ..Default::default() };
        c.maps.put(m, Space::Content);
        let problems: Vec<String> = c.validate().into_iter().filter(|p| p.contains("ramp")).collect();
        let has = |what: &str| problems.iter().any(|p| p.contains(what));
        assert!(!problems.iter().any(|p| p.starts_with("maps/hill: the ramp at 1, 1:")), "{problems:?}");
        assert!(has("the ramp at 4, 1: a ramp goes down one level, 3 to 2, but past its foot the ground is on 1"), "{problems:?}");
        assert!(has("the ramp at 2, 1 and the ramp at 1, 1 both cover 2, 1"), "{problems:?}");
        assert!(has("the ramp at 0, 5 is on water") && has("the ramp at 0, 5: its foot is past the map's edge"), "{problems:?}");
        assert_eq!(problems.len(), 4, "{problems:?}");
        // a map without them says nothing of them
        assert!(!to_text(&Map::default()).contains("ramps"));
    }

    #[test]
    fn a_jump_goes_over_one_cell_between_two_on_one_level() {
        // its ends, two cells apart along x or z; jumped both ways, or from `from` only
        let j = Jump { from: [2, 3], to: [4, 3], one_way: false };
        assert!(Jump::spans([2, 3], [4, 3]) && Jump::spans([1, 5], [1, 3]));
        assert!(!Jump::spans([2, 3], [3, 3]) && !Jump::spans([2, 3], [5, 3]) && !Jump::spans([2, 3], [4, 5]));
        assert_eq!((j.between(), j.way_from([2, 3]), j.way_from([4, 3])), ([3, 3], (1, 0), (-1, 0)));
        assert_eq!((j.from_cell([2, 3]), j.from_cell([4, 3]), j.from_cell([3, 3])), (Some([4, 3]), Some([2, 3]), None));
        let one = Jump { one_way: true, ..j.clone() };
        assert_eq!((one.from_cell([2, 3]), one.from_cell([4, 3])), (Some([4, 3]), None));
        assert!(j.joins([4, 3], [2, 3]) && j.has([4, 3]) && !j.has([3, 3]));
        // both ways: nothing said of its way in its record
        assert!(!to_text(&j).contains("one_way") && to_text(&one).contains("one_way"));
        assert!(!to_text(&Map::default()).contains("jumps"));
    }

    #[test]
    fn jumps_are_checked_where_they_go() {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        c.terrains.put(Terrain { id: "pond".into(), walk: "water".into(), pattern: "water".into(), ..Default::default() }, Space::Content);
        // the ramps' hill: a plateau on 2 up north (z 0, 1), a tower on 3 at its east end, the
        // lowland on 1, a pond at its south-west corner, a ramp down the plateau's edge at 1, 1
        // and a hut at 4, 2
        let mut legend = BTreeMap::new();
        legend.insert("g".to_string(), "grass".to_string());
        legend.insert("w".to_string(), "pond".to_string());
        let mut terrain = vec!["gggggg".to_string(); 6];
        terrain[5] = "wwgggg".into();
        let levels = ["222233", "222233", "111111", "111111", "111111", "111111"].map(String::from).to_vec();
        let ramps = vec![Ramp { at: [1, 1], size: [2, 1], up: "n".into(), ..Default::default() }];
        let buildings = vec![Building { id: "hut".into(), name: "Hut".into(), at: [4, 2], level: 1, cells: vec!["#".into()], floors: vec![Floor::default()], ..Default::default() }];
        let jump = |from: [i32; 2], to: [i32; 2]| Jump { from, to, one_way: false };
        let jumps = vec![
            // over the lowland: fine
            jump([0, 3], [2, 3]),
            // three cells apart
            jump([0, 2], [3, 2]),
            // from the plateau onto the tower
            jump([3, 0], [5, 0]),
            // from the ramp
            jump([1, 1], [3, 1]),
            // into the pond
            jump([1, 5], [3, 5]),
            // off the map
            jump([5, 4], [7, 4]),
            // the first one again, the other way round
            jump([2, 3], [0, 3]),
            // out of the hut
            jump([4, 2], [4, 4]),
        ];
        let m = Map { id: "hill".into(), name: "Hill".into(), width: 6, height: 6, legend, terrain, levels, ramps, buildings, jumps, ..Default::default() };
        c.maps.put(m, Space::Content);
        let problems: Vec<String> = c.validate().into_iter().filter(|p| p.contains("jump")).collect();
        let has = |what: &str| problems.iter().any(|p| p.contains(what));
        assert!(!problems.iter().any(|p| p.starts_with("maps/hill: the jump from 0, 3 to 2, 3")), "{problems:?}");
        assert!(has("the jump from 0, 2 to 3, 2: its ends are in a line with one cell between them"), "{problems:?}");
        assert!(has("the jump from 3, 0 to 5, 0: its ends are on levels 2 and 3 (one level)"), "{problems:?}");
        assert!(has("the jump from 1, 1 to 3, 1: 1, 1 is on the ramp at 1, 1"), "{problems:?}");
        assert!(has("the jump from 1, 5 to 3, 5: 1, 5 is water"), "{problems:?}");
        assert!(has("the jump from 5, 4 to 7, 4: 7, 4 is off the map"), "{problems:?}");
        assert!(has("the jump from 2, 3 to 0, 3 is there twice"), "{problems:?}");
        assert!(has("the jump from 4, 2 to 4, 4: 4, 2 is under building \"hut\""), "{problems:?}");
        assert_eq!(problems.len(), 7, "{problems:?}");
    }

    #[test]
    fn what_lies_along_ramps_is_on_one_one_to_a_ramp() {
        let mut c = Content::default();
        c.terrains.put(Terrain { id: "grass".into(), walk: "walk".into(), ..Default::default() }, Space::Content);
        let stairs = Prop { id: "steps".into(), category: "ramp".into(), footprint: [1, 1], height: 2.0, ramp: Some(RampFit::default()), ..Default::default() };
        c.props.put(stairs.clone(), Space::Content);
        // one made two cells deep, along a ramp no way there is, rising nothing, keeping more of
        // its ends than it has; one of the category saying nothing of how
        let wrong = RampFit { along: "sideways".into(), rise: 0.0, ends: 0.5 };
        c.props.put(Prop { id: "slab".into(), footprint: [1, 2], ramp: Some(wrong), ..stairs.clone() }, Space::Content);
        c.props.put(Prop { id: "chute".into(), ramp: None, ..stairs.clone() }, Space::Content);
        // 8 x 6: a plateau on 2 up north (z 0, 1), the lowland on 1; two ramps down to it
        let mut legend = BTreeMap::new();
        legend.insert("g".to_string(), "grass".to_string());
        let levels = ["22222222", "22222222", "11111111", "11111111", "11111111", "11111111"].map(String::from).to_vec();
        let ramps = vec![Ramp { at: [1, 1], size: [2, 1], up: "n".into(), ..Default::default() }, Ramp { at: [5, 1], size: [2, 1], up: "n".into(), ..Default::default() }];
        let placed = |id: &str, at: [f64; 2], level: Level| Placed { prop: id.into(), at, level, ..Default::default() };
        let props = vec![
            // on the first ramp, its centre; then another one there
            placed("steps", [2.0, 1.5], 2),
            placed("steps", [1.5, 1.5], 2),
            // on the second ramp, but a level down
            placed("steps", [6.0, 1.5], 1),
            // on the lowland
            placed("steps", [3.5, 4.5], 1),
        ];
        let m = Map { id: "hill".into(), name: "Hill".into(), width: 8, height: 6, legend, terrain: vec!["gggggggg".to_string(); 6], levels, ramps, props, ..Default::default() };
        c.maps.put(m, Space::Content);
        let problems = c.validate();
        let has = |what: &str| problems.iter().any(|p| p.contains(what));
        assert!(has("props/slab: it lies along a ramp \"sideways\": stretch or repeat"), "{problems:?}");
        assert!(has("props/slab: along a ramp, it rises 0") && has("props/slab: along a ramp, it keeps 0.5 of each end"), "{problems:?}");
        assert!(has("props/slab: it's 2 cells deep: a prop along a ramp is made one cell deep"), "{problems:?}");
        assert!(has("props/chute: what lies along ramps says how"), "{problems:?}");
        assert!(has("maps/hill: \"steps\" and \"steps\" both lie along the ramp at 1, 1: one to a ramp"), "{problems:?}");
        assert!(has("maps/hill: \"steps\" lies along the ramp at 5, 1 on level 1, but the ramp is on 2"), "{problems:?}");
        assert!(has("maps/hill: \"steps\" at 3.5, 4.5 lies along ramps, but there's no ramp there"), "{problems:?}");
        assert!(!problems.iter().any(|p| p.starts_with("props/steps")), "{problems:?}");
        assert_eq!(problems.iter().filter(|p| p.contains("ramp")).count(), 8, "{problems:?}");
        // in the record: how, how high, the ends only when some are kept; none, nothing
        let text = to_text(&stairs);
        assert!(text.contains("\"ramp\": {\n    \"along\": \"stretch\",\n    \"rise\": 1.0\n  }"), "{text}");
        assert!(!to_text(&Prop::default()).contains("ramp"));
        // a prop along ramps fits the ramp: it isn't scaled
        assert!(!stairs.scalable() && stairs.folders() == ["Ramps"]);
    }

    /// The open water of a map, by depth: nothing said of a good one; a reversed, out of range
    /// or Abyss elevation, underwater at 0 or above, the open water for the surface, a time of
    /// day that isn't one, a creature that isn't there, each said; an encounter's condition too.
    #[test]
    fn underwater_pools_and_encounter_conditions_are_checked() {
        let example = r#"{ "id": "west_shores",
          "zones": { },
          "underwater": [
            { "condition": { "underwater": true, "elevation": [-3, -1] },
              "pools": { "day": [["finny", 6], ["bubblet", 8]], "night": [["finny", 6]] } },
            { "condition": { "underwater": true, "elevation": [-20, -4] },
              "pools": { "day": [["abyssal", 20]] } } ] }"#;
        let mut c = Content::default();
        for id in ["finny", "bubblet", "abyssal"] {
            c.creatures.put(Creature { id: id.into(), name: id.into(), ..Default::default() }, Space::Content);
        }
        c.regions.put(Region { id: "west".into(), name: "West".into(), ..Default::default() }, Space::Content);
        c.maps.put(Map { id: "west_shores".into(), name: "West shores".into(), width: 1, height: 1, ..Default::default() }, Space::Content);
        let said = |c: &Content, what: &str| c.validate().into_iter().filter(|p| p.starts_with(what)).collect::<Vec<_>>();
        let example: Spawns = serde_json::from_str(example).unwrap();
        assert_eq!(example.underwater_at("day", -2).len(), 2);
        c.spawns.put(example.clone(), Space::Content);
        assert!(said(&c, "spawns/").is_empty(), "{:?}", said(&c, "spawns/"));
        let mut bad = example.clone();
        bad.underwater[0].condition.elevation = Some([-1, -3]);
        bad.underwater[1].condition.elevation = Some([-21, -4]);
        bad.underwater.push(UnderwaterPool { condition: Condition { underwater: Some(true), elevation: Some([0, 2]) }, pools: [("dusk".to_string(), vec![("ghost".to_string(), 5)])].into() });
        bad.underwater.push(UnderwaterPool { condition: Condition { underwater: Some(false), elevation: Some([ABYSS, 0]) }, ..Default::default() });
        c.spawns.put(bad, Space::Content);
        assert_eq!(
            said(&c, "spawns/"),
            [
                "spawns/west_shores: underwater pool 1: condition: elevation -1 to -3: the least first",
                "spawns/west_shores: underwater pool 2: condition: elevation -21 to -4: levels are -20 to 60",
                "spawns/west_shores: underwater pool 3: \"dusk\" isn't morning, day or night",
                "spawns/west_shores: underwater pool 3: creature \"ghost\", no such creature",
                "spawns/west_shores: underwater pool 3: condition: elevation 0 to 2: underwater is below level 0, never reached",
                "spawns/west_shores: underwater pool 4: condition: elevation: nobody stands on the Abyss",
                "spawns/west_shores: underwater pool 4: condition: underwater false, but the open water only fills while diving",
            ]
        );
        // the open water of a game's record names the game's own creatures only
        c.spawns.put(example, Space::Content);
        let mut only_temp = c.clone();
        only_temp.creatures = Default::default();
        for id in ["finny", "bubblet"] {
            only_temp.creatures.put(Creature { id: id.into(), name: id.into(), ..Default::default() }, Space::Content);
        }
        only_temp.creatures.put(Creature { id: "abyssal".into(), name: "abyssal".into(), ..Default::default() }, Space::Temporary);
        assert_eq!(said(&only_temp, "spawns/"), ["spawns/west_shores: underwater pool 2: in content/ but names the placeholder \"abyssal\": save it in temporary/"]);
        // an encounter: no condition, nothing said; a bad one said
        let shore = Encounter { id: "shore".into(), name: "Shore".into(), region: "west".into(), kind: "wild".into(), ..Default::default() };
        c.encounters.put(shore.clone(), Space::Content);
        assert!(said(&c, "encounters/").is_empty(), "{:?}", said(&c, "encounters/"));
        c.encounters.put(Encounter { condition: Condition { underwater: Some(true), elevation: Some([1, 3]) }, ..shore }, Space::Content);
        assert_eq!(said(&c, "encounters/"), ["encounters/shore: condition: elevation 1 to 3: underwater is below level 0, never reached"]);
    }

    /// A creature's drops: nothing said of a good table; an item that isn't there, a gatherable
    /// one, one that's neither, a rate of 0 or past 100, a count from 0 or the wrong way round,
    /// the same item twice, a game creature dropping a placeholder, each said. An item comes
    /// from one place at most: a source that isn't "drop", "gather" or none is said (both, however
    /// it's written), a drop in a pocket the Bag hasn't too, and a world with no prospecting.
    #[test]
    fn drops_and_where_items_come_from_are_checked() {
        let mut c = Content::default();
        let item = |id: &str, source: &str| Item { id: id.into(), name: id.into(), pocket: "items".into(), source: source.into(), ..Default::default() };
        for (id, source) in [("fur_tuft", "drop"), ("sap_drop", "drop"), ("potion", "gather"), ("map", "")] {
            c.items.put(item(id, source), Space::Content);
        }
        c.items.put(item("relic", "drop"), Space::Temporary);
        let drop = |item: &str, rate: f64| ItemDrop { item: item.into(), rate, ..Default::default() };
        let said = |c: &Content, what: &str| c.validate().into_iter().filter(|p| p.starts_with(what)).collect::<Vec<_>>();
        // a common drop, and a rare one of 1 to 3 that only a team prospecting 150 finds
        let good = Creature { id: "tumbelin".into(), name: "Tumbelin".into(), drops: vec![drop("fur_tuft", 40.0), ItemDrop { count: [1, 3], min_prospecting: 150, ..drop("sap_drop", 12.5) }], ..Default::default() };
        c.creatures.put(good.clone(), Space::Content);
        assert!(said(&c, "creatures/tumbelin: drops").is_empty() && said(&c, "items/").is_empty(), "{:?}", c.validate());
        let bad = vec![drop("pebble", 10.0), drop("potion", 5.0), drop("map", 5.0), drop("fur_tuft", 0.0), drop("sap_drop", 120.0), ItemDrop { count: [0, 2], ..drop("relic", 5.0) }, ItemDrop { count: [3, 1], ..drop("fur_tuft", 5.0) }];
        c.creatures.put(Creature { drops: bad, ..good }, Space::Content);
        assert_eq!(
            said(&c, "creatures/tumbelin: drops"),
            [
                "creatures/tumbelin: drops \"pebble\", no such item",
                "creatures/tumbelin: drops \"potion\", a gatherable item (source \"gather\"): an item is dropped or gathered, never both",
                "creatures/tumbelin: drops \"map\", which isn't droppable (its source isn't \"drop\")",
                "creatures/tumbelin: drops \"fur_tuft\": rate 0 (a percent: more than 0, at most 100)",
                "creatures/tumbelin: drops \"sap_drop\": rate 120 (a percent: more than 0, at most 100)",
                "creatures/tumbelin: drops \"relic\": in content/ but names a placeholder item: save the item in content/ too",
                "creatures/tumbelin: drops \"relic\": count 0 to 2 (at least 1, the least first)",
                "creatures/tumbelin: drops \"fur_tuft\": count 3 to 1 (at least 1, the least first)",
                "creatures/tumbelin: drops \"fur_tuft\" twice",
            ]
        );
        // a placeholder creature may drop a placeholder item
        c.creatures.put(Creature { id: "wisp".into(), name: "Wisp".into(), drops: vec![drop("relic", 5.0)], ..Default::default() }, Space::Temporary);
        assert!(said(&c, "creatures/wisp: drops").is_empty(), "{:?}", said(&c, "creatures/wisp: drops"));
        // an item is dropped, gathered or neither: never both, however it's written
        for both in ["both", "drop,gather", "drop gather", "Drop"] {
            let mut c = c.clone();
            c.items.put(item("odd", both), Space::Content);
            assert_eq!(said(&c, "items/"), [format!("items/odd: source \"{both}\" (drop, gather or none: an item is one or the other, never both)")]);
        }
        let listed = Content::default().add(Space::Content, "items/odd.json", serde_json::json!({ "id": "odd", "name": "Odd", "source": ["drop", "gather"] }));
        assert!(listed.as_ref().is_err_and(|e| e.starts_with("items/odd.json: invalid type")), "{listed:?}");
        // a drop goes in a pocket the Bag has; a gathered item or one from neither isn't asked
        let mut pocketless = c.clone();
        pocketless.items.put(Item { pocket: "materials".into(), ..item("fur_tuft", "drop") }, Space::Content);
        pocketless.items.put(Item { pocket: "berries".into(), ..item("potion", "gather") }, Space::Content);
        assert_eq!(said(&pocketless, "items/"), ["items/fur_tuft: a drop in pocket \"materials\", which the Bag hasn't (settings: bag)"]);
        // the world's prospecting: 0 said
        c.settings.put(Settings { base_prospecting: 0, ..Default::default() }, Space::Content);
        assert_eq!(said(&c, "settings/"), ["settings/world: base_prospecting 0: at least 1 (100: every drop's rate as written)"]);
    }

    /// A container on a map holds a gathered item or one from neither, the same one in many
    /// containers too; a droppable one is said, as are an item that isn't there, a container
    /// holding nothing and a prop holding an item that isn't a container.
    #[test]
    fn containers_hold_gatherable_items_never_droppable_ones() {
        let mut c = Content::default();
        let item = |id: &str, source: &str| Item { id: id.into(), name: id.into(), pocket: "items".into(), source: source.into(), ..Default::default() };
        for (id, source) in [("fur_tuft", "drop"), ("potion", "gather"), ("map", "")] {
            c.items.put(item(id, source), Space::Content);
        }
        c.props.put(Prop { id: "chest".into(), name: "Chest".into(), category: "container".into(), footprint: [1, 1], ..Default::default() }, Space::Content);
        c.props.put(Prop { id: "rock".into(), name: "Rock".into(), category: "decoration".into(), footprint: [1, 1], ..Default::default() }, Space::Content);
        let placed = |prop: &str, x: f64, item: Option<&str>| Placed { prop: prop.into(), at: [x, 0.5], item: item.map(String::from), ..Default::default() };
        let said = |c: &Content| c.validate().into_iter().filter(|p| p.starts_with("maps/meadow") && p.contains("hold")).collect::<Vec<_>>();
        let map = |props: Vec<Placed>| Map { id: "meadow".into(), name: "Meadow".into(), width: 8, height: 1, props, ..Default::default() };
        c.maps.put(map(vec![placed("chest", 0.5, Some("potion")), placed("chest", 1.5, Some("potion")), placed("chest", 2.5, Some("map"))]), Space::Content);
        assert!(said(&c).is_empty(), "{:?}", said(&c));
        c.maps.put(map(vec![placed("chest", 0.5, Some("fur_tuft")), placed("chest", 1.5, Some("pebble")), placed("chest", 2.5, None), placed("rock", 3.5, Some("potion"))]), Space::Content);
        assert_eq!(
            said(&c),
            [
                "maps/meadow: \"chest\" at [0.5, 0.5] holds \"fur_tuft\", which is droppable: containers hold gatherable items",
                "maps/meadow: \"chest\" at [1.5, 0.5] holds \"pebble\", no such item",
                "maps/meadow: the container \"chest\" at [2.5, 0.5] holds nothing: pick its item (Select it: Holds)",
                "maps/meadow: \"rock\" at [3.5, 0.5] holds an item but isn't a container",
            ]
        );
    }

    /// In the files: a creature with no drops, an item from neither place and the world's own
    /// prospecting of 100 add no word; a drop's count and its prospecting lock only when they're
    /// set; written by hand, a whole rate and no count read as that rate and one; all read back
    /// as they were written.
    #[test]
    fn drops_and_sources_are_written_only_when_there() {
        let plain = Creature { id: "cobbin".into(), name: "Cobbin".into(), ..Default::default() };
        assert!(!to_text(&plain).contains("drops"));
        let rare = ItemDrop { item: "stone_shard".into(), rate: 12.5, count: [1, 3], min_prospecting: 150 };
        let dropping = Creature { drops: vec![ItemDrop { item: "pebble_chip".into(), rate: 40.0, ..Default::default() }, rare], ..plain };
        let text = to_text(&dropping);
        let table = "  \"drops\": [\n    { \"item\": \"pebble_chip\", \"rate\": 40.0 },\n    { \"item\": \"stone_shard\", \"rate\": 12.5, \"count\": [1, 3], \"min_prospecting\": 150 }\n  ],\n  \"body\"";
        assert!(text.contains(table), "{text}");
        assert_eq!(serde_json::from_str::<Creature>(&text).unwrap(), dropping);
        let by_hand: ItemDrop = serde_json::from_str(r#"{ "item": "pebble_chip", "rate": 40 }"#).unwrap();
        assert_eq!((by_hand.rate, by_hand.count, by_hand.min_prospecting), (40.0, [1, 1], 0));
        let potion = Item { id: "potion".into(), name: "Potion".into(), pocket: "consumables".into(), ..Default::default() };
        assert!(!to_text(&potion).contains("source"));
        let gathered = Item { source: "gather".into(), ..potion };
        assert!(to_text(&gathered).contains("  \"pocket\": \"consumables\",\n  \"source\": \"gather\",\n"), "{}", to_text(&gathered));
        assert_eq!(serde_json::from_str::<Item>(&to_text(&gathered)).unwrap(), gathered);
        assert!(!to_text(&Settings::default()).contains("prospecting"));
        assert_eq!(serde_json::from_str::<Settings>(r#"{ "id": "world" }"#).unwrap().base_prospecting, 100, "a world from before");
        let keen = Settings { base_prospecting: 200, ..Default::default() };
        assert!(to_text(&keen).contains("\"base_prospecting\": 200"));
        assert_eq!(serde_json::from_str::<Settings>(&to_text(&keen)).unwrap(), keen);
    }

    /// The game's own items and drops: nothing said of them; Potion is found in the world (so
    /// it never drops), and each droppable item has a name, a description and a cost.
    #[test]
    fn the_games_items_and_drops_hold() {
        let c = disk::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let problems: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("items/") || p.contains(": drops \"") || p.contains("prospecting")).collect();
        assert!(problems.is_empty(), "{problems:?}");
        let own: Vec<&Item> = c.items.entries().iter().filter(|e| e.space == Space::Content).map(|e| &e.value).collect();
        assert!(own.iter().any(|i| i.id == "potion" && i.gatherable()), "Potion is gathered");
        let drops: Vec<&&Item> = own.iter().filter(|i| i.droppable()).collect();
        assert!(!drops.is_empty(), "the game has droppable items");
        for i in drops {
            assert!(!i.name.is_empty() && !i.description.is_empty() && i.price > 0, "{}: a name, a description and a cost", i.id);
        }
        // every creature of the game drops something, its file as the editor would write it
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/data/creatures");
        for e in c.creatures.entries().iter().filter(|e| e.space == Space::Content) {
            assert!(!e.value.drops.is_empty(), "{}: a drop table", e.value.id);
            let was = std::fs::read_to_string(root.join(format!("{}.json", e.value.id))).unwrap().replace("\r\n", "\n");
            assert_eq!(to_text(&e.value), was, "{}: read and written as it is", e.value.id);
        }
    }

    /// The game's items found in the world: the two IDPs are gathered, the Prime IDP from
    /// neither place; Route 1 has item balls holding gathered items, nothing said of them.
    #[test]
    fn the_games_gathered_items_lie_on_route_1() {
        let c = disk::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let source = |id: &str| c.items.get(id).map(|i| i.source.clone());
        assert_eq!((source("idp"), source("idp_reinforced"), source("idp_prime")), (Some("gather".into()), Some("gather".into()), Some(String::new())));
        let route = c.maps.get("route_1").expect("Route 1");
        let held: Vec<&str> = route.props.iter().filter(|p| p.prop == "item_ball").filter_map(|p| p.item.as_deref()).collect();
        assert!(held.len() >= 2, "{held:?}");
        assert!(held.iter().all(|i| c.items.get(i).is_some_and(|i| i.gatherable())), "{held:?}");
        let said: Vec<String> = c.validate().into_iter().filter(|p| p.starts_with("maps/route_1") && (p.contains("item_ball") || p.contains("hold"))).collect();
        assert!(said.is_empty(), "{said:?}");
    }
}
