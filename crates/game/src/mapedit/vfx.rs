//! Particle systems played on the map, in the editor and the overworld alike (`spawn_vfx`, the
//! `vfx:` page command, and those the map and its props play of themselves: `Map::vfx`,
//! `Prop::vfx`, spawned where they stand when the map opens and again when it or the content
//! changes them): stepped each frame at the runtime's pace over the map's ground,
//! dormant past their `max_distance` from the camera's target (the runtime's), culled by their
//! `bounds` against the camera's view, drawn as the renderer's particle batches, their lights
//! kept beside the lamps (`lights::merge`).

use std::collections::BTreeMap;

use eframe::egui_wgpu::RenderState;
use glam::Vec3;
use render::scene::SceneRenderer;
use world::vfx_sim::{Anchor, Effects, Quality};

use super::MapEditor;
use crate::platform::Load;
use crate::vfx_draw::Drawn;

/// The first seed of the systems the map and its props play of themselves (apart from those
/// spawned one by one, which count up from 0).
const PLACED_SEEDS: u64 = 1 << 32;

impl MapEditor {
    /// Plays particle system `id` at `at` with `params` (its user parameters' values), as long as
    /// it plays of itself: its key, or none when there's no such system or too many play
    /// already. Each one has a seed of its own (how many came before it), never the clock's.
    pub fn spawn_vfx(&mut self, id: &str, at: Vec3, params: &BTreeMap<String, serde_json::Value>) -> Option<u64> {
        let seed = self.vfx_spawned;
        self.vfx_spawned += 1;
        if self.systems.is_none() {
            self.systems = Some(self.new_effects());
        }
        self.systems.as_mut()?.play(id, params, seed, Anchor::at(at))
    }

    /// The content's systems made ready to play at the Options' quality, each emitter that asks
    /// for the GPU put there where the renderer can (`vfx_draw::place_on_gpu`): what every
    /// `Effects` of the editor is made from (the map's, the Timeline panel's).
    pub(super) fn new_effects(&mut self) -> Effects {
        let mut fx = Effects::from_content(&self.content, self.vfx_quality()).0;
        if self.vfx_resolver.can_compute() != self.particles_gpu {
            self.vfx_resolver = render::particles_gpu::Resolver::new(self.particles_gpu);
        }
        crate::vfx_draw::place_on_gpu(&mut fx, &mut self.vfx_resolver);
        fx
    }

    /// The content's systems changed (a `vfx` or `emitters` record edited, made or saved):
    /// every `Effects` made from them is made anew, the map's and its props' own playing
    /// again from their seeds, the Timeline panel's from its start.
    pub(super) fn vfx_content_changed(&mut self) {
        self.clear_vfx();
        self.tl.vfx = None;
    }

    /// Every particle system playing let go at once (the map's and its props' own start again).
    pub fn clear_vfx(&mut self) {
        self.systems = None;
        self.placed_vfx = (vec![], vec![]);
        self.placed_vfx_stale = true;
    }

    /// The systems the map and its props play of themselves, worked out again when they've
    /// changed, place by place: one whose system, parameters and rect are as they were plays on,
    /// carried to where it now stands (`set_anchor`, no restart); any other is let go and
    /// played anew, with the seed of its place among them, an area system over its rect
    /// (`PlacedVfx::size`); those past the end are let go. A place keeps its key, or none where
    /// the play was refused, so the keys stay in step with the places. The page's `vfxplaced`
    /// says how many play, written each time they're worked out.
    fn spawn_placed_vfx(&mut self) {
        if !self.placed_vfx_stale {
            return;
        }
        self.placed_vfx_stale = false;
        let places = world::vfx_places::places(&self.map, &self.content, self.level_height);
        let playing = |keys: &[Option<u64>]| keys.iter().flatten().count().to_string();
        if places == self.placed_vfx.0 {
            // nothing changed: they play on (none after none still says 0)
            crate::platform::set_hook("vfxplaced", &playing(&self.placed_vfx.1));
            return;
        }
        if !places.is_empty() && self.systems.is_none() {
            self.systems = Some(self.new_effects());
        }
        let (before, keys_before) = std::mem::take(&mut self.placed_vfx);
        let mut keys = Vec::with_capacity(places.len());
        if let Some(fx) = self.systems.as_mut() {
            for (i, p) in places.iter().enumerate() {
                let anchor = Anchor { at: p.at, forward: p.forward };
                match before.get(i).zip(keys_before.get(i).copied().flatten()) {
                    Some((q, key)) if q.system == p.system && q.params == p.params && q.size == p.size => {
                        if let Some(inst) = fx.get_mut(key) {
                            inst.set_anchor(anchor);
                        }
                        keys.push(Some(key));
                    }
                    was => {
                        if let Some(inst) = was.and_then(|(_, key)| fx.get_mut(key)) {
                            inst.stop();
                        }
                        keys.push(fx.play_sized(&p.system, &p.params, PLACED_SEEDS + i as u64, anchor, p.size));
                    }
                }
            }
            for &key in keys_before.iter().skip(places.len()).flatten() {
                if let Some(inst) = fx.get_mut(key) {
                    inst.stop();
                }
            }
        }
        crate::platform::set_hook("vfxplaced", &playing(&keys));
        self.placed_vfx = (places, keys);
    }

    /// The particle systems playing (none before the first is spawned).
    pub fn systems(&self) -> Option<&Effects> {
        self.systems.as_ref()
    }

    /// A point of the map's ground (where it stands at x, z; the sea's level off the map), or the
    /// camera's target when none is given.
    pub fn vfx_point(&self, at: Option<(f32, f32)>) -> Vec3 {
        match at {
            Some((x, z)) => Vec3::new(x, self.ground_height(x, z), z),
            None => self.cam.target,
        }
    }

    fn ground_height(&self, x: f32, z: f32) -> f32 {
        self.map.ground_at(x.floor() as i32, z.floor() as i32).map_or(0.0, |l| l as f32 * self.level_height)
    }

    pub(super) fn vfx_quality(&self) -> Quality {
        Quality { particles: self.particles, particle_lights: self.particle_lights.min(255) as u8 }
    }

    /// The systems playing, `dt` seconds on: told the time, the Options and where the camera
    /// looks, stepped at the runtime's pace over the map's ground; those done let go.
    pub(super) fn tick_vfx(&mut self, dt: f64) {
        // the Visual effects panel's preview, played apart
        self.tick_preview(dt);
        self.spawn_placed_vfx();
        if self.systems.is_none() {
            return;
        }
        let (quality, hours, focus) = (self.vfx_quality(), self.hours, self.cam.target);
        let (map, lh) = (&self.map, self.level_height);
        let ground = |x: f32, z: f32| map.ground_at(x.floor() as i32, z.floor() as i32).map_or(0.0, |l| l as f32 * lh);
        let Some(fx) = self.systems.as_mut() else { return };
        fx.set_quality(quality);
        fx.set_focus(focus);
        let keys: Vec<u64> = fx.instances().map(|(k, _)| k).collect();
        for key in keys {
            if let Some(i) = fx.get_mut(key) {
                let a = i.anchor();
                i.set_engine(crate::vfx_draw::engine(&a, hours, quality.particles, a.at, focus));
            }
        }
        fx.advance(dt, &ground);
    }

    /// What the systems playing draw, those the camera sees (the Visual effects panel's preview
    /// and the Timeline's vfx clips with them); `view_proj` none: all of them.
    fn vfx_drawn_by(&self, view_proj: Option<glam::Mat4>) -> Drawn {
        let mut out = match &self.systems {
            Some(fx) => crate::vfx_draw::draw(fx, &self.content, self.hours, view_proj),
            None => Drawn::default(),
        };
        for fx in [self.vfx_edit.preview.drawn(), self.timeline_effects()].into_iter().flatten() {
            let d = crate::vfx_draw::draw(fx, &self.content, self.hours, view_proj);
            out.batches.extend(d.batches);
            out.lights.extend(d.lights);
            out.textures.extend(d.textures);
            out.textures.sort();
            out.textures.dedup();
        }
        out
    }

    /// What the systems playing draw, those the camera sees.
    pub(super) fn vfx_drawn(&self) -> Drawn {
        self.vfx_drawn_by(Some(self.view_proj))
    }

    /// The pictures the systems playing draw, read from their files and sent to the GPU (one
    /// that can't be read is left out).
    pub(super) fn load_vfx(&mut self, r: &mut SceneRenderer, rs: &RenderState) {
        if self.systems.is_none() && self.vfx_edit.preview.drawn().is_none() && self.timeline_effects().is_none() {
            return;
        }
        let wanted = self.vfx_drawn_by(None).textures;
        for (key, pixelated) in wanted {
            if r.has_texture(&key) || self.vfx_failed.contains(&key) {
                continue;
            }
            self.files.request(&key);
            match self.files.get(&key) {
                Load::Pending => {}
                Load::Ready(bytes) => match image::load_from_memory(&bytes) {
                    Ok(img) => {
                        let img = img.to_rgba8();
                        r.add_texture(&rs.device, &rs.queue, &key, img.as_raw(), img.width(), img.height(), !pixelated);
                    }
                    Err(_) => {
                        self.vfx_failed.insert(key);
                    }
                },
                Load::Failed(_) => {
                    self.vfx_failed.insert(key);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A looping system: 8 glowing motes a second, each living a second.
    const MOTES: &str = r##"{
      "id": "motes_check",
      "name": "Motes",
      "loop": true,
      "duration": 1.0,
      "bounds": { "centre": [0, 1, 0], "extent": [2, 2, 2] },
      "scalability": { "max_distance": 20 },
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

    /// An area system: a burst of 40 still motes living two seconds, each at its point of the
    /// rect and half a cell up, over its own 6 by 2 cells.
    const MEADOW: &str = r##"{
      "id": "meadow_check",
      "name": "Meadow",
      "loop": true,
      "duration": 0,
      "placement": "area",
      "area": { "size": [6, 2] },
      "bounds": { "centre": [0, 1, 0], "extent": [1, 1, 1] },
      "scalability": { "max_distance": 30 },
      "emitters": [{
        "id": "motes",
        "max_particles": 64,
        "spawn": [{ "module": "spawn_burst", "count": 40 }],
        "particle_spawn": [
          { "module": "initial_position", "offset": [0, 0.5, 0] },
          { "module": "initial_lifetime", "seconds": 2.0 }
        ],
        "renderers": [{ "type": "sprite", "texture": "#glow", "blend": "additive", "glow": 2 }]
      }]
    }"##;

    fn editor() -> MapEditor {
        let mut c = content::Content::default();
        c.vfx.put(serde_json::from_str(MOTES).unwrap(), content::Space::Content);
        let dir = std::env::temp_dir().join("battle-frontier-vfx");
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(dir.to_str().unwrap()));
        let mut map = world::WorldMap::new("vfx_field", "Vfx field", 16, 16, "grass");
        map.level.iter_mut().for_each(|l| *l = 2);
        ed.map = map;
        ed.cam.target = Vec3::new(8.0, 2.0 * ed.level_height, 8.0);
        ed.particles = 1.0;
        ed
    }

    fn rect() -> egui::Rect {
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))
    }

    /// Spawned on the ground at a point, a system plays there (on the cells' level), draws in the
    /// frame once stepped, and is cleared; a system there isn't is refused.
    #[test]
    fn a_system_spawned_on_the_map_draws_and_clears() {
        let mut ed = editor();
        let at = ed.vfx_point(Some((6.5, 9.5)));
        assert_eq!(at, Vec3::new(6.5, 2.0 * ed.level_height, 9.5));
        assert_eq!(ed.vfx_point(None), ed.cam.target);
        assert!(ed.spawn_vfx("motes_check", at, &BTreeMap::new()).is_some());
        assert!(ed.spawn_vfx("nothing", at, &BTreeMap::new()).is_none());
        for _ in 0..30 {
            ed.tick_vfx(1.0 / 30.0);
        }
        let alive = ed.systems().map_or(0, |s| s.alive());
        assert!(alive >= 6, "{alive} motes");
        let f = ed.frame(0.0, rect());
        let b = f.particles.iter().find(|b| b.texture == "#glow").expect("its batch");
        assert_eq!(b.instances.len(), alive);
        assert!(b.instances.iter().all(|p| (Vec3::from(p.pos) - (at + Vec3::Y)).length() < 0.6), "round where it was spawned");
        ed.clear_vfx();
        assert!(ed.systems().is_none() && ed.frame(0.0, rect()).particles.is_empty());
    }

    /// The systems the map and its props play of themselves start with it, where they stand:
    /// the map's on its ground, the prop's from its feet. Worked out again with nothing changed,
    /// they play on as they were; the prop moved, its system goes with it (the one before let
    /// go); every system let go, they start again.
    #[test]
    fn the_maps_and_its_props_systems_play_where_they_stand() {
        let mut ed = editor();
        let mut c = (*ed.content).clone();
        let lamp = content::Prop { id: "glow_post".into(), category: "decoration".into(), footprint: [1, 1], vfx: vec![content::PropVfx { system: "motes_check".into(), at: [0.0, 1.0, 0.0], ..Default::default() }], ..Default::default() };
        c.props.put(lamp, content::Space::Content);
        ed.content = Arc::new(c);
        ed.map.vfx = vec![content::MapVfx { system: "motes_check".into(), at: [4.5, 4.5], ..Default::default() }];
        ed.map.props.push(content::Placed { prop: "glow_post".into(), at: [10.5, 10.5], level: 2, ..Default::default() });
        ed.tick_vfx(1.0 / 30.0);
        let places = |ed: &MapEditor| ed.systems().map(|s| s.instances().filter(|(_, i)| i.spawning()).map(|(_, i)| i.anchor().at).collect::<Vec<_>>()).unwrap_or_default();
        let lh = ed.level_height;
        assert_eq!(places(&ed), [Vec3::new(4.5, 2.0 * lh, 4.5), Vec3::new(10.5, 2.0 * lh + 1.0, 10.5)]);
        let keys = ed.placed_vfx.1.clone();
        ed.placed_vfx_stale = true;
        ed.tick_vfx(1.0 / 30.0);
        assert_eq!(ed.placed_vfx.1, keys, "nothing changed: played on");
        ed.map.props[0].at = [12.5, 10.5];
        ed.placed_vfx_stale = true;
        ed.tick_vfx(1.0 / 30.0);
        assert_eq!(places(&ed), [Vec3::new(4.5, 2.0 * lh, 4.5), Vec3::new(12.5, 2.0 * lh + 1.0, 10.5)]);
        ed.clear_vfx();
        ed.tick_vfx(1.0 / 30.0);
        assert_eq!(places(&ed).len(), 2, "started again");
    }

    /// The page's `vfxplaced` says how many the map now open places, 0 on a map with none: after
    /// a map with two in another editor (the menu's world, then `map:` opening a fresh editor),
    /// and after every system is let go (`vfx:off`) on a map that has none left.
    #[test]
    fn a_map_with_no_placed_systems_hooks_none() {
        let with_two = || {
            let mut ed = editor();
            let mut c = (*ed.content).clone();
            let lamp = content::Prop { id: "glow_post".into(), category: "decoration".into(), footprint: [1, 1], vfx: vec![content::PropVfx { system: "motes_check".into(), at: [0.0, 1.0, 0.0], ..Default::default() }], ..Default::default() };
            c.props.put(lamp, content::Space::Content);
            ed.content = Arc::new(c);
            ed.map.vfx = vec![content::MapVfx { system: "motes_check".into(), at: [4.5, 4.5], ..Default::default() }];
            ed.map.props.push(content::Placed { prop: "glow_post".into(), at: [10.5, 10.5], level: 2, ..Default::default() });
            ed.tick_vfx(1.0 / 30.0);
            assert_eq!(crate::platform::hook("vfxplaced").as_deref(), Some("2"));
            ed
        };
        // the menu's world placed two; the editor opened next, on a map with none
        let _menu = with_two();
        let mut ed = editor();
        ed.tick_vfx(1.0 / 30.0);
        assert_eq!(crate::platform::hook("vfxplaced").as_deref(), Some("0"), "a fresh editor on a map with none");
        // every system let go, then the map has none left
        let mut ed = with_two();
        ed.clear_vfx();
        ed.map.vfx.clear();
        ed.map.props.clear();
        ed.tick_vfx(1.0 / 30.0);
        assert_eq!(crate::platform::hook("vfxplaced").as_deref(), Some("0"), "let go, then a map with none");
    }

    /// A map's area system plays over its entry's rect (the system's own where the entry gives
    /// no size), each mote on the map's ground under it: those over the cells a level up stand a
    /// level higher than those over the anchor's.
    #[test]
    fn a_maps_area_system_plays_over_its_rect_on_the_ground() {
        let mut ed = editor();
        let mut c = (*ed.content).clone();
        c.vfx.put(serde_json::from_str(MEADOW).unwrap(), content::Space::Content);
        ed.content = Arc::new(c);
        // the cells from x 8 on a level up
        for z in 0..16 {
            for x in 8..16 {
                ed.map.level[z * 16 + x] = 3;
            }
        }
        let entry = |at: [f64; 2], size: [f64; 2]| content::MapVfx { system: "meadow_check".into(), at, size, ..Default::default() };
        ed.map.vfx = vec![entry([7.0, 8.0], [6.0, 2.0]), entry([4.0, 12.0], [0.0, 0.0])];
        ed.tick_vfx(1.0 / 30.0);
        assert_eq!(crate::platform::hook("vfxplaced").as_deref(), Some("2"));
        let played: Vec<(Option<[f32; 2]>, Vec<Vec3>)> = ed.systems().expect("they play").instances().map(|(_, i)| (i.area(), i.emitters().flat_map(|e| e.particles.position().iter().map(|p| i.anchor().to_world(*p)).collect::<Vec<_>>()).collect())).collect();
        assert_eq!(played.iter().map(|p| p.0).collect::<Vec<_>>(), [Some([6.0, 2.0]), Some([6.0, 2.0])], "the entry's rect, else the system's own");
        let (lh, wide) = (ed.level_height, &played[0].1);
        assert!(wide.len() == 40 && wide.iter().all(|p| (4.0..=10.0).contains(&p.x) && (7.0..=9.0).contains(&p.z)), "over its rect: {wide:?}");
        let (low, high): (Vec<&Vec3>, Vec<&Vec3>) = wide.iter().partition(|p| p.x < 8.0);
        assert!(!low.is_empty() && !high.is_empty(), "{} low, {} high", low.len(), high.len());
        assert!(low.iter().all(|p| (p.y - (2.0 * lh + 0.5)).abs() < 1e-5) && high.iter().all(|p| (p.y - (3.0 * lh + 0.5)).abs() < 1e-5), "on the ground under each: {wide:?}");
        assert!(played[1].1.iter().all(|p| (1.0..=7.0).contains(&p.x) && (11.0..=13.0).contains(&p.z)), "its own 6 by 2 round its place");
    }

    /// Out of the camera's view a system isn't drawn; past its `max_distance` from where the
    /// camera looks it's dormant (nothing alive), and plays again when the camera comes back.
    #[test]
    fn a_system_out_of_sight_is_culled_and_far_off_dormant() {
        let mut ed = editor();
        let at = ed.vfx_point(Some((8.0, 8.0)));
        ed.spawn_vfx("motes_check", at, &BTreeMap::new());
        for _ in 0..30 {
            ed.tick_vfx(1.0 / 30.0);
        }
        assert!(!ed.frame(0.0, rect()).particles.is_empty());
        // the camera looking far off, past its reach: out of sight, and dormant
        ed.cam.target = Vec3::new(200.0, 0.0, 200.0);
        assert!(ed.frame(0.0, rect()).particles.is_empty(), "culled out of sight");
        for _ in 0..10 {
            ed.tick_vfx(1.0 / 30.0);
        }
        assert_eq!(ed.systems().map(|s| s.alive()), Some(0), "dormant far off");
        ed.cam.target = at;
        for _ in 0..30 {
            ed.tick_vfx(1.0 / 30.0);
        }
        assert!(ed.systems().map_or(0, |s| s.alive()) > 0, "playing again in reach");
    }
}
