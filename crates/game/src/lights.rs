//! The lights a frame draws: the lamps (the map's, the props', the creatures') and the lights
//! of the effects' particles, kept to the renderer's `MAX_LIGHTS` together. The lamps come
//! first, as before particles had any; the particles' have a budget of their own on top (the
//! Options' Particles: `Quality.particle_lights`), and when the whole passes `MAX_LIGHTS` it's
//! the farthest lamps that go, never a nearer one nor a particle's light kept by the budget.

use glam::Vec3;
use render::scene::{SpotLight, MAX_LIGHTS};

/// The lights kept of `lamps` and `particles` (each with its distance to the camera's target),
/// nearest first in each: at most `budget` of the particles' lights, and of the lamps as many
/// as there's room for beside them. The lamps are given back as they came (`L`: whatever the
/// producer draws one with, its glow too), the particles' lights as the renderer's.
pub fn merge<L>(mut lamps: Vec<(f32, L)>, mut particles: Vec<(f32, SpotLight)>, budget: usize) -> (Vec<L>, Vec<SpotLight>) {
    particles.sort_by(|a, b| a.0.total_cmp(&b.0));
    particles.truncate(budget.min(MAX_LIGHTS));
    lamps.sort_by(|a, b| a.0.total_cmp(&b.0));
    lamps.truncate(MAX_LIGHTS - particles.len());
    (lamps.into_iter().map(|(_, l)| l).collect(), particles.into_iter().map(|(_, l)| l).collect())
}

/// A particle system's light (a `light` renderer's, its colour, intensity and range as they
/// are this frame) at `pos`: a point light, as a lamp of kind "point" is. A `night_only` one is
/// as lit as the lamps are at `hours`, and none at all by day (not a dark light that counts
/// against the budget); any other whatever the time. (The bridge from the particle runtime to
/// the frame, `vfx_draw`, makes them.)
pub fn particle_light(color: Vec3, intensity: f32, range: f32, pos: Vec3, night_only: bool, hours: f32) -> Option<SpotLight> {
    let on = if night_only { crate::stage::lamps_at(hours) } else { 1.0 };
    if on <= 0.0 {
        return None;
    }
    let outer = std::f32::consts::PI;
    Some(SpotLight { pos, dir: Vec3::NEG_Y, color: color * (intensity * on), range, inner: outer - 0.001, outer })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(x: f32) -> SpotLight {
        particle_light(Vec3::ONE, 1.0, 4.0, Vec3::new(x, 1.0, 0.0), false, 12.0).expect("not night-only")
    }

    /// 40 lamps and 4 particle lights (budget 4): 32 in all, the 4 particle lights kept, the
    /// 28 nearest lamps kept and the 12 farthest dropped, whatever order they came in.
    #[test]
    fn the_farthest_lamps_make_room_for_the_particles_lights() {
        let lamps: Vec<(f32, usize)> = (0..40).rev().map(|k| (k as f32, k)).collect();
        let particles: Vec<(f32, SpotLight)> = (0..4).map(|k| (100.0 + k as f32, light(k as f32))).collect();
        let (kept, theirs) = merge(lamps, particles, 4);
        assert_eq!(kept.len() + theirs.len(), MAX_LIGHTS);
        assert_eq!(theirs.len(), 4, "the particles' lights kept, far as they are");
        assert_eq!(kept, (0..28).collect::<Vec<_>>(), "the nearest lamps kept, nearest first");
        // under the cap nothing goes
        let (kept, theirs) = merge((0..10).map(|k| (k as f32, k)).collect(), vec![(1.0, light(0.0))], 4);
        assert_eq!((kept.len(), theirs.len()), (10, 1));
    }

    /// A budget of 1 keeps the nearest particle light only; a budget of 0 none.
    #[test]
    fn a_budget_of_one_keeps_the_nearest_particle_light() {
        let particles = vec![(5.0, light(5.0)), (2.0, light(2.0)), (9.0, light(9.0))];
        let (_, theirs) = merge(Vec::<(f32, ())>::new(), particles.clone(), 1);
        assert_eq!(theirs.len(), 1);
        assert_eq!(theirs[0].pos.x, 2.0);
        assert!(merge(Vec::<(f32, ())>::new(), particles, 0).1.is_empty());
    }

    /// A particle's light is a point light (every way), at its intensity; a night-only one is
    /// no light at all by day (noon, and the day's edge at 7:00), dim at dusk and full at night.
    #[test]
    fn a_particle_light_is_a_point_light_lit_by_night_when_it_says() {
        let l = particle_light(Vec3::new(1.0, 0.5, 0.0), 2.0, 6.0, Vec3::ZERO, false, 12.0).unwrap();
        assert_eq!((l.color, l.range), (Vec3::new(2.0, 1.0, 0.0), 6.0));
        assert!(l.outer >= std::f32::consts::PI - 1e-6 && l.inner < l.outer);
        assert!(particle_light(Vec3::ONE, 2.0, 6.0, Vec3::ZERO, true, 12.0).is_none(), "none by day");
        assert!(particle_light(Vec3::ONE, 2.0, 6.0, Vec3::ZERO, true, 7.0).is_none(), "none at the day's edge");
        let dusk = particle_light(Vec3::ONE, 2.0, 6.0, Vec3::ZERO, true, 19.25).expect("dim at dusk");
        assert!(dusk.color.x > 0.0 && dusk.color.x < 2.0, "{dusk:?}");
        assert_eq!(particle_light(Vec3::ONE, 2.0, 6.0, Vec3::ZERO, true, 23.5).unwrap().color, Vec3::splat(2.0));
    }
}
