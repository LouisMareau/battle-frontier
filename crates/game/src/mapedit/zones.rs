//! The Zones tool: areas creatures roam, who lives in each by time of day (the map's
//! `spawns` record, saved in `temporary/` while it names placeholders), and links that send
//! creatures out of a treeline to a zone (drag from the forest's edge onto the zone). The
//! creatures roam the map while "Creatures" is on; "Debug" shows every area, link and path.
//! Underwater pools (in the same record) say who swims around a diver, and at which depths.

use content::{Condition, Space, SpawnLink, UnderwaterPool, Zone};
use egui::RichText;
use glam::{Vec2, Vec3};
use render::scene::{Billboard, SceneRenderer, Shape, ShapeKind};
use rules::config::Period;
use world::spawn::{Phase, Pools};

use super::{hint, mark, section, MapEditor};
use crate::platform::Load;

const ZONE_COLORS: [[f32; 4]; 6] = [
    [0.95, 0.75, 0.2, 0.35],
    [0.85, 0.35, 0.75, 0.35],
    [0.3, 0.8, 0.95, 0.35],
    [0.95, 0.45, 0.3, 0.35],
    [0.55, 0.9, 0.35, 0.35],
    [0.6, 0.55, 0.95, 0.35],
];
const LINK: [f32; 4] = [1.0, 0.55, 0.1, 0.85];

/// Whose creature list the panel shows: a zone's or an underwater pool's.
#[derive(Clone, Copy)]
enum Pool {
    Zone(usize),
    Water(usize),
}

/// A condition in a few words, for the list of underwater pools.
fn condition_text(c: &Condition) -> String {
    let under = match c.underwater {
        Some(true) => "underwater",
        Some(false) => "not underwater",
        None => "anywhere",
    };
    match c.elevation {
        Some([lo, hi]) if lo == hi => format!("{under}, level {lo}"),
        Some([lo, hi]) => format!("{under}, levels {lo} to {hi}"),
        None => format!("{under}, any level"),
    }
}

pub(super) fn period_key(p: Period) -> &'static str {
    match p {
        Period::Morning => "morning",
        Period::Day => "day",
        Period::Night => "night",
    }
}

fn quad(corners: [Vec3; 4], color: [f32; 4]) -> Shape {
    Shape { kind: ShapeKind::Quad { corners }, center: Vec3::ZERO, color, additive: false }
}

/// A flat arrow on the ground, from one point to another.
pub(super) fn arrow(from: Vec3, to: Vec3, width: f32, color: [f32; 4], out: &mut Vec<Shape>) {
    let d = Vec3::new(to.x - from.x, 0.0, to.z - from.z);
    let len = d.length();
    if len < 0.2 {
        return;
    }
    let dir = d / len;
    let side = Vec3::new(-dir.z, 0.0, dir.x);
    let head = (len * 0.3).clamp(0.3, 0.9);
    let neck = to - dir * head;
    let (a, b) = (from + side * width / 2.0, from - side * width / 2.0);
    let (c, e) = (neck - side * width / 2.0, neck + side * width / 2.0);
    out.push(quad([a, b, c, e], color));
    let w = width * 2.2;
    out.push(quad([neck + side * w / 2.0, neck - side * w / 2.0, to, to], color));
}

/// How near the walker's cell's middle a roaming creature touches them, in cells.
const TOUCH: f32 = 0.7;
/// How near the middle of the cell ahead a creature is reached with A.
const REACH: f32 = 0.9;

impl MapEditor {
    /// The map's spawns record (or a new, empty one).
    pub(super) fn load_spawns(&mut self) {
        self.spawns = match self.content.spawns.entry(&self.map.id) {
            Some(e) => e.value.clone(),
            None => content::Spawns { id: self.map.id.clone(), ..Default::default() },
        };
        self.spawner.reset();
    }

    /// Each zone's pool, then the open water's (the underwater pools matching a diver's depth).
    fn pools(&self) -> Pools {
        let period = period_key(self.period());
        let mut pools: Pools = self.map.zones.iter().map(|z| self.spawns.zones.get(&z.mark).and_then(|p| p.get(period)).cloned().unwrap_or_default()).collect();
        pools.push(self.spawns.underwater_at(period, self.depth()));
        pools
    }

    /// A frame of the creatures' lives.
    pub(super) fn tick(&mut self, now: f64) {
        let dt = ((now - self.last_tick) / 1000.0).clamp(0.0, 0.1);
        self.last_tick = now;
        // (a map with no zones still has its open water, and its swimmers to see off)
        if !self.creatures_on || self.map.zones.is_empty() && self.spawns.underwater.is_empty() && self.spawner.roamers.is_empty() {
            return;
        }
        if self.blocked.is_none() {
            self.blocked = Some(self.map.blocked(&self.content));
        }
        let depth = self.depth();
        let diving = self.walker.is_some() && world::spawn::underwater(depth);
        if diving && self.swimmable.is_none() {
            self.swimmable = Some(self.map.swimmable(&self.content));
        }
        let around = match (&self.walker, &self.swimmable) {
            (Some(w), Some(swimmable)) if diving => Some(world::spawn::Around { cell: w.cell, depth, swimmable }),
            _ => None,
        };
        let pools = self.pools();
        self.spawner.step(&self.map, self.blocked.as_ref().unwrap(), &pools, around, dt);
        // dimmed by how far they are from a diver's level, easing to it
        for r in &mut self.spawner.roamers {
            r.ease_shown(&self.map, depth, dt as f32);
        }
        crate::platform::set_hook("roamers", &self.spawner.roamers.len().to_string());
        let roaming: Vec<String> = self.spawner.roamers.iter().take(8).map(|r| format!("{}:{:.2},{:.2}:{:?}", r.creature, r.pos.x, r.pos.y, r.phase)).collect();
        crate::platform::set_hook("roaming", &roaming.join(";"));
        // id:level:offset (- off a diver):how visible
        let looks: Vec<String> = self
            .spawner
            .roamers
            .iter()
            .take(16)
            .map(|r| format!("{}:{}:{}:{:.2}", r.id, r.level_in(&self.map), r.offset(&self.map, depth).map_or("-".into(), |o| o.to_string()), r.shown))
            .collect();
        crate::platform::set_hook("roamlook", &looks.join(";"));
    }

    /// Where a roaming creature's feet are: at the level it swims at (counted from the water's
    /// surface over its cell, as a diver's depth is: the sea's at level 0, a raised lake's
    /// higher), or on its ground.
    pub(super) fn roamer_feet(&self, r: &world::spawn::Roamer) -> Vec3 {
        let y = match r.elevation {
            Some(l) => {
                (self.water_surface(r.pos.x.floor() as i32, r.pos.y.floor() as i32) as f32 + l as f32) * self.level_height
            }
            None => self.ground_at(r.pos.x, r.pos.y),
        };
        Vec3::new(r.pos.x, y, r.pos.y)
    }

    /// Whether a roaming creature is on a diver's level (or the player isn't diving): only
    /// those trample grass and make sounds.
    pub(super) fn roamer_level_with_player(&self, r: &world::spawn::Roamer) -> bool {
        r.offset(&self.map, self.depth()).is_none_or(|o| o == 0)
    }

    /// The level the walker battles at: their depth while diving, their cell's level else.
    fn battle_level(&self) -> content::Level {
        let depth = self.depth();
        match &self.walker {
            Some(w) if !world::spawn::underwater(depth) => self.map.level_at(w.cell.0, w.cell.1).unwrap_or(0),
            _ => depth,
        }
    }

    /// The roaming creature the walker meets: one touching them, or with `a` one just ahead;
    /// only one on their own level (`can_battle`). Dimmed neighbours are passed through.
    pub(super) fn roamer_met(&self, a: bool) -> Option<usize> {
        let w = self.walker.as_ref()?;
        let d = super::actors::step_of(w.facing);
        let centre = |c: (i32, i32)| Vec2::new(c.0 as f32 + 0.5, c.1 as f32 + 0.5);
        let (own, ahead) = (centre(w.cell), centre((w.cell.0 + d.0, w.cell.1 + d.1)));
        let level = self.battle_level();
        self.spawner.roamers.iter().position(|r| r.can_battle(&self.map, level) && (r.pos.distance(own) < TOUCH || a && r.pos.distance(ahead) < REACH))
    }

    /// A roaming creature met (`roamer_met`) and listed in a wild encounter for where the
    /// walker is: the game is asked for its battle, and it goes from the map.
    pub(super) fn meet_roamer(&mut self, a: bool) {
        if !self.creatures_on {
            return;
        }
        let Some(k) = self.roamer_met(a) else { return };
        let (depth, level) = (self.depth(), self.battle_level());
        let r = &self.spawner.roamers[k];
        let Some(e) = crate::presets::wild_encounter(self.content.encounters.iter(), &r.creature, world::spawn::underwater(depth), level) else { return };
        crate::platform::set_hook("roambattle", &format!("{}:{}:{}", r.creature, level, e.id));
        self.story.battle_over = false;
        self.story.request = Some(super::Request::Wild { encounter: e.id.clone(), creature: r.creature.clone(), level: r.level });
        let r = &mut self.spawner.roamers[k];
        r.phase = Phase::Vanishing;
    }

    /// Who's in a zone's or an underwater pool's list for this time of day.
    fn list_mut(&mut self, pool: Pool) -> &mut Vec<(String, u8)> {
        let period = self.pool_period.clone();
        match pool {
            Pool::Zone(zone) => {
                let mark = self.map.zones[zone].mark.clone();
                self.spawns.zones.entry(mark).or_default().entry(period).or_default()
            }
            Pool::Water(k) => self.spawns.underwater[k].pools.entry(period).or_default(),
        }
    }

    // ------------------------------------------------------------ the panel

    pub(super) fn zones_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Zones");
        ui.horizontal(|ui| {
            mark("uiPaintZones", &ui.radio_value(&mut self.linking, false, "Paint zones"));
            mark("uiLinkMode", &ui.radio_value(&mut self.linking, true, "Link treelines"));
        });
        if self.linking {
            hint(ui, "Drag from the edge of a tree area onto a zone: creatures come out of those trees, roam the zone, then go back.");
        } else {
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.remove_cells, false, "Add cells");
                ui.radio_value(&mut self.remove_cells, true, "Remove");
            });
            ui.add(egui::Slider::new(&mut self.brush, 0..=4).custom_formatter(|v, _| format!("{0}×{0}", v as i32 * 2 + 1)));
            hint(ui, "Alt: the other way. Painting with no zone picked makes one.");
        }
        ui.add_space(4.0);
        for i in 0..self.map.zones.len() {
            let z = &self.map.zones[i];
            let cells = self.map.zone.iter().filter(|&&c| c as usize == i + 1).count();
            if ui.selectable_label(self.zone_sel == Some(i), format!("{} ({}) · {cells} cells", z.name, z.mark)).clicked() {
                self.zone_sel = Some(i);
            }
        }
        if ui.small_button("New zone").clicked() {
            self.checkpoint();
            self.new_zone();
        }
        if let Some(i) = self.zone_sel.filter(|&i| i < self.map.zones.len()) {
            section(ui, "Zone");
            let before = self.map.zones[i].clone();
            let mut remove = false;
            {
                let z = &mut self.map.zones[i];
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut z.name).desired_width(f32::INFINITY));
                });
                ui.add(egui::Slider::new(&mut z.count, 1..=12).text("at once"));
                ui.checkbox(&mut z.appear_inside, "Creatures appear inside").on_hover_text("Off: they only come from linked treelines");
                let (mut lo, mut hi) = (z.stay[0], z.stay[1]);
                ui.add(egui::Slider::new(&mut lo, 5.0..=120.0).text("stay at least").suffix(" s"));
                ui.add(egui::Slider::new(&mut hi, 5.0..=120.0).text("at most").suffix(" s"));
                z.stay = [lo.min(hi), hi.max(lo)];
                if ui.small_button("Remove this zone").clicked() {
                    remove = true;
                }
            }
            if self.map.zones[i] != before {
                self.dirty = true;
            }
            if remove {
                self.checkpoint();
                let mark = self.map.zones[i].mark.clone();
                self.map.remove_zone(i);
                self.spawns.zones.remove(&mark);
                self.zone_sel = None;
                self.spawner.reset();
                return;
            }
            self.pool_panel(ui, Pool::Zone(i));
        }
        section(ui, "Links");
        if self.map.links.is_empty() {
            hint(ui, "None yet: in Link treelines, drag a forest's edge onto a zone.");
        }
        let mut remove = None;
        let mut changed = false;
        for (k, l) in self.map.links.iter_mut().enumerate() {
            let from = self.map.tree_areas.iter().find(|a| a.mark == l.area).map(|a| a.name.clone()).unwrap_or_else(|| l.area.clone());
            let to = self.map.zones.iter().find(|z| z.mark == l.zone).map(|z| z.name.clone()).unwrap_or_else(|| l.zone.clone());
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{from} ({} cells) to {to}", l.treeline.len())).size(12.5));
                if ui.small_button("remove").clicked() {
                    remove = Some(k);
                }
            });
            changed |= ui.add(egui::Slider::new(&mut l.every, 1.0..=60.0).text("every").suffix(" s")).changed();
            let (mut lo, mut hi) = (l.stay[0], l.stay[1]);
            changed |= ui.add(egui::Slider::new(&mut lo, 5.0..=120.0).text("stay at least").suffix(" s")).changed();
            changed |= ui.add(egui::Slider::new(&mut hi, 5.0..=120.0).text("at most").suffix(" s")).changed();
            l.stay = [lo.min(hi), hi.max(lo)];
            ui.add_space(4.0);
        }
        if changed {
            self.dirty = true;
        }
        if let Some(k) = remove {
            self.checkpoint();
            self.map.links.remove(k);
            self.spawner.reset();
        }
        self.underwater_panel(ui);
    }

    /// Who swims around a diver, anywhere on the map: pools, each with where it applies.
    fn underwater_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Underwater");
        hint(ui, "Who swims around a diver, anywhere on the map: every pool whose condition matches the diver's depth.");
        for k in 0..self.spawns.underwater.len() {
            let text = format!("Pool {} · {}", k + 1, condition_text(&self.spawns.underwater[k].condition));
            if ui.selectable_label(self.water_sel == Some(k), text).clicked() {
                self.water_sel = Some(k);
            }
        }
        let new = ui.small_button("New underwater pool");
        mark("uiNewWaterPool", &new);
        if new.clicked() {
            self.spawns.underwater.push(UnderwaterPool { condition: Condition { underwater: Some(true), elevation: None }, ..Default::default() });
            self.water_sel = Some(self.spawns.underwater.len() - 1);
            self.dirty = true;
        }
        let Some(k) = self.water_sel.filter(|&k| k < self.spawns.underwater.len()) else {
            return;
        };
        section(ui, "Underwater pool");
        let min_level = self.content.world().min_level;
        let before = self.spawns.underwater[k].condition.clone();
        let mut remove = false;
        {
            let c = &mut self.spawns.underwater[k].condition;
            ui.horizontal(|ui| {
                ui.label("Underwater");
                ui.radio_value(&mut c.underwater, None, "Any");
                ui.radio_value(&mut c.underwater, Some(true), "Yes");
                ui.radio_value(&mut c.underwater, Some(false), "No");
            });
            let mut some = c.elevation.is_some();
            ui.checkbox(&mut some, "Only at some depths").on_hover_text("The diver's level: 0 is the surface, the depths below it");
            if some {
                let [mut lo, mut hi] = c.elevation.unwrap_or([min_level.max(-3), -1]);
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut lo).range(min_level..=0).prefix("from "));
                    ui.add(egui::DragValue::new(&mut hi).range(min_level..=0).prefix("to "));
                });
                c.elevation = Some([lo.min(hi), hi.max(lo)]);
            } else {
                c.elevation = None;
            }
            if c.underwater == Some(false) {
                hint(ui, "The open water only fills while diving: this pool never will.");
            }
            if ui.small_button("Remove this pool").clicked() {
                remove = true;
            }
        }
        if self.spawns.underwater[k].condition != before {
            self.dirty = true;
        }
        if remove {
            self.spawns.underwater.remove(k);
            self.water_sel = None;
            self.dirty = true;
            return;
        }
        self.pool_panel(ui, Pool::Water(k));
    }

    fn pool_panel(&mut self, ui: &mut egui::Ui, which: Pool) {
        section(ui, "Who lives here");
        ui.horizontal(|ui| {
            for p in ["morning", "day", "night"] {
                if ui.selectable_label(self.pool_period == p, p).clicked() {
                    self.pool_period = p.into();
                }
            }
        });
        let content = self.content.clone();
        let mut remove = None;
        let mut changed = false;
        let pool = self.list_mut(which).clone();
        for (k, (c, lv)) in pool.iter().enumerate() {
            ui.horizontal(|ui| {
                let e = content.creatures.entry(c);
                let name = e.map(|e| e.value.name.clone()).unwrap_or_else(|| c.clone());
                ui.label(name);
                if e.map(|e| e.space == Space::Temporary).unwrap_or(false) {
                    ui.label(RichText::new("temporary").size(10.0).color(super::TEMP));
                }
                let mut l = *lv;
                if ui.add(egui::DragValue::new(&mut l).range(1..=100).prefix("Lv ")).changed() {
                    self.list_mut(which)[k].1 = l;
                    changed = true;
                }
                if ui.small_button("remove").clicked() {
                    remove = Some(k);
                }
            });
        }
        if let Some(k) = remove {
            self.list_mut(which).remove(k);
            changed = true;
        }
        let filter = ui.add(egui::TextEdit::singleline(&mut self.creature_filter).hint_text("Add a creature: type a name").desired_width(f32::INFINITY));
        mark("uiCreatureFilter", &filter);
        let f = self.creature_filter.to_lowercase();
        if !f.is_empty() {
            let found: Vec<(String, String)> = content
                .creatures
                .iter()
                .filter(|c| c.id.contains(&f) || c.name.to_lowercase().contains(&f))
                .take(8)
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect();
            for (k, (id, name)) in found.into_iter().enumerate() {
                let b = ui.small_button(format!("+ {name}"));
                if k == 0 {
                    mark("uiAddFirst", &b);
                }
                if b.clicked() {
                    self.list_mut(which).push((id, 5));
                    changed = true;
                }
            }
        }
        if changed {
            self.dirty = true;
        }
        let n = self.list_mut(which).len();
        crate::platform::set_hook("pool", &n.to_string());
    }

    fn new_zone(&mut self) {
        let n = self.map.zones.len() + 1;
        let mark = self.map.free_zone_mark();
        // nobody lives there yet: a pool the spawns record still has under its letter was a
        // zone's the map no longer has (its file put back to an older one, say)
        self.spawns.zones.remove(&mark);
        self.map.zones.push(Zone { mark, name: format!("Zone {n}"), ..Default::default() });
        self.zone_sel = Some(self.map.zones.len() - 1);
    }

    // ------------------------------------------------------------ the view

    #[allow(clippy::too_many_arguments)]
    pub(super) fn zones_view(&mut self, alt: bool, pressed: bool, down: bool, released: bool, over_view: bool) {
        let cell = self.ground_hit;
        if self.linking {
            self.hover_treeline = match cell {
                Some((x, z)) if self.link_drag.is_none() && self.map.area_edge(x, z) => self.map.treeline(x, z, 5),
                _ => vec![],
            };
            if pressed && over_view && !self.hover_treeline.is_empty() {
                self.link_drag = Some(self.hover_treeline.clone());
            }
            if released {
                if let (Some(line), Some((x, z))) = (self.link_drag.take(), cell) {
                    let zi = self.map.index(x, z).map(|i| self.map.zone[i] as usize).unwrap_or(0);
                    let area = self.map.index(line[0].0, line[0].1).map(|i| self.map.area[i] as usize).unwrap_or(0);
                    if zi > 0 && area > 0 {
                        self.checkpoint();
                        let link = SpawnLink {
                            area: self.map.tree_areas[area - 1].mark.clone(),
                            treeline: line.iter().map(|c| [c.0, c.1]).collect(),
                            zone: self.map.zones[zi - 1].mark.clone(),
                            ..Default::default()
                        };
                        self.map.links.push(link);
                        self.zone_sel = Some(zi - 1);
                        self.spawner.reset();
                        self.status = "Linked: creatures will come out of those trees".into();
                    } else {
                        self.status = "Drop the link on a zone".into();
                    }
                }
            }
            return;
        }
        if pressed && over_view {
            self.checkpoint();
            self.stroke = true;
            if self.zone_sel.is_none() && !(self.remove_cells != alt) {
                self.new_zone();
            }
        }
        if self.stroke && down {
            if let Some(c) = cell {
                let remove = self.remove_cells != alt;
                let mark = if remove { 0 } else { self.zone_sel.map(|z| z as u8 + 1).unwrap_or(0) };
                for c in self.line_to(c) {
                    for (x, z) in self.brush_cells(c) {
                        let i = self.map.index(x, z).unwrap();
                        if self.map.zone[i] != mark && (remove || mark > 0) {
                            self.map.zone[i] = mark;
                            self.zones_changed = true;
                        }
                    }
                }
            }
        }
        if released && self.zones_changed {
            self.zones_changed = false;
            self.spawner.reset();
        }
    }

    /// The ground's height at a cell's centre (a ramp's slope there too).
    pub(super) fn cell_y(&self, x: i32, z: i32) -> f32 {
        self.ground_at(x as f32 + 0.5, z as f32 + 0.5)
    }

    /// The ground's height at a point of the map (a ramp's slope there too).
    pub(super) fn ground_at(&self, px: f32, pz: f32) -> f32 {
        let level = self.map.level_at(px.floor() as i32, pz.floor() as i32).unwrap_or(0);
        self.map.ground_y(px, pz, level, self.level_height)
    }

    fn treeline_centre(&self, line: &[(i32, i32)]) -> Vec3 {
        let n = line.len().max(1) as f32;
        let (sx, sz) = line.iter().fold((0.0, 0.0), |(a, b), c| (a + c.0 as f32 + 0.5, b + c.1 as f32 + 0.5));
        let (x, z) = (sx / n, sz / n);
        Vec3::new(x, self.ground_at(x, z) + 0.1, z)
    }

    fn zone_centre(&self, zone: usize) -> Option<Vec3> {
        let cells: Vec<(i32, i32)> = (0..self.map.height as i32)
            .flat_map(|z| (0..self.map.width as i32).map(move |x| (x, z)))
            .filter(|&(x, z)| self.map.index(x, z).map(|i| self.map.zone[i] as usize == zone + 1).unwrap_or(false))
            .collect();
        if cells.is_empty() {
            return None;
        }
        Some(self.treeline_centre(&cells))
    }

    pub(super) fn zones_shapes(&self, shapes: &mut Vec<Shape>) {
        let lh = self.level_height;
        let rect = |x: f32, y: f32, z: f32, color: [f32; 4]| Shape { kind: ShapeKind::Rect { width: 1.0, depth: 1.0 }, center: Vec3::new(x, y, z), color, additive: false };
        let in_tool = self.tool == super::Tool::Zones;
        if in_tool || self.debug {
            let [x0, z0, x1, z1] = self.near_box();
            for z in z0..z1 {
                for x in x0..x1 {
                    let i = self.map.index(x, z).unwrap();
                    let y = self.map.level[i] as f32 * lh + 0.06;
                    let zi = self.map.zone[i];
                    if zi > 0 {
                        let mut c = ZONE_COLORS[(zi as usize - 1) % ZONE_COLORS.len()];
                        if Some(zi as usize - 1) == self.zone_sel {
                            c[3] = 0.55;
                        }
                        shapes.push(rect(x as f32 + 0.5, y, z as f32 + 0.5, c));
                    } else if self.debug && self.map.area[i] > 0 {
                        shapes.push(rect(x as f32 + 0.5, y, z as f32 + 0.5, [0.1, 0.45, 0.15, 0.3]));
                    }
                }
            }
        }
        if in_tool || self.debug {
            for l in &self.map.links {
                let line: Vec<(i32, i32)> = l.treeline.iter().map(|c| (c[0], c[1])).collect();
                for &(x, z) in &line {
                    shapes.push(rect(x as f32 + 0.5, self.cell_y(x, z) + 0.07, z as f32 + 0.5, [1.0, 0.55, 0.1, 0.45]));
                }
                if let Some(zi) = self.map.zones.iter().position(|z| z.mark == l.zone) {
                    if let Some(to) = self.zone_centre(zi) {
                        arrow(self.treeline_centre(&line), to, 0.28, LINK, shapes);
                    }
                }
            }
        }
        if in_tool {
            for &(x, z) in &self.hover_treeline {
                shapes.push(rect(x as f32 + 0.5, self.cell_y(x, z) + 0.08, z as f32 + 0.5, [1.0, 1.0, 1.0, 0.45]));
            }
            if let (Some(line), Some(p)) = (&self.link_drag, self.ground_point()) {
                arrow(self.treeline_centre(line), p, 0.3, [1.0, 1.0, 1.0, 0.8], shapes);
            }
            if !self.linking {
                if let Some((x, z)) = self.ground_hit {
                    let s = (self.brush * 2 + 1) as f32;
                    shapes.push(Shape { kind: ShapeKind::Rect { width: s, depth: s }, center: Vec3::new(x as f32 + 0.5, self.cell_y(x, z) + 0.09, z as f32 + 0.5), color: [1.0, 1.0, 1.0, 0.3], additive: false });
                }
            }
        }
        if self.debug {
            // where each creature is going
            for r in &self.spawner.roamers {
                let mut from = Vec3::new(r.pos.x, self.ground_at(r.pos.x, r.pos.y) + 0.1, r.pos.y);
                for p in &r.path {
                    let to = Vec3::new(p.x, self.ground_at(p.x, p.y) + 0.1, p.y);
                    let d = Vec3::new(to.x - from.x, 0.0, to.z - from.z).normalize_or_zero();
                    let side = Vec3::new(-d.z, 0.0, d.x) * 0.04;
                    shapes.push(quad([from + side, from - side, to - side, to + side], [1.0, 1.0, 1.0, 0.6]));
                    from = to;
                }
            }
        }
    }

    /// The ground point under the pointer (on its cell's level).
    fn ground_point(&self) -> Option<Vec3> {
        let (x, z) = self.ground_hit?;
        let y = self.cell_y(x, z);
        let (o, d) = self.last_ray?;
        Self::plane(o, d, y).map(|p| p + Vec3::Y * 0.1)
    }

    // ------------------------------------------------------------ the creatures

    /// The lights the roaming creatures carry, where they are and the way they face (as
    /// much of each as there is of its creature).
    pub(super) fn creature_lights(&self) -> Vec<world::lights::PlacedLight> {
        let mut out = vec![];
        for r in &self.spawner.roamers {
            let Some(l) = self.content.creatures.get(&r.creature).and_then(|c| c.light.as_ref()) else { continue };
            // a hidden one (3 levels or more from a diver) carries none
            let (_, dim) = world::spawn::shade(r.shown);
            if dim <= 0.0 {
                continue;
            }
            let feet = self.roamer_feet(r);
            let mut placed = world::lights::carried(l, feet, Vec3::new(r.heading.x, 0.0, r.heading.y));
            placed.light.intensity *= (r.presence.clamp(0.0, 1.0) * dim) as f64;
            out.push(placed);
        }
        out
    }

    /// The roaming creatures as pictures standing on the map (and their shadows).
    pub(super) fn creature_billboards(&mut self, tint: [f32; 4], billboards: &mut Vec<Billboard>, shapes: &mut Vec<Shape>) {
        if !self.creatures_on {
            return;
        }
        let (_, forward) = self.cam.ground_axes();
        let away = Vec2::new(forward.x, forward.z);
        let content = self.content.clone();
        for r in &self.spawner.roamers {
            let Some(e) = content.creatures.entry(&r.creature) else { continue };
            let c = &e.value;
            // one with a model: drawn as it (creature_scene)
            if c.prop.is_some() {
                continue;
            }
            // dimmed and darkened a level or two from a diver, hidden further
            if r.shown <= 0.0 {
                continue;
            }
            let (dark, dim) = world::spawn::shade(r.shown);
            let back = r.moving && r.heading.dot(away) > 0.35;
            let (path, b) = if back { (&c.sprites.back, c.sprites.back_box) } else { (&c.sprites.front, c.sprites.front_box) };
            let pos = self.roamer_feet(r);
            let grow = 0.25 + 0.75 * r.presence.clamp(0.0, 1.0);
            let h = ((c.body.height_m as f32) * 1.1).clamp(0.45, 2.4) * grow;
            shapes.push(Shape { kind: ShapeKind::Disc { radius: 0.3 * h.max(0.6), squash: 0.6 }, center: pos + Vec3::Y * 0.03, color: [0.0, 0.0, 0.0, 0.28 * grow * dim], additive: false });
            let Some(path) = path.as_ref().map(|p| e.space.asset(p)) else { continue };
            match self.sprites.get(&path) {
                Some(Some((w, ht))) => {
                    let (w, ht) = (*w as f32, *ht as f32);
                    let bw = ((b[2] - b[0]).max(1)) as f32;
                    let bh = ((b[3] - b[1]).max(1)) as f32;
                    billboards.push(Billboard {
                        texture: path,
                        pos,
                        size: Vec2::new(h * bw / bh, h),
                        offset: Vec2::ZERO,
                        uv: [b[0] as f32 / w, b[1] as f32 / ht, b[2] as f32 / w, b[3] as f32 / ht],
                        color: [tint[0] * dark, tint[1] * dark, tint[2] * dark, tint[3] * r.shown],
                        casts_shadow: false,
                        toon: c.toon,
                    });
                }
                Some(None) => {}
                None => {
                    if !self.sprites_wanted.contains(&path) {
                        self.sprites_wanted.push(path);
                    }
                }
            }
        }
    }

    /// The roaming creatures that have a model (their record's `prop`), added to `out`: each
    /// standing where it is, facing the way it goes, as big as there is of it (it grows in
    /// and shrinks away). Only those fully shown: the ones dimmed by a diver's level are
    /// `creature_faded`.
    pub(super) fn creature_scene(&self, out: &mut world::mesh::Scene) {
        if !self.creatures_on {
            return;
        }
        for r in self.spawner.roamers.iter().filter(|r| r.shown >= 1.0) {
            self.creature_model(r, out);
        }
    }

    /// One roaming creature's model, where it is, added to `out` (false: it has none).
    fn creature_model(&self, r: &world::spawn::Roamer, out: &mut world::mesh::Scene) -> bool {
        let Some(prop) = self.content.creatures.get(&r.creature).and_then(|c| c.prop.as_ref()).and_then(|p| self.content.props.get(p)) else { return false };
        let pos = self.roamer_feet(r);
        let grow = 0.25 + 0.75 * r.presence.clamp(0.0, 1.0);
        // facing 0 looks along +z, 90 along -x (actors::step_of)
        let facing = (-r.heading.x).atan2(r.heading.y).to_degrees();
        out.append(&world::mesh::prop_scene(prop, &self.models), world::mesh::placement(pos, facing, grow));
        true
    }

    /// The models of the roaming creatures dimmed a level or two from a diver (or fading to
    /// it), darkened, each with how see-through it's drawn; hidden ones not at all.
    pub(super) fn creature_faded(&self) -> Vec<(world::mesh::Scene, f32)> {
        if !self.creatures_on {
            return vec![];
        }
        let mut out = vec![];
        for r in self.spawner.roamers.iter().filter(|r| r.shown > 0.0 && r.shown < 1.0) {
            let mut part = world::mesh::Scene::default();
            if !self.creature_model(r, &mut part) {
                continue;
            }
            let (dark, _) = world::spawn::shade(r.shown);
            for v in part.plain.vertices.iter_mut().chain(part.textured.values_mut().flat_map(|m| m.vertices.iter_mut())) {
                for c in &mut v.color[..3] {
                    *c *= dark;
                }
            }
            out.push((part, r.shown));
        }
        out
    }

    /// Loads the creatures' pictures the frames asked for.
    pub(super) fn load_sprites(&mut self, r: &mut SceneRenderer, rs: &eframe::egui_wgpu::RenderState) {
        let wanted = std::mem::take(&mut self.sprites_wanted);
        for path in wanted {
            if r.has_texture(&path) {
                let size = r.texture_size(&path);
                self.sprites.insert(path, size);
                continue;
            }
            self.files.request(&path);
            match self.files.get(&path) {
                Load::Pending => self.sprites_wanted.push(path),
                Load::Failed(_) => {
                    self.sprites.insert(path, None);
                }
                Load::Ready(bytes) => match image::load_from_memory(&bytes) {
                    Ok(img) => {
                        let img = img.to_rgba8();
                        let (w, h) = img.dimensions();
                        r.add_texture(&rs.device, &rs.queue, &path, &img, w, h, false);
                        self.sprites.insert(path, Some((w, h)));
                    }
                    Err(_) => {
                        self.sprites.insert(path, None);
                    }
                },
            }
        }
    }

    /// Saves the spawns record where its creatures allow: temporary/ while it names a
    /// placeholder, content/ when it only names the game's own creatures.
    pub(super) fn save_spawns(&mut self) -> Option<String> {
        self.spawns.id = self.map.id.clone();
        self.spawns.zones.retain(|mark, periods| {
            periods.retain(|_, pool| !pool.is_empty());
            !periods.is_empty() && self.map.zones.iter().any(|z| &z.mark == mark)
        });
        for pool in &mut self.spawns.underwater {
            pool.pools.retain(|_, list| !list.is_empty());
        }
        if self.spawns.zones.is_empty() && self.spawns.underwater.is_empty() {
            return None;
        }
        let named = self.spawns.zones.values().flat_map(|p| p.values()).chain(self.spawns.underwater.iter().flat_map(|p| p.pools.values()));
        let placeholder = named.flatten().any(|(c, _)| self.content.creatures.entry(c).map(|e| e.space == Space::Temporary).unwrap_or(true));
        let space = if placeholder { Space::Temporary } else { Space::Content };
        #[cfg(not(target_arch = "wasm32"))]
        let saved = {
            let root = std::path::PathBuf::from(std::env::var("GAME_ROOT").unwrap_or_else(|_| ".".into()));
            content::disk::save(&root, space, &self.spawns).map(|p| p.display().to_string())
        };
        #[cfg(target_arch = "wasm32")]
        let saved = {
            let name = format!("{}.spawns.json", self.spawns.id);
            super::saving::browser_save_record(space, &self.spawns, &name).map(|kept| if kept { "this browser".to_string() } else { format!("{name} (put it in {}/data/spawns/{}.json)", space.dir(), self.spawns.id) })
        };
        let mut c = (*self.content).clone();
        c.spawns.put(self.spawns.clone(), space);
        self.content = std::sync::Arc::new(c);
        Some(match saved {
            Ok(p) => format!("creatures in {p}"),
            Err(e) => format!("creatures not saved: {e}"),
        })
    }

    /// For the debug panel: what's roaming.
    pub(super) fn roamer_summary(&self) -> String {
        let coming = self.spawner.roamers.iter().filter(|r| r.phase == Phase::Coming).count();
        let leaving = self.spawner.roamers.iter().filter(|r| r.phase == Phase::Leaving).count();
        format!("{} creatures · {coming} coming · {leaving} going back", self.spawner.roamers.len())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::super::Request;
    use super::*;

    /// Nobody on the map pushes the grass; the walker does, at its feet, as wide as a
    /// walker is; and nothing when the checks turn the trampling off.
    #[test]
    fn whoever_walks_through_the_grass_pushes_it_aside() {
        let mut ed = MapEditor::new(Arc::new(content::Content::default()), None, crate::platform::Files::new("."));
        assert!(ed.pushers(0.0).is_empty(), "nobody about");
        ed.walk_to(3, 3);
        let p = ed.pushers(1000.0);
        assert_eq!(p.len(), 1, "just arrived: no trail yet");
        assert!((3.0..4.0).contains(&p[0].at.x) && (3.0..4.0).contains(&p[0].at.z) && p[0].reach > 0.3 && p[0].reach < 1.0 && p[0].strength == 1.0, "{p:?}");
        ed.trample = false;
        assert!(ed.pushers(1000.0).is_empty(), "turned off for the checks");
    }

    #[test]
    fn a_new_zone_starts_with_nobody() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/tests").join(format!("zones-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut ed = MapEditor::new(Arc::new(content::Content::default()), None, crate::platform::Files::new(root.to_str().unwrap()));
        // the map has zone "a"; the spawns record also has creatures under "b", a zone gone
        // from the map
        ed.map.zones = vec![Zone { mark: "a".into(), ..Default::default() }];
        ed.spawns.zones.insert("a".into(), [("day".to_string(), vec![("one".to_string(), 5)])].into());
        ed.spawns.zones.insert("b".into(), [("day".to_string(), vec![("two".to_string(), 5), ("three".to_string(), 7)])].into());
        ed.new_zone();
        assert_eq!(ed.map.zones.last().map(|z| z.mark.as_str()), Some("b"), "the letter that's free on the map");
        assert_eq!(ed.zone_sel, Some(1));
        assert!(ed.list_mut(Pool::Zone(1)).is_empty(), "nobody in it");
        assert_eq!(ed.spawns.zones["a"]["day"].len(), 1, "the other zones' creatures kept");
        std::fs::remove_dir_all(&root).ok();
    }

    /// Creatures 0, 1, 2 and 3 levels from a diver: shown as `dim` says (the last hidden),
    /// only the level one tramples and is heard; back at the surface all fade back in.
    #[test]
    fn creatures_dim_by_their_level_off_a_diver() {
        let mut ed = MapEditor::new(Arc::new(content::Content::default()), None, crate::platform::Files::new("."));
        let mut m = world::WorldMap::new("t", "Test", 12, 8, "grass");
        m.level.fill(-1);
        for (k, mark) in ["a", "b", "c", "d"].into_iter().enumerate() {
            m.zones.push(Zone { mark: mark.into(), count: 2, appear_inside: true, stay: [60.0, 60.0], ..Default::default() });
            for z in 1..7 {
                for x in [2 + 2 * k, 3 + 2 * k] {
                    m.zone[z * 12 + x] = k as u8 + 1;
                    m.level[z * 12 + x] = -1 - k as i8;
                }
            }
            let pool: std::collections::BTreeMap<String, Vec<(String, u8)>> = ["morning", "day", "night"].into_iter().map(|p| (p.to_string(), vec![(format!("c{k}"), 5)])).collect();
            ed.spawns.zones.insert(mark.into(), pool);
        }
        ed.map = m;
        ed.blocked = None;
        ed.creatures_on = true;
        ed.walk_to(0, 0);
        ed.walker.as_mut().unwrap().depth = -1;
        let mut now = 0.0;
        let mut run = |ed: &mut MapEditor, secs: f64| {
            for _ in 0..(secs * 60.0) as usize {
                now += 1000.0 / 60.0;
                ed.tick(now);
            }
        };
        run(&mut ed, 15.0);
        let mut offsets = std::collections::BTreeSet::new();
        for r in ed.spawner.roamers.iter().filter(|r| r.presence >= 1.0) {
            let o = r.offset(&ed.map, -1).unwrap();
            assert_eq!(r.shown, world::spawn::dim(o).0, "{} at level {}", r.creature, r.level_in(&ed.map));
            assert_eq!(ed.roamer_level_with_player(r), o == 0);
            offsets.insert(o);
        }
        assert_eq!(offsets.into_iter().collect::<Vec<_>>(), [0, 1, 2, 3], "one of each");
        let look = crate::platform::hook("roamlook").unwrap();
        assert!(look.split(';').any(|l| l.ends_with(":3:0.00")) && look.split(';').any(|l| l.ends_with(":0:1.00")), "{look}");
        // up to the surface: everyone fades back in, nobody's gone
        let ids: Vec<u32> = ed.spawner.roamers.iter().map(|r| r.id).collect();
        ed.walker.as_mut().unwrap().depth = 0;
        run(&mut ed, world::spawn::SHOWN_EASE as f64 + 0.05);
        assert!(ed.spawner.roamers.iter().all(|r| r.shown == 1.0 && ed.roamer_level_with_player(r)));
        assert!(ids.iter().all(|id| ed.spawner.roamers.iter().any(|r| r.id == *id)), "nobody respawned");
    }

    /// Creatures on bands at -1 to -4 met by a walker: only one on the walker's level, fully
    /// there and listed in a matching wild encounter starts a battle (led by it, and it goes);
    /// dimmed neighbours touched or faced set nothing off.
    #[test]
    fn only_a_creature_on_the_walker_s_level_can_be_battled() {
        let mut c = content::Content::default();
        let pools: std::collections::BTreeMap<String, Vec<(String, u8)>> = ["morning", "day", "night"].into_iter().map(|p| (p.to_string(), (0..3).map(|k| (format!("c{k}"), 5)).collect())).collect();
        c.encounters.put(content::Encounter { id: "bands".into(), kind: "wild".into(), pools, ..Default::default() }, Space::Content);
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new("."));
        let mut m = world::WorldMap::new("t", "Test", 12, 8, "grass");
        m.level.fill(-1);
        for (k, mark) in ["a", "b", "c", "d"].into_iter().enumerate() {
            m.zones.push(Zone { mark: mark.into(), count: 2, appear_inside: true, stay: [60.0, 60.0], ..Default::default() });
            for z in 1..7 {
                for x in [2 + 2 * k, 3 + 2 * k] {
                    m.zone[z * 12 + x] = k as u8 + 1;
                    m.level[z * 12 + x] = -1 - k as i8;
                }
            }
            let pool: std::collections::BTreeMap<String, Vec<(String, u8)>> = ["morning", "day", "night"].into_iter().map(|p| (p.to_string(), vec![(format!("c{k}"), 5 + k as u8)])).collect();
            ed.spawns.zones.insert(mark.into(), pool);
        }
        ed.map = m;
        ed.blocked = None;
        ed.creatures_on = true;
        ed.walk_to(0, 0);
        let mut now = 0.0;
        let mut run = |ed: &mut MapEditor, secs: f64| {
            for _ in 0..(secs * 60.0) as usize {
                now += 1000.0 / 60.0;
                ed.tick(now);
            }
        };
        // the walker on a creature's own cell, or the cell before it facing it (A)
        let meet = |ed: &mut MapEditor, id: u32, a: bool| -> Option<Request> {
            let k = ed.spawner.roamers.iter().position(|r| r.id == id).unwrap();
            let cell = (ed.spawner.roamers[k].pos.x.floor() as i32, ed.spawner.roamers[k].pos.y.floor() as i32);
            ed.spawner.roamers[k].pos = Vec2::new(cell.0 as f32 + 0.5, cell.1 as f32 + 0.5);
            let w = ed.walker.as_mut().unwrap();
            (w.cell, w.facing) = if a { ((cell.0, cell.1 - 1), 0.0) } else { (cell, 0.0) };
            ed.story.request = None;
            ed.meet_roamer(a);
            ed.story.request.take()
        };
        for depth in [-1, -2, -4] {
            ed.walker.as_mut().unwrap().depth = depth;
            run(&mut ed, 15.0);
            let here: Vec<(u32, u8, String, u8)> = ed.spawner.roamers.iter().filter(|r| r.presence >= 1.0 && r.phase != Phase::Vanishing).map(|r| (r.id, r.offset(&ed.map, depth).unwrap(), r.creature.clone(), r.level)).collect();
            assert!(here.iter().any(|h| h.1 == 0) && here.iter().any(|h| h.1 > 0), "at {depth}: {here:?}");
            for (id, offset, creature, level) in here {
                let listed = creature != "c3";
                let got = meet(&mut ed, id, false);
                if offset == 0 && listed {
                    assert_eq!(got, Some(Request::Wild { encounter: "bands".into(), creature: creature.clone(), level }), "at {depth}: {creature} on its level");
                    assert_eq!(ed.spawner.roamers.iter().find(|r| r.id == id).unwrap().phase, Phase::Vanishing, "met: it goes");
                    assert_eq!(crate::platform::hook("roambattle").unwrap(), format!("{creature}:{depth}:bands"));
                } else {
                    assert_eq!(got, None, "at {depth}: {creature} {offset} levels off (listed: {listed}) touched");
                    assert_eq!(meet(&mut ed, id, true), None, "at {depth}: {creature} {offset} levels off faced with A");
                }
            }
        }
        // on the surface, on the dry ground of band a (-1): its creatures, not band b's (-2)
        ed.walker.as_mut().unwrap().depth = 0;
        run(&mut ed, 20.0);
        let mut seen = std::collections::BTreeSet::new();
        let here: Vec<(u32, content::Level)> = ed.spawner.roamers.iter().filter(|r| r.presence >= 1.0 && r.phase != Phase::Vanishing && r.creature != "c3").map(|r| (r.id, r.level_in(&ed.map))).collect();
        for (id, level) in here {
            // stood on its own cell: the same level, so a battle
            assert!(meet(&mut ed, id, false).is_some(), "level {level} on its own ground");
            seen.insert(level);
        }
        assert!(seen.len() >= 2, "{seen:?}");
        // a creature one cell up a cliff, faced with A from below: not on the walker's level
        let b = ed.spawner.roamers.iter().find(|r| r.presence >= 1.0 && r.phase != Phase::Vanishing && r.creature == "c1").map(|r| r.id);
        if let Some(id) = b {
            let k = ed.spawner.roamers.iter().position(|r| r.id == id).unwrap();
            ed.spawner.roamers[k].pos = Vec2::new(4.5, 3.5);
            let w = ed.walker.as_mut().unwrap();
            (w.cell, w.facing) = ((3, 3), 270.0);
            ed.story.request = None;
            ed.meet_roamer(true);
            assert_eq!(ed.story.request, None, "a level below it");
        }
    }

    /// A sea with no zones: a diver has its open water fill around them from the pools that
    /// match their depth, and the swimmers go once they surface.
    #[test]
    fn the_open_water_fills_around_a_diver_on_a_map_with_no_zones() {
        let mut c = content::Content::default();
        c.terrains.put(content::Terrain { id: "sea".into(), name: "Sea".into(), walk: "water".into(), ..Default::default() }, content::Space::Content);
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new("."));
        let mut m = world::WorldMap::new("t", "Test", 24, 24, "sea");
        m.level.fill(-6);
        ed.map = m;
        ed.blocked = None;
        ed.swimmable = None;
        let every = |who: &str| -> std::collections::BTreeMap<String, Vec<(String, u8)>> { ["morning", "day", "night"].into_iter().map(|p| (p.to_string(), vec![(who.to_string(), 5)])).collect() };
        ed.spawns.underwater.push(UnderwaterPool { condition: Condition { underwater: Some(true), elevation: Some([-3, -1]) }, pools: every("shallow") });
        ed.spawns.underwater.push(UnderwaterPool { condition: Condition { underwater: Some(true), elevation: Some([-20, -4]) }, pools: every("deep") });
        ed.creatures_on = true;
        ed.walk_to(12, 12);
        let mut now = 0.0;
        let mut run = |ed: &mut MapEditor, secs: f64| {
            for _ in 0..(secs * 60.0) as usize {
                now += 1000.0 / 60.0;
                ed.tick(now);
            }
        };
        run(&mut ed, 10.0);
        assert!(ed.spawner.roamers.is_empty(), "nobody at the surface");
        ed.walker.as_mut().unwrap().depth = -2;
        run(&mut ed, 20.0);
        assert!(!ed.spawner.roamers.is_empty(), "the open water stayed empty");
        for r in &ed.spawner.roamers {
            let level = r.elevation.expect("an open-water creature");
            assert!((-6..=0).contains(&level) && (level + 2).abs() <= 4 && r.creature == "shallow", "{} at {level}", r.creature);
        }
        assert_eq!(crate::platform::hook("roamers").unwrap(), ed.spawner.roamers.len().to_string());
        // a swimmer's feet at its level under the sea's surface (0)
        let lh = ed.level_height;
        let mut swimmer = ed.spawner.roamers[0].clone();
        assert_eq!(ed.roamer_feet(&swimmer).y, swimmer.elevation.unwrap() as f32 * lh);
        // back at the surface: they shrink away
        ed.walker.as_mut().unwrap().depth = 0;
        run(&mut ed, 1.0);
        assert!(ed.spawner.roamers.is_empty(), "swimmers left at the surface");
        // on a lake raised on a plateau at 3 (its rim's floor at 3, its middle dug to 1), a
        // level under its surface is level 2, not -1 in the ground under it
        let mut m = world::WorldMap::new("t", "Test", 24, 24, "grass");
        m.level.fill(3);
        let sea = m.terrain_index("sea");
        for z in 8..17 {
            for x in 8..17 {
                let i = m.index(x, z).unwrap();
                m.terrain[i] = sea;
                if (9..16).contains(&x) && (9..16).contains(&z) {
                    m.level[i] = 1;
                }
            }
        }
        ed.map = m;
        (swimmer.pos, swimmer.elevation) = (glam::Vec2::new(12.5, 12.5), Some(-1));
        assert_eq!(ed.roamer_feet(&swimmer).y, 2.0 * lh, "a level under the raised lake's surface");
    }

    /// An underwater pool's list is its own, by time of day, beside the zones'; its condition
    /// reads in a few words.
    #[test]
    fn an_underwater_pool_keeps_its_own_creatures() {
        let mut ed = MapEditor::new(Arc::new(content::Content::default()), None, crate::platform::Files::new("."));
        ed.map.zones = vec![Zone { mark: "a".into(), ..Default::default() }];
        ed.spawns.underwater.push(UnderwaterPool { condition: Condition { underwater: Some(true), elevation: Some([-3, -1]) }, ..Default::default() });
        ed.list_mut(Pool::Water(0)).push(("finny".into(), 6));
        ed.pool_period = "night".into();
        ed.list_mut(Pool::Water(0)).push(("glow".into(), 9));
        assert_eq!(ed.spawns.underwater[0].pools["day"], [("finny".to_string(), 6)]);
        assert_eq!(ed.spawns.underwater[0].pools["night"], [("glow".to_string(), 9)]);
        assert!(ed.list_mut(Pool::Zone(0)).is_empty() && ed.spawns.zones["a"].len() == 1, "the zone's list apart");
        assert_eq!(condition_text(&ed.spawns.underwater[0].condition), "underwater, levels -3 to -1");
        assert_eq!(condition_text(&Condition { underwater: None, elevation: Some([-2, -2]) }), "anywhere, level -2");
        assert_eq!(condition_text(&Condition::default()), "anywhere, any level");
    }
}
