//! The Build tool's Doors and windows: a door or a window put at a point on a wall face of the
//! volume layer (`WorldMap::wall_openings`), not on a cell. The point under the pointer is found
//! on the face it's over, in sixteenths of a cell (free, so it saves exactly and never steps);
//! a click puts the kind picked in the Build panel there, centred on the pointer; a press on one
//! put and a drag moves it; Erase over one takes it out before any block. Shift snaps: along the
//! wall to quarter cells, or to the middle of its straight run and the middles between that and
//! its ends, or to a neighbour's spacing; up to the kind's sill, or to a neighbour's height. What
//! `WorldMap::can_open` refuses is said and changes nothing. A gesture is one undo step, the
//! solver's window pieces the hole cuts into pinned as plain walls in it (`laid::pin_walls`);
//! one that changes nothing makes none.

use content::{Level, Prop, WallOpening};
use glam::Vec3;
use world::{NoOpening, WorldMap};

use super::blocks::pick;
use super::{hint, mark, section, MapEditor};

/// How near (sixteenths) a run's middle or a neighbour's spacing must be for Shift to take it
/// over the nearest quarter cell.
const SNAP: i32 = 4;

/// A point on a wall face, under the pointer: the face's side (its place in
/// `WallOpening::SIDES`), the line the face stands on (x for an east or west face, z for a north
/// or south one), the point along the map's own axis and up from level 0, both in sixteenths of
/// a cell, and the slab of the block hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WallPoint {
    pub side: usize,
    pub line: i32,
    pub along: i32,
    pub up: i32,
    pub slab: Level,
}

/// A press on a door or window put: which one, and where the pointer took it from its centre
/// and its bottom (sixteenths), so it doesn't jump to the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Drag {
    pub i: usize,
    pub grab: (i32, i32),
}

/// The Doors and windows place's state, under the Build tool.
#[derive(Default)]
pub(super) struct OpeningTool {
    /// the kind picked in the Build panel (none: the first door)
    pub kind: Option<String>,
    /// what a click (or the drag under way) puts now, and whether it may
    pub aim: Option<(WallOpening, Result<(), NoOpening>)>,
    /// the press was on one put: it's moved as it's let go
    pub drag: Option<Drag>,
    /// Erase pressed over one: it's taken out as it's let go
    pub erase: Option<usize>,
    /// what the status line was told while hovering (`openings_says`): taken back once the
    /// pointer is where a click may put one
    pub said: Option<String>,
    /// the point on a wall under the pointer this frame (none: off the walls)
    pub point: Option<WallPoint>,
    /// where the pointer was when the last gesture was let go: the status line keeps that
    /// gesture's answer ("put", or why not) till the pointer leaves the point
    pub kept: Option<WallPoint>,
    /// the place had the pointer this frame (`openings_input`); none, and what it aimed at is
    /// let go (`openings_unseen`)
    pub seen: bool,
}

/// The wall face point a ray meets first: on a block's side (not its top or underside), on the
/// map; none elsewhere.
pub(super) fn wall_point(map: &WorldMap, lh: f32, origin: Vec3, dir: Vec3) -> Option<WallPoint> {
    let hit = pick(map, lh, origin, dir).filter(|h| h.block && h.face[1] == 0 && map.inside(h.at.0, h.at.1))?;
    let (x, z, slab) = hit.at;
    let (side, line, axis) = match (hit.face[0], hit.face[2]) {
        (0, -1) => (0, z, 0),
        (1, 0) => (1, x + 1, 2),
        (0, 1) => (2, z + 1, 0),
        _ => (3, x, 2),
    };
    let d = dir.to_array();
    let across = 2 - axis;
    if d[across].abs() < 1e-6 {
        return None;
    }
    let p = origin + dir * ((line as f32 - origin.to_array()[across]) / d[across]);
    let along = (p.to_array()[axis] * 16.0).round() as i32;
    let up = (p.y / lh * 16.0).round() as i32;
    Some(WallPoint { side, line, along, up, slab })
}

/// The face cell `k` along a wall: the cell whose block carries the face (as `WallOpening::faces`).
fn face_cell(side: usize, line: i32, k: i32) -> [i32; 2] {
    match side {
        0 => [k, line],
        1 => [line - 1, k],
        2 => [k, line - 1],
        _ => [line, k],
    }
}

/// The opening of `kind` (its own size `w`, `h`: 0 for the kind's) on wall `side`, `line`, its
/// centre at `centre` along the map's axis and its bottom at `bottom` up from level 0, both in
/// sixteenths: named by the face cell under its centre and the slab under its bottom, so `u`
/// and `v` stay within that face.
pub(super) fn opening_on(kind: &str, (w, h): (u16, u16), side: usize, line: i32, centre: i32, bottom: i32) -> WallOpening {
    // the faces looking north and east run from their east and south ends, seen from outside
    let reversed = side < 2;
    let k = if reversed { (centre - 1).div_euclid(16) } else { centre.div_euclid(16) };
    let u = if reversed { 16 * (k + 1) - centre } else { centre - 16 * k };
    let slab = bottom.div_euclid(16).clamp(Level::MIN as i32, Level::MAX as i32);
    WallOpening { kind: kind.into(), at: face_cell(side, line, k), side: WallOpening::SIDES[side].into(), slab: slab as Level, u, v: bottom - 16 * slab, w, h }
}

/// An opening's wall (`side`, `line`), its centre along the map's axis and its bottom up from
/// level 0, in sixteenths (none: not a side).
pub(super) fn placed_at(o: &WallOpening, size: (i32, i32)) -> Option<(usize, i32, i32, i32)> {
    let (line, along, up) = o.span(size)?;
    Some((o.side_index()?, line, (along[0] + along[1]) / 4, up[0]))
}

/// The door or window put on the map whose box the point is in (its index in `wall_openings`).
pub(super) fn opening_under(map: &WorldMap, content: &content::Content, p: WallPoint) -> Option<usize> {
    map.wall_openings.iter().position(|o| {
        let size = o.size(content.props.get(&o.kind));
        o.side_index() == Some(p.side) && o.span(size).is_some_and(|(line, along, up)| line == p.line && along[0] <= 2 * p.along && 2 * p.along <= along[1] && up[0] <= p.up && p.up <= up[1])
    })
}

impl MapEditor {
    /// The doors and windows one can pick: the props of those categories, doors first, by name.
    pub(super) fn opening_kinds(&self) -> Vec<&Prop> {
        let mut kinds: Vec<&Prop> = self.content.props.iter().filter(|p| p.category == "door" || p.category == "window").collect();
        kinds.sort_by(|a, b| (a.category != "door", &a.name).cmp(&(b.category != "door", &b.name)));
        kinds
    }

    /// The kind a click puts: the one picked, else the first door.
    pub(super) fn opening_kind(&self) -> Option<String> {
        let kinds = self.opening_kinds();
        match &self.blocks.opening.kind {
            Some(k) if kinds.iter().any(|p| p.id == *k) => Some(k.clone()),
            _ => kinds.first().map(|p| p.id.clone()),
        }
    }

    /// The Build panel's part for Doors and windows: the kinds to pick from.
    pub(super) fn openings_panel(&mut self, ui: &mut egui::Ui) {
        section(ui, "Doors and windows");
        hint(ui, "Click a wall to put the one picked, centred on the pointer, anywhere along it. Press on one and drag to move it; Erase takes one out. Shift snaps: quarter cells along the wall, its middle, the kind's sill, a neighbour's height and spacing.");
        let picked = self.opening_kind();
        let mut pick = None;
        for p in self.opening_kinds() {
            let r = ui.selectable_label(picked.as_deref() == Some(p.id.as_str()), format!("{} · {}", p.name, p.category));
            mark(&format!("uiOpeningKind_{}", p.id), &r);
            if r.clicked() {
                pick = Some(p.id.clone());
            }
        }
        if pick.is_some() {
            self.blocks.opening.kind = pick;
        }
    }

    /// The pointer on the map with Doors and windows: what a click (or the drag under way)
    /// would put is worked out (`aim`); a press on one put begins its drag. Nothing changes till
    /// it's let go (`openings_stroke_ends`).
    pub(super) fn openings_input(&mut self, origin: Vec3, dir: Vec3, hovered: bool, pressed: bool, shift: bool) {
        let p = if hovered { wall_point(&self.map, self.level_height, origin, dir) } else { None };
        if pressed && hovered {
            self.blocks.opening.drag = p.and_then(|p| {
                let i = opening_under(&self.map, &self.content, p)?;
                let o = &self.map.wall_openings[i];
                let (_, _, centre, bottom) = placed_at(o, o.size(self.content.props.get(&o.kind)))?;
                Some(Drag { i, grab: (centre - p.along, bottom - p.up) })
            });
            self.stroke = true;
        }
        // (while dragging, off any wall: where it was last seen fit)
        match p.and_then(|p| self.opening_aim(p, shift)) {
            Some(aim) => self.blocks.opening.aim = Some(aim),
            None if self.blocks.opening.drag.is_none() || !self.stroke => self.blocks.opening.aim = None,
            None => {}
        }
        (self.blocks.opening.point, self.blocks.opening.seen) = (p, true);
        self.openings_says(p);
    }

    /// A frame the place didn't have the pointer (off the view, another tool or place in hand):
    /// nothing is aimed at any more, unless a drag is under way (it keeps where it was last seen
    /// fit), so no ghost is left behind, and what the status line was told is taken back.
    pub(super) fn openings_unseen(&mut self) {
        if std::mem::take(&mut self.blocks.opening.seen) {
            return;
        }
        let t = &mut self.blocks.opening;
        if !(self.stroke && t.drag.is_some()) {
            t.aim = None;
        }
        (t.point, t.kept) = (None, None);
        if t.said.take().is_some_and(|said| said == self.status) {
            self.status.clear();
        }
    }

    /// While hovering (no stroke), the status line says why a click wouldn't put the door or
    /// window the ghost shows red, as the click itself would. It speaks only when that changes,
    /// so a click's own message stays till then, and not at all while the pointer is still on
    /// the point a gesture was let go at (`kept`: right after a put, the door just put is what
    /// the ghost overlaps); the pointer moving where one may go (or off the walls) takes back
    /// what it said.
    fn openings_says(&mut self, p: Option<WallPoint>) {
        if self.stroke {
            return;
        }
        if p.is_some() && p == self.blocks.opening.kept {
            return;
        }
        self.blocks.opening.kept = None;
        let say = match &self.blocks.opening.aim {
            Some((o, Err(no))) => Some(format!("Doors and windows: {} at {}, {} level {} side {} not put, {}", o.kind, o.at[0], o.at[1], o.slab, o.side, no.why())),
            _ => None,
        };
        let said = &mut self.blocks.opening.said;
        match say {
            Some(say) if said.as_ref() != Some(&say) => {
                self.status = say.clone();
                *said = Some(say);
            }
            Some(_) => {}
            None => {
                if said.take().is_some_and(|said| said == self.status) {
                    self.status.clear();
                }
            }
        }
    }

    /// What goes at point `p`: the one dragged, moved by as much as the pointer, else the kind
    /// picked centred on the pointer; snapped with Shift; and whether `can_open` takes it.
    fn opening_aim(&self, p: WallPoint, shift: bool) -> Option<(WallOpening, Result<(), NoOpening>)> {
        let drag = self.blocks.opening.drag.filter(|_| self.stroke);
        let (kind, own, grab) = match drag.and_then(|d| Some((d, self.map.wall_openings.get(d.i)?))) {
            Some((d, o)) => (o.kind.clone(), (o.w, o.h), d.grab),
            None => {
                let kind = self.opening_kind()?;
                let h = WallOpening::default().size(self.content.props.get(&kind)).1;
                (kind, (0, 0), (0, -(h / 2)))
            }
        };
        let prop = self.content.props.get(&kind);
        let size = WallOpening { w: own.0, h: own.1, ..Default::default() }.size(prop);
        let (mut centre, mut bottom) = (p.along + grab.0, p.up + grab.1);
        let except = drag.map(|d| d.i);
        if shift {
            let sill = prop.map_or(0, |k| (k.sill * 16.0).round() as i32);
            (centre, bottom) = self.snapped(p, (centre, bottom), size, sill, except);
        }
        let o = opening_on(&kind, own, p.side, p.line, centre, bottom);
        let ok = self.map.can_open(&o, except, &self.content);
        Some((o, ok))
    }

    /// Shift's snap of a free centre and bottom on the wall of point `p`: along, the middle of
    /// the straight run the point is on and the middles between it and the run's ends, or a
    /// neighbour's spacing (another on the wall within a cell: as far from it as it is from the
    /// next), when one is within `SNAP`, else the nearest quarter cell; up, a neighbour's
    /// height, else the kind's `sill` above the slab floor nearest it.
    fn snapped(&self, p: WallPoint, (centre, bottom): (i32, i32), (w, _): (i32, i32), sill: i32, except: Option<usize>) -> (i32, i32) {
        let d = [[0, -1], [1, 0], [0, 1], [-1, 0]][p.side];
        let open = |k: i32| self.map.open_face(face_cell(p.side, p.line, k), p.slab as i32, d);
        let mut special = vec![];
        let k = centre.div_euclid(16);
        if open(k) {
            let (mut a, mut b) = (k, k);
            while open(a - 1) && a - k > -256 {
                a -= 1;
            }
            while open(b + 1) && b - k < 256 {
                b += 1;
            }
            let len = 16 * (b + 1 - a);
            special.extend((1..4).map(|q| 16 * a + (len * q + 2) / 4));
        }
        // the others on this wall, by centre: (centre, bottom, half width)
        let mut others: Vec<(i32, i32, i32)> = self
            .map
            .wall_openings
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != except)
            .filter_map(|(_, o)| {
                let size = o.size(self.content.props.get(&o.kind));
                let (side, line, c, b) = placed_at(o, size)?;
                (side == p.side && line == p.line).then_some((c, b, size.0 / 2))
            })
            .collect();
        others.sort();
        let near: Vec<&(i32, i32, i32)> = others.iter().filter(|(c, _, half)| (c - centre).abs() - half - w / 2 <= 16).collect();
        for &&(c, _, _) in &near {
            let next = others.iter().filter(|o| o.0 != c).map(|o| (o.0 - c).abs()).min();
            if let Some(gap) = next {
                special.extend([c - gap, c + gap]);
            }
        }
        let quarter = (centre as f32 / 4.0).round() as i32 * 4;
        let centre = special.into_iter().filter(|s| (s - centre).abs() <= SNAP).min_by_key(|s| (s - centre).abs()).unwrap_or(quarter);
        let bottom = match near.iter().min_by_key(|(c, _, _)| (c - centre).abs()) {
            Some(&&(_, b, _)) => b,
            None => 16 * ((bottom - sill) as f32 / 16.0).round() as i32 + sill,
        };
        (centre, bottom)
    }

    /// The gesture let go: the one dragged moved where the pointer took it, or the kind picked
    /// put at the click, as one undo step with the window pieces its hole cuts into pinned as
    /// plain walls; refused, or nothing changed: no undo step, and the status says why.
    pub(super) fn openings_stroke_ends(&mut self) {
        let drag = self.blocks.opening.drag.take();
        // its answer stays in the status line while the pointer stays where it was let go
        self.blocks.opening.kept = self.blocks.opening.point;
        let Some((o, ok)) = self.blocks.opening.aim.clone() else {
            if drag.is_none() {
                self.status = "Doors and windows: click a block's side to put one".into();
            }
            return;
        };
        let what = format!("{} at {}, {} level {} side {}", o.kind, o.at[0], o.at[1], o.slab, o.side);
        if let Err(why) = ok {
            self.status = format!("Doors and windows: {what} not {}, {}", if drag.is_some() { "moved" } else { "put" }, why.why());
            return;
        }
        if drag.is_some_and(|d| self.map.wall_openings.get(d.i) == Some(&o)) {
            return;
        }
        let was_dirty = self.dirty;
        self.checkpoint();
        let done = match drag {
            Some(d) => self.map.move_opening(d.i, o.clone(), &self.content),
            None => self.map.put_opening(o.clone(), &self.content),
        };
        if let Err(why) = done {
            self.undo.pop();
            self.dirty = was_dirty;
            self.status = format!("Doors and windows: {what} not put, {}", why.why());
            return;
        }
        let pinned = match world::laid::Hole::of(&o, &self.content, self.level_height) {
            Some(hole) => world::laid::pin_walls(&mut self.map, &hole, self.level_height),
            None => 0,
        };
        self.need_buildings = true;
        let pinned = if pinned > 0 { format!(" ({pinned} window piece{} made plain wall)", if pinned == 1 { "" } else { "s" }) } else { String::new() };
        self.status = format!("Doors and windows: {what} {}, u {} v {}{pinned}", if drag.is_some() { "moved" } else { "put" }, o.u, o.v);
        self.blocks.opening.aim = None;
    }

    /// Erase pressed over a door or window: it's the one taken out as it's let go, not the
    /// block behind it (`blocks_stroke_ends`).
    pub(super) fn erase_opening_at(&mut self, origin: Vec3, dir: Vec3) -> bool {
        let i = wall_point(&self.map, self.level_height, origin, dir).and_then(|p| opening_under(&self.map, &self.content, p));
        self.blocks.opening.erase = i;
        i.is_some()
    }

    /// The door or window at `i` taken out, one undo step.
    pub(super) fn erase_opening(&mut self, i: usize) {
        if i >= self.map.wall_openings.len() {
            return;
        }
        self.checkpoint();
        let o = self.map.wall_openings.remove(i);
        self.need_buildings = true;
        self.status = format!("Doors and windows: {} at {}, {} level {} side {} taken out", o.kind, o.at[0], o.at[1], o.slab, o.side);
    }

    /// What the checks read: the map's doors and windows on wall faces
    /// ("kind,x,z,slab,side,u,v,w,h;…"), what a click puts now with "ok" or why not
    /// ("kind,x,z,slab,side,u,v,w,h|ok"), and the kind picked.
    pub(super) fn openings_hooks(&self) {
        let text = |o: &WallOpening| format!("{},{},{},{},{},{},{},{},{}", o.kind, o.at[0], o.at[1], o.slab, o.side, o.u, o.v, o.w, o.h);
        crate::platform::set_hook("wallopenings", &self.map.wall_openings.iter().map(text).collect::<Vec<_>>().join(";"));
        let aim = self.blocks.opening.aim.as_ref().map(|(o, ok)| format!("{}|{}", text(o), ok.map_or_else(|why| why.why(), |_| "ok")));
        crate::platform::set_hook("openingaim", &aim.unwrap_or_default());
        crate::platform::set_hook("openingkind", &self.opening_kind().unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::super::blocks::tests::{click, down, editor, game_content, stroke};
    use super::super::blocks::BuildPlace;
    use super::*;
    use content::ModuleLayer;

    /// A wall two blocks high along row 4, from x 2 to 8, laid by the solver; Doors and
    /// windows picked with the glass door.
    fn walled() -> MapEditor {
        let mut ed = editor(game_content());
        stroke(&mut ed, &[down(2, 4), down(8, 4)]);
        ed.level = 1;
        stroke(&mut ed, &[down(2, 4), down(8, 4)]);
        ed.level = 0;
        assert_eq!(ed.map.blocks.len(), 14);
        ed.blocks.place = BuildPlace::Openings;
        ed.blocks.opening.kind = Some("glass_door".into());
        ed
    }

    /// Level, from the south, at `x` along the wall and `up` sixteenths above level 0.
    fn at(ed: &MapEditor, x: f32, up: f32) -> (Vec3, Vec3) {
        (Vec3::new(x, up / 16.0 * ed.level_height, 12.0), Vec3::NEG_Z)
    }

    /// A press, a drag along the rays, the release, as the view gives them.
    fn gesture(ed: &mut MapEditor, rays: &[(Vec3, Vec3)], shift: bool) {
        for (k, &(o, d)) in rays.iter().enumerate() {
            ed.openings_input(o, d, true, k == 0, shift);
        }
        if ed.stroke {
            ed.openings_stroke_ends();
        }
        (ed.stroke, ed.blocks.opening.drag) = (false, None);
    }

    /// An opening as the tests read it: kind, cell, side, slab, u and v.
    type Put<'a> = (&'a str, [i32; 2], &'a str, Level, i32, i32);

    fn openings(ed: &MapEditor) -> Vec<Put<'_>> {
        ed.map.wall_openings.iter().map(|o| (o.kind.as_str(), o.at, o.side.as_str(), o.slab, o.u, o.v)).collect()
    }

    /// The pointer on a wall's side gives the point on it in sixteenths, the face named by
    /// the cell under it; the record made from a centre and a bottom gives them back.
    #[test]
    fn the_point_under_the_pointer_is_found_on_the_face() {
        let ed = walled();
        let lh = ed.level_height;
        let (o, d) = at(&ed, 3.3, 14.0);
        assert_eq!(wall_point(&ed.map, lh, o, d), Some(WallPoint { side: 2, line: 5, along: 53, up: 14, slab: 0 }));
        // from the north, the east end of the wall, and the ground: none
        let north = wall_point(&ed.map, lh, Vec3::new(5.5, 20.0 / 16.0 * lh, -3.0), Vec3::Z).unwrap();
        assert_eq!((north.side, north.line, north.along, north.slab), (0, 4, 88, 1));
        let east = wall_point(&ed.map, lh, Vec3::new(14.0, 0.5 * lh, 4.25), Vec3::NEG_X).unwrap();
        assert_eq!((east.side, east.line, east.along), (1, 9, 68));
        let (o, d) = down(5, 7);
        assert_eq!(wall_point(&ed.map, lh, o, d), None, "the ground's top");
        for side in 0..4 {
            for centre in [40, 47, 48, 49, 63] {
                let o = opening_on("glass_door", (0, 0), side, 5, centre, 21);
                assert!((0..=16).contains(&o.u) && (0..16).contains(&o.v), "{o:?}");
                let size = o.size(ed.content.props.get("glass_door"));
                assert_eq!(placed_at(&o, size), Some((side, 5, centre, 21)), "{o:?}");
            }
        }
    }

    /// A click puts the kind picked centred on the pointer, off the grid; Shift snaps it to a
    /// quarter cell and the sill, or to a neighbour's height; a press on one and a drag moves
    /// it; each one undo step, and one that changes nothing, or is refused, none.
    #[test]
    fn a_click_puts_a_door_a_drag_moves_it_and_shift_snaps() {
        let mut ed = walled();
        let steps = ed.undo.len();
        let ray = at(&ed, 3.3, 14.0);
        gesture(&mut ed, &[ray], false);
        assert_eq!(openings(&ed), [("glass_door", [3, 4], "s", 0, 5, 1)], "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 1);
        assert!(ed.status.starts_with("Doors and windows: glass_door at 3, 4 level 0 side s put"), "{}", ed.status);
        // Shift: the nearest quarter cell (100), the floor (a door's sill is 0)
        let ray = at(&ed, 6.1, 14.0);
        gesture(&mut ed, &[ray], true);
        assert_eq!(openings(&ed)[1], ("glass_door", [6, 4], "s", 0, 4, 0));
        assert_eq!(ed.undo.len(), steps + 2);
        // the first dragged along: it keeps where it was taken from, one undo step
        let rays = [at(&ed, 3.3, 14.0), at(&ed, 3.8, 15.0), at(&ed, 4.3, 14.0)];
        gesture(&mut ed, &rays, false);
        assert_eq!(openings(&ed), [("glass_door", [4, 4], "s", 0, 5, 1), ("glass_door", [6, 4], "s", 0, 4, 0)], "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 3);
        // a click on one: nothing moved, no undo step
        let ray = at(&ed, 4.3, 14.0);
        gesture(&mut ed, &[ray], false);
        assert_eq!(ed.undo.len(), steps + 3);
        // refused: over the other, no undo step, the status says why
        let before = ed.map.wall_openings.clone();
        let ray = at(&ed, 5.6, 14.0);
        gesture(&mut ed, &[ray], false);
        assert_eq!((ed.map.wall_openings.clone(), ed.undo.len()), (before.clone(), steps + 3));
        assert!(ed.status.ends_with("not put, it overlaps another door or window"), "{}", ed.status);
        let ray = at(&ed, 8.9, 14.0);
        gesture(&mut ed, &[ray], false);
        assert!(ed.status.ends_with("it leaves the wall (past a corner or the storey's top)"), "{}", ed.status);
        // a window with Shift beside the door: at the door's height
        ed.blocks.opening.kind = Some("small_window".into());
        let ray = at(&ed, 3.0, 20.0);
        gesture(&mut ed, &[ray], true);
        assert_eq!(openings(&ed)[0], ("small_window", [3, 4], "s", 0, 0, 1), "{}", ed.status);
        // and alone on the north face: its sill (11)
        let lh = ed.level_height;
        let (o, d) = (Vec3::new(5.4, 20.0 / 16.0 * lh, -3.0), Vec3::Z);
        gesture(&mut ed, &[(o, d)], true);
        let north: Vec<_> = openings(&ed).into_iter().filter(|o| o.2 == "n").collect();
        assert_eq!(north, [("small_window", [5, 4], "n", 0, 8, 11)], "{}", ed.status);
        // every gesture undone, one step each
        for _ in 0..5 {
            ed.undo();
        }
        assert!(ed.map.wall_openings.is_empty());
        assert_eq!(ed.undo.len(), steps);
    }

    /// Erase over a door takes the door, not the block behind it; on a block whose face a
    /// door's box covers, the block goes and the door with it, in the same undo step, and undo
    /// brings both back.
    #[test]
    fn erase_takes_a_door_first_and_a_wall_takes_its_doors() {
        let mut ed = walled();
        for x in [3.3, 6.1] {
            let ray = at(&ed, x, 14.0);
            gesture(&mut ed, &[ray], false);
        }
        assert_eq!(ed.map.wall_openings.len(), 2);
        let (steps, blocks) = (ed.undo.len(), ed.map.blocks.clone());
        ed.blocks.place = BuildPlace::Erase;
        let ray = at(&ed, 6.1, 10.0);
        click(&mut ed, ray);
        assert_eq!(openings(&ed), [("glass_door", [3, 4], "s", 0, 5, 1)], "{}", ed.status);
        assert_eq!((ed.map.blocks.clone(), ed.undo.len()), (blocks.clone(), steps + 1));
        assert!(ed.status.ends_with("taken out"), "{}", ed.status);
        // the block over the door, above its top (28): the block and the door go
        let ray = at(&ed, 3.4, 30.0);
        click(&mut ed, ray);
        assert!(ed.map.block_at(3, 4, 1).is_none() && ed.map.wall_openings.is_empty(), "{}", ed.status);
        assert_eq!(ed.undo.len(), steps + 2);
        ed.undo();
        assert_eq!((ed.map.blocks.clone(), openings(&ed)), (blocks, vec![("glass_door", [3, 4], "s", 0, 5, 1)]));
    }

    /// The solver's window pieces a door's hole cuts into are written as plain walls put by
    /// hand in the door's own undo step; undo gives the windows back.
    #[test]
    fn a_door_over_the_solvers_window_pins_a_plain_wall() {
        let mut ed = walled();
        let walls: Vec<usize> = ed.map.modules.iter().enumerate().filter(|(_, p)| p.layer == ModuleLayer::Volume && p.module == world::laid::WALL_PIECE).map(|(i, _)| i).collect();
        assert!(!walls.is_empty(), "the solver laid plain walls");
        for &i in &walls {
            ed.map.modules[i].module = world::laid::WINDOW_PIECE.into();
        }
        let was = ed.map.modules.clone();
        let steps = ed.undo.len();
        let ray = at(&ed, 5.5, 14.0);
        gesture(&mut ed, &[ray], false);
        assert_eq!(ed.undo.len(), steps + 1);
        let pinned: Vec<_> = ed.map.modules.iter().zip(&was).filter(|(now, then)| now != then).collect();
        assert!(!pinned.is_empty(), "{}", ed.status);
        for (now, then) in &pinned {
            assert_eq!((now.module.as_str(), now.by_hand, now.turn, now.flip), (world::laid::WALL_PIECE, true, then.turn, then.flip));
        }
        assert!(ed.status.contains("made plain wall"), "{}", ed.status);
        ed.undo();
        assert_eq!(ed.map.modules, was);
    }

    /// Hovering a wall, the ghost is the door a click would put, where it would go, its hole cut
    /// out of copies of the pieces round it only (the map's own pieces and doors as they were);
    /// a drag shows it where it's going; red, with why in the status line, where it's refused,
    /// and that taken back once the pointer is where one may go; none off the walls.
    #[test]
    fn the_ghost_shows_the_door_at_the_pointer_cut_into_the_pieces_round_it() {
        use super::super::ghost::{GhostKind, GHOST_BLUE, GHOST_RED, PIECE_ALPHA};
        // the middles of a mesh's triangles of one colour
        let tris = |m: &world::mesh::Mesh, rgb: [f32; 3]| -> Vec<Vec3> {
            m.indices.as_chunks::<3>().0.iter().filter(|t| m.vertices[t[0] as usize].color[..3] == rgb).map(|t| t.iter().map(|&i| Vec3::from(m.vertices[i as usize].pos)).sum::<Vec3>() / 3.0).collect()
        };
        let mut ed = walled();
        let (modules, put) = (ed.map.modules.clone(), ed.map.wall_openings.clone());
        let (o, d) = at(&ed, 3.3, 14.0);
        ed.openings_input(o, d, true, false, false);
        let g = ed.blocks_ghost().expect("a ghost over the wall");
        assert_eq!((g.kind, g.hook(), g.reason), (GhostKind::Openings, "openings|3,4,0||".to_string(), None));
        let door = g.opening.clone().unwrap();
        assert_eq!((door.at, door.side.as_str(), door.u, door.v), ([3, 4], "s", 5, 1), "what the click puts");
        ed.ghost_tick(0.0);
        let s = ed.ghost_scene().expect("drawn");
        let hole = world::laid::Hole::of(&door, &ed.content, ed.level_height).unwrap();
        let blue = tris(&s.plain, GHOST_BLUE);
        assert!(blue.iter().all(|c| !(c.cmpgt(hole.lo + 1e-3).all() && c.cmplt(hole.hi - 1e-3).all())), "the hole is cut out of the ghost's pieces");
        // on the wall's face, a hair out of the real one, either side of the hole
        let face: Vec<&Vec3> = blue.iter().filter(|c| c.z > 5.0 && c.z < 5.05).collect();
        assert!(face.iter().any(|c| c.x < hole.lo.x) && face.iter().any(|c| c.x > hole.hi.x), "{face:?}");
        // the reveal and the door are drawn in the hole; all at the ghost's alpha
        assert!(s.plain.vertices.iter().any(|v| v.color[..3] != GHOST_BLUE));
        assert!(s.plain.vertices.iter().chain(s.textured.values().flat_map(|m| m.vertices.iter())).all(|v| (v.color[3] - PIECE_ALPHA).abs() < 1e-6));
        assert_eq!((&ed.map.modules, &ed.map.wall_openings), (&modules, &put), "nothing on the map changed while hovering");

        // put, then another over it: red, and the status line says why
        gesture(&mut ed, &[(o, d)], false);
        assert_eq!(ed.map.wall_openings.len(), 1);
        let (o, d) = at(&ed, 3.6, 14.0);
        ed.openings_input(o, d, true, false, false);
        let g = ed.blocks_ghost().unwrap();
        assert_eq!((g.hook(), g.reason), ("openings|3,4,0|3,4,0|".to_string(), Some(NoOpening::Overlaps.why())));
        ed.ghost_tick(1.0);
        let s = ed.ghost_scene().unwrap();
        assert!(!tris(&s.plain, GHOST_RED).is_empty() && tris(&s.plain, GHOST_BLUE).is_empty(), "red");
        assert_eq!(ed.status, "Doors and windows: glass_door at 3, 4 level 0 side s not put, it overlaps another door or window");
        // where one may go, the status line takes it back
        let (o, d) = at(&ed, 6.5, 14.0);
        ed.openings_input(o, d, true, false, false);
        assert_eq!((ed.blocks_ghost().unwrap().reason, ed.status.as_str()), (None, ""));

        // a drag: the ghost where it's going, the map's door where it was till let go
        let (o, d) = at(&ed, 3.3, 14.0);
        ed.openings_input(o, d, true, true, false);
        let (o, d) = at(&ed, 4.3, 14.0);
        ed.openings_input(o, d, true, false, false);
        assert_eq!(ed.blocks_ghost().unwrap().opening.map(|o| (o.at, o.u)), Some(([4, 4], 5)));
        assert_eq!(ed.map.wall_openings[0].at, [3, 4]);
        ed.openings_stroke_ends();
        (ed.stroke, ed.blocks.opening.drag) = (false, None);
        assert_eq!(ed.map.wall_openings[0].at, [4, 4]);

        // off the walls: none
        let (o, d) = down(5, 7);
        ed.openings_input(o, d, true, false, false);
        assert!(ed.blocks_ghost().is_none());
    }

    /// The Ground brush raising the ground in front of a wall takes the window on it in the
    /// stroke's own undo step, and the map made smaller past a door takes the door; undo gives
    /// each back.
    #[test]
    fn raised_ground_and_a_smaller_map_take_their_openings_and_undo_gives_them_back() {
        let mut ed = walled();
        ed.blocks.opening.kind = Some("small_window".into());
        for x in [5.5, 3.9] {
            let ray = at(&ed, x, 10.0);
            gesture(&mut ed, &[ray], false);
        }
        assert_eq!(ed.map.wall_openings.len(), 2, "{}", ed.status);
        let (steps, was) = (ed.undo.len(), ed.map.wall_openings.clone());
        // a Ground stroke at level 1 on the cell in front of the first window
        (ed.tool, ed.set_level, ed.level, ed.brush) = (super::super::Tool::Ground, true, 1, 0);
        ed.checkpoint();
        ed.stroke = true;
        ed.paint_ground((5, 5));
        ed.stroke = false;
        assert_eq!(ed.map.level_at(5, 5), Some(1));
        assert_eq!(openings(&ed).iter().map(|o| o.1).collect::<Vec<_>>(), [[3, 4]]);
        assert_eq!(ed.undo.len(), steps + 1);
        ed.undo();
        assert_eq!(ed.map.wall_openings, was);
        // the map made 4 wide, as the Size Apply does: the window named on cell 3 reaches
        // cell 4's face, which is gone, so it goes too
        ed.checkpoint();
        ed.map.resize(4, 10, "grass");
        ed.map.prune_openings(&ed.content);
        assert!(ed.map.wall_openings.is_empty());
        ed.undo();
        assert_eq!(ed.map.wall_openings, was);
    }

    /// Right after a click, the pointer still on the point it was let go at: the status line
    /// keeps the click's answer, though the ghost there is red (it overlaps the door just put);
    /// moved off it, the status line says why again.
    #[test]
    fn the_status_keeps_the_clicks_answer_till_the_pointer_moves() {
        let mut ed = walled();
        let ray = at(&ed, 3.3, 14.0);
        gesture(&mut ed, &[ray], false);
        let put = ed.status.clone();
        assert!(put.starts_with("Doors and windows: glass_door at 3, 4 level 0 side s put, u 5 v 1"), "{put}");
        ed.openings_input(ray.0, ray.1, true, false, false);
        assert_eq!(ed.status, put, "the click's answer stays");
        assert_eq!(ed.blocks_ghost().unwrap().reason, Some(NoOpening::Overlaps.why()), "the ghost is red all the same");
        let moved = at(&ed, 3.5, 14.0);
        ed.openings_input(moved.0, moved.1, true, false, false);
        assert!(ed.status.ends_with("not put, it overlaps another door or window"), "{}", ed.status);
    }

    /// A frame the place doesn't have the pointer (off the view, or another place in hand)
    /// leaves nothing aimed at: no ghost, the `openingaim` hook's aim gone, and what the status
    /// line was told taken back; a drag under way keeps where it was last seen fit.
    #[test]
    fn the_ghost_goes_with_the_pointer_off_the_view_or_another_place() {
        let mut ed = walled();
        let ray = at(&ed, 3.3, 14.0);
        gesture(&mut ed, &[ray], false);
        // over the door just put, moved off the click's point: red, and said
        let over = at(&ed, 3.5, 14.0);
        ed.openings_input(over.0, over.1, true, false, false);
        ed.openings_unseen();
        assert!(ed.blocks_ghost().is_some() && ed.status.contains("not put"), "{}", ed.status);
        // the next frame with the pointer off the view
        ed.openings_unseen();
        assert!(ed.blocks.opening.aim.is_none() && ed.blocks_ghost().is_none());
        assert_eq!(ed.status, "", "what it said is taken back");
        // another place in hand: the same
        ed.openings_input(over.0, over.1, true, false, false);
        ed.openings_unseen();
        assert!(ed.blocks.opening.aim.is_some());
        ed.blocks.place = BuildPlace::Walls;
        ed.openings_unseen();
        assert!(ed.blocks.opening.aim.is_none());
        assert_eq!(ed.status, "");
        // a drag under way keeps where it was last seen fit, and is let go there
        ed.blocks.place = BuildPlace::Openings;
        ed.openings_input(ray.0, ray.1, true, true, false);
        let to = at(&ed, 4.3, 14.0);
        ed.openings_input(to.0, to.1, true, false, false);
        ed.openings_unseen();
        ed.openings_unseen();
        assert_eq!(ed.blocks.opening.aim.as_ref().map(|(o, _)| o.at), Some([4, 4]));
        ed.openings_stroke_ends();
        (ed.stroke, ed.blocks.opening.drag) = (false, None);
        assert_eq!(ed.map.wall_openings[0].at, [4, 4], "{}", ed.status);
    }
}
