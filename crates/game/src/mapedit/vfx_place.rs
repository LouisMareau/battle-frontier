//! The Effects tool: the particle systems the map plays of itself (`Map::vfx`), put on it,
//! picked, moved, resized and deleted. A system is picked from the content's; a click on the
//! ground puts a point system there, a drag draws an area system's rect (a click: the system's
//! own size). A click on one picks it, a drag moves it, the picked area's corners resize it,
//! Delete removes it; its panel sets its place, lift, size and user parameters. Every change is
//! one undo step, and the map's systems are worked out again after it (`spawn_placed_vfx`: a
//! move carries the one playing along, any other change plays it anew). The checks drive it
//! with `vfxplace`, `vfxmove`, `vfxsize`, `vfxdel` and `vfxsel`, and read `vfxsel`.

use content::{MapVfx, Space};
use egui::RichText;
use glam::Vec3;
use render::scene::{Shape, ShapeKind};

use super::{hint, mark, section, MapEditor, Tool, OWN, TEMP};

/// How near a point system's place a click picks it, cells.
const PICK: f64 = 0.6;
/// How near a corner of the picked area a press takes its handle, cells.
const HANDLE: f64 = 0.4;
/// A drag shorter than this both ways is a click, cells.
const CLICK: f64 = 0.4;
/// The least side of an area drawn or resized, cells.
const LEAST: f64 = 0.25;
const GIZMO: [f32; 4] = [0.75, 0.55, 1.0, 0.45];
const PICKED: [f32; 4] = [1.0, 0.85, 1.0, 0.95];

/// What a drag on the view does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// an area system's rect drawn from this corner
    Draw([f64; 2]),
    /// an entry moved, the pointer held this far from its place
    Move(usize, [f64; 2]),
    /// the picked area resized, its other corner held
    Resize(usize, [f64; 2]),
}

#[derive(Default)]
pub(super) struct VfxPlace {
    /// the system a click puts (none: a click only picks)
    pub system: Option<String>,
    /// the map's entry picked
    pub sel: Option<usize>,
    drag: Option<Drag>,
    /// the ground point under the pointer
    pointer: Option<[f64; 2]>,
    /// the drag, or a field being edited, has made its undo step
    stepped: bool,
}

impl VfxPlace {
    /// Out of the view: no point under the pointer.
    pub fn left(&mut self) {
        self.pointer = None;
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// The rect two corners span: its centre and size (each side `LEAST` at least).
fn span(a: [f64; 2], b: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    ([round((a[0] + b[0]) / 2.0), round((a[1] + b[1]) / 2.0)], [round((a[0] - b[0]).abs().max(LEAST)), round((a[1] - b[1]).abs().max(LEAST))])
}

/// Two numbers, "x,z".
fn pair(t: &str) -> Option<[f64; 2]> {
    let (a, b) = t.split_once(',')?;
    Some([a.trim().parse().ok()?, b.trim().parse().ok()?])
}

/// An outline of the flat rect `w` by `d` round `c`, `t` thick.
fn outline(c: Vec3, w: f32, d: f32, t: f32, color: [f32; 4], out: &mut Vec<Shape>) {
    let (hw, hd) = (w / 2.0, d / 2.0);
    for (ox, oz, ww, dd) in [(0.0, -hd, w + t, t), (0.0, hd, w + t, t), (-hw, 0.0, t, d - t), (hw, 0.0, t, d - t)] {
        out.push(Shape { kind: ShapeKind::Rect { width: ww, depth: dd }, center: c + Vec3::new(ox, 0.0, oz), color, additive: false });
    }
}

impl MapEditor {
    /// An entry's rect, the entry's size or its system's own; none for a point system or a
    /// system there isn't.
    fn vfx_rect(&self, v: &MapVfx) -> Option<[f64; 2]> {
        let s = self.content.vfx.get(&v.system).filter(|s| s.is_area())?;
        Some(if v.size == [0.0; 2] { s.area.size } else { v.size })
    }

    fn vfx_on_map(&self, at: [f64; 2]) -> bool {
        at[0] >= 0.0 && at[1] >= 0.0 && at[0] <= self.map.width as f64 && at[1] <= self.map.height as f64
    }

    /// The map's list changed by `f`, after an undo step when `step`; its systems worked out
    /// again.
    fn vfx_change(&mut self, step: bool, f: impl FnOnce(&mut Vec<MapVfx>)) {
        if step {
            self.checkpoint();
        }
        f(&mut self.map.vfx);
        self.placed_vfx_stale = true;
        self.dirty = true;
    }

    /// Puts system `id` on the map at `at` (x, z), an area system `size` cells (none: its own
    /// size, unwritten), and picks it: its index, or none when there's no such system or the
    /// place is off the map.
    pub(super) fn place_vfx(&mut self, id: &str, at: [f64; 2], size: Option<[f64; 2]>) -> Option<usize> {
        let Some(s) = self.content.vfx.get(id) else {
            self.status = format!("Effects: no system \"{id}\"");
            return None;
        };
        if !self.vfx_on_map(at) {
            self.status = "Effects: put it on the map".into();
            return None;
        }
        let size = match size {
            Some(size) if s.is_area() => size.map(|e| round(e.max(LEAST))),
            _ => [0.0; 2],
        };
        let name = if s.name.is_empty() { id.to_string() } else { s.name.clone() };
        let entry = MapVfx { system: id.to_string(), at: at.map(round), size, ..Default::default() };
        self.vfx_change(true, |l| l.push(entry));
        let i = self.map.vfx.len() - 1;
        self.vfx_place.sel = Some(i);
        self.status = format!("Effect {}: {name}", i + 1);
        Some(i)
    }

    /// Moves entry `i` to `at` (one undo step when `step`): whether it moved.
    pub(super) fn move_vfx(&mut self, i: usize, at: [f64; 2], step: bool) -> bool {
        let at = at.map(round);
        if self.map.vfx.get(i).is_none_or(|v| v.at == at) || !self.vfx_on_map(at) {
            return false;
        }
        self.vfx_change(step, |l| l[i].at = at);
        true
    }

    /// Entry `i`, an area system's, made `size` cells round `at` (one undo step when `step`):
    /// whether it changed. A point system has no size.
    pub(super) fn size_vfx(&mut self, i: usize, at: [f64; 2], size: [f64; 2], step: bool) -> bool {
        let Some(v) = self.map.vfx.get(i) else { return false };
        if self.vfx_rect(v).is_none() || !self.vfx_on_map(at) {
            return false;
        }
        let (at, size) = (at.map(round), size.map(|e| round(e.max(LEAST))));
        if v.at == at && v.size == size {
            return false;
        }
        self.vfx_change(step, |l| (l[i].at, l[i].size) = (at, size));
        true
    }

    /// Takes entry `i` off the map (one undo step): whether there was one.
    pub(super) fn delete_vfx(&mut self, i: usize) -> bool {
        if i >= self.map.vfx.len() {
            return false;
        }
        self.vfx_change(true, |l| {
            l.remove(i);
        });
        self.vfx_place.sel = None;
        self.vfx_place.drag = None;
        self.status = format!("Effect {} deleted", i + 1);
        true
    }

    // ------------------------------------------------------------ the view

    /// The picked area's corner under `p`: the entry and its other corner.
    fn vfx_handle(&self, p: [f64; 2]) -> Option<(usize, [f64; 2])> {
        let i = self.vfx_place.sel?;
        let v = self.map.vfx.get(i)?;
        let s = self.vfx_rect(v)?;
        let (hw, hd) = (s[0] / 2.0, s[1] / 2.0);
        [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
            .into_iter()
            .find(|(sx, sz)| (p[0] - (v.at[0] + sx * hw)).abs() <= HANDLE && (p[1] - (v.at[1] + sz * hd)).abs() <= HANDLE)
            .map(|(sx, sz)| (i, [v.at[0] - sx * hw, v.at[1] - sz * hd]))
    }

    /// The entry under `p`: the nearest point system's within `PICK`, else the smallest area
    /// holding it.
    fn vfx_pick(&self, p: [f64; 2]) -> Option<usize> {
        let mut point: Option<(f64, usize)> = None;
        let mut area: Option<(f64, usize)> = None;
        for (i, v) in self.map.vfx.iter().enumerate() {
            let (dx, dz) = (p[0] - v.at[0], p[1] - v.at[1]);
            match self.vfx_rect(v) {
                None => {
                    let d = (dx * dx + dz * dz).sqrt();
                    if d <= PICK && point.is_none_or(|(b, _)| d <= b) {
                        point = Some((d, i));
                    }
                }
                Some(s) => {
                    if dx.abs() <= s[0] / 2.0 && dz.abs() <= s[1] / 2.0 && area.is_none_or(|(b, _)| s[0] * s[1] <= b) {
                        area = Some((s[0] * s[1], i));
                    }
                }
            }
        }
        point.or(area).map(|(_, i)| i)
    }

    /// The pointer on the view: `p` the ground point under it (x, z), pressed, held or let go.
    pub(super) fn vfx_place_view(&mut self, p: Option<[f64; 2]>, pressed: bool, down: bool, released: bool) {
        self.vfx_place.pointer = p;
        if let (true, Some(p)) = (pressed, p) {
            self.vfx_place.stepped = false;
            self.vfx_place.drag = None;
            if let Some((i, other)) = self.vfx_handle(p) {
                self.vfx_place.drag = Some(Drag::Resize(i, other));
            } else if let Some(i) = self.vfx_pick(p) {
                self.vfx_place.sel = Some(i);
                let at = self.map.vfx[i].at;
                self.vfx_place.drag = Some(Drag::Move(i, [p[0] - at[0], p[1] - at[1]]));
            } else if let Some(id) = self.vfx_place.system.clone() {
                match self.content.vfx.get(&id).map(|s| s.is_area()) {
                    Some(true) => self.vfx_place.drag = Some(Drag::Draw(p)),
                    Some(false) => {
                        self.place_vfx(&id, p, None);
                    }
                    None => self.vfx_place.system = None,
                }
            } else {
                self.vfx_place.sel = None;
            }
        }
        if let (true, Some(d), Some(p)) = (down && !pressed, self.vfx_place.drag, p) {
            let step = !self.vfx_place.stepped;
            let changed = match d {
                Drag::Move(i, grab) => self.move_vfx(i, [p[0] - grab[0], p[1] - grab[1]], step),
                Drag::Resize(i, other) => {
                    let (at, size) = span(p, other);
                    self.size_vfx(i, at, size, step)
                }
                Drag::Draw(_) => false,
            };
            self.vfx_place.stepped |= changed;
        }
        if released {
            if let Some(Drag::Draw(from)) = self.vfx_place.drag {
                let to = p.unwrap_or(from);
                if let Some(id) = self.vfx_place.system.clone() {
                    if (to[0] - from[0]).abs() < CLICK && (to[1] - from[1]).abs() < CLICK {
                        self.place_vfx(&id, from, None);
                    } else {
                        let (at, size) = span(from, to);
                        self.place_vfx(&id, at, Some(size));
                    }
                }
            }
            self.vfx_place.drag = None;
            self.vfx_place.stepped = false;
        }
    }

    /// The gizmos: a ring on the ground and the footprint of its bounds for a point system, the
    /// rect's outline for an area (the picked one brighter, its corners' handles on it), the
    /// rect being drawn, and where a click would put the picked point system.
    pub(super) fn vfx_place_shapes(&self, out: &mut Vec<Shape>) {
        let ground = |at: [f64; 2]| self.vfx_point(Some((at[0] as f32, at[1] as f32))) + Vec3::Y * 0.06;
        let ring = |c: Vec3, color: [f32; 4]| Shape { kind: ShapeKind::Ring { inner: 0.32, outer: 0.45 }, center: c, color, additive: false };
        for (i, v) in self.map.vfx.iter().enumerate() {
            let color = if self.vfx_place.sel == Some(i) { PICKED } else { GIZMO };
            let c = ground(v.at);
            match self.vfx_rect(v) {
                Some(s) => {
                    outline(c, s[0] as f32, s[1] as f32, 0.1, color, out);
                    if self.vfx_place.sel == Some(i) {
                        for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                            let at = c + Vec3::new(sx * s[0] as f32 / 2.0, 0.0, sz * s[1] as f32 / 2.0);
                            out.push(Shape { kind: ShapeKind::Rect { width: 0.4, depth: 0.4 }, center: at, color, additive: false });
                        }
                    }
                }
                None => {
                    out.push(ring(c, color));
                    if let Some(b) = self.content.vfx.get(&v.system).map(|s| &s.bounds) {
                        let centre = c + Vec3::new(b.centre[0] as f32, 0.0, b.centre[2] as f32);
                        outline(centre, 2.0 * b.extent[0] as f32, 2.0 * b.extent[2] as f32, 0.05, [color[0], color[1], color[2], color[3] * 0.5], out);
                    }
                }
            }
        }
        match (self.vfx_place.drag, self.vfx_place.pointer) {
            (Some(Drag::Draw(from)), Some(p)) => {
                let (at, size) = span(from, p);
                outline(ground(at), size[0] as f32, size[1] as f32, 0.1, [1.0, 1.0, 1.0, 0.7], out);
            }
            (None, Some(p)) if self.vfx_place.system.as_ref().and_then(|id| self.content.vfx.get(id)).is_some_and(|s| !s.is_area()) => {
                out.push(ring(ground(p), [1.0, 1.0, 1.0, 0.5]));
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ the panel

    pub(super) fn vfx_place_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Effects");
        hint(ui, "Pick a system, then click the ground to put it there; an area system: drag its rect (a click: its own size). Click one to pick it, drag it to move it, drag the picked area's corners to resize it; Delete removes it.");
        let systems: Vec<(String, String, Space, bool, bool)> = self.content.vfx.entries().iter().map(|e| (e.value.id.clone(), e.value.name.clone(), e.space, e.value.is_area(), e.value.looping)).collect();
        ui.label(RichText::new("Systems").strong());
        if systems.is_empty() {
            hint(ui, "No systems yet: make one in the Visual effects panel.");
        }
        egui::ScrollArea::vertical().id_salt("vfx-place-systems").max_height(160.0).show(ui, |ui| {
            for (id, name, space, area, looping) in &systems {
                let picked = self.vfx_place.system.as_deref() == Some(id.as_str());
                let text = RichText::new(format!("{} · {}", if name.is_empty() { id } else { name }, if *area { "area" } else { "point" })).color(if *space == Space::Temporary { TEMP } else { OWN });
                let r = ui.selectable_label(picked, text).on_hover_text(format!("{id}: {}", if *looping { "loops" } else { "plays once" }));
                mark(&format!("uiVfxPlaceSystem_{id}"), &r);
                if r.clicked() {
                    self.vfx_place.system = if picked { None } else { Some(id.clone()) };
                }
            }
        });
        ui.separator();
        ui.label(RichText::new(format!("On this map: {}", self.map.vfx.len())).strong());
        for i in 0..self.map.vfx.len() {
            let v = &self.map.vfx[i];
            let system = self.content.vfx.get(&v.system);
            let how = match system {
                None => "no such system".to_string(),
                Some(s) => {
                    let plays = if s.looping { "loops" } else { "plays once" };
                    match self.vfx_rect(v) {
                        Some(r) => format!("{plays}, {} by {} cells", r[0], r[1]),
                        None => plays.to_string(),
                    }
                }
            };
            let r = ui.selectable_label(self.vfx_place.sel == Some(i), format!("{}. {} at {}, {} · {how}", i + 1, v.system, v.at[0], v.at[1]));
            mark(&format!("uiVfxPlaced_{i}"), &r);
            if r.clicked() {
                self.vfx_place.sel = Some(i);
            }
        }
        if let Some(i) = self.vfx_place.sel {
            self.vfx_entry_fields(ui, i);
        }
    }

    /// The picked entry's place, lift, size and user parameters, and its Delete: each edit one
    /// undo step (a drag or a typed number: one in all).
    fn vfx_entry_fields(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(before) = self.map.vfx.get(i).cloned() else { return };
        let mut v = before.clone();
        let (w, h) = (self.map.width as f64, self.map.height as f64);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("at");
            mark("uiVfxPlaceX", &ui.add(egui::DragValue::new(&mut v.at[0]).range(0.0..=w).speed(0.05).max_decimals(2)));
            mark("uiVfxPlaceZ", &ui.add(egui::DragValue::new(&mut v.at[1]).range(0.0..=h).speed(0.05).max_decimals(2)));
            ui.label("lift");
            mark("uiVfxPlaceLift", &ui.add(egui::DragValue::new(&mut v.lift).range(-10.0..=20.0).speed(0.05).max_decimals(2).suffix(" cells")));
        });
        if let Some(mut s) = self.vfx_rect(&before) {
            let own = before.size == [0.0; 2];
            ui.horizontal(|ui| {
                ui.label("size");
                let a = ui.add(egui::DragValue::new(&mut s[0]).range(LEAST..=w.max(LEAST)).speed(0.05).max_decimals(2));
                let b = ui.add(egui::DragValue::new(&mut s[1]).range(LEAST..=h.max(LEAST)).speed(0.05).max_decimals(2));
                mark("uiVfxPlaceW", &a);
                mark("uiVfxPlaceD", &b);
                if a.changed() || b.changed() {
                    v.size = s;
                }
                let r = ui.add_enabled(!own, egui::Button::new("Its own")).on_hover_text("The system's own size (the entry writes none)");
                if r.clicked() {
                    v.size = [0.0; 2];
                }
            });
        }
        if let Some(system) = self.content.vfx.get(&before.system).cloned() {
            if !system.user.is_empty() {
                ui.label(RichText::new("User parameters").strong());
                for (name, param) in &system.user {
                    let mut val = v.params.get(name).cloned().unwrap_or_else(|| param.default.clone());
                    if super::vfx_preview::param_field(ui, name, param, &mut val) {
                        v.params.insert(name.clone(), val);
                    }
                }
                if !v.params.is_empty() && ui.button("Defaults").on_hover_text("Every parameter back to the system's default").clicked() {
                    v.params.clear();
                }
            }
        }
        let del = ui.button("Delete").on_hover_text("Take it off the map (Delete)");
        mark("uiVfxPlaceDelete", &del);
        if del.clicked() {
            self.delete_vfx(i);
            return;
        }
        if v != before {
            v.at = v.at.map(round);
            let step = !self.vfx_place.stepped;
            self.vfx_change(step, |l| l[i] = v);
            self.vfx_place.stepped = true;
        }
        // the edit over (nothing held, no number being typed): the next is a step of its own
        if !ui.input(|i| i.pointer.any_down()) && ui.ctx().memory(|m| m.focused().is_none()) {
            self.vfx_place.stepped = false;
        }
    }

    // ------------------------------------------------------------ the checks

    /// The checks: `vfxplace:<id>@x,z[~w,d]` puts a system as a click (or a drag) would and
    /// picks it, `vfxmove:<i>@x,z` moves entry `i`, `vfxsize:<i>~w,d` resizes it round its
    /// place, `vfxdel:<i>` deletes it and `vfxsel:<i>` picks it (none: nothing picked). Each
    /// change is one undo step; the tool is the Effects tool from then on.
    pub fn vfx_place_command(&mut self, verb: &str, arg: &str) {
        let arg = arg.trim();
        let index = |t: &str| t.trim().parse::<usize>().ok().filter(|&i| i < self.map.vfx.len());
        self.tool = Tool::Effects;
        match verb {
            "vfxplace" => {
                let (head, size) = match arg.split_once('~') {
                    Some((h, s)) => (h, pair(s)),
                    None => (arg, None),
                };
                if let Some((id, at)) = head.split_once('@').and_then(|(id, at)| Some((id.trim(), pair(at)?))) {
                    self.place_vfx(id, at, size);
                }
            }
            "vfxmove" => {
                if let Some((i, at)) = arg.split_once('@').and_then(|(i, at)| Some((index(i)?, pair(at)?))) {
                    self.move_vfx(i, at, true);
                }
            }
            "vfxsize" => {
                if let Some((i, size)) = arg.split_once('~').and_then(|(i, s)| Some((index(i)?, pair(s)?))) {
                    let at = self.map.vfx[i].at;
                    self.size_vfx(i, at, size, true);
                }
            }
            "vfxdel" => {
                if let Some(i) = index(arg) {
                    self.delete_vfx(i);
                }
            }
            "vfxsel" => self.vfx_place.sel = index(arg),
            _ => {}
        }
    }

    /// The page's `vfxsel`: the picked entry's index, or nothing.
    pub(super) fn vfx_place_hooks(&self) {
        crate::platform::set_hook("vfxsel", &self.vfx_place.sel.map(|i| i.to_string()).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A point system: a loop of motes, with a user parameter.
    const MOTES: &str = r##"{
      "id": "motes_check",
      "name": "Motes",
      "loop": true,
      "duration": 1.0,
      "bounds": { "centre": [0, 1, 0], "extent": [2, 2, 2] },
      "user": { "Rate": { "type": "float", "default": 8 } },
      "emitters": [{
        "id": "motes",
        "max_particles": 32,
        "update": [{ "module": "spawn_rate", "per_second": 8 }],
        "particle_spawn": [
          { "module": "initial_position", "shape": "sphere", "radius": 0.5, "offset": [0, 1, 0] },
          { "module": "initial_lifetime", "seconds": 1.0 }
        ],
        "renderers": [{ "type": "sprite", "texture": "#glow", "blend": "additive" }]
      }]
    }"##;

    /// An area system, 6 by 2 cells of its own.
    const MEADOW: &str = r##"{
      "id": "meadow_check",
      "name": "Meadow",
      "loop": true,
      "duration": 0,
      "placement": "area",
      "area": { "size": [6, 2] },
      "emitters": [{
        "id": "motes",
        "max_particles": 64,
        "spawn": [{ "module": "spawn_burst", "count": 20 }],
        "particle_spawn": [
          { "module": "initial_position", "offset": [0, 0.5, 0] },
          { "module": "initial_lifetime", "seconds": 2.0 }
        ],
        "renderers": [{ "type": "sprite", "texture": "#glow", "blend": "additive" }]
      }]
    }"##;

    fn editor() -> MapEditor {
        let mut c = content::Content::default();
        c.vfx.put(serde_json::from_str(MOTES).unwrap(), Space::Content);
        c.vfx.put(serde_json::from_str(MEADOW).unwrap(), Space::Content);
        let lamp = content::Prop { id: "glow_post".into(), category: "decoration".into(), footprint: [1, 1], vfx: vec![content::PropVfx { system: "motes_check".into(), ..Default::default() }], ..Default::default() };
        c.props.put(lamp, Space::Content);
        let dir = std::env::temp_dir().join("battle-frontier-vfx-place");
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(dir.to_str().unwrap()));
        let mut map = world::WorldMap::new("vfx_place", "Vfx place", 16, 16, "grass");
        map.level.iter_mut().for_each(|l| *l = 2);
        ed.map = map;
        ed.cam.target = Vec3::new(8.0, 2.0 * ed.level_height, 8.0);
        ed.particles = 1.0;
        ed
    }

    fn tick(ed: &mut MapEditor) {
        ed.tick_vfx(1.0 / 30.0);
    }

    fn hook(key: &str) -> String {
        crate::platform::hook(key).unwrap_or_default()
    }

    type Play = Option<(u64, [f32; 2], Option<[f32; 2]>)>;

    /// Each place's key, where the system it plays stands (x, z) and its rect, while it plays
    /// (none where it was refused or let go).
    fn playing(ed: &MapEditor) -> Vec<Play> {
        let fx = ed.systems();
        ed.placed_vfx.1.iter().map(|k| k.and_then(|k| fx?.get(k).filter(|i| i.spawning()).map(|i| (k, [i.anchor().at.x, i.anchor().at.z], i.area())))).collect()
    }

    fn key(p: &Play) -> u64 {
        p.expect("it plays").0
    }

    /// The page's `vfxplace` puts a point system and an area one (its size, or its own), each
    /// one undo step, picked as it's put; they play where they stand. A system there isn't, a
    /// place off the map, are refused; a point system takes no size.
    #[test]
    fn a_point_and_an_area_system_are_placed_and_play() {
        let mut ed = editor();
        ed.vfx_place_command("vfxplace", "motes_check@4.5,4.5");
        assert_eq!(ed.tool, Tool::Effects);
        ed.vfx_place_command("vfxplace", "meadow_check@8,8~4,3");
        ed.vfx_place_command("vfxplace", "meadow_check@12,12");
        let entry = |system: &str, at: [f64; 2], size: [f64; 2]| MapVfx { system: system.into(), at, size, ..Default::default() };
        assert_eq!(ed.map.vfx, [entry("motes_check", [4.5, 4.5], [0.0; 2]), entry("meadow_check", [8.0, 8.0], [4.0, 3.0]), entry("meadow_check", [12.0, 12.0], [0.0; 2])]);
        assert_eq!((ed.undo.len(), ed.vfx_place.sel), (3, Some(2)), "one step each, the last picked");
        ed.vfx_place_hooks();
        assert_eq!(hook("vfxsel"), "2");
        tick(&mut ed);
        assert_eq!(hook("vfxplaced"), "3");
        let p = playing(&ed);
        assert_eq!(p.iter().map(|p| p.map(|p| (p.1, p.2))).collect::<Vec<_>>(), [Some(([4.5, 4.5], None)), Some(([8.0, 8.0], Some([4.0, 3.0]))), Some(([12.0, 12.0], Some([6.0, 2.0])))]);
        // refused: no such system, off the map, no place
        for arg in ["nothing@1,1", "motes_check@40,4", "motes_check@1"] {
            ed.vfx_place_command("vfxplace", arg);
        }
        assert_eq!((ed.map.vfx.len(), ed.undo.len()), (3, 3), "nothing put, no step");
        // a point system's size isn't written; an area's too small is the least
        ed.vfx_place_command("vfxplace", "motes_check@2,2~5,5");
        assert_eq!(ed.map.vfx[3].size, [0.0; 2]);
        ed.vfx_place_command("vfxplace", "meadow_check@2,10~0.01,3");
        assert_eq!(ed.map.vfx[4].size, [LEAST, 3.0]);
        ed.vfx_place_command("vfxsel", "");
        ed.vfx_place_hooks();
        assert_eq!(hook("vfxsel"), "", "nothing picked");
    }

    /// A move carries the system playing along (the same key, no restart); a resize or a
    /// change of its parameters plays it anew; every other place plays on with its key.
    #[test]
    fn a_move_carries_its_system_a_resize_or_parameters_play_it_anew() {
        let mut ed = editor();
        for arg in ["motes_check@4.5,4.5", "meadow_check@8,8~4,3", "motes_check@12,4"] {
            ed.vfx_place_command("vfxplace", arg);
        }
        tick(&mut ed);
        let keys: Vec<u64> = playing(&ed).iter().map(key).collect();
        ed.vfx_place_command("vfxmove", "0@6,6.5");
        tick(&mut ed);
        let p = playing(&ed);
        assert_eq!(p.iter().map(key).collect::<Vec<_>>(), keys, "moved, not restarted");
        assert_eq!(p[0].unwrap().1, [6.0, 6.5]);
        let y = ed.systems().unwrap().get(keys[0]).unwrap().anchor().at.y;
        assert_eq!(y, 2.0 * ed.level_height, "on the ground there");
        ed.vfx_place_command("vfxsize", "1~5,5");
        tick(&mut ed);
        let p = playing(&ed);
        assert_eq!((key(&p[0]), key(&p[2])), (keys[0], keys[2]), "the others play on");
        assert_ne!(key(&p[1]), keys[1], "resized: played anew");
        assert_eq!(p[1].unwrap().2, Some([5.0, 5.0]));
        assert!(!ed.systems().unwrap().get(keys[1]).is_some_and(|i| i.spawning()), "the one before let go");
        // a point system takes no size
        assert!(!ed.size_vfx(0, [6.0, 6.5], [3.0, 3.0], true));
        // its parameters changed: played anew
        let resized = key(&p[1]);
        ed.vfx_change(true, |l| {
            l[2].params.insert("Rate".into(), serde_json::json!(4.0));
        });
        tick(&mut ed);
        let p = playing(&ed);
        assert_eq!((key(&p[0]), key(&p[1])), (keys[0], resized));
        assert_ne!(key(&p[2]), keys[2]);
        assert_eq!(ed.undo.len(), 6, "three placed, moved, resized, parameters");
    }

    /// Delete takes a place off and its system stops; undo brings it back playing, redo takes
    /// it off again; undoing the placements stops what they put. The map as saved changes in
    /// its list of systems alone.
    #[test]
    fn delete_undo_and_redo_play_the_right_systems() {
        let mut ed = editor();
        ed.vfx_place_command("vfxplace", "motes_check@4.5,4.5");
        ed.vfx_place_command("vfxplace", "meadow_check@10,10");
        tick(&mut ed);
        assert_eq!(hook("vfxplaced"), "2");
        let motes = key(&playing(&ed)[0]);
        ed.vfx_place_command("vfxdel", "0");
        assert_eq!((ed.map.vfx.len(), ed.vfx_place.sel), (1, None));
        tick(&mut ed);
        assert_eq!(hook("vfxplaced"), "1");
        assert!(!ed.systems().unwrap().get(motes).is_some_and(|i| i.spawning()), "deleted: stopped");
        assert_eq!(playing(&ed)[0].unwrap().1, [10.0, 10.0]);
        ed.undo();
        tick(&mut ed);
        assert_eq!((ed.map.vfx.len(), hook("vfxplaced").as_str()), (2, "2"), "undone: back");
        assert_eq!(playing(&ed).iter().map(|p| p.unwrap().1).collect::<Vec<_>>(), [[4.5, 4.5], [10.0, 10.0]]);
        ed.redo();
        tick(&mut ed);
        assert_eq!((ed.map.vfx.len(), hook("vfxplaced").as_str()), (1, "1"), "redone: off again");
        // back past the delete, then the area's placement, then the point's
        ed.undo();
        ed.undo();
        tick(&mut ed);
        assert_eq!((ed.map.vfx.len(), hook("vfxplaced").as_str()), (1, "1"));
        ed.undo();
        tick(&mut ed);
        assert_eq!((ed.map.vfx.len(), hook("vfxplaced").as_str()), (0, "0"));
        assert!(ed.systems().unwrap().instances().all(|(_, i)| !i.spawning()), "nothing left playing");
        let before = serde_json::to_value(ed.map.to_record()).unwrap();
        ed.vfx_place_command("vfxplace", "meadow_check@8,8~4,3");
        let mut after = serde_json::to_value(ed.map.to_record()).unwrap();
        assert_eq!(after["vfx"], serde_json::json!([{ "system": "meadow_check", "at": [8.0, 8.0], "size": [4.0, 3.0] }]));
        after.as_object_mut().unwrap().remove("vfx");
        assert_eq!(after, before);
    }

    /// An undo that isn't the tool's works the systems out again too: a prop playing one,
    /// undone, stops it; redone, it plays.
    #[test]
    fn an_undone_prop_stops_its_system() {
        let mut ed = editor();
        ed.checkpoint();
        ed.map.props.push(content::Placed { prop: "glow_post".into(), at: [6.5, 6.5], level: 2, ..Default::default() });
        ed.placed_vfx_stale = true;
        tick(&mut ed);
        assert_eq!(hook("vfxplaced"), "1");
        ed.undo();
        tick(&mut ed);
        assert_eq!(hook("vfxplaced"), "0");
        ed.redo();
        tick(&mut ed);
        assert_eq!(hook("vfxplaced"), "1");
    }

    /// A play refused (a system there isn't) keeps its place among the keys: the others move
    /// and change as their own, and once it's put right it plays.
    #[test]
    fn a_refused_play_keeps_the_keys_in_step() {
        let mut ed = editor();
        ed.map.vfx = ["motes_check", "nothing", "motes_check"].iter().enumerate().map(|(i, s)| MapVfx { system: s.to_string(), at: [2.0 + 4.0 * i as f64, 3.0], ..Default::default() }).collect();
        ed.placed_vfx_stale = true;
        tick(&mut ed);
        let p = playing(&ed);
        assert_eq!((p[0].is_some(), p[1].is_none(), p[2].is_some(), hook("vfxplaced").as_str()), (true, true, true, "2"));
        let (first, last) = (key(&p[0]), key(&p[2]));
        ed.vfx_place_command("vfxmove", "2@12,9");
        tick(&mut ed);
        let p = playing(&ed);
        assert_eq!((key(&p[0]), key(&p[2]), p[2].unwrap().1), (first, last, [12.0, 9.0]), "the third moved, itself");
        ed.vfx_change(true, |l| l[1].system = "motes_check".into());
        tick(&mut ed);
        let p = playing(&ed);
        assert_eq!((key(&p[0]), key(&p[2]), hook("vfxplaced").as_str()), (first, last, "3"));
        assert_eq!(p[1].unwrap().1, [6.0, 3.0]);
    }

    /// The pointer: a click puts the picked point system; a drag draws an area's rect (a click:
    /// its own size); a press on one picks it and a drag moves it, the picked area's corner
    /// resizes it; each a single undo step, however many frames it takes.
    #[test]
    fn the_pointer_puts_picks_moves_and_resizes() {
        let mut ed = editor();
        let drag = |ed: &mut MapEditor, path: &[[f64; 2]]| {
            ed.vfx_place_view(Some(path[0]), true, true, false);
            for &p in &path[1..] {
                ed.vfx_place_view(Some(p), false, true, false);
            }
            ed.vfx_place_view(path.last().copied(), false, false, true);
        };
        ed.vfx_place.system = Some("motes_check".into());
        drag(&mut ed, &[[3.0, 3.0]]);
        assert_eq!((ed.map.vfx.len(), ed.map.vfx[0].at, ed.undo.len()), (1, [3.0, 3.0], 1));
        ed.vfx_place.system = Some("meadow_check".into());
        drag(&mut ed, &[[8.0, 8.0], [10.0, 9.0], [12.0, 10.0]]);
        assert_eq!((ed.map.vfx[1].at, ed.map.vfx[1].size, ed.undo.len()), ([10.0, 9.0], [4.0, 2.0], 2), "drawn, one step");
        drag(&mut ed, &[[5.0, 13.0], [5.1, 13.1]]);
        assert_eq!((ed.map.vfx[2].at, ed.map.vfx[2].size), ([5.0, 13.0], [0.0; 2]), "a click: its own size");
        // a press on the point picks it, a drag moves it (a step in all)
        drag(&mut ed, &[[3.2, 3.1], [4.2, 4.1], [5.2, 5.1]]);
        assert_eq!((ed.vfx_place.sel, ed.map.vfx[0].at, ed.map.vfx.len(), ed.undo.len()), (Some(0), [5.0, 5.0], 3, 4));
        // a press in the area picks it (nothing put); its corner dragged out resizes it
        drag(&mut ed, &[[11.0, 9.5]]);
        assert_eq!((ed.vfx_place.sel, ed.map.vfx.len(), ed.undo.len()), (Some(1), 3, 4), "picked, unmoved");
        drag(&mut ed, &[[12.1, 9.9], [13.0, 10.5], [14.0, 11.0]]);
        assert_eq!((ed.map.vfx[1].at, ed.map.vfx[1].size, ed.undo.len()), ([11.0, 9.5], [6.0, 3.0], 5), "the far corner held");
        ed.vfx_place_hooks();
        assert_eq!(hook("vfxsel"), "1");
        // the gizmos: a ring and its bounds' outline for the point, an outline for each area,
        // the picked one brighter with its four handles
        let mut shapes = vec![];
        ed.vfx_place_shapes(&mut shapes);
        let rings = shapes.iter().filter(|s| matches!(s.kind, ShapeKind::Ring { .. })).count();
        assert_eq!((rings, shapes.len()), (1, 1 + 4 + (4 + 4) + 4), "{shapes:?}");
        assert_eq!(shapes.iter().filter(|s| s.color == PICKED).count(), 8, "the picked one brighter");
        // nothing to put: a press on bare ground lets the pick go
        ed.vfx_place.system = None;
        drag(&mut ed, &[[1.0, 14.0]]);
        assert_eq!((ed.vfx_place.sel, ed.map.vfx.len()), (None, 3));
        tick(&mut ed);
        assert_eq!(hook("vfxplaced"), "3");
    }

    /// The last tool has no digit key: it's clicked, and its tooltip names none; Build has two.
    #[test]
    fn the_effects_tool_is_clicked_not_keyed() {
        assert_eq!(Tool::ALL.len(), 10);
        assert_eq!((Tool::ALL[9].0, Tool::ALL[9].0.key()), (Tool::Effects, "effects"));
        assert_eq!(super::super::tool_tip(Tool::Place, "Put a prop"), "3 · Put a prop");
        assert_eq!(super::super::tool_tip(Tool::Build, "Build"), "5 or 9 · Build");
        assert_eq!(super::super::tool_tip(Tool::Strokes, "Draw"), "0 · Draw");
        assert_eq!(super::super::tool_tip(Tool::Effects, "Put systems"), "Put systems");
    }
}
