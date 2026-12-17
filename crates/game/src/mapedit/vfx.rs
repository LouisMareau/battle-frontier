//! Particle systems played on the map, in the editor and the overworld alike (`spawn_vfx`, the
//! `vfx:` page command): stepped each frame at the runtime's pace over the map's ground,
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

impl MapEditor {
    /// Plays particle system `id` at `at` with `params` (its user parameters' values), as long as
    /// it plays of itself: its key, or none when there's no such system or too many play
    /// already. Each one has a seed of its own (how many came before it), never the clock's.
    pub fn spawn_vfx(&mut self, id: &str, at: Vec3, params: &BTreeMap<String, serde_json::Value>) -> Option<u64> {
        let seed = self.vfx_spawned;
        self.vfx_spawned += 1;
        if self.systems.is_none() {
            let mut fx = Effects::from_content(&self.content, self.vfx_quality()).0;
            if self.vfx_resolver.can_compute() != self.particles_gpu {
                self.vfx_resolver = render::particles_gpu::Resolver::new(self.particles_gpu);
            }
            crate::vfx_draw::place_on_gpu(&mut fx, &mut self.vfx_resolver);
            self.systems = Some(fx);
        }
        self.systems.as_mut()?.play(id, params, seed, Anchor::at(at))
    }

    /// Every particle system playing let go at once.
    pub fn clear_vfx(&mut self) {
        self.systems = None;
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
    /// with them); `view_proj` none: all of them.
    fn vfx_drawn_by(&self, view_proj: Option<glam::Mat4>) -> Drawn {
        let mut out = match &self.systems {
            Some(fx) => crate::vfx_draw::draw(fx, &self.content, self.hours, view_proj),
            None => Drawn::default(),
        };
        if let Some(fx) = self.vfx_edit.preview.drawn() {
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
        if self.systems.is_none() && self.vfx_edit.preview.drawn().is_none() {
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
