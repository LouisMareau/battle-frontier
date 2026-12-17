//! The VFX records as the graph shows them (`view`), and what's done on the graph carried back
//! into them (`apply`). The record is what's edited: the graph is drawn from it anew after each
//! change, so a record opened and written untouched is the same bytes, and Undo is the record's
//! own snapshots. Two views:
//!
//! - a system's: its own node, a node per user parameter (`User.<name>`), a box per emitter with
//!   the events its modules raise and its handlers (an event linked to every handler listening
//!   for it: by name, from the emitter its `from` names or from any), and a node per system its
//!   handlers spawn (linked from the action; the nested system's user parameters as inputs, a
//!   parameter of this system linked into one it's passed down to). Where each is drawn is the
//!   system's `layout`, keyed by the node's id: `System`, `User.<name>`, `<emitter>` and
//!   `<emitter>.<handler>.<action>` (a handler by its id, else `#<place>`).
//! - an emitter's (one of the system's, or a shared emitter on its own): its four lanes in the
//!   order they run, then its renderers and its handlers, each a stack of nodes in list order (a
//!   module's inputs as rows, a user parameter linked into each input bound to it). A node
//!   dragged moves in its stack, or a module to another lane the catalogue lets it stand in;
//!   none of it is in `layout`, since the lists are the order.
//!
//! An emitter that extends a shared one shows each list it doesn't write from the shared
//! emitter, dimmed and read only, until the list is overridden (copied, ids and all); a list it
//! writes says it overrides, marks the entries that differ from the shared one's ("changed",
//! "added") and names those it left out. Comments and groups are the record's `notes`: the
//! system's for its view, each emitter's for its own.

use std::collections::{BTreeMap, BTreeSet};

use content::{Content, VfxAction, VfxBind, VfxEmitter, VfxHandler, VfxLane, VfxModule, VfxNote, VfxParam, VfxPin, VfxRenderer, VfxSystem};
use serde_json::{json, Value};

use super::vfx_graph::{Graph, Intent, Item, Link, Node, Note, Pin, PinRef, Row, GRID};

/// What's edited: a particle system, or a shared emitter on its own.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Doc {
    System(VfxSystem),
    Emitter(VfxEmitter),
}

impl Doc {
    /// The record as Save writes it.
    pub fn text(&self) -> String {
        match self {
            Doc::System(s) => content::to_text(s),
            Doc::Emitter(e) => content::to_text(e),
        }
    }
}

/// Which view of it: the system's, or an emitter's (by id: one of the system's, or the shared
/// emitter itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    System,
    Emitter(String),
}

/// One of an emitter's lists, as its view lays them out from left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stack {
    Lane(VfxLane),
    Renderers,
    On,
}

impl Stack {
    pub const ALL: [Stack; 6] = [Stack::Lane(VfxLane::Spawn), Stack::Lane(VfxLane::Update), Stack::Lane(VfxLane::ParticleSpawn), Stack::Lane(VfxLane::ParticleUpdate), Stack::Renderers, Stack::On];

    /// Its field in the file, and its header node's id.
    pub fn key(self) -> &'static str {
        match self {
            Stack::Lane(l) => l.name(),
            Stack::Renderers => "renderers",
            Stack::On => "on",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Stack::Lane(VfxLane::Spawn) => "Emitter spawn",
            Stack::Lane(VfxLane::Update) => "Emitter update",
            Stack::Lane(VfxLane::ParticleSpawn) => "Particle spawn",
            Stack::Lane(_) => "Particle update",
            Stack::Renderers => "Renderers",
            Stack::On => "Events",
        }
    }

    fn parse(key: &str) -> Option<Stack> {
        Stack::ALL.into_iter().find(|s| s.key() == key)
    }
}

/// A change asked for: what the canvas did, or one of the panel's buttons.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Edit {
    Canvas(Intent),
    /// a new emitter in the system
    AddEmitter,
    /// a module of the catalogue at the end of a lane it may stand in
    AddModule(VfxLane, String),
    /// a renderer of a type, a handler, at the end of their lists
    AddRenderer(String),
    AddHandler,
    /// a list the emitter inherits written: the shared one's copied, ids and all
    Override(Stack),
    /// a list written given back to the shared emitter
    Revert(Stack),
    /// a list written empty: nothing in it, nothing inherited
    Clear(Stack),
    /// an input of a module, a handler's `event` or `from`, a renderer's field, by its node and
    /// name: set (a constant or a binding), or unwritten (`None`: its default)
    SetInput { node: String, input: String, value: Option<Value> },
    /// the system's user parameters changed
    Param(ParamEdit),
    /// a field of the system (`duration`, `loop`, `seed`, `placement` and an area's `distribute`,
    /// `spacing`, `jitter` and `size`, on its own node) or of one of its emitters (`particles`,
    /// its `max_particles`, and `extends`, on its box)
    SetField { node: String, field: String, value: Value },
}

/// What's done to the system's user parameters.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ParamEdit {
    /// a new one, `Param<n>`: a float, 1 unless set
    Add,
    /// renamed, and every binding of the system that reads it with it
    Rename(String, String),
    /// its type, default, range or names as given
    Set(String, VfxParam),
    /// taken out (refused while something reads it)
    Delete(String),
}

/// The system's own node, and its key in `layout`.
pub(super) const SYSTEM: &str = "System";
/// The least an area's spacing or a side of its size is set to, in cells (the check wants over 0).
pub(super) const AREA_LEAST: f64 = 0.1;
const SYSTEM_COLOUR: [u8; 3] = [70, 90, 150];
const EMITTER_COLOUR: [u8; 3] = [150, 90, 50];
const USER_COLOUR: [u8; 3] = [60, 120, 80];
const NESTED_COLOUR: [u8; 3] = [110, 80, 150];
const LIST_COLOUR: [u8; 3] = [75, 75, 85];
const MODULE_COLOUR: [u8; 3] = [55, 95, 135];
const RENDERER_COLOUR: [u8; 3] = [135, 105, 45];
const HANDLER_COLOUR: [u8; 3] = [125, 60, 60];
const UNKNOWN_COLOUR: [u8; 3] = [170, 50, 50];
/// An emitter's view: how far apart its lists are and how wide their nodes (grid units), where
/// the user parameters go.
const COLUMN: i32 = 32;
const WIDE: i32 = 28;
const PARAMS_X: i32 = -30;
const NOT_AN_EMITTER: &str = "this view shows no emitter";

fn row(label: &str, value: impl Into<String>) -> Row {
    Row { label: label.into(), value: value.into(), ..Default::default() }
}

fn pin(id: &str, ty: &str) -> Option<Pin> {
    Some(Pin { id: id.into(), ty: ty.into() })
}

fn title(name: &str, id: &str) -> String {
    if name.is_empty() { id.into() } else { name.into() }
}

/// How tall a node is, in grid units (to put the next one under it).
fn height(n: &Node) -> i32 {
    (n.rect().height() / GRID).ceil() as i32
}

/// An entry of a list by its id, or by its place in the list when it has none (a file written
/// by hand).
fn key(id: &str, i: usize) -> String {
    if id.is_empty() { format!("#{i}") } else { id.into() }
}

/// What a value says, short: a constant as JSON (a name bare), a binding by what it reads.
pub(super) fn says(v: &Value) -> String {
    match VfxBind::read(v) {
        Ok(VfxBind::Const(Value::String(s))) => s,
        Ok(VfxBind::Const(v)) => v.to_string(),
        Ok(VfxBind::User(n)) => format!("User.{n}"),
        Ok(VfxBind::Attr(a)) => a,
        Ok(VfxBind::Range([a, b])) => format!("{a} to {b}"),
        Ok(VfxBind::Curve(p)) => format!("a curve of {} points", p.len()),
        Err(_) => v.to_string(),
    }
}

/// The type of an input's pin.
fn pin_type(p: VfxPin) -> &'static str {
    match p {
        VfxPin::Of(t) => t.name(),
        VfxPin::Choice(_) => "enum",
        VfxPin::Curve => "curve",
        VfxPin::Event => "event",
        VfxPin::Attr => "attr",
    }
}

/// The user parameter a value reads, if it's bound to one.
fn reads_user(v: &Value) -> Option<String> {
    VfxBind::read(v).ok()?.user().map(str::to_string)
}

/// What an emitter plays as: over the shared one it extends (as the content has it), else itself.
fn played(e: &VfxEmitter, content: &Content) -> VfxEmitter {
    match content.emitters.get(&e.extends) {
        Some(shared) if e.is_extending() => e.resolved(shared),
        _ => e.clone(),
    }
}

/// The events an emitter's modules raise (their `event` inputs), each once, in order.
fn raised(e: &VfxEmitter) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for m in VfxLane::EMITTER.into_iter().flat_map(|l| e.lane(l)) {
        let Some(def) = m.def() else { continue };
        for i in def.inputs.iter().filter(|i| i.pin == VfxPin::Event) {
            if let Some(Value::String(ev)) = m.inputs.get(i.name) {
                if !ev.is_empty() && !out.contains(ev) {
                    out.push(ev.clone());
                }
            }
        }
    }
    out
}

fn names(list: &[VfxModule]) -> String {
    if list.is_empty() {
        "none".into()
    } else {
        list.iter().map(|m| m.module.as_str()).collect::<Vec<_>>().join(", ")
    }
}

fn note(n: &VfxNote) -> Note {
    let c = u32::from_str_radix(n.color.trim_start_matches('#'), 16).ok().filter(|_| n.color.len() == 7);
    Note { id: n.id.clone(), text: n.text.clone(), at: n.at, size: n.size, colour: c.map_or([0; 3], |c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]) }
}

fn record_note(n: &Note) -> VfxNote {
    let color = if n.colour == [0; 3] { String::new() } else { format!("#{:02x}{:02x}{:02x}", n.colour[0], n.colour[1], n.colour[2]) };
    VfxNote { id: n.id.clone(), text: n.text.clone(), at: n.at, size: n.size, color }
}

/// The record as a graph, in the view `place`; the shared emitters and the nested systems as
/// the content has them.
pub(super) fn view(doc: &Doc, place: &Place, content: &Content) -> Graph {
    match (doc, place) {
        (Doc::System(s), Place::System) => system_view(s, content),
        (Doc::System(s), Place::Emitter(id)) => s.emitter(id).map_or_else(Graph::default, |e| emitter_view(e, &s.user, content)),
        (Doc::Emitter(e), _) => emitter_view(e, &BTreeMap::new(), content),
    }
}

fn param_node(id: &str, name: &str, p: &VfxParam, at: [i32; 2]) -> Node {
    let value = if p.default.is_null() { String::new() } else { says(&p.default) };
    let rows = vec![Row { label: p.ty.clone(), value, output: pin("value", &p.ty), ..Default::default() }];
    Node { id: id.into(), title: name.into(), badge: "User".into(), at, width: 22, colour: USER_COLOUR, rows, fixed: true, ghost: false }
}

/// The id (and `layout` key) of the node of a system a handler's action spawns.
fn nested_key(emitter: &str, h: &VfxHandler, k: usize, j: usize) -> String {
    format!("{emitter}.{}.{j}", key(&h.id, k))
}

fn nested_node(id: &str, a: &VfxAction, content: &Content, at: [i32; 2]) -> Node {
    let nested = content.vfx.get(&a.system);
    let mut rows = vec![Row { label: "spawned by".into(), input: pin("system", "system"), ..Default::default() }];
    for (name, p) in nested.into_iter().flat_map(|ns| ns.user.iter()) {
        let value = a.params.get(name).map(says).unwrap_or_else(|| if p.default.is_null() { String::new() } else { format!("({})", says(&p.default)) });
        rows.push(Row { label: name.clone(), value, input: pin(&format!("param:{name}"), &p.ty), ..Default::default() });
    }
    for (name, v) in a.params.iter().filter(|(n, _)| nested.is_none_or(|ns| !ns.user.contains_key(*n))) {
        rows.push(row(name, says(v)));
    }
    let (title, badge) = match nested {
        Some(ns) => (title(&ns.name, &ns.id), "nested system".to_string()),
        None => (a.system.clone(), "no such system".to_string()),
    };
    Node { id: id.into(), title, badge, at, width: 26, colour: NESTED_COLOUR, rows, fixed: true, ghost: false }
}

fn system_view(s: &VfxSystem, content: &Content) -> Graph {
    let mut g = Graph::default();
    let at = |key: &str, auto: [i32; 2]| s.layout.get(key).copied().unwrap_or(auto);
    let mut rows = vec![row("duration", if s.duration > 0.0 { format!("{} s", s.duration) } else { "until stopped".into() }), row("loop", if s.looping { "yes" } else { "no" }), row("seed", s.seed.to_string())];
    rows.push(row("placement", if s.placement.is_empty() { "point" } else { s.placement.as_str() }));
    // an area's own rows (its block kept, and hidden, on a point system)
    if s.is_area() {
        let a = &s.area;
        rows.push(row("distribute", a.distribution()));
        rows.push(row("spacing", format!("{} cells", a.spacing)));
        if matches!(a.distribution(), "jittered" | "edge") {
            rows.push(row("jitter", a.jitter.to_string()));
        }
        rows.push(row("size", format!("{} by {} cells", a.size[0], a.size[1])));
    }
    for (name, lane) in [("spawn", &s.spawn), ("update", &s.update)].into_iter().filter(|(_, l)| !l.is_empty()) {
        rows.push(row(name, names(lane)));
    }
    g.nodes.push(Node { id: SYSTEM.into(), title: title(&s.name, &s.id), badge: "system".into(), at: at(SYSTEM, [0, 0]), width: 24, colour: SYSTEM_COLOUR, rows, fixed: true, ghost: false });
    let mut y = 0;
    for (name, p) in &s.user {
        let id = format!("User.{name}");
        let n = param_node(&id, name, p, at(&id, [PARAMS_X, y]));
        y += height(&n) + 2;
        g.nodes.push(n);
    }
    let played: Vec<VfxEmitter> = s.emitters.iter().map(|e| played(e, content)).collect();
    let raises: Vec<Vec<String>> = played.iter().map(raised).collect();
    let mut y = 0;
    for ((e, p), raises) in s.emitters.iter().zip(&played).zip(&raises) {
        let mut rows = vec![row("particles", p.max_particles.map_or("-".to_string(), |n| n.to_string())), row("extends", e.extends.clone())];
        for lane in VfxLane::EMITTER {
            let inherited = e.is_extending() && lane_ref(e, lane).is_none();
            rows.push(row(Stack::Lane(lane).label(), if inherited { format!("inherited: {}", names(p.lane(lane))) } else { names(e.lane(lane)) }));
        }
        let kinds: Vec<&str> = p.renderers.iter().flatten().map(|r| r.ty.as_str()).collect();
        rows.push(row("renderers", if kinds.is_empty() { "none".to_string() } else { kinds.join(", ") }));
        for ev in raises {
            rows.push(Row { label: "raises".into(), value: ev.clone(), output: pin(&format!("raise:{ev}"), "event"), ..Default::default() });
        }
        for (k, h) in p.on.iter().flatten().enumerate() {
            let listens = if h.from.is_empty() { h.event.clone() } else { format!("{} from {}", h.event, h.from) };
            rows.push(Row { label: "on".into(), value: listens, input: pin(&format!("on:{k}"), "event"), ..Default::default() });
            for (j, a) in h.actions.iter().enumerate() {
                rows.push(Row { label: a.action.clone(), value: a.system.clone(), output: pin(&format!("do:{k}.{j}"), "system"), ..Default::default() });
            }
        }
        let badge = if e.is_extending() { format!("extends {}", e.extends) } else { "emitter".into() };
        let n = Node { id: e.id.clone(), title: title(&p.name, &e.id), badge, at: at(&e.id, [32, y]), width: 30, colour: EMITTER_COLOUR, rows, fixed: false, ghost: false };
        y += height(&n) + 3;
        let (beside, mut below) = (n.at[0] + n.width + 6, n.at[1]);
        g.nodes.push(n);
        // the systems its handlers spawn, beside it
        for (k, h) in p.on.iter().flatten().enumerate() {
            for (j, a) in h.actions.iter().enumerate().filter(|(_, a)| !a.system.is_empty()) {
                let id = nested_key(&e.id, h, k, j);
                let n = nested_node(&id, a, content, at(&id, [beside, below]));
                below += height(&n) + 2;
                g.links.push(Link { from: PinRef::new(&e.id, &format!("do:{k}.{j}")), to: PinRef::new(&id, "system") });
                for (name, v) in &a.params {
                    let input = format!("param:{name}");
                    if let Some(u) = reads_user(v).filter(|u| s.user.contains_key(u) && n.pin(&input).is_some()) {
                        g.links.push(Link { from: PinRef::new(&format!("User.{u}"), "value"), to: PinRef::new(&id, &input) });
                    }
                }
                g.nodes.push(n);
            }
        }
    }
    // each event to the handlers listening for it
    for (b, pb) in s.emitters.iter().zip(&played) {
        for (k, h) in pb.on.iter().flatten().enumerate() {
            for (a, ra) in s.emitters.iter().zip(&raises) {
                if (h.from.is_empty() || h.from == a.id) && ra.contains(&h.event) {
                    g.links.push(Link { from: PinRef::new(&a.id, &format!("raise:{}", h.event)), to: PinRef::new(&b.id, &format!("on:{k}")) });
                }
            }
        }
    }
    g.notes = s.notes.iter().map(note).collect();
    g
}

/// An entry of an emitter's lists: a module, a renderer, a handler.
trait Entry: Clone + PartialEq {
    fn entry_id(&self) -> &str;
}

impl Entry for VfxModule {
    fn entry_id(&self) -> &str {
        &self.id
    }
}

impl Entry for VfxRenderer {
    fn entry_id(&self) -> &str {
        &self.id
    }
}

impl Entry for VfxHandler {
    fn entry_id(&self) -> &str {
        &self.id
    }
}

fn lane_ref(e: &VfxEmitter, lane: VfxLane) -> &Option<Vec<VfxModule>> {
    match lane {
        VfxLane::Spawn | VfxLane::SystemSpawn => &e.spawn,
        VfxLane::Update | VfxLane::SystemUpdate => &e.update,
        VfxLane::ParticleSpawn => &e.particle_spawn,
        VfxLane::ParticleUpdate => &e.particle_update,
    }
}

fn lane_mut(e: &mut VfxEmitter, lane: VfxLane) -> &mut Option<Vec<VfxModule>> {
    match lane {
        VfxLane::Spawn | VfxLane::SystemSpawn => &mut e.spawn,
        VfxLane::Update | VfxLane::SystemUpdate => &mut e.update,
        VfxLane::ParticleSpawn => &mut e.particle_spawn,
        VfxLane::ParticleUpdate => &mut e.particle_update,
    }
}

/// How an entry of a list written over a shared one's differs from it: "added" (no entry of its
/// id there), "changed", or nothing.
fn differs<T: Entry>(it: &T, theirs: &[T]) -> &'static str {
    match theirs.iter().find(|t| !it.entry_id().is_empty() && t.entry_id() == it.entry_id()) {
        None => "added",
        Some(t) if t != it => "changed",
        Some(_) => "",
    }
}

/// What an emitter's view shows of one of its lists: each entry (its key, itself, how it
/// differs from the shared one's), whether it's the shared emitter's (inherited, read only),
/// and the shared entries a list written over it left out.
type Shown<T> = (Vec<(String, T, &'static str)>, bool, Vec<String>);

fn shown<T: Entry>(own: &Option<Vec<T>>, theirs: Option<&Option<Vec<T>>>, extending: bool) -> Shown<T> {
    let ghost = extending && own.is_none();
    let theirs: &[T] = theirs.and_then(|t| t.as_deref()).unwrap_or(&[]);
    let list: &[T] = if ghost { theirs } else { own.as_deref().unwrap_or(&[]) };
    let marked = extending && !ghost;
    let entries = list.iter().enumerate().map(|(i, t)| (key(t.entry_id(), i), t.clone(), if marked { differs(t, theirs) } else { "" })).collect();
    let left = if marked { theirs.iter().map(|t| t.entry_id()).filter(|id| !id.is_empty() && !list.iter().any(|m| m.entry_id() == *id)).map(str::to_string).collect() } else { vec![] };
    (entries, ghost, left)
}

fn module_node(stack: Stack, k: &str, m: &VfxModule, mark: &str, ghost: bool) -> Node {
    let mut rows = vec![];
    let (title, colour) = match m.def() {
        Some(def) => {
            for i in def.inputs {
                let value = match m.inputs.get(i.name) {
                    Some(v) => says(v),
                    None => i.default_value().map_or(String::new(), |d| format!("({})", says(&d))),
                };
                let raises = i.pin == VfxPin::Event;
                rows.push(Row { label: i.name.into(), value, input: if raises { None } else { pin(&format!("in:{}", i.name), pin_type(i.pin)) }, output: if raises { pin("raise", "event") } else { None } });
            }
            (def.name.to_string(), MODULE_COLOUR)
        }
        None => (format!("{} (not in the catalogue)", m.module), UNKNOWN_COLOUR),
    };
    for (name, v) in m.inputs.iter().filter(|(n, _)| m.def().is_none_or(|d| d.input(n).is_none())) {
        rows.push(row(name, says(v)));
    }
    Node { id: format!("{}/{k}", stack.key()), title, badge: mark.into(), at: [0, 0], width: WIDE, colour, rows, fixed: false, ghost }
}

/// A renderer's fields, by its type: those its node shows (to edit), written or not.
pub(super) fn renderer_fields(ty: &str) -> &'static [&'static str] {
    match ty {
        "sprite" => &["texture", "blend", "glow", "facing", "lit", "pixelated", "pixel_style", "soft"],
        "mesh" => &["shape", "texture", "blend", "glow", "lit", "pixelated", "pixel_style", "soft"],
        "light" => &["kind", "color", "intensity", "range", "night_only"],
        _ => &[],
    }
}

fn renderer_node(k: &str, r: &VfxRenderer, mark: &str, ghost: bool) -> Node {
    let o = match serde_json::to_value(r) {
        Ok(Value::Object(o)) => o,
        _ => Default::default(),
    };
    let text = |v: &Value| if VfxBind::read(v).is_ok() { says(v) } else { v.to_string() };
    let fields = renderer_fields(&r.ty);
    let mut rows: Vec<Row> = fields.iter().map(|f| row(f, o.get(*f).map_or(String::new(), text))).collect();
    for (name, v) in o.iter().filter(|(n, _)| !matches!(n.as_str(), "id" | "type") && !fields.contains(&n.as_str())) {
        rows.push(row(name, text(v)));
    }
    let built = content::VFX_RENDERERS.contains(&r.ty.as_str());
    let badge = if built { mark.to_string() } else { "not built yet".into() };
    Node { id: format!("renderers/{k}"), title: if r.ty.is_empty() { "renderer".into() } else { r.ty.clone() }, badge, at: [0, 0], width: WIDE, colour: if built { RENDERER_COLOUR } else { UNKNOWN_COLOUR }, rows, fixed: false, ghost }
}

fn handler_node(k: &str, h: &VfxHandler, mark: &str, ghost: bool) -> Node {
    let mut rows = vec![Row { label: "event".into(), value: h.event.clone(), input: pin("event", "event"), ..Default::default() }];
    rows.push(row("from", h.from.clone()));
    for a in &h.actions {
        rows.push(row(&a.action, a.system.clone()));
    }
    let title = if h.event.is_empty() { "on an event".to_string() } else { format!("on {}", h.event) };
    Node { id: format!("on/{k}"), title, badge: mark.into(), at: [0, 0], width: WIDE, colour: HANDLER_COLOUR, rows, fixed: false, ghost }
}

fn emitter_view(own: &VfxEmitter, user: &BTreeMap<String, VfxParam>, content: &Content) -> Graph {
    let mut g = Graph::default();
    let base = content.emitters.get(&own.extends).filter(|_| own.is_extending());
    let ext = own.is_extending();
    let mut y = 0;
    for (name, p) in user {
        let id = format!("User.{name}");
        let n = param_node(&id, name, p, [PARAMS_X, y]);
        y += height(&n) + 2;
        g.nodes.push(n);
    }
    for (c, stack) in Stack::ALL.into_iter().enumerate() {
        let (nodes, ghost, left): (Vec<Node>, bool, Vec<String>) = match stack {
            Stack::Lane(lane) => {
                let (es, ghost, left) = shown(lane_ref(own, lane), base.map(|b| lane_ref(b, lane)), ext);
                (es.iter().map(|(k, m, mark)| module_node(stack, k, m, mark, ghost)).collect(), ghost, left)
            }
            Stack::Renderers => {
                let (es, ghost, left) = shown(&own.renderers, base.map(|b| &b.renderers), ext);
                (es.iter().map(|(k, r, mark)| renderer_node(k, r, mark, ghost)).collect(), ghost, left)
            }
            Stack::On => {
                let (es, ghost, left) = shown(&own.on, base.map(|b| &b.on), ext);
                (es.iter().map(|(k, h, mark)| handler_node(k, h, mark, ghost)).collect(), ghost, left)
            }
        };
        let x = c as i32 * COLUMN;
        let badge = match (ghost, ext) {
            (true, _) if base.is_none() => format!("inherited from {} (not there)", own.extends),
            (true, _) => format!("inherited from {}", own.extends),
            (false, true) => format!("overrides {}", own.extends),
            (false, false) => String::new(),
        };
        let mut rows = vec![row("entries", nodes.len().to_string())];
        if !left.is_empty() {
            rows.push(row("not here", left.join(", ")));
        }
        let header = Node { id: stack.key().into(), title: stack.label().into(), badge, at: [x, 0], width: WIDE, colour: LIST_COLOUR, rows, fixed: true, ghost };
        let mut y = height(&header) + 2;
        g.nodes.push(header);
        for mut n in nodes {
            n.at = [x, y];
            y += height(&n) + 2;
            g.nodes.push(n);
        }
    }
    // the user parameters into the inputs bound to them; the events raised here to the
    // handlers here listening for them
    let mut links = vec![];
    let mut raises: Vec<(String, String)> = vec![];
    for stack in Stack::ALL.into_iter().take(4) {
        let Stack::Lane(lane) = stack else { continue };
        let list = if ext && lane_ref(own, lane).is_none() { base.map_or(&[][..], |b| b.lane(lane)) } else { own.lane(lane) };
        for (i, m) in list.iter().enumerate() {
            let id = format!("{}/{}", stack.key(), key(&m.id, i));
            for (input, v) in &m.inputs {
                if let Some(u) = reads_user(v).filter(|u| user.contains_key(u)) {
                    links.push(Link { from: PinRef::new(&format!("User.{u}"), "value"), to: PinRef::new(&id, &format!("in:{input}")) });
                }
                if m.def().and_then(|d| d.input(input)).is_some_and(|d| d.pin == VfxPin::Event) {
                    if let Value::String(ev) = v {
                        raises.push((id.clone(), ev.clone()));
                    }
                }
            }
        }
    }
    let on = if ext && own.on.is_none() { base.and_then(|b| b.on.as_deref()) } else { own.on.as_deref() };
    for (k, h) in on.unwrap_or(&[]).iter().enumerate() {
        if !h.from.is_empty() && h.from != own.id {
            continue;
        }
        for (from, _) in raises.iter().filter(|(_, ev)| *ev == h.event) {
            links.push(Link { from: PinRef::new(from, "raise"), to: PinRef::new(&format!("on/{}", key(&h.id, k)), "event") });
        }
    }
    g.links = links.into_iter().filter(|l| g.pin(&l.from).is_some() && g.pin(&l.to).is_some()).collect();
    g.notes = own.notes.iter().map(note).collect();
    g
}

/// Carries a change out on the record: whether it changed it, or why it can't be done. `graph`
/// is the view it was asked on (where its nodes were). A change refused may leave the record
/// half done: apply it to a copy and keep the copy only when it says it changed (`applied`).
pub(super) fn apply(doc: &mut Doc, place: &Place, graph: &Graph, edit: &Edit, content: &Content) -> Result<bool, String> {
    match edit {
        Edit::Canvas(i) => on_canvas(doc, place, graph, i, content),
        Edit::AddEmitter => {
            let Doc::System(s) = doc else { return Err("a shared emitter is one emitter".into()) };
            if s.emitters.len() >= content::VFX_MAX_EMITTERS {
                return Err(format!("a system has {} emitters at most", content::VFX_MAX_EMITTERS));
            }
            let id = (1..).map(|n| format!("emitter{n}")).find(|id| s.emitter(id).is_none()).unwrap_or_default();
            s.emitters.push(VfxEmitter { id, max_particles: Some(64), ..Default::default() });
            Ok(true)
        }
        Edit::AddModule(lane, name) => {
            let def = content::vfx_module(name).ok_or_else(|| format!("{name} isn't a module of the catalogue"))?;
            if !def.lanes.contains(lane) {
                return Err(format!("{name} doesn't stand in {}", Stack::Lane(*lane).label().to_lowercase()));
            }
            let id = fresh(doc, place, content, "m");
            let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
            let ext = e.extends.clone();
            writable(lane_mut(e, *lane), &ext)?.push(VfxModule { id, module: name.clone(), ..Default::default() });
            Ok(true)
        }
        Edit::AddRenderer(ty) => {
            let id = fresh(doc, place, content, "r");
            let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
            let ext = e.extends.clone();
            // a sprite or a mesh drawn with the built-in white picture until another is picked (the
            // check refuses one with none)
            let texture = if matches!(ty.as_str(), "sprite" | "mesh") { "#white".to_string() } else { String::new() };
            writable(&mut e.renderers, &ext)?.push(VfxRenderer { id, ty: ty.clone(), texture, ..Default::default() });
            Ok(true)
        }
        Edit::AddHandler => {
            let id = fresh(doc, place, content, "h");
            let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
            let ext = e.extends.clone();
            writable(&mut e.on, &ext)?.push(VfxHandler { id, ..Default::default() });
            Ok(true)
        }
        Edit::Override(stack) | Edit::Revert(stack) | Edit::Clear(stack) => {
            let op = match edit {
                Edit::Override(_) => Op::Override,
                Edit::Revert(_) => Op::Revert,
                _ => Op::Clear,
            };
            let base = place_base(doc, place, content);
            let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
            list_op(e, base.as_ref(), *stack, &op)
        }
        Edit::SetInput { node, input, value } => set_input(doc, place, node, input, value.clone()),
        Edit::SetField { node, field, value } => match doc {
            Doc::System(s) => set_field(s, node, field, value, content),
            Doc::Emitter(_) => Err("a shared emitter's own fields are in its JSON".into()),
        },
        Edit::Param(p) => match doc {
            Doc::System(s) => param(s, p),
            Doc::Emitter(_) => Err("a shared emitter has no user parameters: the systems extending it do".into()),
        },
    }
}

/// An input of the view's module, handler or renderer set or unwritten.
fn set_input(doc: &mut Doc, place: &Place, node: &str, input: &str, value: Option<Value>) -> Result<bool, String> {
    let list = node.split_once('/').map_or(node, |(l, _)| l);
    match Stack::parse(list) {
        Some(Stack::Lane(_)) => {
            let m = module_mut(doc, place, node)?;
            if m.inputs.get(input) == value.as_ref() {
                return Ok(false);
            }
            match value {
                Some(v) => {
                    m.inputs.insert(input.to_string(), v);
                }
                None => {
                    m.inputs.shift_remove(input);
                }
            }
            Ok(true)
        }
        Some(Stack::On) => {
            let h = handler_mut(doc, place, node)?;
            let v = value.as_ref().and_then(Value::as_str).unwrap_or("").to_string();
            let field = match input {
                "event" => &mut h.event,
                "from" => &mut h.from,
                _ => return Err(format!("a handler has no {input}")),
            };
            let changed = *field != v;
            *field = v;
            Ok(changed)
        }
        Some(Stack::Renderers) => {
            let r = renderer_mut(doc, place, node)?;
            let Ok(Value::Object(mut o)) = serde_json::to_value(&*r) else { return Err("a renderer reads as an object".into()) };
            if o.get(input) == value.as_ref() {
                return Ok(false);
            }
            match value {
                Some(v) => {
                    o.insert(input.to_string(), v);
                }
                None => {
                    o.shift_remove(input);
                }
            }
            *r = serde_json::from_value(Value::Object(o)).map_err(|e| format!("{input}: {e}"))?;
            Ok(true)
        }
        None => Err("it has no inputs".into()),
    }
}

/// A field of the system or of one of its emitters set, as its node shows it.
fn set_field(s: &mut VfxSystem, node: &str, field: &str, v: &Value, content: &Content) -> Result<bool, String> {
    let before = s.clone();
    if node == SYSTEM {
        match field {
            "duration" => s.duration = v.as_f64().ok_or("a number of seconds")?.clamp(0.0, content::VFX_MAX_SECONDS),
            "loop" => s.looping = v.as_bool().ok_or("yes or no")?,
            "seed" => s.seed = v.as_u64().ok_or("a whole number, 0 or more")?,
            // point or area; point (the default) left unwritten, a word as it is kept as written
            "placement" => {
                let to = v.as_str().filter(|p| content::VFX_PLACEMENTS.contains(p)).ok_or("point or area")?;
                if to != if s.is_area() { "area" } else { "point" } {
                    s.placement = if to == "point" { String::new() } else { to.to_string() };
                }
            }
            "distribute" => {
                let to = v.as_str().filter(|d| content::VFX_DISTRIBUTIONS.contains(d)).ok_or("random, grid, jittered or edge")?;
                if to != s.area.distribution() {
                    s.area.distribute = if to == "random" { String::new() } else { to.to_string() };
                }
            }
            "spacing" => s.area.spacing = v.as_f64().ok_or("a number of cells")?.max(AREA_LEAST),
            "jitter" => s.area.jitter = v.as_f64().ok_or("0 to 1")?.clamp(0.0, 1.0),
            "size" => {
                let side = |k: usize| v.get(k).and_then(Value::as_f64).map(|x| x.max(AREA_LEAST));
                s.area.size = [side(0).ok_or("its width and depth, in cells")?, side(1).ok_or("its width and depth, in cells")?];
            }
            _ => return Err(format!("a system's {field} isn't set here")),
        }
    } else {
        let e = s.emitters.iter_mut().find(|e| e.id == node).ok_or("no such emitter")?;
        match field {
            "particles" => e.max_particles = Some(v.as_u64().ok_or("a whole number")?.clamp(1, content::VFX_MAX_PARTICLES_EMITTER as u64) as u32),
            "extends" => {
                let to = v.as_str().unwrap_or("");
                if !to.is_empty() && content.emitters.get(to).is_none() {
                    return Err(format!("there's no shared emitter {to}"));
                }
                e.extends = to.to_string();
            }
            _ => return Err(format!("an emitter's {field} isn't set here")),
        }
    }
    Ok(*s != before)
}

/// Whether a user parameter's name is one (a letter, then letters, digits and _).
fn is_name(n: &str) -> bool {
    n.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Every value of the system a binding may stand in: its modules' inputs, its renderers' bindable
/// fields and other keys, its handlers' parameters passed down.
fn each_value(s: &mut VfxSystem, f: &mut dyn FnMut(&mut Value)) {
    for m in s.spawn.iter_mut().chain(s.update.iter_mut()) {
        m.inputs.values_mut().for_each(&mut *f);
    }
    for e in &mut s.emitters {
        for lane in [&mut e.spawn, &mut e.update, &mut e.particle_spawn, &mut e.particle_update] {
            for m in lane.iter_mut().flatten() {
                m.inputs.values_mut().for_each(&mut *f);
            }
        }
        for r in e.renderers.iter_mut().flatten() {
            for v in [&mut r.color, &mut r.intensity, &mut r.range].into_iter().flatten() {
                f(v);
            }
            r.extra.values_mut().for_each(&mut *f);
        }
        for a in e.on.iter_mut().flatten().flat_map(|h| h.actions.iter_mut()) {
            a.params.values_mut().for_each(&mut *f);
        }
    }
}

/// Where the system reads one of its user parameters (its own lists; a shared emitter's are its
/// own record's).
pub(super) fn param_uses(s: &VfxSystem, name: &str) -> Vec<String> {
    let mut s = s.clone();
    let mut n = 0;
    each_value(&mut s, &mut |v| n += usize::from(reads_user(v).as_deref() == Some(name)));
    let mut out = vec![];
    for e in &s.emitters {
        for m in VfxLane::EMITTER.into_iter().flat_map(|l| e.lane(l)) {
            out.extend(m.inputs.iter().filter(|(_, v)| reads_user(v).as_deref() == Some(name)).map(|(k, _)| format!("{}: {} {k}", e.id, m.module)));
        }
        for r in e.renderers.iter().flatten() {
            out.extend([("color", &r.color), ("intensity", &r.intensity), ("range", &r.range)].into_iter().filter(|(_, v)| v.as_ref().and_then(reads_user).as_deref() == Some(name)).map(|(k, _)| format!("{}: {} {k}", e.id, r.ty)));
        }
        for h in e.on.iter().flatten() {
            out.extend(h.actions.iter().flat_map(|a| a.params.iter()).filter(|(_, v)| reads_user(v).as_deref() == Some(name)).map(|(k, _)| format!("{}: on {} passes {k}", e.id, h.event)));
        }
    }
    if out.len() < n {
        out.push(format!("{} more", n - out.len()));
    }
    out
}

fn param(s: &mut VfxSystem, edit: &ParamEdit) -> Result<bool, String> {
    match edit {
        ParamEdit::Add => {
            if s.user.len() >= content::VFX_MAX_USER {
                return Err(format!("a system has {} user parameters at most", content::VFX_MAX_USER));
            }
            let name = (1..).map(|n| format!("Param{n}")).find(|n| !s.user.contains_key(n)).unwrap_or_default();
            s.user.insert(name, VfxParam { ty: "float".into(), default: json!(1.0), ..Default::default() });
            Ok(true)
        }
        ParamEdit::Rename(old, new) => {
            if old == new {
                return Ok(false);
            }
            if !is_name(new) {
                return Err(format!("{new}: a name starts with a letter and has letters, digits and _"));
            }
            if s.user.contains_key(new) {
                return Err(format!("there's a {new} already"));
            }
            let p = s.user.remove(old).ok_or_else(|| format!("there's no {old}"))?;
            s.user.insert(new.clone(), p);
            let (was, now) = (format!("User.{old}"), format!("User.{new}"));
            each_value(s, &mut |v| match VfxBind::read(v) {
                Ok(VfxBind::User(n)) if n == *old => *v = json!({ "user": new }),
                Ok(VfxBind::Attr(a)) if a == was => *v = json!({ "attr": now }),
                _ => {}
            });
            if let Some(at) = s.layout.remove(&was) {
                s.layout.insert(now, at);
            }
            Ok(true)
        }
        ParamEdit::Set(name, p) => match s.user.get_mut(name) {
            Some(x) if x != p => {
                *x = p.clone();
                Ok(true)
            }
            Some(_) => Ok(false),
            None => Err(format!("there's no {name}")),
        },
        ParamEdit::Delete(name) => {
            let uses = param_uses(s, name);
            if !uses.is_empty() {
                return Err(format!("{name} is read by {}: bind those to something else first", uses.join(", ")));
            }
            s.layout.remove(&format!("User.{name}"));
            Ok(s.user.remove(name).is_some())
        }
    }
}

/// Lines of the check by the node they're about, each with its pin (none: "").
pub(super) type OnNodes = BTreeMap<String, Vec<(String, String)>>;

/// The content check's words on the record as it is here (the shared emitters and the nested
/// systems as the content has them): every line, and those about a node of the view `place`, by
/// the node's id, each with the pin it's about (none: "").
pub(super) fn problems(doc: &Doc, place: &Place, graph: &Graph, content: &Content) -> (Vec<String>, OnNodes) {
    let shared = |id: &str| content.emitters.get(id).cloned();
    let lines = match doc {
        Doc::System(s) => s.problems(&shared, &|id: &str| if id == s.id { Some(s.user.clone()) } else { content.vfx.get(id).map(|x| x.user.clone()) }),
        Doc::Emitter(e) => e.problems(&shared, &|id: &str| content.vfx.get(id).map(|x| x.user.clone())),
    };
    let mut on = OnNodes::new();
    for line in &lines {
        if let (Some(node), pin) = node_of(doc, place, graph, line) {
            on.entry(node).or_default().push((pin, line.clone()));
        }
    }
    (lines, on)
}

/// The node of the view a line of the check is about (the system's own node, or the first list's
/// header, for what's about none of them), and its pin.
fn node_of(doc: &Doc, place: &Place, graph: &Graph, line: &str) -> (Option<String>, String) {
    let first = || graph.node(if *place == Place::System { SYSTEM } else { "spawn" }).map(|n| n.id.clone());
    let (path, _) = line.split_once(": ").filter(|(p, _)| !p.contains(' ')).unwrap_or(("", line));
    // the emitter the path is in, and the path in it
    let (emitter, rest) = match (doc, path.strip_prefix("emitters[")) {
        (Doc::System(s), Some(p)) => {
            let (k, rest) = p.split_once(']').unwrap_or((p, ""));
            let e = s.emitter(k).or_else(|| k.parse::<usize>().ok().and_then(|i| s.emitters.get(i)));
            (e.map(|e| e.id.clone()), rest.trim_start_matches('.'))
        }
        (Doc::Emitter(e), _) => (Some(e.id.clone()), path),
        (Doc::System(_), None) => (None, path),
    };
    let Place::Emitter(here) = place else {
        let user = path.strip_prefix("user.").map(|n| format!("User.{}", n.split(['.', '[']).next().unwrap_or(n)));
        return (user.or(emitter).filter(|id| graph.node(id).is_some()).or_else(first), String::new());
    };
    if emitter.as_deref() != Some(here.as_str()) {
        return (None, String::new());
    }
    let Some((list, after)) = rest.split_once('[') else { return (first(), String::new()) };
    // `<list>[<key>].<input>...`: the entry's node, the input's pin
    let (k, tail) = after.split_once(']').unwrap_or((after, ""));
    let input = tail.strip_prefix('.').map_or("", |t| t.split(['.', '[']).next().unwrap_or(t));
    let node = [format!("{list}/{k}"), format!("{list}/#{k}")].into_iter().find(|n| graph.node(n).is_some()).or_else(|| graph.node(list).map(|n| n.id.clone())).or_else(first);
    let pin = node.as_deref().and_then(|n| graph.node(n)).and_then(|n| n.pin(&format!("in:{input}"))).map(|p| p.id.clone());
    (node, pin.unwrap_or_default())
}

/// The emitter the view `place` shows (none for a system's own view).
pub(super) fn emitter_of<'a>(doc: &'a Doc, place: &Place) -> Option<&'a VfxEmitter> {
    match (doc, place) {
        (Doc::System(s), Place::Emitter(id)) => s.emitter(id),
        (Doc::Emitter(e), _) => Some(e),
        _ => None,
    }
}

/// The module a node of an emitter's view stands for, in a list the emitter writes, and its lane.
pub(super) fn module_of(doc: &Doc, place: &Place, node: &str) -> Option<(VfxLane, VfxModule)> {
    let (list, k) = node.split_once('/')?;
    let Some(Stack::Lane(lane)) = Stack::parse(list) else { return None };
    let e = emitter_of(doc, place)?;
    let i = index(e, None, Stack::Lane(lane), k)?;
    Some((lane, lane_ref(e, lane).as_ref()?.get(i)?.clone()))
}

/// A handler's or a renderer's node's entry as written (in a list the emitter writes), as JSON.
pub(super) fn entry_json(doc: &Doc, place: &Place, node: &str) -> Option<Value> {
    let (list, k) = node.split_once('/')?;
    let e = emitter_of(doc, place)?;
    match Stack::parse(list)? {
        Stack::Renderers => serde_json::to_value(e.renderers.as_ref()?.get(index(e, None, Stack::Renderers, k)?)?).ok(),
        Stack::On => serde_json::to_value(e.on.as_ref()?.get(index(e, None, Stack::On, k)?)?).ok(),
        Stack::Lane(_) => None,
    }
}

fn renderer_mut<'a>(doc: &'a mut Doc, place: &Place, node: &str) -> Result<&'a mut VfxRenderer, String> {
    let k = node.strip_prefix("renderers/").ok_or("not a renderer")?;
    let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
    let i = index(e, None, Stack::Renderers, k);
    let ext = e.extends.clone();
    let list = e.renderers.as_mut().ok_or_else(|| inherited(&ext))?;
    i.and_then(|i| list.get_mut(i)).ok_or_else(|| "no such renderer".into())
}

/// `apply` on a copy: the record changed, none when nothing changed, or why not (the record as
/// it was).
pub(super) fn applied(doc: &Doc, place: &Place, graph: &Graph, edit: &Edit, content: &Content) -> Result<Option<Doc>, String> {
    let mut next = doc.clone();
    Ok(apply(&mut next, place, graph, edit, content)?.then_some(next))
}

/// The emitter a view of `place` edits: one of the system's, or the shared one itself.
fn emitter_mut<'a>(doc: &'a mut Doc, place: &Place) -> Option<&'a mut VfxEmitter> {
    match (doc, place) {
        (Doc::System(s), Place::Emitter(id)) => s.emitters.iter_mut().find(|e| e.id == *id),
        (Doc::Emitter(e), _) => Some(e),
        _ => None,
    }
}

/// Where the notes drawn on the view go.
fn notes_mut<'a>(doc: &'a mut Doc, place: &Place) -> Option<&'a mut Vec<VfxNote>> {
    if *place == Place::System {
        return match doc {
            Doc::System(s) => Some(&mut s.notes),
            Doc::Emitter(e) => Some(&mut e.notes),
        };
    }
    emitter_mut(doc, place).map(|e| &mut e.notes)
}

/// The shared emitter the view's emitter extends, as the content has it.
fn place_base(doc: &Doc, place: &Place, content: &Content) -> Option<VfxEmitter> {
    let e = match (doc, place) {
        (Doc::System(s), Place::Emitter(id)) => s.emitter(id)?,
        (Doc::Emitter(e), _) => e,
        _ => return None,
    };
    content.emitters.get(&e.extends).filter(|_| e.is_extending()).cloned()
}

fn inherited(extends: &str) -> String {
    format!("inherited from {extends}: override it first")
}

/// A list to change: written (an emitter that extends nothing writes an empty one now), or why
/// not (it's inherited).
fn writable<'a, T>(own: &'a mut Option<Vec<T>>, extends: &str) -> Result<&'a mut Vec<T>, String> {
    if own.is_none() && !extends.is_empty() {
        return Err(inherited(extends));
    }
    Ok(own.get_or_insert_with(Vec::new))
}

/// Every id of the record's modules, renderers and handlers, and the shared emitter's the view's
/// emitter extends: a new one takes the first `<prefix><n>` free.
fn fresh(doc: &Doc, place: &Place, content: &Content, prefix: &str) -> String {
    fn of(e: &VfxEmitter, out: &mut BTreeSet<String>) {
        for l in VfxLane::EMITTER {
            out.extend(e.lane(l).iter().map(|m| m.id.clone()));
        }
        out.extend(e.renderers.iter().flatten().map(|r| r.id.clone()));
        out.extend(e.on.iter().flatten().map(|h| h.id.clone()));
    }
    let mut taken = BTreeSet::new();
    match doc {
        Doc::System(s) => {
            taken.extend(s.spawn.iter().chain(&s.update).map(|m| m.id.clone()));
            s.emitters.iter().for_each(|e| of(e, &mut taken));
        }
        Doc::Emitter(e) => of(e, &mut taken),
    }
    if let Some(b) = place_base(doc, place, content) {
        of(&b, &mut taken);
    }
    (1..).map(|n| format!("{prefix}{n}")).find(|id| !taken.contains(id)).unwrap_or_default()
}

/// What's done to one of an emitter's lists.
enum Op {
    Override,
    Revert,
    Clear,
    /// an entry moved from a place to another (counted without it)
    Move(usize, usize),
    Remove(Vec<usize>),
}

fn list_op(e: &mut VfxEmitter, base: Option<&VfxEmitter>, stack: Stack, op: &Op) -> Result<bool, String> {
    let ext = e.extends.clone();
    match stack {
        Stack::Lane(l) => op_on(lane_mut(e, l), base.map(|b| lane_ref(b, l)), &ext, op),
        Stack::Renderers => op_on(&mut e.renderers, base.map(|b| &b.renderers), &ext, op),
        Stack::On => op_on(&mut e.on, base.map(|b| &b.on), &ext, op),
    }
}

fn op_on<T: Clone>(own: &mut Option<Vec<T>>, theirs: Option<&Option<Vec<T>>>, extends: &str, op: &Op) -> Result<bool, String> {
    match op {
        Op::Override | Op::Revert if extends.is_empty() => Err("it extends no shared emitter".into()),
        Op::Override if own.is_some() => Ok(false),
        Op::Override => {
            *own = Some(theirs.and_then(Option::clone).unwrap_or_default());
            Ok(true)
        }
        Op::Revert => Ok(own.take().is_some()),
        Op::Clear if own.as_ref().is_some_and(Vec::is_empty) => Ok(false),
        Op::Clear => {
            *own = Some(vec![]);
            Ok(true)
        }
        Op::Move(..) | Op::Remove(_) => {
            let Some(list) = own.as_mut() else { return if extends.is_empty() { Ok(false) } else { Err(inherited(extends)) } };
            match op {
                Op::Move(from, to) => {
                    if *from >= list.len() || from == to {
                        return Ok(false);
                    }
                    let it = list.remove(*from);
                    list.insert((*to).min(list.len()), it);
                    Ok(true)
                }
                Op::Remove(at) => {
                    let mut at: Vec<usize> = at.iter().copied().filter(|&i| i < list.len()).collect();
                    at.sort_unstable();
                    at.dedup();
                    for i in at.iter().rev() {
                        list.remove(*i);
                    }
                    Ok(!at.is_empty())
                }
                _ => Ok(false),
            }
        }
    }
}

/// Where an entry is in its list as the view shows it (written, else the shared emitter's).
fn index(e: &VfxEmitter, base: Option<&VfxEmitter>, stack: Stack, k: &str) -> Option<usize> {
    fn find<T: Entry>(list: Option<&[T]>, k: &str) -> Option<usize> {
        let list = list.unwrap_or(&[]);
        match k.strip_prefix('#') {
            Some(i) => i.parse().ok().filter(|&i| i < list.len()),
            None => list.iter().position(|t| t.entry_id() == k),
        }
    }
    match stack {
        Stack::Lane(l) => find(lane_ref(e, l).as_deref().or(base.and_then(|b| lane_ref(b, l).as_deref())), k),
        Stack::Renderers => find(e.renderers.as_deref().or(base.and_then(|b| b.renderers.as_deref())), k),
        Stack::On => find(e.on.as_deref().or(base.and_then(|b| b.on.as_deref())), k),
    }
}

fn on_canvas(doc: &mut Doc, place: &Place, graph: &Graph, i: &Intent, content: &Content) -> Result<bool, String> {
    match i {
        Intent::Move { items, by } => moved(doc, place, graph, items, *by, content),
        Intent::Link(l) => link(doc, place, l),
        Intent::Unlink(l) => unlink(doc, place, l),
        Intent::Delete(items) => delete(doc, place, items, content),
        Intent::AddNote(n) => {
            let notes = notes_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
            if notes.iter().any(|x| x.id == n.id) {
                return Ok(false);
            }
            notes.push(record_note(n));
            Ok(true)
        }
        Intent::EditNote { id, text } => match notes_mut(doc, place).and_then(|n| n.iter_mut().find(|n| n.id == *id)) {
            Some(n) if n.text != *text => {
                n.text = text.clone();
                Ok(true)
            }
            _ => Ok(false),
        },
        Intent::ResizeNote { id, size } => match notes_mut(doc, place).and_then(|n| n.iter_mut().find(|n| n.id == *id && n.size != [0, 0])) {
            Some(n) => {
                let size = [size[0].max(4), size[1].max(4)];
                let changed = n.size != size;
                n.size = size;
                Ok(changed)
            }
            None => Ok(false),
        },
        Intent::Open(_) | Intent::Undo | Intent::Redo => Ok(false),
    }
}

/// Nodes and notes moved: in the system's view, each node's place kept in its `layout`; in an
/// emitter's, a node of a list moved in it (or a module to another lane it may stand in).
fn moved(doc: &mut Doc, place: &Place, graph: &Graph, items: &[Item], by: [i32; 2], content: &Content) -> Result<bool, String> {
    if by == [0, 0] {
        return Ok(false);
    }
    let mut changed = false;
    if let Some(notes) = notes_mut(doc, place) {
        for n in notes.iter_mut().filter(|n| items.contains(&Item::Note(n.id.clone()))) {
            n.at = [n.at[0] + by[0], n.at[1] + by[1]];
            changed = true;
        }
    }
    let nodes: Vec<&Node> = items.iter().filter_map(|i| if let Item::Node(id) = i { graph.node(id) } else { None }).collect();
    if *place == Place::System {
        if let Doc::System(s) = doc {
            for n in nodes {
                let at = [n.at[0] + by[0], n.at[1] + by[1]];
                if s.layout.get(&n.id) != Some(&at) {
                    s.layout.insert(n.id.clone(), at);
                    changed = true;
                }
            }
        }
        return Ok(changed);
    }
    match nodes.into_iter().find(|n| n.id.contains('/')) {
        Some(n) => Ok(restack(doc, place, graph, n, by, content)? || changed),
        None => Ok(changed),
    }
}

/// A node of an emitter's list let go `by` from where it was: moved in its list to where it
/// lands among the others, or (a module) to the lane under it, when it may stand there.
fn restack(doc: &mut Doc, place: &Place, graph: &Graph, n: &Node, by: [i32; 2], content: &Content) -> Result<bool, String> {
    let (from_key, k) = n.id.split_once('/').ok_or("not in a list")?;
    let from = Stack::parse(from_key).ok_or("not in a list")?;
    let column = ((n.at[0] + by[0]) as f32 / COLUMN as f32).round().clamp(0.0, (Stack::ALL.len() - 1) as f32) as usize;
    let to = match (from, Stack::ALL[column]) {
        (Stack::Lane(_), to @ Stack::Lane(_)) => to,
        _ => from,
    };
    let y = n.rect().center().y + by[1] as f32 * GRID;
    let at = graph.nodes.iter().filter(|m| m.id != n.id && m.id.split_once('/').is_some_and(|(s, _)| s == to.key()) && m.rect().center().y < y).count();
    let base = place_base(doc, place, content);
    let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
    let i = index(e, base.as_ref(), from, k).ok_or("it's no longer there")?;
    let (Stack::Lane(lf), Stack::Lane(lt)) = (from, to) else { return list_op(e, base.as_ref(), from, &Op::Move(i, at)) };
    if lf == lt {
        return list_op(e, base.as_ref(), from, &Op::Move(i, at));
    }
    let ext = e.extends.clone();
    let m = writable(lane_mut(e, lf), &ext)?.get(i).cloned().ok_or("it's no longer there")?;
    match m.def() {
        Some(def) if def.lanes.contains(&lt) => {}
        Some(_) => return Err(format!("{} doesn't stand in {}", m.module, Stack::Lane(lt).label().to_lowercase())),
        None => return Err(format!("{} isn't in the catalogue: it stays in its lane", m.module)),
    }
    writable(lane_mut(e, lt), &ext)?;
    writable(lane_mut(e, lf), &ext)?.remove(i);
    let list = writable(lane_mut(e, lt), &ext)?;
    list.insert(at.min(list.len()), m);
    Ok(true)
}

/// The action a nested system's node stands for (`<emitter>.<handler>.<action>`), in a list
/// the system writes.
fn nested_action<'a>(s: &'a mut VfxSystem, node: &str) -> Result<&'a mut VfxAction, String> {
    let mut parts = node.splitn(3, '.');
    let (Some(e), Some(h), Some(j)) = (parts.next(), parts.next(), parts.next()) else { return Err("no such action".into()) };
    let j: usize = j.parse().map_err(|_| "no such action")?;
    let e = s.emitters.iter_mut().find(|x| x.id == e).ok_or("no such emitter")?;
    let ext = e.extends.clone();
    let on = e.on.as_mut().ok_or_else(|| inherited(&ext))?;
    let k = match h.strip_prefix('#') {
        Some(k) => k.parse().ok(),
        None => on.iter().position(|x| x.id == h),
    };
    k.and_then(|k| on.get_mut(k)).and_then(|h| h.actions.get_mut(j)).ok_or_else(|| "no such action".into())
}

/// A handler of an emitter's, by its place in the list the system's view shows, in a list the
/// emitter writes.
fn handler_at<'a>(s: &'a mut VfxSystem, emitter: &str, k: &str) -> Result<&'a mut VfxHandler, String> {
    let k: usize = k.parse().map_err(|_| "no such handler")?;
    let e = s.emitters.iter_mut().find(|x| x.id == emitter).ok_or("no such emitter")?;
    let ext = e.extends.clone();
    e.on.as_mut().ok_or_else(|| inherited(&ext))?.get_mut(k).ok_or_else(|| "no such handler".into())
}

/// A module or a handler of the view's emitter, by its node's id, in a list the emitter writes.
fn module_mut<'a>(doc: &'a mut Doc, place: &Place, node: &str) -> Result<&'a mut VfxModule, String> {
    let (s, k) = node.split_once('/').ok_or("not a module")?;
    let Some(Stack::Lane(lane)) = Stack::parse(s) else { return Err("not a module".into()) };
    let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
    let i = index(e, None, Stack::Lane(lane), k);
    let ext = e.extends.clone();
    let list = lane_mut(e, lane).as_mut().ok_or_else(|| inherited(&ext))?;
    i.and_then(|i| list.get_mut(i)).ok_or_else(|| "no such module".into())
}

fn handler_mut<'a>(doc: &'a mut Doc, place: &Place, node: &str) -> Result<&'a mut VfxHandler, String> {
    let k = node.strip_prefix("on/").ok_or("not a handler")?;
    let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
    let i = index(e, None, Stack::On, k);
    let ext = e.extends.clone();
    let list = e.on.as_mut().ok_or_else(|| inherited(&ext))?;
    i.and_then(|i| list.get_mut(i)).ok_or_else(|| "no such handler".into())
}

/// A link made: an event raised to a handler (it listens for it, from that emitter), an action
/// to a nested system (it spawns that one), a user parameter into a nested system's parameter
/// or a module's input (bound to it).
fn link(doc: &mut Doc, place: &Place, l: &Link) -> Result<bool, String> {
    let (from, to) = (l.from.pin.as_str(), l.to.pin.as_str());
    let user = l.from.node.strip_prefix("User.").filter(|_| from == "value");
    if *place == Place::System {
        let Doc::System(s) = doc else { return Ok(false) };
        if let (Some(ev), Some(k)) = (from.strip_prefix("raise:"), to.strip_prefix("on:")) {
            let h = handler_at(s, &l.to.node, k)?;
            if h.event == ev && h.from == l.from.node {
                return Ok(false);
            }
            (h.event, h.from) = (ev.to_string(), l.from.node.clone());
            return Ok(true);
        }
        if let (Some(kj), "system") = (from.strip_prefix("do:"), to) {
            let target = nested_action(s, &l.to.node)?.system.clone();
            let (k, j) = kj.split_once('.').ok_or("no such action")?;
            let j: usize = j.parse().map_err(|_| "no such action")?;
            let a = handler_at(s, &l.from.node, k)?.actions.get_mut(j).ok_or("no such action")?;
            if a.system == target {
                return Ok(false);
            }
            a.system = target;
            return Ok(true);
        }
        if let (Some(user), Some(p)) = (user, to.strip_prefix("param:")) {
            let v = json!({ "user": user });
            let a = nested_action(s, &l.to.node)?;
            if a.params.get(p) == Some(&v) {
                return Ok(false);
            }
            a.params.insert(p.to_string(), v);
            return Ok(true);
        }
        return Err("those don't link".into());
    }
    if let (Some(user), Some(input)) = (user, to.strip_prefix("in:")) {
        let v = json!({ "user": user });
        let m = module_mut(doc, place, &l.to.node)?;
        if m.inputs.get(input) == Some(&v) {
            return Ok(false);
        }
        m.inputs.insert(input.to_string(), v);
        return Ok(true);
    }
    if from == "raise" && to == "event" {
        let raiser = module_mut(doc, place, &l.from.node).ok().and_then(|m| m.inputs.get("event").and_then(Value::as_str).map(str::to_string));
        let ev = raiser.ok_or("it raises no event yet: name it first")?;
        let own = emitter_mut(doc, place).map(|e| e.id.clone()).unwrap_or_default();
        let h = handler_mut(doc, place, &l.to.node)?;
        if h.event == ev && h.from == own {
            return Ok(false);
        }
        (h.event, h.from) = (ev, own);
        return Ok(true);
    }
    Err("those don't link".into())
}

const BY_NAME: &str = "a handler listens for its event by name: change the name, or delete the handler";

/// A link taken off: a binding goes (the input back to its default), an event or an action
/// can't be (the record says them by name).
fn unlink(doc: &mut Doc, place: &Place, l: &Link) -> Result<bool, String> {
    if l.from.pin.starts_with("raise") {
        return Err(BY_NAME.into());
    }
    if l.from.pin.starts_with("do:") {
        return Err("an action spawns a system: link it to another, or delete the handler".into());
    }
    if *place == Place::System {
        let (Doc::System(s), Some(p)) = (doc, l.to.pin.strip_prefix("param:")) else { return Ok(false) };
        return Ok(nested_action(s, &l.to.node)?.params.remove(p).is_some());
    }
    match l.to.pin.strip_prefix("in:") {
        Some(input) => Ok(module_mut(doc, place, &l.to.node)?.inputs.shift_remove(input).is_some()),
        None => Ok(false),
    }
}

/// Deleted: links (as taken off), notes, an emitter in the system's view (its places in the
/// layout with it), entries of the lists in an emitter's.
fn delete(doc: &mut Doc, place: &Place, items: &[Item], content: &Content) -> Result<bool, String> {
    let mut changed = false;
    let mut refused = vec![];
    for l in items.iter().filter_map(|i| if let Item::Link(l) = i { Some(l) } else { None }) {
        match unlink(doc, place, l) {
            Ok(c) => changed |= c,
            Err(e) => refused.push(e),
        }
    }
    if let Some(notes) = notes_mut(doc, place) {
        let n = notes.len();
        notes.retain(|x| !items.contains(&Item::Note(x.id.clone())));
        changed |= notes.len() != n;
    }
    let nodes: Vec<&str> = items.iter().filter_map(|i| if let Item::Node(id) = i { Some(id.as_str()) } else { None }).collect();
    if *place == Place::System {
        if let Doc::System(s) = doc {
            let gone: Vec<String> = nodes.into_iter().filter(|id| s.emitter(id).is_some()).map(str::to_string).collect();
            for id in gone {
                s.emitters.retain(|e| e.id != id);
                let inside = format!("{id}.");
                s.layout.retain(|k, _| *k != id && !k.starts_with(&inside));
                changed = true;
            }
        }
    } else {
        let base = place_base(doc, place, content);
        let e = emitter_mut(doc, place).ok_or(NOT_AN_EMITTER)?;
        for stack in Stack::ALL {
            let at: Vec<usize> = nodes.iter().filter_map(|id| id.split_once('/').filter(|(s, _)| *s == stack.key()).and_then(|(_, k)| index(e, base.as_ref(), stack, k))).collect();
            if at.is_empty() {
                continue;
            }
            match list_op(e, base.as_ref(), stack, &Op::Remove(at)) {
                Ok(c) => changed |= c,
                Err(x) => refused.push(x),
            }
        }
    }
    match refused.first() {
        Some(why) if !changed => Err(why.clone()),
        _ => Ok(changed),
    }
}

/// The system a nested system's node in a system's view stands for.
pub(super) fn nested_system(doc: &Doc, node: &str, content: &Content) -> Option<String> {
    let Doc::System(s) = doc else { return None };
    let mut parts = node.splitn(3, '.');
    let (e, h, j) = (parts.next()?, parts.next()?, parts.next()?.parse::<usize>().ok()?);
    let p = played(s.emitter(e)?, content);
    let on = p.on.as_deref()?;
    let k = match h.strip_prefix('#') {
        Some(k) => k.parse().ok()?,
        None => on.iter().position(|x| x.id == h)?,
    };
    Some(on.get(k)?.actions.get(j)?.system.clone()).filter(|s| !s.is_empty())
}

/// The shared emitter the view's emitter extends, if it does.
pub(super) fn shared_of(doc: &Doc, place: &Place) -> Option<String> {
    let e = match (doc, place) {
        (Doc::System(s), Place::Emitter(id)) => s.emitter(id)?,
        (Doc::Emitter(e), _) => e,
        _ => return None,
    };
    e.is_extending().then(|| e.extends.clone())
}

/// The record's text read back (the JSON tab's Apply): the record it now is, none when it's as
/// it was, or why not: text that isn't the record's JSON (where it goes wrong), another id, or a
/// problem the content check finds that the record as it is hasn't.
pub(super) fn json_applied(doc: &Doc, text: &str, content: &Content) -> Result<Option<Doc>, String> {
    let read = match doc {
        Doc::System(_) => serde_json::from_str::<VfxSystem>(text).map(Doc::System),
        Doc::Emitter(_) => serde_json::from_str::<VfxEmitter>(text).map(Doc::Emitter),
    }
    .map_err(|e| e.to_string())?;
    let id = |d: &Doc| match d {
        Doc::System(s) => s.id.clone(),
        Doc::Emitter(e) => e.id.clone(),
    };
    if id(&read) != id(doc) {
        return Err(format!("its id is {}: a record isn't renamed by its text", id(doc)));
    }
    if read == *doc {
        return Ok(None);
    }
    let had: BTreeSet<String> = problems(doc, &Place::System, &Graph::default(), content).0.into_iter().collect();
    let new: Vec<String> = problems(&read, &Place::System, &Graph::default(), content).0.into_iter().filter(|p| !had.contains(p)).collect();
    if !new.is_empty() {
        return Err(format!("the content check finds {}", new.join("; ")));
    }
    Ok(Some(read))
}

/// The lists of the view's emitter that are the shared emitter's (inherited, read only).
pub(super) fn inherited_lists(doc: &Doc, place: &Place) -> Vec<Stack> {
    let e = match (doc, place) {
        (Doc::System(s), Place::Emitter(id)) => s.emitter(id),
        (Doc::Emitter(e), _) => Some(e),
        _ => None,
    };
    let Some(e) = e.filter(|e| e.is_extending()) else { return vec![] };
    Stack::ALL
        .into_iter()
        .filter(|s| match s {
            Stack::Lane(l) => lane_ref(e, *l).is_none(),
            Stack::Renderers => e.renderers.is_none(),
            Stack::On => e.on.is_none(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapedit::vfx_graph::undo::UndoStack;
    use content::Space;

    fn content() -> Content {
        let mut c = Content::default();
        let shared: VfxEmitter = serde_json::from_value(json!({
            "id": "embers", "name": "Embers", "max_particles": 64,
            "particle_update": [{ "id": "m1", "module": "drag", "amount": 0.5 }, { "id": "m2", "module": "gravity", "accel": -4.0 }],
            "renderers": [{ "id": "r1", "type": "sprite", "texture": "fx/spark.png", "glow": 2.0 }]
        }))
        .unwrap();
        c.emitters.put(shared, Space::Content);
        let pop: VfxSystem = serde_json::from_value(json!({ "id": "pop", "name": "Pop", "duration": 0.5, "user": { "Tint": { "type": "color", "default": "#ffffff" } }, "emitters": [] })).unwrap();
        c.vfx.put(pop, Space::Content);
        c.vfx.put(campfire(), Space::Content);
        c
    }

    /// A system with a parameter, an emitter raising an event, one extending the shared embers
    /// and listening for it (spawning `pop` with the parameter passed down), and its layout.
    fn campfire() -> VfxSystem {
        serde_json::from_value(json!({
            "id": "campfire", "name": "Campfire", "duration": 2.0,
            "user": { "Heat": { "type": "float", "default": 1.0 }, "Tint": { "type": "color", "default": "#ff8000" } },
            "emitters": [
                {
                    "id": "flame", "max_particles": 32,
                    "update": [{ "id": "m3", "module": "spawn_rate", "per_second": { "user": "Heat" } }],
                    "particle_spawn": [{ "id": "m4", "module": "initial_lifetime", "seconds": 0.8 }, { "id": "m5", "module": "initial_size", "size": 0.2 }],
                    "particle_update": [{ "id": "m6", "module": "emit_on_death", "event": "Gone" }]
                },
                {
                    "id": "sparks", "extends": "embers",
                    "on": [{ "id": "h1", "event": "Gone", "do": [{ "action": "spawn_system", "system": "pop", "params": { "Tint": { "user": "Tint" } } }] }]
                }
            ],
            "layout": { "System": [-4, 2], "flame": [40, 0] }
        }))
        .unwrap()
    }

    fn system() -> Doc {
        Doc::System(campfire())
    }

    fn ids(g: &Graph) -> Vec<&str> {
        g.nodes.iter().map(|n| n.id.as_str()).collect()
    }

    fn link(from: (&str, &str), to: (&str, &str)) -> Link {
        Link { from: PinRef::new(from.0, from.1), to: PinRef::new(to.0, to.1) }
    }

    /// Applied as the panel applies it: on a copy, one Undo step when it changed.
    fn step(doc: &mut Doc, undo: &mut UndoStack<Doc>, place: &Place, edit: Edit, c: &Content) -> Result<bool, String> {
        let g = view(doc, place, c);
        match applied(doc, place, &g, &edit, c)? {
            Some(next) => {
                undo.push(std::mem::replace(doc, next));
                Ok(true)
            }
            None => Ok(false),
        }
    }

    #[test]
    fn a_systems_view_shows_its_parameters_emitters_events_and_nested_systems() {
        let c = content();
        let g = view(&system(), &Place::System, &c);
        assert_eq!(ids(&g), ["System", "User.Heat", "User.Tint", "flame", "sparks", "sparks.h1.0"]);
        assert_eq!((g.node("System").unwrap().at, g.node("flame").unwrap().at), ([-4, 2], [40, 0]), "placed by the layout");
        let sparks = g.node("sparks").unwrap();
        assert_eq!(sparks.badge, "extends embers");
        assert!(sparks.rows.iter().any(|r| r.label == "Particle update" && r.value == "inherited: drag, gravity"));
        assert!(g.links.contains(&link(("flame", "raise:Gone"), ("sparks", "on:0"))), "the event to the handler listening for it");
        assert!(g.links.contains(&link(("sparks", "do:0.0"), ("sparks.h1.0", "system"))), "the action to the system it spawns");
        assert!(g.links.contains(&link(("User.Tint", "value"), ("sparks.h1.0", "param:Tint"))), "the parameter passed down");
        assert_eq!(g.links.len(), 3);
        let nested = g.node("sparks.h1.0").unwrap();
        assert_eq!((nested.title.as_str(), nested.badge.as_str()), ("Pop", "nested system"));
        assert_eq!(g.pin(&PinRef::new("sparks.h1.0", "param:Tint")).unwrap().0.ty, "color");
    }

    #[test]
    fn moves_go_into_the_layout_and_undo_gives_the_same_bytes() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let before = doc.text();
        let moved = Edit::Canvas(Intent::Move { items: vec![Item::Node("sparks".into()), Item::Node("User.Heat".into())], by: [3, -2] });
        let was = view(&doc, &Place::System, &c).node("sparks").unwrap().at;
        assert_eq!(step(&mut doc, &mut undo, &Place::System, moved, &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!(s.layout.get("sparks"), Some(&[was[0] + 3, was[1] - 2]));
        assert!(s.layout.contains_key("User.Heat"));
        assert_eq!(view(&doc, &Place::System, &c).node("sparks").unwrap().at, [was[0] + 3, was[1] - 2], "drawn where it was left");
        // read back from its text, the same graph: the layout is the record's
        let again = Doc::System(serde_json::from_str(&doc.text()).unwrap());
        assert_eq!(view(&again, &Place::System, &c), view(&doc, &Place::System, &c));
        undo.undo(&mut doc);
        assert_eq!(doc.text(), before);
    }

    #[test]
    fn a_script_of_edits_undone_gives_the_record_back_byte_for_byte() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let before = doc.text();
        let sys = Place::System;
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::AddEmitter, &c), Ok(true));
        let new = Place::Emitter("emitter1".into());
        // every module of the catalogue in every lane it may stand in, a renderer, a handler
        let mut added = 0;
        for def in content::VFX_CATALOGUE {
            for lane in def.lanes.iter().filter(|l| !l.is_system()) {
                assert_eq!(step(&mut doc, &mut undo, &new, Edit::AddModule(*lane, def.name.into()), &c), Ok(true), "{} in {lane:?}", def.name);
                added += 1;
            }
        }
        assert!(step(&mut doc, &mut undo, &new, Edit::AddModule(VfxLane::Spawn, "drag".into()), &c).is_err(), "not where the catalogue says it stands");
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::AddRenderer("sprite".into()), &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!(s.emitter("emitter1").unwrap().renderers.as_ref().unwrap()[0].texture, "#white", "a sprite added draws, as the check wants");
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::AddHandler, &c), Ok(true));
        let g = view(&doc, &new, &c);
        assert_eq!(g.nodes.iter().filter(|n| n.id.contains('/')).count(), added + 2);
        // a parameter bound to an input and taken off again; a module moved down its lane; one deleted
        let rate = g.nodes.iter().find(|n| n.title == "spawn_rate").unwrap().id.clone();
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::Canvas(Intent::Link(link(("User.Heat", "value"), (&rate, "in:per_second")))), &c), Ok(true));
        assert_eq!(view(&doc, &new, &c).links.len(), 1);
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::Canvas(Intent::Unlink(link(("User.Heat", "value"), (&rate, "in:per_second")))), &c), Ok(true));
        let first = view(&doc, &new, &c).nodes.iter().find(|n| n.id.starts_with("particle_update/")).unwrap().id.clone();
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::Canvas(Intent::Move { items: vec![Item::Node(first.clone())], by: [0, 14] }), &c), Ok(true));
        let order = |doc: &Doc| view(doc, &new, &c).nodes.iter().filter(|n| n.id.starts_with("particle_update/")).map(|n| n.id.clone()).collect::<Vec<_>>();
        assert_ne!(order(&doc)[0], first, "moved down its lane");
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::Canvas(Intent::Delete(vec![Item::Node(first.clone())])), &c), Ok(true));
        assert!(!order(&doc).contains(&first));
        // notes on the emitter's view and the system's
        let note = Note { id: "group1".into(), text: "Sparks".into(), at: [0, -4], size: [20, 10], colour: [90, 120, 170] };
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::Canvas(Intent::AddNote(note.clone())), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &new, Edit::Canvas(Intent::ResizeNote { id: "group1".into(), size: [24, 12] }), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::Canvas(Intent::AddNote(Note { size: [0, 0], ..note.clone() })), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::Canvas(Intent::EditNote { id: "group1".into(), text: "Fire".into() }), &c), Ok(true));
        assert_eq!(view(&doc, &new, &c).notes[0].size, [24, 12]);
        assert_eq!(view(&doc, &sys, &c).notes[0].text, "Fire");
        // what's written reads back the same at every step
        let text = doc.text();
        assert_eq!(Doc::System(serde_json::from_str(&text).unwrap()), doc);
        while undo.undo(&mut doc) {}
        assert_eq!(doc, system());
        assert_eq!(doc.text(), before, "the same bytes");
    }

    #[test]
    fn unknown_fields_survive_an_edit() {
        let c = content();
        let mut v = serde_json::to_value(campfire()).unwrap();
        v["ambience"] = json!("warm");
        v["emitters"][0]["trail"] = json!(true);
        v["emitters"][1]["on"][0]["priority"] = json!(2);
        v["emitters"][1]["on"][0]["do"][0]["delay"] = json!(0.5);
        v["user"]["Heat"]["unit"] = json!("K");
        let s: VfxSystem = serde_json::from_value(v).unwrap();
        let (mut doc, mut undo) = (Doc::System(s), UndoStack::default());
        let before = doc.text();
        step(&mut doc, &mut undo, &Place::System, Edit::Canvas(Intent::Move { items: vec![Item::Node("flame".into())], by: [1, 1] }), &c).unwrap();
        let after = doc.text();
        for k in ["\"ambience\": \"warm\"", "\"trail\": true", "\"priority\": 2", "\"delay\": 0.5", "\"unit\": \"K\""] {
            assert!(after.contains(k), "{k} kept");
        }
        let changed: Vec<(&str, &str)> = before.lines().zip(after.lines()).filter(|(a, b)| a != b).collect();
        assert_eq!((before.lines().count(), changed.len()), (after.lines().count(), 1), "only the layout: {changed:?}");
        assert!(changed[0].0.contains("\"flame\": [40, 0]") && changed[0].1.contains("\"flame\": [41, 1]"), "{changed:?}");
    }

    #[test]
    fn an_inherited_emitter_shows_the_shared_lists_read_only_until_overridden() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let before = doc.text();
        let sparks = Place::Emitter("sparks".into());
        let g = view(&doc, &sparks, &c);
        let header = g.node("particle_update").unwrap();
        assert!(header.ghost && header.badge == "inherited from embers");
        assert!(g.node("particle_update/m1").unwrap().ghost && g.node("renderers/r1").unwrap().ghost);
        assert_eq!(g.node("on").unwrap().badge, "overrides embers", "its handlers are its own");
        assert_eq!(inherited_lists(&doc, &sparks).iter().map(|s| s.key()).collect::<Vec<_>>(), ["spawn", "update", "particle_spawn", "particle_update", "renderers"]);
        // read only: not moved, deleted or bound
        let down = Edit::Canvas(Intent::Move { items: vec![Item::Node("particle_update/m1".into())], by: [0, 12] });
        assert_eq!(step(&mut doc, &mut undo, &sparks, down.clone(), &c), Err("inherited from embers: override it first".into()));
        assert!(step(&mut doc, &mut undo, &sparks, Edit::Canvas(Intent::Delete(vec![Item::Node("particle_update/m2".into())])), &c).is_err());
        // overridden: the shared lane copied with its ids; then changed, added to and left out of
        assert_eq!(step(&mut doc, &mut undo, &sparks, Edit::Override(Stack::Lane(VfxLane::ParticleUpdate)), &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!(s.emitter("sparks").unwrap().particle_update, c.emitters.get("embers").unwrap().particle_update);
        assert_eq!(view(&doc, &sparks, &c).node("particle_update").unwrap().badge, "overrides embers");
        assert_eq!(step(&mut doc, &mut undo, &sparks, Edit::Canvas(Intent::Link(link(("User.Heat", "value"), ("particle_update/m1", "in:amount")))), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sparks, Edit::AddModule(VfxLane::ParticleUpdate, "wind".into()), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sparks, Edit::Canvas(Intent::Delete(vec![Item::Node("particle_update/m2".into())])), &c), Ok(true));
        let g = view(&doc, &sparks, &c);
        assert_eq!(g.node("particle_update/m1").unwrap().badge, "changed");
        let wind = g.nodes.iter().find(|n| n.title == "wind").unwrap();
        assert_eq!((wind.badge.as_str(), wind.ghost), ("added", false));
        assert!(g.node("particle_update").unwrap().rows.iter().any(|r| r.label == "not here" && r.value == "m2"));
        assert!(g.links.contains(&link(("User.Heat", "value"), ("particle_update/m1", "in:amount"))));
        // given back to the shared emitter: the record as it was
        assert_eq!(step(&mut doc, &mut undo, &sparks, Edit::Revert(Stack::Lane(VfxLane::ParticleUpdate)), &c), Ok(true));
        assert_eq!(doc.text(), before);
        // cleared: nothing, and nothing inherited
        assert_eq!(step(&mut doc, &mut undo, &sparks, Edit::Clear(Stack::Renderers), &c), Ok(true));
        assert_eq!(view(&doc, &sparks, &c).node("renderers").unwrap().rows[0].value, "0");
        // a shared emitter on its own: its lists are its own
        let shared = Doc::Emitter(c.emitters.get("embers").unwrap().clone());
        let g = view(&shared, &Place::Emitter("embers".into()), &c);
        assert!(g.nodes.iter().all(|n| !n.ghost) && g.node("particle_update/m2").is_some());
        assert!(step(&mut shared.clone(), &mut undo, &Place::Emitter("embers".into()), Edit::Override(Stack::On), &c).is_err());
    }

    #[test]
    fn a_module_moves_in_its_lane_and_to_another_it_may_stand_in() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let flame = Place::Emitter("flame".into());
        let g = view(&doc, &flame, &c);
        let m4 = g.node("particle_spawn/m4").unwrap().clone();
        // down past m5: after it
        let m5 = g.node("particle_spawn/m5").unwrap().clone();
        assert_eq!(step(&mut doc, &mut undo, &flame, Edit::Canvas(Intent::Move { items: vec![Item::Node(m4.id.clone())], by: [0, height(&m4) + height(&m5)] }), &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!(s.emitter("flame").unwrap().lane(VfxLane::ParticleSpawn).iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m5", "m4"]);
        // emit_on_death may stand in particle spawn too, not in the emitter's update
        let m6 = view(&doc, &flame, &c).node("particle_update/m6").unwrap().clone();
        assert_eq!(step(&mut doc, &mut undo, &flame, Edit::Canvas(Intent::Move { items: vec![Item::Node(m6.id.clone())], by: [-COLUMN, 0] }), &c), Ok(true));
        let g = view(&doc, &flame, &c);
        assert!(g.node("particle_spawn/m6").is_some() && g.node("particle_update/m6").is_none());
        let m6 = g.node("particle_spawn/m6").unwrap().clone();
        assert_eq!(step(&mut doc, &mut undo, &flame, Edit::Canvas(Intent::Move { items: vec![Item::Node(m6.id)], by: [-COLUMN, 0] }), &c), Err("emit_on_death doesn't stand in emitter update".into()));
    }

    #[test]
    fn events_link_by_name_and_what_the_record_cant_say_is_refused() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let sys = Place::System;
        // the flame's own handler listens for what sparks... none raised there: a new one in
        // the flame, linked to its own event
        let flame = Place::Emitter("flame".into());
        assert_eq!(step(&mut doc, &mut undo, &flame, Edit::AddHandler, &c), Ok(true));
        let h = view(&doc, &flame, &c).nodes.iter().find(|n| n.id.starts_with("on/")).unwrap().id.clone();
        assert_eq!(step(&mut doc, &mut undo, &flame, Edit::Canvas(Intent::Link(link(("particle_update/m6", "raise"), (&h, "event")))), &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        let added = &s.emitter("flame").unwrap().on.as_ref().unwrap()[0];
        assert_eq!((added.event.as_str(), added.from.as_str()), ("Gone", "flame"));
        assert!(view(&doc, &sys, &c).links.contains(&link(("flame", "raise:Gone"), ("flame", "on:0"))));
        // an event link can't be taken off: the handler says the name
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::Canvas(Intent::Unlink(link(("flame", "raise:Gone"), ("sparks", "on:0")))), &c), Err(BY_NAME.into()));
        // a parameter passed down, taken off: the nested system's default
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::Canvas(Intent::Unlink(link(("User.Tint", "value"), ("sparks.h1.0", "param:Tint")))), &c), Ok(true));
        assert!(!view(&doc, &sys, &c).links.iter().any(|l| l.to.pin == "param:Tint"));
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::Canvas(Intent::Link(link(("User.Tint", "value"), ("sparks.h1.0", "param:Tint")))), &c), Ok(true));
        // an emitter deleted takes its places in the layout with it
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::Canvas(Intent::Delete(vec![Item::Node("flame".into()), Item::Node("System".into())])), &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        assert!(s.emitter("flame").is_none() && !s.layout.contains_key("flame") && s.layout.contains_key("System"));
    }

    #[test]
    fn inputs_and_fields_are_set_bound_and_unwritten_in_place() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let before = doc.text();
        let flame = Place::Emitter("flame".into());
        let set = |node: &str, input: &str, value: Option<Value>| Edit::SetInput { node: node.into(), input: input.into(), value };
        // a constant over a binding, a new input, unwritten again: each where it was written
        assert_eq!(step(&mut doc, &mut undo, &flame, set("update/m3", "per_second", Some(json!(25.0))), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &flame, set("update/m3", "while", Some(json!(false))), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &flame, set("update/m3", "while", Some(json!(false))), &c), Ok(false), "as it is");
        let m3 = |doc: &Doc| match doc {
            Doc::System(s) => serde_json::to_string(&s.emitter("flame").unwrap().lane(VfxLane::Update)[0]).unwrap(),
            _ => unreachable!(),
        };
        assert_eq!(m3(&doc), r#"{"id":"m3","module":"spawn_rate","per_second":25.0,"while":false}"#);
        assert_eq!(step(&mut doc, &mut undo, &flame, set("update/m3", "per_second", Some(json!({ "range": [2.0, 6.0] }))), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &flame, set("update/m3", "per_second", None), &c), Ok(true));
        assert_eq!(m3(&doc), r#"{"id":"m3","module":"spawn_rate","while":false}"#);
        assert_eq!(view(&doc, &flame, &c).node("update/m3").unwrap().rows[0].value, "(10.0)", "unwritten: its default");
        // a renderer's fields, a handler's event and where it listens
        assert_eq!(step(&mut doc, &mut undo, &flame, Edit::AddRenderer("sprite".into()), &c), Ok(true));
        let r = view(&doc, &flame, &c).nodes.iter().find(|n| n.id.starts_with("renderers/")).unwrap().clone();
        assert_eq!(r.rows.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), renderer_fields("sprite"), "every field it may have, written or not");
        assert_eq!(step(&mut doc, &mut undo, &flame, set(&r.id, "texture", Some(json!("fx/spark.png"))), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &flame, set(&r.id, "glow", Some(json!(2.5))), &c), Ok(true));
        assert!(step(&mut doc, &mut undo, &flame, set(&r.id, "glow", Some(json!("bright"))), &c).is_err(), "not a number");
        let g = view(&doc, &flame, &c);
        let rows = &g.node(&r.id).unwrap().rows;
        assert_eq!((rows[0].value.as_str(), rows[2].value.as_str()), ("fx/spark.png", "2.5"));
        let sparks = Place::Emitter("sparks".into());
        assert_eq!(step(&mut doc, &mut undo, &sparks, set("on/h1", "event", Some(json!("Burst"))), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sparks, set("on/h1", "from", Some(json!("flame"))), &c), Ok(true));
        assert_eq!(view(&doc, &sparks, &c).node("on/h1").unwrap().title, "on Burst");
        // an inherited module's input: override it first
        assert_eq!(step(&mut doc, &mut undo, &sparks, set("particle_update/m1", "amount", Some(json!(1.0))), &c), Err("inherited from embers: override it first".into()));
        while undo.undo(&mut doc) {}
        assert_eq!(doc.text(), before);
    }

    #[test]
    fn user_parameters_are_added_renamed_with_their_bindings_and_deleted_once_unread() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let before = doc.text();
        let sys = Place::System;
        let p = Edit::Param;
        assert_eq!(step(&mut doc, &mut undo, &sys, p(ParamEdit::Add), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sys, Edit::Canvas(Intent::Move { items: vec![Item::Node("User.Heat".into())], by: [1, 1] }), &c), Ok(true));
        // renamed: the flame's spawn rate reads it by its new name, its place in the layout follows
        assert_eq!(step(&mut doc, &mut undo, &sys, p(ParamEdit::Rename("Heat".into(), "Warmth".into())), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sys, p(ParamEdit::Rename("Tint".into(), "Hue".into())), &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!(s.user.keys().map(String::as_str).collect::<Vec<_>>(), ["Hue", "Param1", "Warmth"]);
        assert_eq!(s.emitter("flame").unwrap().lane(VfxLane::Update)[0].inputs["per_second"], json!({ "user": "Warmth" }));
        assert_eq!(s.emitter("sparks").unwrap().on.as_ref().unwrap()[0].actions[0].params["Tint"], json!({ "user": "Hue" }), "passed down by its new name");
        assert!(s.layout.contains_key("User.Warmth") && !s.layout.contains_key("User.Heat"));
        assert!(view(&doc, &Place::Emitter("flame".into()), &c).links.contains(&link(("User.Warmth", "value"), ("update/m3", "in:per_second"))));
        // refused: a name that isn't one, one taken, deleting one that's read
        assert!(step(&mut doc, &mut undo, &sys, p(ParamEdit::Rename("Warmth".into(), "1st".into())), &c).is_err());
        assert_eq!(step(&mut doc, &mut undo, &sys, p(ParamEdit::Rename("Warmth".into(), "Hue".into())), &c), Err("there's a Hue already".into()));
        let read = step(&mut doc, &mut undo, &sys, p(ParamEdit::Delete("Warmth".into())), &c).unwrap_err();
        assert!(read.contains("flame: spawn_rate per_second"), "{read}");
        assert_eq!(step(&mut doc, &mut undo, &sys, p(ParamEdit::Delete("Param1".into())), &c), Ok(true));
        // its type, default and range as given
        let int = VfxParam { ty: "int".into(), default: json!(3), min: Some(0.into()), max: Some(10.into()), ..Default::default() };
        assert_eq!(step(&mut doc, &mut undo, &sys, p(ParamEdit::Set("Warmth".into(), int.clone())), &c), Ok(true));
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!(s.user["Warmth"], int);
        assert!(problems(&doc, &sys, &view(&doc, &sys, &c), &c).0.is_empty(), "an int read as a float is fine");
        while undo.undo(&mut doc) {}
        assert_eq!(doc.text(), before);
        // a shared emitter has none of its own
        let shared = Doc::Emitter(c.emitters.get("embers").unwrap().clone());
        assert!(applied(&shared, &Place::Emitter("embers".into()), &Graph::default(), &p(ParamEdit::Add), &c).is_err());
    }

    #[test]
    fn the_checks_words_land_on_the_nodes_and_pins_they_are_about() {
        let c = content();
        let mut s = campfire();
        s.emitters[0].particle_spawn.as_mut().unwrap()[1].inputs.insert("size".into(), json!("big"));
        s.emitters[1].on.as_mut().unwrap()[0].actions[0].system = "nothing".into();
        s.user.get_mut("Heat").unwrap().default = json!("hot");
        let doc = Doc::System(s);
        let sys = Place::System;
        let g = view(&doc, &sys, &c);
        let (lines, on) = problems(&doc, &sys, &g, &c);
        assert!(lines.len() >= 3, "{lines:?}");
        assert!(on.keys().all(|k| g.node(k).is_some()), "{on:?}");
        assert!(on["flame"].iter().any(|(_, t)| t.contains("particle_spawn[m5].size")), "{on:?}");
        assert!(on["sparks"].iter().any(|(_, t)| t.contains("nothing")), "{on:?}");
        assert!(on.contains_key("User.Heat"), "{on:?}");
        assert_eq!(on.values().map(Vec::len).sum::<usize>(), lines.len(), "every line on a node");
        // in the flame's view: on the module, at the input's pin; the sparks' only in theirs
        let flame = Place::Emitter("flame".into());
        let g = view(&doc, &flame, &c);
        let (_, on) = problems(&doc, &flame, &g, &c);
        assert_eq!(on["particle_spawn/m5"].iter().map(|(pin, _)| pin.as_str()).collect::<Vec<_>>(), ["in:size"]);
        assert!(!on.values().flatten().any(|(_, t)| t.contains("nothing")));
        // the record as it was: none
        assert!(problems(&system(), &sys, &view(&system(), &sys, &c), &c).0.is_empty());
    }

    #[test]
    fn the_systems_and_its_emitters_own_fields_are_set_on_their_nodes() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let before = doc.text();
        let sys = Place::System;
        let set = |node: &str, field: &str, value: Value| Edit::SetField { node: node.into(), field: field.into(), value };
        for (node, field, value) in [(SYSTEM, "duration", json!(3.5)), (SYSTEM, "loop", json!(true)), (SYSTEM, "seed", json!(7)), ("flame", "particles", json!(48)), ("flame", "extends", json!("embers"))] {
            assert_eq!(step(&mut doc, &mut undo, &sys, set(node, field, value), &c), Ok(true), "{node}.{field}");
        }
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!((s.duration, s.looping, s.seed), (3.5, true, 7));
        let flame = s.emitter("flame").unwrap();
        assert_eq!((flame.max_particles, flame.extends.as_str()), (Some(48), "embers"));
        assert_eq!(view(&doc, &sys, &c).node("flame").unwrap().rows[1].value, "embers", "its row says what it extends");
        assert!(step(&mut doc, &mut undo, &sys, set("flame", "extends", json!("nothing_here")), &c).is_err(), "no such shared emitter");
        assert_eq!(step(&mut doc, &mut undo, &sys, set(SYSTEM, "loop", json!(true)), &c), Ok(false), "as it is");
        while undo.undo(&mut doc) {}
        assert_eq!(doc.text(), before);
    }

    /// The System node's placement: point (unwritten) or area; an area shows its distribution,
    /// spacing, jitter (jittered and edge only) and default size, each set in one Undo step and
    /// written in the record; back to point the rows go and the block stays as written.
    #[test]
    fn the_systems_placement_and_its_area_are_set_on_its_node() {
        let c = content();
        let (mut doc, mut undo) = (system(), UndoStack::default());
        let before = doc.text();
        let sys = Place::System;
        let set = |field: &str, value: Value| Edit::SetField { node: SYSTEM.into(), field: field.into(), value };
        let labels = |doc: &Doc| view(doc, &sys, &c).node(SYSTEM).unwrap().rows.iter().map(|r| (r.label.clone(), r.value.clone())).collect::<Vec<_>>();
        let has = |doc: &Doc, l: &str| labels(doc).iter().any(|(k, _)| k == l);
        assert!(labels(&doc).contains(&("placement".into(), "point".into())), "{:?}", labels(&doc));
        assert!(!has(&doc, "distribute") && !has(&doc, "size"), "a point system shows no area");
        assert_eq!(step(&mut doc, &mut undo, &sys, set("placement", json!("point")), &c), Ok(false), "as it is");
        assert!(step(&mut doc, &mut undo, &sys, set("placement", json!("ring")), &c).is_err());
        assert!(step(&mut doc, &mut undo, &sys, set("distribute", json!("ring")), &c).is_err());
        let (depth, _) = undo.depths();
        for (field, value) in [("placement", json!("area")), ("distribute", json!("grid")), ("spacing", json!(2.0)), ("size", json!([16.0, 4.0]))] {
            assert_eq!(step(&mut doc, &mut undo, &sys, set(field, value), &c), Ok(true), "{field}");
        }
        assert_eq!(undo.depths().0, depth + 4, "one Undo step each");
        assert!(!has(&doc, "jitter"), "a grid isn't jittered");
        assert_eq!(step(&mut doc, &mut undo, &sys, set("distribute", json!("jittered")), &c), Ok(true));
        assert_eq!(step(&mut doc, &mut undo, &sys, set("jitter", json!(1.5)), &c), Ok(true), "kept to 1");
        assert_eq!(step(&mut doc, &mut undo, &sys, set("spacing", json!(0.0)), &c), Ok(true), "kept over 0");
        let shown = labels(&doc);
        for (k, v) in [("placement", "area"), ("distribute", "jittered"), ("spacing", "0.1 cells"), ("jitter", "1"), ("size", "16 by 4 cells")] {
            assert!(shown.contains(&(k.into(), v.into())), "{k}: {shown:?}");
        }
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!((s.placement.as_str(), s.area.distribute.as_str(), s.area.spacing, s.area.jitter, s.area.size), ("area", "jittered", 0.1, 1.0, [16.0, 4.0]));
        let said: Vec<String> = s.problems(&|id| c.emitters.get(id).cloned(), &|_| None).into_iter().filter(|p| p.contains("area") || p.contains("placement")).collect();
        assert!(said.is_empty(), "the check takes what the fields set: {said:?}");
        let text = doc.text();
        assert!(text.contains("\"placement\": \"area\"") && text.contains("\"distribute\": \"jittered\""), "the JSON shows them: {text}");
        // back to a point: the rows go, the block stays as written
        assert_eq!(step(&mut doc, &mut undo, &sys, set("placement", json!("point")), &c), Ok(true));
        assert!(!has(&doc, "distribute"));
        let Doc::System(s) = &doc else { unreachable!() };
        assert_eq!((s.placement.as_str(), s.area.size), ("", [16.0, 4.0]));
        assert!(!doc.text().contains("placement") && doc.text().contains("\"area\""));
        while undo.undo(&mut doc) {}
        assert_eq!(doc.text(), before);
    }
}
