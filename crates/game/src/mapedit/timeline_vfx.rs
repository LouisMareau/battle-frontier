//! The Timeline panel's particle systems: each `vfx` clip's system played as the battle stage
//! plays it (on the stand-in user or target, facing as they face, its user parameters from the
//! clip, seeded by the clip's place, stopped after the clip's `seconds` when it has some),
//! apart from the map's systems and drawn with them. They are played by steps from the
//! timeline's start: the playhead going back (a scrub, the loop starting over) or a clip
//! changed plays them again from their seeds, so a moment of the timeline always shows the
//! same particles.
//!
//! Hook for the checks: `tlvfxalive` (the particles alive in the Timeline's systems).

use std::collections::BTreeMap;

use content::Clip;
use glam::Vec3;
use world::vfx_sim::{self, Anchor, Effects};

use super::MapEditor;

pub(super) struct TimelineVfx {
    fx: Effects,
    /// the ability and the clips it was played from (another, or an edit, plays it anew)
    of: (String, Vec<Clip>),
    /// how many steps it has run since the timeline's start
    steps: u64,
    /// each vfx clip played so far, by its place: its system's key and the step it stops at
    /// (none: when it ends of itself)
    started: BTreeMap<usize, (Option<u64>, Option<u64>)>,
}

impl TimelineVfx {
    pub fn effects(&self) -> &Effects {
        &self.fx
    }
}

impl MapEditor {
    /// The Timeline's systems, played up to the playhead: none when it's closed or its ability
    /// has no vfx clip.
    pub(super) fn timeline_vfx_tick(&mut self) {
        let m = match self.tl_move() {
            Some(m) if self.tl.open && m.timeline.clips.iter().any(|c| c.kind == "vfx") => m,
            _ => {
                self.tl.vfx = None;
                crate::platform::set_hook("tlvfxalive", "0");
                return;
            }
        };
        let want = vfx_sim::steps_of(self.tl.t.max(0.0) as f32);
        let quality = self.vfx_quality();
        let stale = self.tl.vfx.as_ref().is_none_or(|v| v.steps > want || v.of.0 != m.id || v.of.1 != m.timeline.clips);
        if stale {
            // (made as the map's are: the emitters that ask for the GPU put there)
            let fx = self.new_effects();
            self.tl.vfx = Some(TimelineVfx { fx, of: (m.id.clone(), m.timeline.clips.clone()), steps: 0, started: BTreeMap::new() });
        }
        // where each clip plays (the actor's feet and facing as it starts), and where it stands now
        let place = |who: &str, t: f64| -> Anchor {
            let (feet, facing, _, _) = self.tl_pose(who, t);
            let a = facing.to_radians();
            Anchor { at: feet, forward: Vec3::new(-a.sin(), 0.0, a.cos()) }
        };
        let clips: Vec<(usize, u64, Anchor, Anchor)> = m
            .timeline
            .clips
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == "vfx")
            .map(|(i, c)| (i, vfx_sim::steps_of(c.at.max(0.0) as f32), place(&c.who, c.at), place(&c.who, self.tl.t)))
            .collect();
        let target = self.tl_pose("target", self.tl.t).0;
        let (hours, focus) = (self.hours, self.cam.target);
        let (map, lh) = (&self.map, self.level_height);
        let ground = |x: f32, z: f32| map.ground_at(x.floor() as i32, z.floor() as i32).map_or(0.0, |l| l as f32 * lh);
        let Some(v) = self.tl.vfx.as_mut() else { return };
        v.fx.set_quality(quality);
        v.fx.set_focus(focus);
        // the clips' starts and stops in order of their steps, each run up to, up to the playhead
        loop {
            let start = clips.iter().filter(|(i, s, ..)| *s <= want && !v.started.contains_key(i)).min_by_key(|(i, s, ..)| (*s, *i));
            let stop = v.started.iter().filter_map(|(&i, &(key, at))| Some((at?, i, key?))).filter(|(at, ..)| *at <= want).min();
            let next = match (start, stop) {
                (Some(&(_, s, ..)), Some((at, ..))) => s.min(at),
                (Some(&(_, s, ..)), None) => s,
                (None, Some((at, ..))) => at,
                (None, None) => break,
            };
            v.fx.run(next.saturating_sub(v.steps), &ground);
            v.steps = v.steps.max(next);
            if let Some((_, i, key)) = stop.filter(|(at, ..)| *at == next) {
                if let Some(inst) = v.fx.get_mut(key) {
                    inst.stop();
                }
                v.started.insert(i, (Some(key), None));
                continue;
            }
            let Some(&(i, s, anchor, _)) = start else { break };
            let c = &m.timeline.clips[i];
            let key = v.fx.play(&c.what, &c.params, i as u64, anchor);
            if let Some(inst) = key.and_then(|k| v.fx.get_mut(k)) {
                inst.set_engine(crate::vfx_draw::engine(&anchor, hours, quality.particles, anchor.at, target));
            }
            let ends = (c.seconds > 0.0).then(|| s + vfx_sim::steps_of(c.seconds as f32).max(1));
            v.started.insert(i, (key, ends));
        }
        // on whoever they're on, as they stand now
        for &(i, _, _, now) in &clips {
            if let Some(inst) = v.started.get(&i).and_then(|&(key, _)| v.fx.get_mut(key?)) {
                inst.set_anchor(now);
                inst.set_engine(crate::vfx_draw::engine(&now, hours, quality.particles, now.at, target));
            }
        }
        v.fx.run(want - v.steps, &ground);
        v.steps = want;
        crate::platform::set_hook("tlvfxalive", &v.fx.alive().to_string());
    }

    /// The Timeline's systems, as the view draws them.
    pub(super) fn timeline_effects(&self) -> Option<&Effects> {
        self.tl.vfx.as_ref().map(TimelineVfx::effects)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A burst of 6 glowing motes that live a second, on whoever its clip names.
    const BURST: &str = r##"{
      "id": "burst_check",
      "name": "Burst",
      "duration": 0.2,
      "bounds": { "centre": [0, 1, 0], "extent": [2, 2, 2] },
      "user": { "Count": { "type": "int", "default": 6, "min": 0, "max": 20 } },
      "scalability": { "max_distance": 30 },
      "emitters": [{
        "id": "motes",
        "max_particles": 32,
        "spawn": [{ "module": "spawn_burst", "count": 6, "at": 0.0 }],
        "particle_spawn": [
          { "module": "initial_position", "shape": "sphere", "radius": 0.4, "offset": [0, 1, 0] },
          { "module": "initial_velocity", "shape": "sphere", "speed": 0.5 },
          { "module": "initial_lifetime", "seconds": 1.0 }
        ],
        "renderers": [{ "type": "sprite", "texture": "#glow", "blend": "additive", "glow": 2 }]
      }]
    }"##;

    fn editor(clips: Vec<Clip>) -> MapEditor {
        let mut c = content::Content::default();
        c.vfx.put(serde_json::from_str(BURST).unwrap(), content::Space::Content);
        let mv = content::Move { id: "dance_check".into(), name: "Dance".into(), timeline: content::Timeline { seconds: 2.0, clips }, ..Default::default() };
        c.moves.put(mv, content::Space::Content);
        let dir = std::env::temp_dir().join("battle-frontier-timeline-vfx");
        let mut ed = MapEditor::new(Arc::new(c), None, crate::platform::Files::new(dir.to_str().unwrap()));
        ed.map = world::WorldMap::new("tl_field", "Timeline field", 16, 16, "grass");
        ed.cam.target = Vec3::new(8.0, 0.0, 8.0);
        ed.particles = 1.0;
        ed.open_timeline("dance_check");
        ed
    }

    fn vfx_clip(who: &str, at: f64, seconds: f64) -> Clip {
        Clip { kind: "vfx".into(), who: who.into(), at, seconds, what: "burst_check".into(), ..Default::default() }
    }

    fn at(ed: &mut MapEditor, t: f64) -> (usize, Vec<u64>) {
        ed.tl.t = t;
        ed.timeline_vfx_tick();
        let fx = ed.timeline_effects().expect("its systems");
        (fx.alive(), fx.instances().map(|(_, i)| i.hash()).collect())
    }

    /// A vfx clip's system plays once the playhead passes the clip, on the actor it names, and
    /// draws in the editor's frame; scrubbed back and forward again, it shows the same particles.
    #[test]
    fn a_vfx_clip_plays_as_the_playhead_passes_it() {
        let mut ed = editor(vec![vfx_clip("target", 0.5, 0.0)]);
        assert_eq!(at(&mut ed, 0.4).0, 0, "not yet");
        let (alive, hash) = at(&mut ed, 0.8);
        assert_eq!(alive, 6);
        let target = ed.tl_pose("target", 0.8).0;
        let f = ed.frame(0.0, egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0)));
        let b = f.particles.iter().find(|b| b.texture == "#glow").expect("its batch");
        assert_eq!(b.instances.len(), 6);
        assert!(b.instances.iter().all(|p| (Vec3::from(p.pos) - (target + Vec3::Y)).length() < 0.8), "round the target");
        at(&mut ed, 1.2);
        assert_eq!(at(&mut ed, 0.8), (alive, hash), "scrubbed back: the same particles");
        assert_eq!(at(&mut ed, 0.2).0, 0, "before the clip again");
    }

    /// An area system's clip plays at the system's own size (a clip gives none), round the
    /// actor it names and turned with them: its motes over the 6 by 2 rect in the actor's frame.
    #[test]
    fn an_area_systems_clip_plays_at_its_own_size() {
        const MEADOW: &str = r##"{ "id": "meadow_check", "placement": "area", "area": { "size": [6, 2] }, "bounds": { "centre": [0, 1, 0], "extent": [1, 1, 1] },
          "emitters": [{ "id": "motes", "max_particles": 64, "spawn": [{ "module": "spawn_burst", "count": 40 }],
            "particle_spawn": [{ "module": "initial_position", "offset": [0, 0.5, 0] }, { "module": "initial_lifetime", "seconds": 2.0 }],
            "renderers": [{ "type": "sprite", "texture": "#glow", "blend": "additive", "glow": 2 }] }] }"##;
        let mut ed = editor(vec![Clip { what: "meadow_check".into(), ..vfx_clip("target", 0.0, 0.0) }]);
        let mut c = (*ed.content).clone();
        c.vfx.put(serde_json::from_str(MEADOW).unwrap(), content::Space::Content);
        ed.content = Arc::new(c);
        assert_eq!(at(&mut ed, 0.5).0, 40);
        let (_, i) = ed.timeline_effects().unwrap().instances().next().unwrap();
        assert_eq!(i.area(), Some([6.0, 2.0]));
        let (feet, facing, _, _) = ed.tl_pose("target", 0.5);
        let a = facing.to_radians();
        assert_eq!(i.anchor(), Anchor { at: feet, forward: Vec3::new(-a.sin(), 0.0, a.cos()) }, "on the target, facing as they face");
        let local = i.emitter("motes").unwrap().particles.position();
        assert!(local.iter().all(|p| p.x.abs() <= 3.0 && p.z.abs() <= 1.0 && p.y == 0.5), "{local:?}");
    }

    /// A clip with `seconds` stops its system then (the particles alive live on); a timeline
    /// with no vfx clip, or closed, has no systems.
    #[test]
    fn a_clip_with_seconds_stops_and_none_plays_without_one() {
        let mut ed = editor(vec![vfx_clip("user", 0.0, 0.1)]);
        assert_eq!(at(&mut ed, 0.5).0, 6);
        let v = ed.tl.vfx.as_ref().unwrap();
        assert!(v.started.values().all(|(_, ends)| ends.is_none()), "stopped at its time");
        ed.tl.open = false;
        ed.timeline_vfx_tick();
        assert!(ed.timeline_effects().is_none());
        let mut plain = editor(vec![Clip { kind: "motion".into(), what: "hop".into(), ..Default::default() }]);
        plain.timeline_vfx_tick();
        assert!(plain.timeline_effects().is_none());
    }
}
