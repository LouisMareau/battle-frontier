//! The Visual effects panel's preview: the system shown played on the editor's view, at the
//! camera's target, as the game plays it (its own `Effects`, apart from the map's, drawn into the
//! same frame: glow, bloom, the particles' lights, the pixelation when it's on). Compiled anew
//! from the content whenever the record changes, so an edit shows at once. Pause, Restart, and a
//! scrub that plays it again from its seed to the time picked (the runtime is deterministic: the
//! same seed, parameters and steps give the same particles); its seed and its user parameters
//! (sliders, within their range) set the same way. A system done starts over. "Simulation only"
//! leaves the renderers out and draws its particles as points in the panel, to see the
//! simulation alone.
//!
//! Hooks for the checks: `vfxpreview` (`off`, `playing`, `paused`), `vfxpreviewalive` (its own:
//! the map's systems have `vfxalive`), `vfxtime` (seconds), `vfxbatches` (the batches it draws on
//! the view), `vfxpreviewerror`.

use std::collections::BTreeMap;
use std::sync::Arc;

use content::{Content, VfxParam, VfxType};
use egui::{Color32, RichText};
use glam::Vec3;
use serde_json::Value;
use world::vfx_sim::{self, Anchor, Effects, Ground, Quality};

use super::{hint, mark, warn, MapEditor};
use crate::platform;

/// How long a system that has no `duration` is scrubbed over, in seconds.
const LOOSE_SECONDS: f32 = 5.0;
/// The pixelation's density while previewing, as the Options' first comes.
const DENSITY: f32 = 0.35;
/// The most steps a replay runs at once when the preview plays on after an edit, a new seed or
/// a parameter (10 s): a system that loops would else be replayed from its seed for as long as
/// it has played, and the editor would stall while it is.
const MOST_REPLAYED: u64 = 600;

/// Where a replay after an edit picks up, `steps` into a system that starts over every `period`
/// steps (0: it doesn't loop): there when that's no further than `MOST_REPLAYED`, else as far
/// as that goes at the same point of its loop (or at `MOST_REPLAYED`, a loop being longer).
fn horizon(steps: u64, period: u64) -> u64 {
    if steps <= MOST_REPLAYED {
        return steps;
    }
    if period == 0 || period > MOST_REPLAYED {
        return MOST_REPLAYED;
    }
    let phase = steps % period;
    phase + (MOST_REPLAYED - phase) / period * period
}

pub(super) struct Preview {
    /// playing on the view
    pub on: bool,
    pub paused: bool,
    /// the renderers left out: the particles as points in the panel
    pub sim_only: bool,
    /// the view pixelated as the game's Options can make it, and how dense
    pub pixelation: bool,
    pub density: f32,
    pub seed: u64,
    /// the user parameters' values set by the sliders (the rest as their records say)
    pub params: BTreeMap<String, Value>,
    fx: Option<Effects>,
    /// what it plays: the system's id and its record's text, and the content it was compiled from
    built: Option<(String, String)>,
    content: Option<Arc<Content>>,
    /// where it plays
    at: Vec3,
    /// how many steps it has run since it started
    steps: u64,
    /// why it can't play, as the content check says
    pub error: Option<String>,
    /// the view's pixelation is the preview's (to be put back when it stops)
    pixelated: bool,
}

impl Default for Preview {
    fn default() -> Self {
        Preview { on: false, paused: false, sim_only: false, pixelation: false, density: DENSITY, seed: 0, params: BTreeMap::new(), fx: None, built: None, content: None, at: Vec3::ZERO, steps: 0, error: None, pixelated: false }
    }
}

impl Preview {
    /// Seconds it has played since it started.
    pub fn time(&self) -> f32 {
        vfx_sim::seconds(self.steps)
    }

    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// What it plays, as the view draws it (none when off, or the simulation alone).
    pub fn drawn(&self) -> Option<&Effects> {
        self.fx.as_ref().filter(|_| self.on && !self.sim_only)
    }

    pub fn effects(&self) -> Option<&Effects> {
        self.fx.as_ref().filter(|_| self.on)
    }

    /// Whether it plays something else than system `id` with this text (another picked, or an
    /// edit since).
    pub fn stale(&self, id: &str, text: &str) -> bool {
        self.built.as_ref().is_none_or(|(i, t)| i != id || t != text)
    }

    /// Plays system `id` of `content` from its seed at `at`, compiled anew, run `steps` steps on
    /// at once (a scrub, or the time it was at before an edit).
    pub fn start(&mut self, content: Arc<Content>, (id, text): (&str, String), at: Vec3, quality: Quality, ground: &dyn Ground, steps: u64) {
        let (mut fx, problems) = Effects::from_content(&content, quality);
        fx.set_focus(at);
        let mine = format!("vfx/{id}: ");
        let problems: Vec<&str> = problems.iter().filter_map(|p| p.strip_prefix(&mine)).collect();
        self.error = (!problems.is_empty()).then(|| problems.join("; "));
        if fx.play(id, &self.params, self.seed, Anchor::at(at)).is_none() && self.error.is_none() {
            self.error = Some(format!("{id} can't play"));
        }
        fx.run(steps, ground);
        (self.fx, self.built, self.content, self.at, self.steps) = (Some(fx), Some((id.to_string(), text)), Some(content), at, steps);
    }

    /// Plays it again from its seed, `steps` steps on (as it was compiled).
    pub fn replay(&mut self, quality: Quality, ground: &dyn Ground, steps: u64) {
        if let (Some(content), Some((id, text))) = (self.content.clone(), self.built.clone()) {
            self.start(content, (&id, text), self.at, quality, ground, steps);
        }
    }

    /// `dt` seconds on (unless paused); a system done starts over.
    pub fn advance(&mut self, dt: f64, quality: Quality, ground: &dyn Ground) {
        if !self.on || self.paused {
            return;
        }
        let Some(fx) = &mut self.fx else { return };
        fx.set_quality(quality);
        fx.set_focus(self.at);
        self.steps += fx.advance(dt, ground) as u64;
        if fx.is_empty() && self.error.is_none() {
            self.replay(quality, ground, 0);
        }
    }

    /// Stops it: nothing plays, nothing is kept.
    pub fn stop(&mut self) {
        (self.on, self.fx, self.built, self.content, self.steps) = (false, None, None, None, 0);
    }
}

/// How long a system is scrubbed over: its duration, or a few seconds when it has none.
fn span(duration: f64) -> f32 {
    if duration > 0.0 {
        duration as f32
    } else {
        LOOSE_SECONDS
    }
}

/// A user parameter's slider (or box), changing `value`: whether it changed. Types with no
/// slider (vectors, colours) say so.
pub(super) fn param_field(ui: &mut egui::Ui, name: &str, p: &VfxParam, value: &mut Value) -> bool {
    let range = |lo: f64, hi: f64| (p.min.as_ref().and_then(|n| n.as_f64()).unwrap_or(lo), p.max.as_ref().and_then(|n| n.as_f64()).unwrap_or(hi));
    let r = match p.kind() {
        Some(VfxType::Float) => {
            let (lo, hi) = range(0.0, 10.0);
            let mut v = value.as_f64().unwrap_or(lo);
            let r = ui.add(egui::Slider::new(&mut v, lo..=hi).text(name));
            if r.changed() {
                *value = serde_json::json!(v);
            }
            r
        }
        Some(VfxType::Int) => {
            let (lo, hi) = range(0.0, 100.0);
            let mut v = value.as_i64().unwrap_or(lo as i64);
            let r = ui.add(egui::Slider::new(&mut v, lo as i64..=hi as i64).text(name));
            if r.changed() {
                *value = serde_json::json!(v);
            }
            r
        }
        Some(VfxType::Bool) => {
            let mut v = value.as_bool().unwrap_or(false);
            let r = ui.checkbox(&mut v, name);
            if r.changed() {
                *value = Value::Bool(v);
            }
            r
        }
        Some(VfxType::Enum) => {
            let mut v = value.as_str().unwrap_or_default().to_string();
            let r = egui::ComboBox::from_id_salt(("vfx-param", name)).selected_text(format!("{name}: {v}")).show_ui(ui, |ui| {
                for name in &p.values {
                    ui.selectable_value(&mut v, name.clone(), name);
                }
            });
            let changed = value.as_str() != Some(v.as_str());
            if changed {
                *value = Value::String(v);
            }
            mark(&format!("uiVfxParam_{name}"), &r.response);
            return changed;
        }
        _ => {
            hint(ui, &format!("{name} ({}): set in the record", p.ty));
            return false;
        }
    };
    mark(&format!("uiVfxParam_{name}"), &r);
    r.changed()
}

impl MapEditor {
    /// The preview `dt` seconds on, and the view's pixelation as it asks; it stops when the panel
    /// closes or shows no system.
    pub(super) fn tick_preview(&mut self, dt: f64) {
        let showing = self.vfx_edit.open && matches!(self.vfx_edit.picked, Some(super::vfx_edit::Picked::System(_)));
        if !showing && self.vfx_edit.preview.on {
            self.vfx_edit.preview.stop();
        }
        let quality = self.vfx_quality();
        let (map, lh) = (&self.map, self.level_height);
        let ground = |x: f32, z: f32| map.ground_at(x.floor() as i32, z.floor() as i32).map_or(0.0, |l| l as f32 * lh);
        let p = &mut self.vfx_edit.preview;
        p.advance(dt, quality, &ground);
        // the view pixelated while it previews so (never in the game's overworld, whose
        // pixelation is the Options')
        let want = p.on && p.pixelation && !self.play;
        if want {
            self.retro.pixelation = Some(p.density.clamp(0.0, 1.0));
        } else if p.pixelated {
            self.retro.pixelation = None;
        }
        p.pixelated = want;
    }

    /// Plays the system shown on the view (again), `steps` steps on: as it's been changed in the
    /// panel (`vfx_played`).
    fn preview_start(&mut self, id: &str, text: String, steps: u64) {
        let (quality, at, content) = (self.vfx_quality(), self.cam.target, self.vfx_played());
        let (map, lh) = (&self.map, self.level_height);
        let ground = |x: f32, z: f32| map.ground_at(x.floor() as i32, z.floor() as i32).map_or(0.0, |l| l as f32 * lh);
        self.vfx_edit.preview.start(content, (id, text), at, quality, &ground, steps);
    }

    /// The preview's controls, beside the graph, for system `id` (its record's text `text`).
    pub(super) fn preview_panel(&mut self, ui: &mut egui::Ui, id: &str, text: &str) {
        let content = self.content.clone();
        let Some(system) = content.vfx.get(id) else { return };
        let period = if system.looping { vfx_sim::steps_of(system.duration as f32) } else { 0 };
        ui.heading("Preview");
        let mut on = self.vfx_edit.preview.on;
        let r = ui.checkbox(&mut on, "Play on the view").on_hover_text("At the camera's target, drawn as in the game: glow, bloom, the particles' lights");
        mark("uiVfxPreview", &r);
        if r.changed() {
            if on {
                self.vfx_edit.preview.on = true;
                self.preview_start(id, text.to_string(), 0);
            } else {
                self.vfx_edit.preview.stop();
            }
        }
        // a record changed (an edit, or another picked) plays anew where it was
        if self.vfx_edit.preview.on && self.vfx_edit.preview.stale(id, text) {
            let same = self.vfx_edit.preview.built.as_ref().is_some_and(|(i, _)| i == id);
            let steps = if same { horizon(self.vfx_edit.preview.steps(), period) } else { 0 };
            self.preview_start(id, text.to_string(), steps);
        }
        let (quality, map, lh) = (self.vfx_quality(), &self.map, self.level_height);
        let ground = |x: f32, z: f32| map.ground_at(x.floor() as i32, z.floor() as i32).map_or(0.0, |l| l as f32 * lh);
        let p = &mut self.vfx_edit.preview;
        let mut replay = None;
        ui.add_enabled_ui(p.on, |ui| {
            ui.horizontal(|ui| {
                let pause = ui.button(if p.paused { "Play" } else { "Pause" });
                mark("uiVfxPause", &pause);
                if pause.clicked() {
                    p.paused = !p.paused;
                }
                let restart = ui.button("Restart").on_hover_text("From its seed, at 0 s");
                mark("uiVfxRestart", &restart);
                if restart.clicked() {
                    replay = Some(0);
                }
            });
            let mut t = p.time().min(span(system.duration));
            let scrub = ui.add(egui::Slider::new(&mut t, 0.0..=span(system.duration)).suffix(" s").text("time")).on_hover_text("Played again from its seed to the time picked");
            mark("uiVfxScrub", &scrub);
            if scrub.changed() {
                p.paused = true;
                replay = Some(vfx_sim::steps_of(t));
            }
            let seed = ui.add(egui::DragValue::new(&mut p.seed).prefix("seed ")).on_hover_text("Each seed plays it a little differently; the same one, the same");
            mark("uiVfxSeed", &seed);
            if seed.changed() {
                replay = Some(horizon(p.steps(), period));
            }
            if !system.user.is_empty() {
                ui.label(RichText::new("User parameters").strong());
                for (name, param) in &system.user {
                    let mut v = p.params.get(name).cloned().unwrap_or_else(|| param.default.clone());
                    if param_field(ui, name, param, &mut v) {
                        p.params.insert(name.clone(), v);
                        replay = Some(horizon(p.steps(), period));
                    }
                }
            }
            ui.separator();
            let r = ui.checkbox(&mut p.sim_only, "Simulation only (points, no renderers)").on_hover_text("The particles alone, drawn as points here; nothing on the view");
            mark("uiVfxSimOnly", &r);
            ui.horizontal(|ui| {
                let r = ui.checkbox(&mut p.pixelation, "Pixelation");
                mark("uiVfxPixelation", &r);
                ui.add_enabled(p.pixelation, egui::Slider::new(&mut p.density, 0.0..=1.0).show_value(false)).on_hover_text("How dense its pixels are, as in the Options");
            });
        });
        if let Some(steps) = replay {
            p.replay(quality, &ground, steps);
        }
        let alive = p.effects().map_or(0, Effects::alive);
        if p.on {
            ui.label(RichText::new(format!("{alive} particles · {:.2} s", p.time())).color(Color32::GRAY));
        }
        if let Some(e) = &p.error {
            warn(ui, e);
        }
        if p.on && p.sim_only {
            points(ui, p);
        } else {
            hint(ui, "It plays at the camera's target: move the camera to look round it.");
        }
        platform::set_hook("vfxpreview", if !p.on { "off" } else if p.paused { "paused" } else { "playing" });
        platform::set_hook("vfxpreviewalive", &alive.to_string());
        platform::set_hook("vfxtime", &format!("{:.2}", p.time()));
        platform::set_hook("vfxpreviewerror", p.error.as_deref().unwrap_or(""));
        let batches = p.drawn().map_or(0, |fx| crate::vfx_draw::draw(fx, &content, self.hours, None).batches.len());
        platform::set_hook("vfxbatches", &batches.to_string());
    }
}

/// The simulation alone: each live particle a dot in its colour, seen from the front (x across,
/// y up), the system's bounds filling the box.
fn points(ui: &mut egui::Ui, p: &Preview) {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(120.0), 180.0), egui::Sense::hover());
    mark("uiVfxPoints", &r);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_gray(18));
    painter.text(rect.left_top() + egui::vec2(6.0, 4.0), egui::Align2::LEFT_TOP, "simulation only", egui::FontId::proportional(11.0), Color32::from_gray(120));
    let Some(fx) = p.effects() else { return };
    for (_, i) in fx.instances() {
        let (centre, half) = i.bounds();
        let scale = rect.height() * 0.45 / half.x.max(half.y).max(0.01);
        let anchor = i.anchor();
        for e in i.emitters() {
            let ps = e.particles;
            for (pos, c) in ps.position().iter().zip(ps.color()) {
                let w = anchor.to_world(*pos) - centre;
                let at = rect.center() + egui::vec2(w.x, -w.y) * scale;
                let col = Color32::from_rgba_unmultiplied((c[0].clamp(0.0, 1.0) * 255.0) as u8, (c[1].clamp(0.0, 1.0) * 255.0) as u8, (c[2].clamp(0.0, 1.0) * 255.0) as u8, (c[3].clamp(0.2, 1.0) * 255.0) as u8);
                painter.circle_filled(at, 2.0, col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A looping system: 8 glowing motes a second, each living a second, a user parameter.
    const MOTES: &str = r##"{
      "id": "motes_preview",
      "name": "Motes",
      "loop": true,
      "duration": 2.0,
      "bounds": { "centre": [0, 1, 0], "extent": [2, 2, 2] },
      "user": { "Heat": { "type": "float", "default": 1.0, "min": 0, "max": 4 } },
      "emitters": [{
        "id": "motes",
        "max_particles": 32,
        "update": [{ "module": "spawn_rate", "per_second": 8 }],
        "particle_spawn": [
          { "module": "initial_position", "shape": "sphere", "radius": 0.5, "offset": [0, 1, 0] },
          { "module": "initial_lifetime", "seconds": 1.0 }
        ],
        "renderers": [{ "type": "sprite", "texture": "#glow", "blend": "additive", "glow": 2 }]
      }]
    }"##;

    fn content(text: &str) -> Arc<Content> {
        let mut c = Content::default();
        c.vfx.put(serde_json::from_str(text).unwrap(), content::Space::Content);
        Arc::new(c)
    }

    fn hash(p: &Preview) -> u64 {
        p.effects().unwrap().instances().next().unwrap().1.hash()
    }

    fn quality() -> Quality {
        Quality { particles: 1.0, ..Default::default() }
    }

    /// Played on long, a looping system plays again after an edit from a bounded horizon, at
    /// the same point of its loop: never replayed for as long as it has played.
    #[test]
    fn a_long_played_loop_is_replayed_from_a_bounded_horizon() {
        assert_eq!(horizon(300, 60), 300, "within the bound: where it was");
        let h = horizon(36_017, 60);
        assert!(h <= MOST_REPLAYED && h % 60 == 17 && h > MOST_REPLAYED - 60, "{h}");
        assert_eq!((horizon(5_000, 0), horizon(5_000, 2_000)), (MOST_REPLAYED, MOST_REPLAYED), "no loop, or a loop longer than the bound");
        let mut p = Preview { on: true, ..Default::default() };
        let ground = vfx_sim::Flat(0.0);
        p.start(content(MOTES), ("motes_preview", String::new()), Vec3::ZERO, quality(), &ground, 3_000);
        assert_eq!(p.steps(), 3_000);
        let period = vfx_sim::steps_of(1.0);
        p.replay(quality(), &ground, horizon(p.steps(), period));
        assert!(p.steps() <= MOST_REPLAYED && p.steps() % period == 3_000 % period, "{}", p.steps());
        assert!(p.effects().unwrap().alive() > 0, "still playing");
    }

    /// Played frame by frame or scrubbed to the same time, the same particles; another seed,
    /// others.
    #[test]
    fn a_scrub_plays_it_again_from_its_seed() {
        let mut p = Preview { on: true, ..Default::default() };
        let ground = vfx_sim::Flat(0.0);
        p.start(content(MOTES), ("motes_preview", String::new()), Vec3::ZERO, quality(), &ground, 0);
        assert!(p.error.is_none(), "{:?}", p.error);
        for _ in 0..45 {
            p.advance(1.0 / 60.0, quality(), &ground);
        }
        let (steps, played) = (p.steps(), hash(&p));
        assert!(steps > 30 && p.effects().unwrap().alive() > 0);
        // scrubbed back to 0, then to that time: the same as played
        p.replay(quality(), &ground, 0);
        assert_eq!(p.steps(), 0);
        p.replay(quality(), &ground, vfx_sim::steps_of(vfx_sim::seconds(steps)));
        assert_eq!((p.steps(), hash(&p)), (steps, played));
        // paused, nothing moves
        p.paused = true;
        p.advance(0.5, quality(), &ground);
        assert_eq!(hash(&p), played);
        // another seed, other particles
        p.seed = 7;
        p.replay(quality(), &ground, steps);
        assert_ne!(hash(&p), played);
    }

    /// An edit to the record shows: the preview is stale and plays the new one.
    #[test]
    fn an_edited_record_plays_anew() {
        let mut p = Preview { on: true, ..Default::default() };
        let ground = vfx_sim::Flat(0.0);
        p.start(content(MOTES), ("motes_preview", "a".into()), Vec3::ZERO, quality(), &ground, 120);
        assert!(!p.stale("motes_preview", "a") && p.stale("motes_preview", "b") && p.stale("other", "a"));
        let before = p.effects().unwrap().alive();
        let fewer = MOTES.replace("\"per_second\": 8", "\"per_second\": 2");
        p.start(content(&fewer), ("motes_preview", "b".into()), Vec3::ZERO, quality(), &ground, 120);
        assert!(p.effects().unwrap().alive() < before, "fewer motes after the edit");
        // one that can't play says why
        let broken = MOTES.replace("\"max_particles\": 32", "\"max_particles\": 99999");
        p.start(content(&broken), ("motes_preview", "c".into()), Vec3::ZERO, quality(), &ground, 0);
        assert!(p.error.is_some());
        p.stop();
        assert!(p.effects().is_none());
    }

    fn editor() -> MapEditor {
        let dir = std::env::temp_dir().join("battle-frontier-vfx-preview");
        let mut ed = MapEditor::new(content(MOTES), None, crate::platform::Files::new(dir.to_str().unwrap()));
        let mut map = world::WorldMap::new("vfx_field", "Vfx field", 16, 16, "grass");
        map.level.iter_mut().for_each(|l| *l = 2);
        ed.map = map;
        ed.cam.target = Vec3::new(8.0, 2.0 * ed.level_height, 8.0);
        ed.particles = 1.0;
        ed
    }

    fn panel(ctx: &egui::Context, ed: &mut MapEditor, events: Vec<egui::Event>) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        platform::clear_hooks();
        let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(screen), ..Default::default() }, |ui| ed.vfx_panel(ui));
        out.textures_delta.clear();
    }

    fn click(ctx: &egui::Context, ed: &mut MapEditor, name: &str) {
        let (x, y) = platform::hook(name).unwrap_or_else(|| panic!("{name} isn't drawn")).split_once(',').map(|(x, y)| (x.parse().unwrap(), y.parse().unwrap())).unwrap();
        let pos = egui::pos2(x, y);
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        panel(ctx, ed, vec![egui::Event::PointerMoved(pos), button(true)]);
        panel(ctx, ed, vec![button(false)]);
    }

    /// Switched on in the panel, the system plays at the camera's target and is drawn in the
    /// editor's frame beside the map's own (its glow's batch); simulation only, it isn't; the
    /// view pixelated while it asks, as it was after; the panel closed, it stops.
    #[test]
    fn the_preview_draws_in_the_editors_frame() {
        let ctx = egui::Context::default();
        crate::title::install_fonts(&ctx);
        let mut ed = editor();
        ed.open_vfx(super::super::vfx_edit::Picked::System("motes_preview".into()));
        panel(&ctx, &mut ed, vec![]);
        panel(&ctx, &mut ed, vec![]);
        assert_eq!(platform::hook("vfxpreview").as_deref(), Some("off"));
        click(&ctx, &mut ed, "uiVfxPreview");
        assert_eq!(platform::hook("vfxpreview").as_deref(), Some("playing"));
        for _ in 0..40 {
            ed.tick_vfx(1.0 / 30.0);
        }
        panel(&ctx, &mut ed, vec![]);
        let alive: usize = platform::hook("vfxpreviewalive").unwrap().parse().unwrap();
        assert!(alive >= 6, "{alive} motes");
        assert_eq!(platform::hook("vfxbatches").as_deref(), Some("1"));
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let f = ed.frame(0.0, rect);
        let b = f.particles.iter().find(|b| b.texture == "#glow").expect("its batch on the view");
        assert_eq!(b.instances.len(), alive);
        assert!(b.instances.iter().all(|i| (Vec3::from(i.pos) - (ed.cam.target + Vec3::Y)).length() < 0.6), "at the camera's target");
        assert!(ed.systems().is_none(), "the map's own systems untouched");
        // pause and restart
        click(&ctx, &mut ed, "uiVfxPause");
        assert_eq!(platform::hook("vfxpreview").as_deref(), Some("paused"));
        let t = ed.vfx_edit.preview.steps();
        ed.tick_vfx(0.5);
        assert_eq!(ed.vfx_edit.preview.steps(), t);
        click(&ctx, &mut ed, "uiVfxRestart");
        assert_eq!(ed.vfx_edit.preview.steps(), 0);
        // the user parameter has its slider
        assert!(platform::hook("uiVfxParam_Heat").is_some());
        // pixelation, put back after
        click(&ctx, &mut ed, "uiVfxPixelation");
        ed.tick_vfx(0.0);
        assert_eq!(ed.retro.pixelation, Some(DENSITY));
        click(&ctx, &mut ed, "uiVfxPixelation");
        ed.tick_vfx(0.0);
        assert_eq!(ed.retro.pixelation, None);
        // simulation only: points in the panel, nothing on the view
        click(&ctx, &mut ed, "uiVfxPause");
        ed.tick_vfx(0.5);
        click(&ctx, &mut ed, "uiVfxSimOnly");
        assert!(platform::hook("uiVfxPoints").is_some());
        assert_eq!(platform::hook("vfxbatches").as_deref(), Some("0"));
        assert!(ed.frame(0.0, rect).particles.is_empty());
        // the panel closed: it stops
        ed.vfx_edit.open = false;
        ed.tick_vfx(0.1);
        assert!(!ed.vfx_edit.preview.on && ed.vfx_edit.preview.effects().is_none());
    }
}
