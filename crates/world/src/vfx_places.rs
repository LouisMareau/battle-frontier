//! Where the particle systems a map plays of itself stand: its own (`Map::vfx`, on the ground
//! at a cell, lifted) and its props' (`Prop::vfx`, from each placed prop's feet, turned with
//! it, as its lamp is: `lights`). Worked out when the map or the content changes, not every
//! frame: a big map has thousands of props.

use std::collections::BTreeMap;

use content::Content;
use glam::Vec3;
use serde_json::Value;

use crate::{QuickMap, WorldMap};

/// A particle system where it plays: its feet in the world, the way it faces (along the
/// ground) and its user parameters' values.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedVfx {
    pub system: String,
    pub at: Vec3,
    pub forward: Vec3,
    pub params: BTreeMap<String, Value>,
}

/// Every particle system the map plays of itself, its own first, then its props' in the
/// order they're placed (a ramp's copies laid along it: the first).
pub fn places(map: &WorldMap, content: &Content, level_height: f32) -> Vec<PlacedVfx> {
    let mut out = vec![];
    for v in &map.vfx {
        let (x, z) = (v.at[0] as f32, v.at[1] as f32);
        let ground = map.ground_at(x.floor() as i32, z.floor() as i32).map_or(0.0, |l| l as f32 * level_height);
        out.push(PlacedVfx { system: v.system.clone(), at: Vec3::new(x, ground + v.lift as f32, z), forward: Vec3::Z, params: v.params.clone() });
    }
    // the props playing some, looked up quickly for each of a big map's props
    let playing: QuickMap<&str, &content::Prop> = content.props.iter().filter(|p| !p.vfx.is_empty()).map(|p| (p.id.as_str(), p)).collect();
    if playing.is_empty() {
        return out;
    }
    for p in &map.props {
        let Some(&prop) = playing.get(p.prop.as_str()) else { continue };
        let Some(put) = map.puts(p, prop, level_height).into_iter().next() else { continue };
        let forward = put.way(Vec3::Z);
        let forward = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::Z);
        for v in &prop.vfx {
            let at = put.point(Vec3::new(v.at[0] as f32, v.at[1] as f32, v.at[2] as f32));
            out.push(PlacedVfx { system: v.system.clone(), at, forward, params: v.params.clone() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use content::{MapVfx, Placed, Prop, PropVfx};

    /// A map's own system stands on the ground at its cell, lifted; a prop's goes with the
    /// prop, turned with it; a prop with none plays nothing.
    #[test]
    fn systems_stand_on_the_ground_and_turn_with_their_props() {
        let mut content = Content::default();
        let well = Prop { id: "well".into(), category: "decoration".into(), footprint: [1, 1], vfx: vec![PropVfx { system: "mist".into(), at: [0.0, 1.0, 0.5], ..Default::default() }], ..Default::default() };
        let rock = Prop { id: "rock".into(), category: "rock".into(), footprint: [1, 1], ..Default::default() };
        content.props.put(well, content::Space::Content);
        content.props.put(rock, content::Space::Content);
        let mut map = WorldMap::new("m", "M", 8, 8, "grass");
        map.level.iter_mut().for_each(|l| *l = 2);
        map.vfx = vec![MapVfx { system: "flies".into(), at: [3.5, 4.5], lift: 1.0, ..Default::default() }];
        let place = |prop: &str, turn: f64| Placed { prop: prop.into(), at: [5.5, 5.5], level: 2, turn, ..Default::default() };
        map.props = vec![place("rock", 0.0), place("well", 90.0)];
        let got = places(&map, &content, 0.5);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].system.as_str(), got[0].at, got[0].forward), ("flies", Vec3::new(3.5, 2.0, 4.5), Vec3::Z));
        let feet = map.prop_foot(&map.props[1], 0.5);
        assert_eq!(got[1].system, "mist");
        assert!((got[1].at.y - (feet.y + 1.0)).abs() < 1e-5, "a cell up from its feet: {:?}", got[1].at);
        let ahead = Vec3::new(got[1].forward.x, 0.0, got[1].forward.z) * 0.5;
        assert!((got[1].at - (feet + Vec3::Y + ahead)).length() < 1e-4, "half a cell ahead of it, the way it's turned: {:?}", got[1]);
        assert!((got[1].forward - Vec3::Z).length() > 0.5, "turned with it");
    }
}
