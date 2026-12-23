//! Modules: the pieces the map's solver (WFC) lays, one file each under `data/modules/`. A
//! module is a mesh made for one corner of the cell grid (a dual node: 2 x 2 cells across, two
//! slabs high on the volume layer), with the blocks it fills (`occupancy`) and the tags on its
//! faces; the shapes of its faces are derived from the occupancy, never typed. See
//! `docs/research/wfc-modules-format.md` for the contract.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, Serializer};

use crate::socket::{class_key, occupancy_code, tag_problems, tags_mate, Dir, Shape, Tag, Tuple};

/// A module's weight: 1 to this (the solver's `MAX_WEIGHT`; a world test ties the two).
pub const MODULE_MAX_WEIGHT: u32 = 65_535;

/// How far a volume module's mesh may stand out of its blocks, in cells: a pent roof over a
/// terrace (`Module::overhang`; the mesh test in the world's `laid.rs` holds pieces to it).
pub const MODULE_MAX_OVERHANG: f64 = 0.4;

/// The layer a module is laid on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModuleLayer {
    /// blocks of ground and walls, from the map's `blocks`
    Volume,
    /// along a drawn curve (paths, rivers)
    Stroke,
    /// small pieces on what the others laid (railings, trims)
    Detail,
}

/// The faces a key of `tags` or `sockets` can name, in the order they're written.
pub const FACES: [&str; 6] = ["north", "east", "south", "west", "up", "down"];

/// The faces of the detail layer: an edge piece's two ends (its -x end, its +x end as
/// authored) and a vertex piece's one socket, what it takes from the edge pieces meeting it.
/// A face or cell piece has none (`detail_faces`).
pub const DETAIL_FACES: [&str; 3] = ["start", "end", "join"];

/// Where a detail piece stands (`Module::slot`): the slot kinds of the detail layer.
pub const DETAIL_SLOTS: [&str; 4] = ["edge", "vertex", "face", "cell"];

/// The scopes a detail piece's `count` may hold over.
pub const COUNT_SCOPES: [&str; 3] = ["group", "run", "building"];

/// The scopes a volume module's `count` may hold over: `map`, every node of the map's blocks;
/// `building`, each piece of them joined through the nodes' faces (blocks a cell or more
/// apart are two buildings).
pub const VOLUME_COUNT_SCOPES: [&str; 2] = ["map", "building"];

/// The detail faces a piece standing in a slot of this kind has.
pub fn detail_faces(slot: &str) -> &'static [&'static str] {
    match slot {
        "edge" => &DETAIL_FACES[..2],
        "vertex" => &DETAIL_FACES[2..],
        _ => &[],
    }
}

impl ModuleLayer {
    pub fn name(self) -> &'static str {
        match self {
            ModuleLayer::Volume => "volume",
            ModuleLayer::Stroke => "stroke",
            ModuleLayer::Detail => "detail",
        }
    }

    /// The faces of a module of this layer: a stroke module's are the four sides of its cell,
    /// open where it has a socket (the chain goes on that way); the detail layer's are
    /// `DETAIL_FACES`, of which one piece has those of its slot kind (`detail_faces`).
    pub fn faces(self) -> &'static [&'static str] {
        match self {
            ModuleLayer::Volume => &FACES[..6],
            ModuleLayer::Stroke => &FACES[..4],
            ModuleLayer::Detail => &DETAIL_FACES,
        }
    }
}

/// The eight blocks a volume module fills: each slab's four in the order north-west,
/// north-east, south-west, south-east, as `0` (empty) and `1` (filled).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occupancy {
    pub low: String,
    pub high: String,
}

impl Occupancy {
    /// The eight blocks, low slab first (each `nw, ne, sw, se`); none unless both strings are
    /// four of `0` and `1`.
    pub fn bits(&self) -> Option<[bool; 8]> {
        let mut out = [false; 8];
        for (s, slab) in [&self.low, &self.high].into_iter().enumerate() {
            if slab.len() != 4 {
                return None;
            }
            for (i, c) in slab.chars().enumerate() {
                out[s * 4 + i] = match c {
                    '0' => false,
                    '1' => true,
                    _ => return None,
                };
            }
        }
        Some(out)
    }

    /// Nothing filled, or everything: the two classes drawn with no mesh.
    pub fn is_air_or_solid(&self) -> bool {
        self.bits()
            .is_some_and(|b| b.iter().all(|&x| x) || b.iter().all(|&x| !x))
    }
}

/// Tags (or sockets) by face name, written in the order of `FACES` then `DETAIL_FACES` (names
/// that aren't faces last, by name), however they were typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Faces(pub BTreeMap<String, String>);

impl Faces {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, face: &str) -> Option<&str> {
        self.0.get(face).map(String::as_str)
    }

    /// The faces in their written order.
    pub fn ordered(&self) -> Vec<(&str, &str)> {
        let mut out: Vec<(&str, &str)> = self
            .0
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let rank = |k: &str| {
            FACES
                .iter()
                .chain(&DETAIL_FACES)
                .position(|f| *f == k)
                .unwrap_or(FACES.len() + DETAIL_FACES.len())
        };
        out.sort_by_key(|(k, _)| (rank(k), *k));
        out
    }
}

impl Serialize for Faces {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.ordered())
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn sorted<S: Serializer>(ids: &[String], s: S) -> Result<S::Ok, S::Error> {
    let mut ids: Vec<&String> = ids.iter().collect();
    ids.sort();
    s.collect_seq(ids)
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

fn no_overhang(v: &f64) -> bool {
    *v == 0.0
}

/// Face names in the order of `FACES` (names that aren't faces last, by name).
fn in_face_order<S: Serializer>(names: &[String], s: S) -> Result<S::Ok, S::Error> {
    let mut names: Vec<&String> = names.iter().collect();
    names.sort_by_key(|n| (FACES.iter().position(|f| f == n).unwrap_or(FACES.len()), n.as_str()));
    s.collect_seq(names)
}

/// How many slots of a scope a detail piece may take (`Module::count`): `min` to `max` (each
/// optional), the scope one of `COUNT_SCOPES` (`group`: the slots solved together, one style
/// of one source; `run`: each run of edges between two junctions; `building`: every group of
/// one building). A volume module's counts the nodes laid with it, over one of
/// `VOLUME_COUNT_SCOPES`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetailCount {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
    pub scope: String,
}

/// A detail socket's words, sorted and each once: `rail|post` is `["post", "rail"]`. `None`
/// unless every word is a plain tag name (no sign, no `@k`).
pub fn socket_set(text: &str) -> Option<Vec<String>> {
    let mut out = vec![];
    for word in text.split('|') {
        let tag = Tag::parse(word)?;
        if tag.sign.is_some() || tag.rot.is_some() {
            return None;
        }
        out.push(tag.name);
    }
    out.sort();
    out.dedup();
    Some(out)
}

/// What a detail socket set is, for the messages that refuse one.
pub const SOCKET_SET_GRAMMAR: &str = "names of a-z, 0-9 and _ starting with a letter, joined by |";

/// `data/modules/<id>.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Module {
    pub id: String,
    pub layer: ModuleLayer,
    /// where a detail piece stands: one of `DETAIL_SLOTS` (detail layer only, and required
    /// there)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub slot: String,
    /// its model, under the space's assets/ (a .glb); empty only for nothing filled or
    /// everything filled, which draw nothing
    pub mesh: String,
    /// how often the solver picks it: 1 to `MODULE_MAX_WEIGHT`, shared by its variants (a
    /// detail piece's are not shared: each weighs it whole)
    pub weight: u32,
    /// it may be laid mirrored too (east and west swapped)
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirror: bool,
    /// a plain mesh for its occupancy, with no tags: what a kit falls back on
    #[serde(default, skip_serializing_if = "is_false")]
    pub plain: bool,
    /// one walks up and down it, a level, from the top of its low slab to the top of its two
    /// high blocks (volume layer; it fills its low slab and two side-by-side high blocks)
    #[serde(default, skip_serializing_if = "is_false")]
    pub stairs: bool,
    /// how far its mesh stands out of its blocks into its node's empty ones, in cells (volume
    /// layer, never a plain module; 0 for not at all, at most `MODULE_MAX_OVERHANG`): a pent
    /// roof over a terrace. Where a run of it meets another kind of piece its end shows open
    #[serde(default, skip_serializing_if = "no_overhang")]
    pub overhang: f64,
    /// the blocks it fills (volume layer only)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occupancy: Option<Occupancy>,
    /// tags on its faces (volume layer; a face without one mates any)
    #[serde(default, skip_serializing_if = "Faces::is_empty")]
    pub tags: Faces,
    /// sockets on its faces (the other layers; a stroke module only on its open sides, a
    /// detail piece on every face of its slot kind, `detail_faces`, each a word or a set of
    /// words `a|b` that mates any socket sharing one)
    #[serde(default, skip_serializing_if = "Faces::is_empty")]
    pub sockets: Faces,
    /// the stroke style it's laid for (`Settings::strokes`; stroke layer), or the style of the
    /// slots a detail piece stands in (a railing's; detail layer, empty for unstyled slots)
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub style: String,
    /// a post stands in it (stroke layer): a style's `max_run` counts the cells between posts
    #[serde(default, skip_serializing_if = "is_false")]
    pub post: bool,
    /// modules it's never laid beside (by id, in any turn), written in order
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "sorted"
    )]
    pub not_next_to: Vec<String>,
    /// the tags a slot must have for a detail piece to stand in it (detail layer), written in
    /// order: the piece is laid only where they are all among the slot's; a need may be a set
    /// (`end|line|corner`), met by any one of its tags
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "sorted"
    )]
    pub needs: Vec<String>,
    /// the most edge slots in a row, along a run, a detail piece may take (detail layer; 0
    /// for no limit)
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_run: u32,
    /// how many slots of a scope a detail piece may take (detail layer), or how many nodes of a
    /// scope a volume module may be laid on (volume layer: the kit's `Count` constraint)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<DetailCount>,
    /// the faces a person walks through, as authored (volume layer; turned and mirrored with
    /// the module): its variants are the walkable ones of the kit's `Connected` constraint,
    /// which keeps each building's walkable nodes in one piece. Written in face order.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        serialize_with = "in_face_order"
    )]
    pub walk: Vec<String>,
}

impl Default for Module {
    fn default() -> Module {
        Module {
            id: String::new(),
            layer: ModuleLayer::Volume,
            mesh: String::new(),
            weight: 1,
            mirror: false,
            plain: false,
            stairs: false,
            overhang: 0.0,
            occupancy: None,
            tags: Faces::default(),
            sockets: Faces::default(),
            style: String::new(),
            post: false,
            not_next_to: vec![],
            slot: String::new(),
            needs: vec![],
            max_run: 0,
            count: None,
            walk: vec![],
        }
    }
}

impl Module {
    /// What's wrong with the record on its own, as the content check says it (without the
    /// `modules/<id>: ` in front). `known` says whether a module id exists.
    pub fn problems(&self, known: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut out = vec![];
        let layer = self.layer.name();
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        {
            out.push("its id must be lowercase letters, digits and _".to_string());
        }
        if !(1..=MODULE_MAX_WEIGHT).contains(&self.weight) {
            out.push(format!(
                "weight {}: 1 to {MODULE_MAX_WEIGHT} (MAX_WEIGHT)",
                self.weight
            ));
        }
        match (self.layer, &self.occupancy) {
            (ModuleLayer::Volume, None) => {
                out.push("no occupancy: a volume module says which blocks it fills".to_string())
            }
            (ModuleLayer::Volume, Some(o)) => {
                for (slab, s) in [("low", &o.low), ("high", &o.high)] {
                    if s.len() != 4 || !s.chars().all(|c| c == '0' || c == '1') {
                        out.push(format!("occupancy {slab} \"{s}\": four of 0 and 1 (north-west, north-east, south-west, south-east)"));
                    }
                }
            }
            (_, Some(_)) => out.push(format!(
                "occupancy on the {layer} layer: only volume modules fill blocks"
            )),
            (_, None) => {}
        }
        if self.stairs {
            let step = self.occupancy.as_ref().is_some_and(|o| {
                o.low == "1111" && ["1100", "0011", "1010", "0101"].contains(&o.high.as_str())
            });
            if !step {
                out.push("stairs, but not a step: stairs fill their low slab and two side-by-side blocks of the high one (low 1111, high 0011 turned)".to_string());
            }
        }
        if self.overhang != 0.0 {
            if self.layer != ModuleLayer::Volume {
                out.push(format!("overhang on the {layer} layer: only volume modules stand out of their blocks"));
            } else if self.overhang.is_nan() || self.overhang < 0.0 || self.overhang > MODULE_MAX_OVERHANG {
                out.push(format!("overhang {}: 0 to {MODULE_MAX_OVERHANG} of a cell out of its blocks (MAX_OVERHANG)", self.overhang));
            } else if self.plain {
                out.push("overhang on a plain module: the solver's fall-back stays inside its blocks".to_string());
            }
        }
        let detail = self.layer == ModuleLayer::Detail;
        let slot_known = DETAIL_SLOTS.contains(&self.slot.as_str());
        match (detail, self.slot.as_str()) {
            (true, "") => out.push(
                "no slot: a detail piece says where it stands (edge, vertex, face or cell)"
                    .to_string(),
            ),
            (true, s) if !slot_known => out.push(format!(
                "slot \"{s}\": no such slot ({})",
                DETAIL_SLOTS.join(", ")
            )),
            (false, s) if !s.is_empty() => out.push(format!(
                "slot on the {layer} layer: only detail modules have one"
            )),
            _ => {}
        }
        let faces = if detail {
            detail_faces(&self.slot)
        } else {
            self.layer.faces()
        };
        let list = faces.join(", ");
        let (named, other) = if self.layer == ModuleLayer::Volume {
            (("tags", &self.tags), ("sockets", &self.sockets))
        } else {
            (("sockets", &self.sockets), ("tags", &self.tags))
        };
        if !other.1.is_empty() {
            out.push(format!(
                "{} on the {layer} layer: it has {}",
                other.0, named.0
            ));
        }
        for (face, tag) in named.1.ordered() {
            if detail && !slot_known {
                // the slot's own message says it
                break;
            } else if detail && faces.is_empty() {
                out.push(format!(
                    "sockets \"{face}\": a {} piece has none",
                    self.slot
                ));
            } else if !faces.contains(&face) {
                out.push(format!("{} \"{face}\": no such face ({list})", named.0));
            } else if tag.is_empty() {
                out.push(format!(
                    "{} {face}: empty (leave the face out for no tag)",
                    named.0
                ));
            } else if detail && socket_set(tag).is_none() {
                out.push(format!(
                    "sockets {face}: \"{tag}\" is not a socket ({SOCKET_SET_GRAMMAR})"
                ));
            }
        }
        match (self.layer, self.style.is_empty()) {
            (ModuleLayer::Stroke, true) => out.push("no style: a stroke module says the stroke style it's laid for".to_string()),
            (ModuleLayer::Volume, false) => out.push(format!("style \"{}\" on the {layer} layer: only stroke and detail modules have one", self.style)),
            _ => {}
        }
        if self.post && self.layer != ModuleLayer::Stroke {
            out.push(format!("post on the {layer} layer: only stroke modules have posts"));
        }
        if detail {
            for face in faces.iter().filter(|f| self.sockets.get(f).is_none()) {
                out.push(format!(
                    "sockets: none on {face} (every face of a detail {} piece has one)",
                    self.slot
                ));
            }
        }
        out.extend(self.detail_problems());
        out.extend(self.volume_problems());
        if self.plain
            && !(self.tags.is_empty()
                && self.sockets.is_empty()
                && self.walk.is_empty()
                && self.not_next_to.is_empty())
        {
            out.push("plain, so it has no tags, sockets, walk or not_next_to".to_string());
        }
        if self.mesh.is_empty()
            && !self
                .occupancy
                .as_ref()
                .is_some_and(|o| self.layer == ModuleLayer::Volume && o.is_air_or_solid())
        {
            out.push("no mesh: only a module filling nothing or everything draws none".to_string());
        }
        // the tags' and sockets' own words (a known face, read by the tag grammar)
        out.extend(tag_problems(named.0, named.1));
        let mut seen: Vec<&str> = vec![];
        for n in &self.not_next_to {
            if n == &self.id {
                out.push("not_next_to names itself".to_string());
            } else if !known(n) {
                // the maps laying it: `disk::check_stale_modules`
                out.push(format!("not_next_to \"{n}\", no such module (renamed: write its new id here; deleted: take it out)"));
            }
            if seen.contains(&n.as_str()) {
                out.push(format!("not_next_to names \"{n}\" twice"));
            }
            seen.push(n);
        }
        out
    }

    /// What's wrong with the detail layer's own fields: `needs`, `max_run` and `count`, which
    /// only a detail piece has.
    fn detail_problems(&self) -> Vec<String> {
        let mut out = vec![];
        let layer = self.layer.name();
        if self.layer != ModuleLayer::Detail {
            for (field, set) in [
                ("needs", !self.needs.is_empty()),
                ("max_run", self.max_run > 0),
            ] {
                if set {
                    out.push(format!(
                        "{field} on the {layer} layer: only detail modules have it"
                    ));
                }
            }
            if self.count.is_some() && self.layer != ModuleLayer::Volume {
                out.push(format!(
                    "count on the {layer} layer: only detail and volume modules have it"
                ));
            }
            return out;
        }
        let mut seen: Vec<&str> = vec![];
        for n in &self.needs {
            if socket_set(n).is_none() {
                out.push(format!(
                    "needs \"{n}\": not a tag, nor tags any one of which will do ({SOCKET_SET_GRAMMAR})"
                ));
            }
            if seen.contains(&n.as_str()) {
                out.push(format!("needs names \"{n}\" twice"));
            }
            seen.push(n);
        }
        if self.max_run > 0 && self.slot != "edge" {
            out.push(format!(
                "max_run on a {} piece: runs are of edge pieces",
                self.slot
            ));
        }
        if let Some(c) = &self.count {
            if !COUNT_SCOPES.contains(&c.scope.as_str()) {
                out.push(format!(
                    "count scope \"{}\": {}",
                    c.scope,
                    COUNT_SCOPES.join(", ")
                ));
            }
            if let (Some(min), Some(max)) = (c.min, c.max) {
                if min > max {
                    out.push(format!("count: min {min} above max {max}"));
                }
            }
            if c.scope == "run" && self.slot != "edge" {
                out.push(format!(
                    "count scope run on a {} piece: runs are of edge pieces",
                    self.slot
                ));
            }
        }
        out
    }

    /// What's wrong with the volume layer's constraint fields: `count` (over a map or each
    /// building) and `walk`, which only a volume module has.
    fn volume_problems(&self) -> Vec<String> {
        let mut out = vec![];
        if self.layer != ModuleLayer::Volume {
            if !self.walk.is_empty() {
                out.push(format!(
                    "walk on the {} layer: only volume modules have it",
                    self.layer.name()
                ));
            }
            return out;
        }
        let empty = self
            .occupancy
            .as_ref()
            .and_then(Occupancy::bits)
            .is_some_and(|b| b.iter().all(|&x| !x));
        if let Some(c) = &self.count {
            if !VOLUME_COUNT_SCOPES.contains(&c.scope.as_str()) {
                out.push(format!(
                    "count scope \"{}\": {}",
                    c.scope,
                    VOLUME_COUNT_SCOPES.join(", ")
                ));
            }
            match (c.min, c.max) {
                (Some(min), Some(max)) if min > max => {
                    out.push(format!("count: min {min} above max {max}"))
                }
                (None, None) => out.push("count: no min and no max: it limits nothing".to_string()),
                _ => {}
            }
            if empty {
                out.push("count on a module filling nothing: no node holds it".to_string());
            }
        }
        let mut seen: Vec<&str> = vec![];
        for w in &self.walk {
            if !FACES.contains(&w.as_str()) {
                out.push(format!(
                    "walk \"{w}\": no such face ({})",
                    FACES.join(", ")
                ));
            }
            if seen.contains(&w.as_str()) {
                out.push(format!("walk names \"{w}\" twice"));
            }
            seen.push(w);
        }
        if empty && !self.walk.is_empty() {
            out.push("walk on a module filling nothing: nobody walks there".to_string());
        }
        out
    }

    /// The faces of `walk` as bits by `Dir` index (`1 << d`), as authored; none for a name
    /// that isn't a face.
    pub fn walk_mask(&self) -> Option<u8> {
        self.walk
            .iter()
            .try_fold(0u8, |m, w| Dir::from_name(w).map(|d| m | 1 << d.index()))
    }
}

/// A walk mask (`Module::walk_mask`) laid mirrored first if `flip`, then turned `turn`
/// quarters clockwise, as the module's tags are (`Tuple::variant`).
pub fn walk_variant(mask: u8, turn: u8, flip: bool) -> u8 {
    let mut out = 0u8;
    for d in Dir::ALL.into_iter().filter(|d| mask >> d.index() & 1 == 1) {
        let mut d = if flip { d.mirrored() } else { d };
        for _ in 0..turn % 4 {
            d = d.turned();
        }
        out |= 1 << d.index();
    }
    out
}

/// The most variants one layer's kit may have (the solver's `MAX_VARIANTS`; a world test ties
/// the two).
pub const MODULE_MAX_VARIANTS: u32 = 4096;
/// What a module's weight is scaled by before its variants share it (the solver's
/// `WEIGHT_SCALE`): 840 divides by 1 to 8, so every share is exact.
pub const MODULE_WEIGHT_SCALE: u32 = 840;

impl ModuleLayer {
    /// The face (by its index in `faces`) a neighbour shows back through face `face`. On the
    /// detail layer an edge piece's start and end meet a vertex piece's join; the join meets
    /// a start or an end (which one is the tie's, its direction: `start` stands for both).
    pub fn opposite(self, face: usize) -> usize {
        match self {
            ModuleLayer::Volume | ModuleLayer::Stroke => [2, 3, 0, 1, 5, 4][face],
            ModuleLayer::Detail => [2, 2, 0][face],
        }
    }
}

/// One way a module is laid: mirrored first if `flip`, then turned `turn` quarters clockwise.
/// A map bakes its key (module id, turn, flip), never the index a kit gives it, so adding a
/// module to a kit moves no baked record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleVariant {
    pub module: String,
    pub layer: ModuleLayer,
    pub turn: u8,
    pub flip: bool,
    /// the module's weight times `MODULE_WEIGHT_SCALE`, shared evenly by its variants
    pub weight: u32,
    /// the blocks it fills (volume layer; 0 on the others)
    pub occupancy: u8,
    /// the tag or socket on each face of the layer, in the order of `ModuleLayer::faces`
    pub faces: Vec<Option<Tag>>,
    /// the module's `not_next_to`
    pub not_next_to: Vec<String>,
    /// the faces one walks through in this way, by `Dir` index (volume layer; 0 elsewhere)
    pub walk: u8,
}

impl ModuleVariant {
    /// What a map bakes: (module id, turn, flip).
    pub fn key(&self) -> (&str, u8, bool) {
        (&self.module, self.turn, self.flip)
    }

    /// Its blocks and tags (volume layer only).
    pub fn tuple(&self) -> Option<Tuple> {
        if self.layer != ModuleLayer::Volume {
            return None;
        }
        let mut tags: [Option<Tag>; 6] = Default::default();
        tags.clone_from_slice(&self.faces);
        Some(Tuple {
            occupancy: self.occupancy,
            tags,
        })
    }

    /// Whether `other` may stand beyond face `face` (by its index in the layer's faces): the
    /// shapes fit (volume layer), the tags or sockets meet, and neither module names the other
    /// in its `not_next_to`. The same answer from the other side: `a.mates(d, b)` is
    /// `b.mates(opposite(d), a)`.
    pub fn mates(&self, face: usize, other: &ModuleVariant) -> bool {
        if self.layer != other.layer
            || self.not_next_to.contains(&other.module)
            || other.not_next_to.contains(&self.module)
        {
            return false;
        }
        let back = self.layer.opposite(face);
        let shapes = self.layer != ModuleLayer::Volume || {
            let d = Dir::ALL[face];
            Shape::of(self.occupancy, d).mates(Shape::of(other.occupancy, d.opposite()))
        };
        shapes
            && tags_mate(
                self.layer,
                self.faces[face].as_ref(),
                other.faces[back].as_ref(),
            )
    }
}

/// A module's variants, in (turn, flip) order. Generated with the mirror outer and the turn
/// inner (`(0, 0), (1, 0), (2, 0), (3, 0), (0, 1), ...`), keeping the first of each distinct
/// (occupancy, tags), so a mirrored mesh is laid only where no turn of the plain one does;
/// the mirror only if the module has `mirror`. Each gets `weight * 840 / variants`. Stroke
/// modules turn and mirror their four sockets the same way (distinct socket lists kept). A
/// detail piece is laid as authored (turn 0) and, an edge piece whose two ends differ, turned
/// round (turn 2, its start and end swapped), each variant weighing `weight * 840` whole (a
/// railing's span weighs the same either way round); its faces are `DETAIL_FACES`, each socket
/// a set as one tag named by its words sorted and joined by `|` (`tags_mate` reads it). None
/// for a record the content check refuses (occupancy or a tag it can't read).
pub fn module_variants(m: &Module) -> Vec<ModuleVariant> {
    let mut kept: Vec<(u8, bool, u8, Vec<Option<Tag>>)> = vec![];
    if m.layer == ModuleLayer::Detail {
        if !DETAIL_SLOTS.contains(&m.slot.as_str()) {
            return vec![];
        }
        let mut faces: Vec<Option<Tag>> = vec![None; DETAIL_FACES.len()];
        for (i, &face) in DETAIL_FACES.iter().enumerate() {
            if !detail_faces(&m.slot).contains(&face) {
                continue;
            }
            match m.sockets.get(face).map(socket_set) {
                Some(None) => return vec![],
                words => {
                    faces[i] = words.flatten().map(|w| Tag {
                        name: w.join("|"),
                        sign: None,
                        rot: None,
                    })
                }
            }
        }
        let turned = (m.slot == "edge" && faces[0] != faces[1])
            .then(|| vec![faces[1].clone(), faces[0].clone(), faces[2].clone()]);
        kept.push((0, false, 0, faces));
        kept.extend(turned.map(|f| (2, false, 0, f)));
        let whole =
            (u64::from(m.weight) * u64::from(MODULE_WEIGHT_SCALE)).min(u64::from(u32::MAX)) as u32;
        return kept
            .into_iter()
            .map(|(turn, flip, occupancy, faces)| ModuleVariant {
                module: m.id.clone(),
                layer: m.layer,
                turn,
                flip,
                weight: whole,
                occupancy,
                faces,
                not_next_to: m.not_next_to.clone(),
                walk: 0,
            })
            .collect();
    }
    // where one walks through, as authored (volume layer)
    let mut walk = 0;
    if m.layer == ModuleLayer::Volume {
        let (Some(base), Some(mask)) = (Tuple::of(m), m.walk_mask()) else {
            return vec![];
        };
        walk = mask;
        let flips: &[bool] = if m.mirror { &[false, true] } else { &[false] };
        // two ways differing only by where one walks through stay two
        let mut seen: Vec<(Tuple, u8)> = vec![];
        for &flip in flips {
            for turn in 0..4 {
                let t = (base.variant(turn, flip), walk_variant(walk, turn, flip));
                if !seen.contains(&t) {
                    kept.push((turn, flip, t.0.occupancy, t.0.tags.to_vec()));
                    seen.push(t);
                }
            }
        }
    } else {
        let mut faces = vec![];
        for &face in m.layer.faces() {
            match m.sockets.get(face).map(|s| Tag::parse_on(face, s)) {
                Some(Err(_)) => return vec![],
                socket => faces.push(socket.and_then(Result::ok)),
            }
        }
        let flips: &[bool] = if m.mirror { &[false, true] } else { &[false] };
        let mut seen: Vec<Vec<Option<Tag>>> = vec![];
        for &flip in flips {
            for turn in 0..4 {
                let f = stroke_faces(&faces, turn, flip);
                if !seen.contains(&f) {
                    kept.push((turn, flip, 0, f.clone()));
                    seen.push(f);
                }
            }
        }
    }
    kept.sort_by_key(|&(turn, flip, ..)| (turn, flip));
    let share = (u64::from(m.weight) * u64::from(MODULE_WEIGHT_SCALE) / kept.len() as u64)
        .min(u64::from(u32::MAX)) as u32;
    kept.into_iter()
        .map(|(turn, flip, occupancy, faces)| ModuleVariant {
            module: m.id.clone(),
            layer: m.layer,
            turn,
            flip,
            weight: share,
            occupancy,
            faces,
            not_next_to: m.not_next_to.clone(),
            walk: walk_variant(walk, turn, flip),
        })
        .collect()
}

/// A stroke module's sockets (north, east, south, west) laid mirrored first if `flip` (east and
/// west swap, each socket mirrored), then turned `turn` quarters clockwise (north goes east).
pub fn stroke_faces(faces: &[Option<Tag>], turn: u8, flip: bool) -> Vec<Option<Tag>> {
    let mut f: Vec<Option<Tag>> = faces.to_vec();
    if flip {
        f = vec![f[0].clone(), f[3].clone(), f[2].clone(), f[1].clone()];
        f.iter_mut().flatten().for_each(|t| *t = t.mirrored());
    }
    for _ in 0..turn % 4 {
        f = vec![f[3].clone(), f[0].clone(), f[1].clone(), f[2].clone()];
    }
    f
}

/// The variants of a layer's modules, in (module id, turn, flip) order whatever order the
/// modules come in: the solver's variant `i` is the `i`th.
pub fn layer_variants<'a>(
    modules: impl IntoIterator<Item = &'a Module>,
    layer: ModuleLayer,
) -> Vec<ModuleVariant> {
    let mut on: Vec<&Module> = modules.into_iter().filter(|m| m.layer == layer).collect();
    on.sort_by(|a, b| a.id.cmp(&b.id));
    on.into_iter().flat_map(module_variants).collect()
}

/// Where a face of a layer looks, as the kit check says it: "to the north", "above"...
pub fn toward(layer: ModuleLayer, face: usize) -> &'static str {
    match layer {
        ModuleLayer::Detail => ["at its start", "at its end", "where it joins"][face],
        ModuleLayer::Volume | ModuleLayer::Stroke => [
            "to the north",
            "to the east",
            "to the south",
            "to the west",
            "above",
            "below",
        ][face],
    }
}

/// The variants nothing can stand beside, by arc consistency over the whole kit: a variant with
/// no living mate beyond some face dies, and so on until nothing more dies (a stroke module's
/// closed side needs no mate: nothing is laid beyond it). Each as (its index in `variants`, the
/// first face it had no mate on), in the variants' order. Who may stand beyond each face is
/// kept as one bit per variant, `n * faces * n / 8` bytes: 12 MiB at `MODULE_MAX_VARIANTS` on
/// six faces (a list of indices per face took up to 800 MB there).
pub fn dead_variants(variants: &[ModuleVariant]) -> Vec<(usize, usize)> {
    let n = variants.len();
    if n == 0 {
        return vec![];
    }
    let faces = variants[0].faces.len();
    let words = n.div_ceil(64);
    // who may stand beyond each face of each variant: the row of (a, f) has b's bit set
    let mut mates = vec![0u64; n * faces * words];
    for (row, (a, f)) in mates
        .chunks_exact_mut(words)
        .zip((0..n).flat_map(|a| (0..faces).map(move |f| (a, f))))
    {
        for (b, other) in variants.iter().enumerate() {
            if variants[a].mates(f, other) {
                row[b / 64] |= 1 << (b % 64);
            }
        }
    }
    let mut living = vec![u64::MAX; words];
    if !n.is_multiple_of(64) {
        living[words - 1] = (1 << (n % 64)) - 1;
    }
    let mut dead: Vec<Option<usize>> = vec![None; n];
    loop {
        let mut changed = false;
        for a in 0..n {
            if dead[a].is_some() {
                continue;
            }
            let closed = |f: usize| variants[a].layer == ModuleLayer::Stroke && variants[a].faces[f].is_none();
            let alone = |f: usize| {
                let row = &mates[(a * faces + f) * words..][..words];
                row.iter().zip(&living).all(|(m, l)| m & l == 0)
            };
            if let Some(f) = (0..faces).find(|&f| !closed(f) && alone(f)) {
                dead[a] = Some(f);
                living[a / 64] &= !(1 << (a % 64));
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    dead.into_iter()
        .enumerate()
        .filter_map(|(i, d)| d.map(|f| (i, f)))
        .collect()
}

/// What's wrong with one layer's modules taken together, as the content check says it: a kit
/// the solver would refuse for its size (`MAX_VARIANTS`, the solver's `BuildError::Variants`),
/// a variant nothing can stand beside (it could never be laid, and leaves the solver stuck), and
/// a module whose blocks no plain module fills in any of its ways (nothing to fall back on).
pub fn kit_problems<'a>(
    modules: impl IntoIterator<Item = &'a Module>,
    layer: ModuleLayer,
) -> Vec<String> {
    let modules: Vec<&Module> = modules.into_iter().filter(|m| m.layer == layer).collect();
    let name = layer.name();
    let variants = layer_variants(modules.iter().copied(), layer);
    let mut out = vec![];
    if variants.len() > MODULE_MAX_VARIANTS as usize {
        out.push(format!(
            "modules: layer {name} has {n} variants, past MAX_VARIANTS ({MODULE_MAX_VARIANTS}): the solver refuses it (BuildError::Variants({n})); use fewer modules, or drop \"mirror\" where a turn gives the same",
            n = variants.len()
        ));
        return out;
    }
    // a detail slot can always take nothing (`none`), so no piece dies for want of a mate
    let dead = if layer == ModuleLayer::Detail {
        vec![]
    } else {
        dead_variants(&variants)
    };
    for (i, face) in dead {
        let v = &variants[i];
        out.push(format!(
            "modules: layer {name}: {} (turn {}, mirror {}) has no mate {}",
            v.module,
            v.turn,
            u8::from(v.flip),
            toward(layer, face)
        ));
    }
    // walkable pieces that can never stand walk face to walk face: no two walkable nodes join
    let walking = variants.iter().any(|v| v.walk != 0);
    let joins = |a: &ModuleVariant, b: &ModuleVariant| {
        (0..6).any(|d| a.walk >> d & 1 == 1 && b.walk >> layer.opposite(d) & 1 == 1 && a.mates(d, b))
    };
    if layer == ModuleLayer::Volume && walking && !variants.iter().any(|a| variants.iter().any(|b| joins(a, b))) {
        out.push(format!(
            "modules: layer {name}: no two walk modules meet through faces they both walk through: walkable nodes never join, so a building holds one at most"
        ));
    }
    if layer == ModuleLayer::Volume {
        let plain: Vec<u8> = modules
            .iter()
            .filter(|m| m.plain)
            .flat_map(|m| module_variants(m))
            .map(|v| v.occupancy)
            .collect();
        for m in modules.iter().filter(|m| !m.plain) {
            let lacking = module_variants(m)
                .iter()
                .any(|v| !plain.contains(&v.occupancy));
            if let (true, Some(o)) = (lacking, &m.occupancy) {
                out.push(format!(
                    "modules/{}: no plain module fills its blocks (low {}, high {}) in every way it's laid: add one with \"plain\": true, for the solver to fall back on",
                    m.id, o.low, o.high
                ));
            }
        }
    }
    out
}

/// How much of every way blocks can be filled a layer's plain modules cover, as a note of the
/// content check (a report: a small kit lacks most classes). For the volume layer when it has
/// modules: `modules: volume: plain modules cover 7 of 70 turn classes (63 lack one), 7 of 55
/// with mirrors (48 lack one)`; the mirror count only when every plain module has `mirror`.
pub fn kit_coverage<'a>(
    modules: impl IntoIterator<Item = &'a Module>,
    layer: ModuleLayer,
) -> Option<String> {
    let modules: Vec<&Module> = modules.into_iter().filter(|m| m.layer == layer).collect();
    if layer != ModuleLayer::Volume || modules.is_empty() {
        return None;
    }
    let plain: Vec<&Module> = modules.into_iter().filter(|m| m.plain).collect();
    let classes = |mirror: bool| {
        let mut keys: Vec<u8> = plain
            .iter()
            .filter_map(|m| occupancy_code(m))
            .map(|c| class_key(c, mirror))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys.len()
    };
    let turns = classes(false);
    let mut out = format!(
        "modules: volume: plain modules cover {turns} of {TURN_CLASSES} turn classes ({} lack one)",
        TURN_CLASSES - turns
    );
    if !plain.is_empty() && plain.iter().all(|m| m.mirror) {
        let both = classes(true);
        out.push_str(&format!(
            ", {both} of {MIRROR_CLASSES} with mirrors ({} lack one)",
            MIRROR_CLASSES - both
        ));
    }
    Some(out)
}

/// The ways eight blocks can be filled, told apart up to a turn (and a mirror): 70 and 55 (the
/// socket tests count them).
pub const TURN_CLASSES: usize = 70;
pub const MIRROR_CLASSES: usize = 55;

#[cfg(test)]
mod variant_tests {
    use super::*;

    fn module(json: &str) -> Module {
        serde_json::from_str(json).unwrap()
    }

    const CORNER: &str = r#"{ "id": "wall_outer_corner", "layer": "volume", "mesh": "models/wall_outer_corner.glb", "weight": 2, "mirror": true,
        "occupancy": { "low": "0001", "high": "0000" }, "tags": { "east": "stone", "south": "stone" } }"#;
    const RUN: &str = r#"{ "id": "wall_run", "layer": "volume", "mesh": "models/wall_run.glb", "weight": 1, "mirror": true,
        "occupancy": { "low": "0011", "high": "0000" }, "tags": { "west": "stone", "east": "stone" } }"#;

    fn keys(vs: &[ModuleVariant]) -> Vec<(String, u8, bool, u32)> {
        vs.iter()
            .map(|v| (v.module.clone(), v.turn, v.flip, v.weight))
            .collect()
    }

    #[test]
    fn the_worked_example_has_four_variants_each() {
        let vs = layer_variants(&[module(RUN), module(CORNER)], ModuleLayer::Volume);
        let want: Vec<(String, u8, bool, u32)> = (0..4)
            .map(|t| ("wall_outer_corner".to_string(), t, false, 420))
            .chain((0..4).map(|t| ("wall_run".to_string(), t, false, 210)))
            .collect();
        assert_eq!(keys(&vs), want);
        // the variants are the turns of the record, and every one is distinct
        let corner = Tuple::of(&module(CORNER)).unwrap();
        for (t, v) in vs[..4].iter().enumerate() {
            assert_eq!(v.tuple(), Some(corner.variant(t as u8, false)));
        }
        for (i, a) in vs.iter().enumerate() {
            assert!(vs[i + 1..].iter().all(|b| a.tuple() != b.tuple()));
        }
        // the corner's east face meets the run's west face, and both ways
        let east = Dir::East.index();
        assert!(vs[0].mates(east, &vs[4]));
        assert!(vs[4].mates(Dir::West.index(), &vs[0]));
        assert!(
            !vs[0].mates(east, &vs[0]),
            "the corner's east 10.00 against its own west 00.00"
        );
    }

    /// A mirrored variant is kept when no turn makes it: a chiral tag or a rotation index on
    /// up or down does that even where the blocks are mirror-symmetric.
    #[test]
    fn a_mirror_the_turns_dont_make_is_kept() {
        let slab = |tag: &str, mirror: bool| {
            module(&format!(
                r#"{{ "id": "m", "layer": "volume", "mesh": "m.glb", "weight": 1, "mirror": {mirror},
                "occupancy": {{ "low": "1111", "high": "0000" }}, "tags": {{ "up": "{tag}" }} }}"#
            ))
        };
        // a chiral tag on top of a full slab: one turn, and its mirror
        let vs = module_variants(&slab("rim+", true));
        assert_eq!(
            vs.iter()
                .map(|v| (v.turn, v.flip, v.weight))
                .collect::<Vec<_>>(),
            [(0, false, 420), (0, true, 420)]
        );
        assert_eq!(vs[1].faces[Dir::Up.index()], Tag::parse("rim-"));
        assert_eq!(
            module_variants(&slab("rim+", false)).len(),
            1,
            "no mirror unless asked"
        );
        assert_eq!(
            module_variants(&slab("rim", true)).len(),
            1,
            "an unsigned tag is its own mirror"
        );
        // a rotation index on a run: the mirror points `@1` to `@3`, which no turn of the run does
        let run = |tag: &str| {
            module(&format!(
                r#"{{ "id": "m", "layer": "volume", "mesh": "m.glb", "weight": 1, "mirror": true,
                "occupancy": {{ "low": "0011", "high": "0000" }}, "tags": {{ "down": "{tag}" }} }}"#
            ))
        };
        let vs = module_variants(&run("cap@1"));
        assert_eq!(vs.len(), 8);
        assert!(vs.iter().all(|v| v.weight == 105));
        let flipped = vs.iter().find(|v| (v.turn, v.flip) == (0, true)).unwrap();
        assert_eq!(flipped.occupancy, vs[0].occupancy);
        assert_eq!(flipped.faces[Dir::Down.index()], Tag::parse("cap@3"));
        // pointing along the mirror's axis, the mirror is the run itself
        assert_eq!(module_variants(&run("cap@0")).len(), 4);
    }

    #[test]
    fn variants_dont_depend_on_the_modules_order() {
        let ms = [module(CORNER), module(RUN)];
        let a = layer_variants(&ms, ModuleLayer::Volume);
        let b = layer_variants(ms.iter().rev(), ModuleLayer::Volume);
        assert_eq!(a, b);
        // another layer's modules aren't this layer's variants
        assert!(layer_variants(&ms, ModuleLayer::Stroke).is_empty());
    }

    /// Mating is the same from both sides, `not_next_to` holds for every variant either way,
    /// and the stroke layer's sockets mate strictly.
    #[test]
    fn mating_is_symmetric_and_not_next_to_holds_both_ways() {
        let mut run = module(RUN);
        let corner = module(CORNER);
        let pillar = module(
            r#"{ "id": "pillar", "layer": "volume", "mesh": "p.glb", "weight": 1, "mirror": true, "occupancy": { "low": "0001", "high": "0000" } }"#,
        );
        let vs = layer_variants([&run, &corner, &pillar], ModuleLayer::Volume);
        let mut meets = 0;
        for a in &vs {
            for b in &vs {
                for d in 0..6 {
                    let m = a.mates(d, b);
                    assert_eq!(m, b.mates(ModuleLayer::Volume.opposite(d), a));
                    meets +=
                        usize::from(m && a.module == "wall_run" && b.module == "wall_outer_corner");
                }
            }
        }
        assert!(meets > 0);
        run.not_next_to = vec!["wall_outer_corner".into()];
        let vs = layer_variants([&run, &corner, &pillar], ModuleLayer::Volume);
        for a in &vs {
            for b in &vs {
                for d in 0..6 {
                    if (a.module.as_str(), b.module.as_str()) == ("wall_run", "wall_outer_corner")
                        || (a.module.as_str(), b.module.as_str())
                            == ("wall_outer_corner", "wall_run")
                    {
                        assert!(!a.mates(d, b), "{:?} {d} {:?}", a.key(), b.key());
                    }
                }
            }
        }
        let rail = module(
            r#"{ "id": "rail", "layer": "stroke", "style": "fence", "mesh": "r.glb", "weight": 3, "sockets": { "west": "rail", "east": "rail" } }"#,
        );
        let end = module(
            r#"{ "id": "end", "layer": "stroke", "style": "fence", "mesh": "e.glb", "weight": 1, "sockets": { "west": "rail" } }"#,
        );
        let vs = layer_variants([&rail, &end], ModuleLayer::Stroke);
        // the end turns four ways; the rail two (a half turn is the rail again)
        assert_eq!(
            keys(&vs),
            [
                ("end".into(), 0, false, 210),
                ("end".into(), 1, false, 210),
                ("end".into(), 2, false, 210),
                ("end".into(), 3, false, 210),
                ("rail".into(), 0, false, 1260),
                ("rail".into(), 1, false, 1260)
            ]
        );
        let (east, west) = (1, 3);
        assert!(vs[4].mates(east, &vs[4]) && vs[4].mates(west, &vs[4]));
        // the end open to the west ends a rail to its west; turned twice, it ends one to its east
        assert!(vs[4].mates(east, &vs[0]) && vs[2].mates(east, &vs[4]));
        assert!(
            !vs[4].mates(west, &vs[0]),
            "the end has no socket on east: it meets nothing there"
        );
        // across the rail, north and south, nothing meets: the sides are closed
        assert!(!vs[4].mates(0, &vs[5]));
    }

    /// A stroke module's sockets turn clockwise (north goes east) and mirror east for west.
    #[test]
    fn stroke_sockets_turn_and_mirror() {
        let t = |s: &str| Some(Tag::parse(s).unwrap());
        let faces = vec![t("a"), t("b+"), None, None];
        assert_eq!(stroke_faces(&faces, 1, false), [None, t("a"), t("b+"), None]);
        assert_eq!(stroke_faces(&faces, 0, true), [t("a"), None, None, t("b-")]);
        assert_eq!(stroke_faces(&faces, 3, true), [None, None, t("b-"), t("a")]);
        assert_eq!(stroke_faces(&faces, 4, false), faces);
        // a corner piece with mirror: its mirror is a turn of it, so four variants
        let corner = module(
            r#"{ "id": "c", "layer": "stroke", "style": "path", "mesh": "c.glb", "weight": 1, "mirror": true, "sockets": { "east": "p", "south": "p" } }"#,
        );
        assert_eq!(module_variants(&corner).len(), 4);
        // a cross is the same every way: one variant
        let cross = module(
            r#"{ "id": "x", "layer": "stroke", "style": "path", "mesh": "x.glb", "weight": 1, "mirror": true, "sockets": { "north": "p", "east": "p", "south": "p", "west": "p" } }"#,
        );
        assert_eq!(module_variants(&cross).len(), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{to_text, Content, Space};

    fn corner() -> Module {
        let tags = Faces(
            [("east", "stone"), ("south", "stone")]
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        );
        Module {
            id: "wall_outer_corner".into(),
            mesh: "models/wall_outer_corner.glb".into(),
            weight: 2,
            mirror: true,
            occupancy: Some(Occupancy {
                low: "0001".into(),
                high: "0000".into(),
            }),
            tags,
            ..Default::default()
        }
    }

    fn rail() -> Module {
        let sockets = Faces(
            [("west", "rail"), ("east", "rail")]
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        );
        Module {
            id: "rail".into(),
            layer: ModuleLayer::Stroke,
            style: "fence".into(),
            mesh: "models/rail.glb".into(),
            sockets,
            ..Default::default()
        }
    }

    const CORNER: &str = r#"{
  "id": "wall_outer_corner",
  "layer": "volume",
  "mesh": "models/wall_outer_corner.glb",
  "weight": 2,
  "mirror": true,
  "occupancy": {
    "low": "0001",
    "high": "0000"
  },
  "tags": {
    "east": "stone",
    "south": "stone"
  }
}
"#;

    fn said(m: &Module) -> Vec<String> {
        m.problems(&|id| id == "wall_run")
    }

    /// A module's file reads and writes back to the same text, and a file typed in another
    /// order (keys, faces, not_next_to) writes the one text, which reads back the same.
    #[test]
    fn a_module_reads_and_writes_back_byte_for_byte() {
        let m: Module = serde_json::from_str(CORNER).unwrap();
        assert_eq!(m, corner());
        assert_eq!(to_text(&m), CORNER);
        let full = Module {
            plain: false,
            not_next_to: vec!["wall_run".into(), "arch".into()],
            ..corner()
        };
        let text = to_text(&full);
        assert!(
            text.contains(r#""not_next_to": ["arch", "wall_run"]"#),
            "{text}"
        );
        let again: Module = serde_json::from_str(&text).unwrap();
        assert_eq!(to_text(&again), text);
        let typed = r#"{ "tags": { "south": "stone", "east": "stone" }, "weight": 2, "occupancy": { "high": "0000", "low": "0001" },
            "mirror": true, "plain": false, "not_next_to": [], "mesh": "models/wall_outer_corner.glb", "layer": "volume", "id": "wall_outer_corner" }"#;
        assert_eq!(
            to_text(&serde_json::from_str::<Module>(typed).unwrap()),
            CORNER
        );
        // a stroke module's sockets keep their faces' order too
        let r = rail();
        let text = to_text(&r);
        assert!(
            text.contains(
                "\"sockets\": {
    \"east\": \"rail\",
    \"west\": \"rail\"
  },
  \"style\": \"fence\""
            ),
            "{text}"
        );
        assert_eq!(
            to_text(&serde_json::from_str::<Module>(&to_text(&r)).unwrap()),
            to_text(&r)
        );
    }

    #[test]
    fn a_good_module_has_nothing_said() {
        assert!(said(&corner()).is_empty(), "{:?}", said(&corner()));
        assert!(said(&rail()).is_empty(), "{:?}", said(&rail()));
        let air = Module {
            id: "air".into(),
            plain: true,
            occupancy: Some(Occupancy {
                low: "0000".into(),
                high: "0000".into(),
            }),
            ..Default::default()
        };
        let solid = Module {
            id: "solid".into(),
            plain: true,
            occupancy: Some(Occupancy {
                low: "1111".into(),
                high: "1111".into(),
            }),
            ..Default::default()
        };
        assert!(
            said(&air).is_empty() && said(&solid).is_empty(),
            "{:?} {:?}",
            said(&air),
            said(&solid)
        );
        assert!(said(&Module {
            not_next_to: vec!["wall_run".into()],
            ..corner()
        })
        .is_empty());
    }

    #[test]
    fn a_weight_out_of_range_is_said() {
        for w in [0, 65_536, 70_000] {
            assert_eq!(
                said(&Module {
                    weight: w,
                    ..corner()
                }),
                [format!("weight {w}: 1 to 65535 (MAX_WEIGHT)")]
            );
        }
        assert!(said(&Module {
            weight: 65_535,
            ..corner()
        })
        .is_empty());
    }

    #[test]
    fn a_bad_occupancy_is_said() {
        let with = |low: &str, high: &str| {
            said(&Module {
                occupancy: Some(Occupancy {
                    low: low.into(),
                    high: high.into(),
                }),
                ..corner()
            })
        };
        assert_eq!(
            with("001", "0000"),
            [
                r#"occupancy low "001": four of 0 and 1 (north-west, north-east, south-west, south-east)"#
            ]
        );
        assert_eq!(
            with("0001", "00x0"),
            [
                r#"occupancy high "00x0": four of 0 and 1 (north-west, north-east, south-west, south-east)"#
            ]
        );
        assert_eq!(
            said(&Module {
                occupancy: None,
                ..corner()
            }),
            ["no occupancy: a volume module says which blocks it fills"]
        );
        assert_eq!(
            said(&Module {
                occupancy: Some(Occupancy::default()),
                ..rail()
            }),
            ["occupancy on the stroke layer: only volume modules fill blocks"]
        );
    }

    #[test]
    fn a_tag_on_a_face_there_isnt_is_said() {
        let mut m = corner();
        m.tags.0.insert("top".into(), "stone".into());
        m.tags.0.insert("next".into(), "stone".into());
        assert_eq!(
            said(&m),
            [
                r#"tags "next": no such face (north, east, south, west, up, down)"#,
                r#"tags "top": no such face (north, east, south, west, up, down)"#
            ]
        );
        let mut m = corner();
        m.tags.0.insert("up".into(), String::new());
        assert_eq!(said(&m), ["tags up: empty (leave the face out for no tag)"]);
        // sockets on the volume layer, tags on another
        assert_eq!(
            said(&Module {
                sockets: rail().sockets,
                ..corner()
            }),
            ["sockets on the volume layer: it has tags"]
        );
        assert_eq!(
            said(&Module {
                tags: corner().tags,
                ..rail()
            }),
            ["tags on the stroke layer: it has sockets"]
        );
    }

    #[test]
    fn a_socket_missing_on_another_layer_is_said() {
        // a stroke module is open only where it has sockets: an end has one, a lone dot none
        let mut m = rail();
        m.sockets.0.remove("east");
        assert!(said(&m).is_empty(), "{:?}", said(&m));
        m.sockets.0.clear();
        assert!(said(&m).is_empty(), "{:?}", said(&m));
        // a stroke module says its style, and only a stroke module has one, or a post
        assert_eq!(
            said(&Module { style: String::new(), ..rail() }),
            ["no style: a stroke module says the stroke style it's laid for"]
        );
        assert_eq!(
            said(&Module { style: "fence".into(), post: true, ..corner() }),
            [
                "style \"fence\" on the volume layer: only stroke and detail modules have one",
                "post on the volume layer: only stroke modules have posts"
            ]
        );
        // a detail piece has a socket on each face of its slot kind
        let detail = Module {
            layer: ModuleLayer::Detail,
            slot: "edge".into(),
            sockets: Faces::default(),
            style: String::new(),
            ..rail()
        };
        assert_eq!(
            said(&detail),
            [
                "sockets: none on start (every face of a detail edge piece has one)",
                "sockets: none on end (every face of a detail edge piece has one)"
            ]
        );
        // the volume layer's absent tags are fine (they mate anything)
        assert!(said(&Module {
            tags: Faces::default(),
            ..corner()
        })
        .is_empty());
    }

    #[test]
    fn a_bad_id_plain_mesh_or_neighbour_is_said() {
        assert_eq!(
            said(&Module {
                id: "Wall-Run".into(),
                ..corner()
            }),
            ["its id must be lowercase letters, digits and _"]
        );
        assert_eq!(
            said(&Module {
                plain: true,
                ..corner()
            }),
            ["plain, so it has no tags, sockets, walk or not_next_to"]
        );
        assert_eq!(
            said(&Module {
                mesh: String::new(),
                ..corner()
            }),
            ["no mesh: only a module filling nothing or everything draws none"]
        );
        let m = Module {
            not_next_to: vec![
                "arch".into(),
                "wall_outer_corner".into(),
                "wall_run".into(),
                "wall_run".into(),
            ],
            ..corner()
        };
        assert_eq!(
            said(&m),
            [
                r#"not_next_to "arch", no such module (renamed: write its new id here; deleted: take it out)"#,
                "not_next_to names itself",
                r#"not_next_to names "wall_run" twice"#
            ]
        );
    }

    /// An unknown layer can't be read: the file is refused with what serde says.
    #[test]
    fn an_unknown_layer_is_refused() {
        let mut c = Content::default();
        let e = c
            .add(
                Space::Content,
                "modules/odd.json",
                serde_json::json!({ "id": "odd", "layer": "roof", "mesh": "", "weight": 1 }),
            )
            .unwrap_err();
        assert!(e.starts_with("modules/odd.json: unknown variant `roof`, expected one of `volume`, `stroke`, `detail`"), "{e}");
    }

    /// Two files can't give one id: a file whose id isn't its name is refused, and the same
    /// id again replaces the record (the game's own over a temporary one).
    #[test]
    fn one_id_is_one_module() {
        let mut c = Content::default();
        let json = |m: &Module| serde_json::to_value(m).unwrap();
        let e = c
            .add(Space::Content, "modules/corner.json", json(&corner()))
            .unwrap_err();
        assert_eq!(
            e,
            r#"modules/corner.json: its id is "wall_outer_corner", the file says "corner""#
        );
        c.add(
            Space::Content,
            "modules/wall_outer_corner.json",
            json(&corner()),
        )
        .unwrap();
        c.add(
            Space::Temporary,
            "modules/wall_outer_corner.json",
            json(&Module {
                weight: 9,
                ..corner()
            }),
        )
        .unwrap();
        c.add(
            Space::Content,
            "modules/wall_outer_corner.json",
            json(&Module {
                weight: 3,
                ..corner()
            }),
        )
        .unwrap();
        assert_eq!(c.modules.len(), 1);
        assert_eq!(c.modules.get("wall_outer_corner").unwrap().weight, 3);
    }

    /// The content check says a module's problems with its file in front.
    #[test]
    fn the_content_check_says_a_modules_problems() {
        let mut c = Content::default();
        c.modules.put(
            Module {
                weight: 0,
                not_next_to: vec!["wall_run".into()],
                ..corner()
            },
            Space::Content,
        );
        let p: Vec<String> = c
            .validate()
            .into_iter()
            .filter(|p| p.starts_with("modules/"))
            .collect();
        assert_eq!(
            p,
            [
                "modules/wall_outer_corner: weight 0: 1 to 65535 (MAX_WEIGHT)",
                r#"modules/wall_outer_corner: not_next_to "wall_run", no such module (renamed: write its new id here; deleted: take it out)"#,
                // the kit taken whole: no plain module to fall back on
                r#"modules/wall_outer_corner: no plain module fills its blocks (low 0001, high 0000) in every way it's laid: add one with "plain": true, for the solver to fall back on"#
            ]
        );
    }

    /// `overhang`: a volume piece may stand out of its blocks up to 0.4 of a cell, never a plain
    /// one (the fall-back stays in its blocks) and never a piece of another layer; 0 is left out.
    #[test]
    fn an_overhang_is_checked() {
        let known = |_: &str| true;
        let skirt = Module { overhang: 0.4, ..corner() };
        assert_eq!(skirt.problems(&known), Vec::<String>::new());
        assert!(crate::to_text(&skirt).contains("\"overhang\": 0.4,"));
        assert!(!crate::to_text(&corner()).contains("overhang"));
        for (v, said) in [(0.5, "overhang 0.5: 0 to 0.4 of a cell out of its blocks (MAX_OVERHANG)"), (-0.1, "overhang -0.1: 0 to 0.4 of a cell out of its blocks (MAX_OVERHANG)")] {
            assert_eq!(Module { overhang: v, ..corner() }.problems(&known), [said]);
        }
        let plain = Module { overhang: 0.2, plain: true, tags: Faces::default(), ..corner() };
        assert_eq!(plain.problems(&known), ["overhang on a plain module: the solver's fall-back stays inside its blocks"]);
        let rail = Module { layer: ModuleLayer::Stroke, occupancy: None, tags: Faces::default(), style: "fence".into(), overhang: 0.2, ..corner() };
        assert!(rail.problems(&known).contains(&"overhang on the stroke layer: only volume modules stand out of their blocks".to_string()));
    }

    /// A module's mesh must be a file under its space's assets/; air and solid have none.
    #[test]
    fn a_missing_mesh_file_is_said() {
        let root = std::env::temp_dir().join(format!("bf-module-mesh-{}", std::process::id()));
        std::fs::create_dir_all(root.join("content/assets/models")).unwrap();
        std::fs::write(
            root.join("content/assets/models/wall_outer_corner.glb"),
            b"glTF",
        )
        .unwrap();
        let mut c = Content::default();
        c.modules.put(corner(), Space::Content);
        c.modules.put(
            Module {
                id: "wall_run".into(),
                mesh: "models/wall_run.glb".into(),
                ..corner()
            },
            Space::Content,
        );
        c.modules.put(
            Module {
                id: "air".into(),
                mesh: String::new(),
                occupancy: Some(Occupancy {
                    low: "0000".into(),
                    high: "0000".into(),
                }),
                ..Default::default()
            },
            Space::Content,
        );
        let missing = crate::disk::missing_files(&root, &c);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(
            missing,
            ["modules/wall_run: its mesh content/assets/models/wall_run.glb isn't there"]
        );
    }

    /// The modules are in id order however their files came (disk, a bundle's object, any
    /// order a folder lists them in).
    #[test]
    fn modules_are_in_id_order_whatever_order_they_came_in() {
        let ids = [
            "wall_run",
            "air",
            "wall_outer_corner",
            "solid",
            "pillar_run",
            "ground_flat",
            "pillar_corner",
        ];
        let record = |id: &str| {
            serde_json::to_value(Module {
                id: id.into(),
                ..corner()
            })
            .unwrap()
        };
        let load = |order: Vec<&str>| {
            let mut c = Content::default();
            for id in order {
                c.add(Space::Content, &format!("modules/{id}.json"), record(id))
                    .unwrap();
            }
            c.sort();
            c.modules.iter().map(to_text).collect::<Vec<_>>()
        };
        let forward = load(ids.to_vec());
        let reversed = load(ids.iter().rev().copied().collect());
        // a fixed shuffle (no randomness in tests)
        let shuffled = load([3, 6, 0, 5, 2, 4, 1].iter().map(|&i| ids[i]).collect());
        assert_eq!(forward, reversed);
        assert_eq!(forward, shuffled);
        let mut want: Vec<&str> = ids.to_vec();
        want.sort();
        let mut c = Content::default();
        for id in ids.iter().rev() {
            c.add(Space::Content, &format!("modules/{id}.json"), record(id))
                .unwrap();
        }
        c.sort();
        assert_eq!(
            c.modules.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            want
        );
    }

    fn walkway() -> Module {
        serde_json::from_str(
            r#"{ "id": "walkway", "layer": "volume", "mesh": "models/walkway.glb", "weight": 1, "mirror": true,
                "occupancy": { "low": "1111", "high": "0000" }, "walk": ["south", "north"],
                "count": { "min": 1, "scope": "building" } }"#,
        )
        .unwrap()
    }

    #[test]
    fn a_volume_module_reads_and_writes_count_and_walk() {
        let m = walkway();
        assert_eq!(m.count, Some(DetailCount { min: Some(1), max: None, scope: "building".into() }));
        let text = to_text(&m);
        assert!(text.contains("\"count\": {\n    \"min\": 1,\n    \"scope\": \"building\"\n  }"), "{text}");
        assert!(text.contains("\"walk\": [\"north\", \"south\"]"), "written in face order: {text}");
        let back: Module = serde_json::from_str(&text).unwrap();
        assert_eq!(back, Module { walk: vec!["north".into(), "south".into()], ..m.clone() });
        assert_eq!(to_text(&back), text);
        // without them, neither is written
        let bare = to_text(&Module { count: None, walk: vec![], ..m });
        assert!(!bare.contains("\"count\"") && !bare.contains("\"walk\""), "{bare}");
        assert!(said(&walkway()).is_empty(), "{:?}", said(&walkway()));
        assert!(said(&Module { count: Some(DetailCount { min: None, max: Some(2), scope: "map".into() }), ..walkway() }).is_empty());
    }

    #[test]
    fn what_is_wrong_with_a_volume_count_or_walk_is_said() {
        let count = |min, max, scope: &str| Some(DetailCount { min, max, scope: scope.into() });
        let with = |c| Module { count: c, walk: vec![], ..walkway() };
        assert_eq!(said(&with(count(Some(1), None, "group"))), ["count scope \"group\": map, building"]);
        assert_eq!(said(&with(count(Some(3), Some(2), "map"))), ["count: min 3 above max 2"]);
        assert_eq!(said(&with(count(None, None, "map"))), ["count: no min and no max: it limits nothing"]);
        let air = Some(Occupancy { low: "0000".into(), high: "0000".into() });
        assert_eq!(
            said(&Module { occupancy: air.clone(), mesh: String::new(), ..walkway() }),
            ["count on a module filling nothing: no node holds it", "walk on a module filling nothing: nobody walks there"]
        );
        let walk = |w: &[&str]| Module { walk: w.iter().map(|s| s.to_string()).collect(), count: None, ..walkway() };
        assert_eq!(said(&walk(&["top"])), ["walk \"top\": no such face (north, east, south, west, up, down)"]);
        assert_eq!(said(&walk(&["north", "up", "north"])), ["walk names \"north\" twice"]);
        assert_eq!(said(&Module { plain: true, ..walk(&["north"]) }), ["plain, so it has no tags, sockets, walk or not_next_to"]);
        // walk is the volume layer's; count the volume and detail layers'
        assert_eq!(
            said(&Module { walk: vec!["north".into()], count: count(Some(1), None, "map"), ..rail() }),
            ["count on the stroke layer: only detail and volume modules have it", "walk on the stroke layer: only volume modules have it"]
        );
        // the content check says them under the module's file
        let mut c = Content::default();
        c.add(Space::Content, "modules/walkway.json", serde_json::to_value(walk(&["top"])).unwrap()).unwrap();
        assert!(c.validate().contains(&"modules/walkway: walk \"top\": no such face (north, east, south, west, up, down)".to_string()), "{:?}", c.validate());
    }

    #[test]
    fn walk_turns_and_mirrors_with_the_module() {
        let n = 1 << Dir::North.index();
        let e = 1 << Dir::East.index();
        let up = 1 << Dir::Up.index();
        assert_eq!(walk_variant(n | up, 1, false), e | up);
        assert_eq!(walk_variant(e, 0, true), 1 << Dir::West.index());
        assert_eq!(walk_variant(e, 1, true), 1 << Dir::North.index(), "mirrored first, then turned");
        // a flat top turns into itself, but its walk doesn't: each way it's walked is kept
        let one_way = Module { walk: vec!["north".into()], ..walkway() };
        let ways: Vec<(u8, bool, u8)> = module_variants(&one_way).iter().map(|v| (v.turn, v.flip, v.walk)).collect();
        assert_eq!(ways, [(0, false, n), (1, false, e), (2, false, 1 << Dir::South.index()), (3, false, 1 << Dir::West.index())]);
        // through both ends, half of them are the same
        assert_eq!(module_variants(&walkway()).iter().map(|v| v.walk).collect::<Vec<_>>(), [n | 1 << Dir::South.index(), e | 1 << Dir::West.index()]);
        // without walk, a flat top is one variant, as before
        assert_eq!(module_variants(&Module { walk: vec![], ..walkway() }).len(), 1);
    }

    #[test]
    fn walk_modules_that_never_meet_are_said() {
        let said_kit = |ms: &[Module]| kit_problems(ms, ModuleLayer::Volume).into_iter().filter(|p| p.contains("walk modules")).collect::<Vec<_>>();
        let plain = Module { id: "flat".into(), plain: true, walk: vec![], count: None, ..walkway() };
        let both = said_kit(&[walkway(), plain.clone()]);
        assert!(both.is_empty(), "two walkways meet north to south: {both:?}");
        // walked through only upward: two never stand up face to down face (a flat top's up is air)
        let up = Module { walk: vec!["up".into()], ..walkway() };
        assert_eq!(
            said_kit(&[up, plain]),
            ["modules: layer volume: no two walk modules meet through faces they both walk through: walkable nodes never join, so a building holds one at most"]
        );
    }
}

#[cfg(test)]
mod kit_tests {
    use super::*;
    use std::path::Path;

    /// The sample kit as committed (`content/data/modules/`), by id.
    /// The sample kit's nine committed modules and the stroke pieces (the starter house kit
    /// beside them is the world crate's to test: `volume::tests`).
    fn sample() -> Vec<Module> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/data/modules");
        let ids = [
            "air",
            "ground_corner",
            "ground_flat",
            "ground_run",
            "pillar_corner",
            "pillar_run",
            "solid",
            "wall_outer_corner",
            "wall_run",
        ];
        let mut out: Vec<Module> = ids
            .iter()
            .map(|id| {
                let text = std::fs::read_to_string(dir.join(format!("{id}.json"))).unwrap();
                serde_json::from_str(&text).unwrap()
            })
            .collect();
        // and the stroke pieces (path, wall, fence) beside them
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let m: Module = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
            if m.layer == ModuleLayer::Stroke {
                out.push(m);
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    fn without(kit: &[Module], ids: &[&str]) -> Vec<Module> {
        kit.iter()
            .filter(|m| !ids.contains(&m.id.as_str()))
            .cloned()
            .collect()
    }

    fn tagged(kit: &[Module], id: &str, tags: &[(&str, &str)], mirror: bool) -> Vec<Module> {
        let mut kit = kit.to_vec();
        let m = kit.iter_mut().find(|m| m.id == id).unwrap();
        m.tags = Faces(
            tags.iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        );
        m.mirror = mirror;
        kit
    }

    /// What a kit without the plain pillars says before anything is broken: the walls have no
    /// plain fallback.
    const BROKEN_FALLBACK: [&str; 2] = [
        "modules/wall_outer_corner: no plain module fills its blocks (low 0001, high 0000) in every way it's laid: add one with \"plain\": true, for the solver to fall back on",
        "modules/wall_run: no plain module fills its blocks (low 0011, high 0000) in every way it's laid: add one with \"plain\": true, for the solver to fall back on",
    ];
    /// (a): the run's brick face, turned with it; the ground run under a run loses its only partner.
    const EXPECT_A: [&str; 10] = [
        "modules: layer volume: ground_run (turn 0, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 1, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 2, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 3, mirror 0) has no mate above",
        "modules: layer volume: wall_run (turn 0, mirror 0) has no mate to the east",
        "modules: layer volume: wall_run (turn 1, mirror 0) has no mate to the south",
        "modules: layer volume: wall_run (turn 2, mirror 0) has no mate to the west",
        "modules: layer volume: wall_run (turn 3, mirror 0) has no mate to the north",
        BROKEN_FALLBACK[0],
        BROKEN_FALLBACK[1],
    ];
    /// (b): each turn of the run dies on the first `edge+` face it shows; the ground run under it follows.
    const EXPECT_B: [&str; 10] = [
        "modules: layer volume: ground_run (turn 0, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 1, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 2, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 3, mirror 0) has no mate above",
        "modules: layer volume: wall_run (turn 0, mirror 0) has no mate to the east",
        "modules: layer volume: wall_run (turn 1, mirror 0) has no mate to the north",
        "modules: layer volume: wall_run (turn 2, mirror 0) has no mate to the east",
        "modules: layer volume: wall_run (turn 3, mirror 0) has no mate to the north",
        BROKEN_FALLBACK[0],
        BROKEN_FALLBACK[1],
    ];
    /// (d): the ground run's top and the pillar run's foot, every turn of each.
    const EXPECT_D: [&str; 8] = [
        "modules: layer volume: ground_run (turn 0, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 1, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 2, mirror 0) has no mate above",
        "modules: layer volume: ground_run (turn 3, mirror 0) has no mate above",
        "modules: layer volume: pillar_run (turn 0, mirror 0) has no mate below",
        "modules: layer volume: pillar_run (turn 1, mirror 0) has no mate below",
        "modules: layer volume: pillar_run (turn 2, mirror 0) has no mate below",
        "modules: layer volume: pillar_run (turn 3, mirror 0) has no mate below",
    ];

    fn said(kit: &[Module]) -> Vec<String> {
        kit_problems(kit, ModuleLayer::Volume)
    }

    /// The committed kit: each file as `to_text` writes it, 27 variants, nothing said, and the
    /// coverage the research note worked out by hand (7 of 70, 7 of 55).
    #[test]
    fn the_sample_kit_passes_with_its_coverage() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/data/modules");
        for m in sample() {
            let was = std::fs::read_to_string(dir.join(format!("{}.json", m.id)))
                .unwrap()
                .replace("\r\n", "\n");
            assert_eq!(crate::to_text(&m), was, "{}: as written", m.id);
            assert!(
                m.problems(&|_| true).is_empty(),
                "{}: {:?}",
                m.id,
                m.problems(&|_| true)
            );
        }
        let kit = sample();
        // the path, wall and fence pieces: an end, a line, a corner, a tee, a cross and a dot
        // each (the fence's line a run and a post), nothing said of them either
        let strokes = kit.iter().filter(|m| m.layer == ModuleLayer::Stroke).count();
        assert_eq!((kit.len() - strokes, strokes), (9, 19));
        assert_eq!(kit_problems(&kit, ModuleLayer::Stroke), Vec::<String>::new());
        assert_eq!(layer_variants(&kit, ModuleLayer::Stroke).len(), 3 * (4 + 2 + 4 + 4 + 1 + 1) + 2);
        assert_eq!(layer_variants(&kit, ModuleLayer::Volume).len(), 27);
        assert_eq!(said(&kit), Vec::<String>::new());
        assert_eq!(
            kit_coverage(&kit, ModuleLayer::Volume).unwrap(),
            "modules: volume: plain modules cover 7 of 70 turn classes (63 lack one), 7 of 55 with mirrors (48 lack one)"
        );
        // no mirror count once a plain module can't be mirrored; none for a layer with nothing
        let mut one = kit.clone();
        one.iter_mut()
            .find(|m| m.id == "pillar_run")
            .unwrap()
            .mirror = false;
        assert_eq!(
            kit_coverage(&one, ModuleLayer::Volume).unwrap(),
            "modules: volume: plain modules cover 7 of 70 turn classes (63 lack one)"
        );
        assert_eq!(kit_coverage(&kit, ModuleLayer::Stroke), None);
    }

    /// (a) A tag no neighbour carries: with the plain pillars gone, every module that can stand
    /// east of the run is stone, and the run's east face is brick. (Mirrored, the run would be
    /// its own brick partner: its mirror has brick on the west.)
    #[test]
    fn a_tag_with_no_mate_is_a_dead_variant() {
        let kit = without(&sample(), &["pillar_corner", "pillar_run"]);
        // the walls alone still close (stone meets stone), apart from the fallback rule
        assert_eq!(said(&kit), BROKEN_FALLBACK);
        let p = said(&tagged(
            &kit,
            "wall_run",
            &[("east", "brick"), ("west", "stone")],
            false,
        ));
        assert_eq!(p, EXPECT_A);
        let mirrored = said(&tagged(
            &kit,
            "wall_run",
            &[("east", "brick"), ("west", "stone")],
            true,
        ));
        assert_eq!(mirrored, BROKEN_FALLBACK);
    }

    /// (b) A chiral sign with no opposite: `edge+` on both sides of an unmirrored run meets only
    /// `edge+`, which isn't its mate.
    #[test]
    fn an_unmatched_chiral_sign_is_a_dead_variant() {
        let kit = without(&sample(), &["pillar_corner", "pillar_run"]);
        let p = said(&tagged(
            &kit,
            "wall_run",
            &[("east", "edge+"), ("west", "edge+")],
            false,
        ));
        assert_eq!(p, EXPECT_B);
        // mirrored, the run carries `edge-` too, and its variants meet each other
        let p = said(&tagged(
            &kit,
            "wall_run",
            &[("east", "edge+"), ("west", "edge+")],
            true,
        ));
        assert_eq!(p, BROKEN_FALLBACK);
    }

    /// (c) Too many variants: 1025 lopsided modules of four turns each are 4100, past the
    /// solver's 4096.
    #[test]
    fn an_oversized_kit_quotes_max_variants() {
        let kit: Vec<Module> = (0..1025)
            .map(|i| Module {
                id: format!("m{i:04}"),
                mesh: "models/m.glb".into(),
                occupancy: Some(Occupancy {
                    low: "0001".into(),
                    high: "0000".into(),
                }),
                ..Default::default()
            })
            .collect();
        assert_eq!(
            said(&kit),
            ["modules: layer volume has 4100 variants, past MAX_VARIANTS (4096): the solver refuses it (BuildError::Variants(4100)); use fewer modules, or drop \"mirror\" where a turn gives the same"]
        );
        assert!(said(&kit[..1024])
            .iter()
            .all(|p| !p.contains("MAX_VARIANTS")));
    }

    /// (d) A profile pointing the wrong way: the ground run's top points north (`cap@0`), the
    /// pillar run's foot east (`cap@1`), and their blocks pin their turns, so no turn lines them
    /// up. (On blocks every turn fills alike, a turn always would.) The walls are gone, or their
    /// untagged feet would stand on anything.
    #[test]
    fn a_rotation_index_with_no_mate_is_a_dead_variant() {
        let kit = without(&sample(), &["wall_outer_corner", "wall_run"]);
        let kit = tagged(&kit, "ground_run", &[("up", "cap@0")], false);
        let kit = tagged(&kit, "pillar_run", &[("down", "cap@1")], false);
        assert_eq!(said(&kit), EXPECT_D);
    }

    /// A tagged module whose blocks no plain module fills has nothing to fall back on.
    #[test]
    fn a_module_with_no_plain_fallback_is_said() {
        assert_eq!(
            said(&without(&sample(), &["pillar_run"])),
            ["modules/wall_run: no plain module fills its blocks (low 0011, high 0000) in every way it's laid: add one with \"plain\": true, for the solver to fall back on"]
        );
    }

    /// Arc consistency kills what only the dead could stand by: a chain of three where the
    /// last has no mate takes the others with it, each with the face it lost.
    #[test]
    fn dead_variants_die_in_a_chain() {
        let stroke = |id: &str, prev: &str, next: &str| Module {
            id: id.into(),
            layer: ModuleLayer::Stroke,
            style: "fence".into(),
            mesh: "models/m.glb".into(),
            sockets: Faces(
                [("west", prev), ("east", next)]
                    .into_iter()
                    .map(|(k, v)| (k.into(), v.into()))
                    .collect(),
            ),
            ..Default::default()
        };
        // a.east=x- meets b.west=x+; b.east=y- meets c.west=y+; c.east=z- meets nothing (signed
        // sockets, so a piece turned round doesn't meet itself); d is a plain run
        let kit = [
            stroke("a", "w", "x-"),
            stroke("b", "x+", "y-"),
            stroke("c", "y+", "z-"),
            stroke("d", "w", "w"),
        ];
        let vs = layer_variants(&kit, ModuleLayer::Stroke);
        let dead: Vec<(String, u8, usize)> = dead_variants(&vs).into_iter().map(|(i, f)| (vs[i].module.clone(), vs[i].turn, f)).collect();
        // each turn of a, b and c dies on the face its east socket turned to
        let mut want = vec![];
        for id in ["a", "b", "c"] {
            for turn in 0..4u8 {
                want.push((id.to_string(), turn, (1 + turn as usize) % 4));
            }
        }
        assert_eq!(dead, want);
        let said = kit_problems(&kit, ModuleLayer::Stroke);
        assert_eq!(said.len(), 12);
        assert_eq!(said[0], "modules: layer stroke: a (turn 0, mirror 0) has no mate to the east");
    }

    /// `dead_variants` as it was, with a list of mates per face: the bits must say the same.
    fn dead_variants_by_lists(variants: &[ModuleVariant]) -> Vec<(usize, usize)> {
        let n = variants.len();
        let faces = variants.first().map_or(0, |v| v.faces.len());
        let mates: Vec<Vec<Vec<usize>>> = (0..n)
            .map(|a| {
                (0..faces)
                    .map(|f| (0..n).filter(|&b| variants[a].mates(f, &variants[b])).collect())
                    .collect()
            })
            .collect();
        let mut dead: Vec<Option<usize>> = vec![None; n];
        loop {
            let mut changed = false;
            for a in 0..n {
                if dead[a].is_some() {
                    continue;
                }
                let closed = |f: usize| variants[a].layer == ModuleLayer::Stroke && variants[a].faces[f].is_none();
                if let Some(f) = (0..faces).find(|&f| !closed(f) && mates[a][f].iter().all(|&b| dead[b].is_some())) {
                    dead[a] = Some(f);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        dead.into_iter()
            .enumerate()
            .filter_map(|(i, d)| d.map(|f| (i, f)))
            .collect()
    }

    /// The bits give what the lists gave, on the sample kit (both layers) and on each broken
    /// kit above: the same variants, the same first face, the same order. A chain dying across
    /// a word of bits (variants 62 to 73) takes three passes; no variants is no kit.
    #[test]
    fn dead_variants_match_the_lists_they_replace() {
        let open = without(&sample(), &["pillar_corner", "pillar_run"]);
        let kits = [
            sample(),
            open.clone(),
            tagged(&open, "wall_run", &[("east", "brick"), ("west", "stone")], false),
            tagged(&open, "wall_run", &[("east", "brick"), ("west", "stone")], true),
            tagged(&open, "wall_run", &[("east", "edge+"), ("west", "edge+")], false),
            tagged(&open, "wall_run", &[("east", "edge+"), ("west", "edge+")], true),
            tagged(
                &tagged(&without(&sample(), &["wall_outer_corner", "wall_run"]), "ground_run", &[("up", "cap@0")], false),
                "pillar_run",
                &[("down", "cap@1")],
                false,
            ),
        ];
        let mut some_die = 0;
        for (k, kit) in kits.iter().enumerate() {
            for layer in [ModuleLayer::Volume, ModuleLayer::Stroke] {
                let vs = layer_variants(kit, layer);
                let dead = dead_variants(&vs);
                assert_eq!(dead, dead_variants_by_lists(&vs), "kit {k}, layer {}", layer.name());
                some_die += usize::from(!dead.is_empty());
            }
        }
        assert_eq!(some_die, 3, "kits (a), (b) and (d) each lose variants");
        // 62 plain runs (one variant each), then the chain x, y, z of four turns each, as in
        // `dead_variants_die_in_a_chain`: z dies first, y on the next pass, x on the third
        let stroke = |id: String, prev: &str, next: &str| Module {
            id,
            layer: ModuleLayer::Stroke,
            style: "fence".into(),
            mesh: "models/m.glb".into(),
            sockets: Faces(
                [("north", "w"), ("east", next), ("south", "w"), ("west", prev)]
                    .into_iter()
                    .map(|(k, v)| (k.into(), v.into()))
                    .collect(),
            ),
            ..Default::default()
        };
        let mut kit: Vec<Module> = (0..62).map(|i| stroke(format!("a{i:02}"), "w", "w")).collect();
        kit.push(stroke("x".into(), "w", "x-"));
        kit.push(stroke("y".into(), "x+", "y-"));
        kit.push(stroke("z".into(), "y+", "z-"));
        let vs = layer_variants(&kit, ModuleLayer::Stroke);
        assert_eq!(vs.len(), 74);
        let dead = dead_variants(&vs);
        assert_eq!(dead, dead_variants_by_lists(&vs));
        assert_eq!(dead.iter().map(|&(i, _)| i).collect::<Vec<_>>(), (62..74).collect::<Vec<_>>());
        assert_eq!(dead_variants(&[]), vec![]);
    }
}

#[cfg(test)]
mod stairs_tests {
    use super::*;

    /// Stairs are a step: the low slab full and two side-by-side high blocks, any way round.
    #[test]
    fn stairs_must_be_a_step() {
        let stairs = |high: &str| Module {
            id: "stairs".into(),
            mesh: "models/stairs.glb".into(),
            stairs: true,
            occupancy: Some(Occupancy {
                low: "1111".into(),
                high: high.into(),
            }),
            ..Default::default()
        };
        let said = |m: &Module| m.problems(&|_| true).into_iter().filter(|p| p.starts_with("stairs")).count();
        for high in ["0011", "1100", "0101", "1010"] {
            assert_eq!(said(&stairs(high)), 0, "{high}");
        }
        for high in ["0001", "0110", "1111", "0000"] {
            assert_eq!(said(&stairs(high)), 1, "{high}");
        }
        assert_eq!(said(&Module { occupancy: None, ..stairs("0011") }), 1);
        assert_eq!(said(&Module { stairs: false, ..stairs("0110") }), 0);
    }
}
